//! System audio capture: WASAPI loopback of the default render endpoint, analysed by
//! [`crate::audio::Analyzer`] and published through [`SharedAudio`].
//!
//! The capture runs on its own thread in the multithreaded COM apartment and only while the
//! controller asks for it (an audio reactive package is visible). It waits on the stream's
//! event (`AUDCLNT_STREAMFLAGS_EVENTCALLBACK`) and on a stop event; loopback delivers no
//! packets while nothing plays, so wait timeouts feed silence to the analyzer and the values
//! decay to zero. A changed default device (checked every two seconds) or an invalidated one
//! restarts the session; other failures are retried with a growing delay.
//!
//! Stopping never waits for the thread: a WASAPI or MMDevice call can block for seconds (a
//! Bluetooth endpoint going away, the audio service restarting), and the controller, which
//! starts and stops the capture, must stay responsive. A stopped thread is retired; a new
//! capture thread first waits for its predecessor to end, so two never capture at once.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use windows::Win32::Foundation::{PROPERTYKEY, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient, IAudioClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::Win32::System::Threading::WaitForMultipleObjects;
use windows::core::GUID;

use super::util::{ComGuard, Event};
use crate::audio::format::{WAVE_FORMAT_EXTENSIBLE, downmix, sample_format};
use crate::audio::{Analyzer, AudioFrame, AudioStatus, SharedAudio};
use crate::control::ControlEvent;
use crate::service::Input;

/// `PKEY_Device_FriendlyName` (defined here to avoid pulling in the FunctionDiscovery API).
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
/// How often the default device is compared with the captured one.
const DEVICE_CHECK: Duration = Duration::from_secs(2);
/// Wait timeout while sound is playing or decaying.
const ACTIVE_TIMEOUT_MS: u32 = 100;
/// Wait timeout once everything decayed to silence.
const IDLE_TIMEOUT_MS: u32 = 500;
const RETRY_MIN: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(30);

/// Starts and stops the capture thread.
#[derive(Debug)]
pub(crate) struct AudioCapture {
    shared: SharedAudio,
    control: Sender<ControlEvent>,
    running: Option<(JoinHandle<()>, Arc<Event>)>,
    /// A stopped thread that may still be finishing a WASAPI call.
    retiring: Option<JoinHandle<()>>,
}

impl AudioCapture {
    pub(crate) fn new(shared: SharedAudio, control: Sender<ControlEvent>) -> Self {
        Self { shared, control, running: None, retiring: None }
    }

    /// The stopped thread, unless it has ended (then it is joined).
    fn take_retiring(&mut self) -> Option<JoinHandle<()>> {
        let handle = self.retiring.take()?;
        if handle.is_finished() {
            if handle.join().is_err() {
                tracing::error!("the audio capture thread panicked");
            }
            return None;
        }
        Some(handle)
    }

    /// Starts or stops the capture.
    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        if enabled == self.running.is_some() {
            return;
        }
        if enabled {
            let stop = match Event::manual() {
                Ok(e) => Arc::new(e),
                Err(e) => {
                    self.report(AudioStatus::Error { message: format!("CreateEvent: {e}") });
                    return;
                }
            };
            let (shared, control, thread_stop) = (self.shared.clone(), self.control.clone(), Arc::clone(&stop));
            let predecessor = self.take_retiring();
            match std::thread::Builder::new().name("fx-audio".into()).spawn(move || {
                if let Some(previous) = predecessor
                    && !wait_for_predecessor(previous, &thread_stop)
                {
                    return;
                }
                capture_thread(&thread_stop, &shared, &control);
            }) {
                Ok(handle) => self.running = Some((handle, stop)),
                Err(e) => self.report(AudioStatus::Error { message: format!("cannot start the capture thread: {e}") }),
            }
        } else {
            self.stop();
        }
    }

    /// Signals the thread to stop and retires it without waiting (it resets the shared values
    /// when it ends).
    fn stop(&mut self) {
        if let Some((handle, stop)) = self.running.take() {
            stop.set();
            // A thread that is still finishing replaces an older retired one: the newer one
            // waits for its predecessor, so waiting for it covers both.
            if let Some(older) = self.take_retiring() {
                drop(older);
            }
            self.retiring = Some(handle);
            self.shared.set(AudioFrame::default());
            self.report(AudioStatus::Stopped);
        }
    }

    fn report(&self, status: AudioStatus) {
        let _ = self.control.send(ControlEvent::Input(Input::Audio(status)));
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Waits until the previous capture thread ended; returns `false` if this one was stopped
/// meanwhile.
fn wait_for_predecessor(previous: JoinHandle<()>, stop: &Event) -> bool {
    while !previous.is_finished() {
        if stop.wait(Some(Duration::from_millis(50))) {
            return false;
        }
    }
    if previous.join().is_err() {
        tracing::error!("the audio capture thread panicked");
    }
    true
}

/// Why a capture session ended.
enum SessionEnd {
    /// The stop event was signalled.
    Stopped,
    /// The default device changed or the endpoint was invalidated: start again at once.
    DeviceChanged,
}

fn capture_thread(stop: &Event, shared: &SharedAudio, control: &Sender<ControlEvent>) {
    let report = |status: AudioStatus| {
        let _ = control.send(ControlEvent::Input(Input::Audio(status)));
    };
    let _com = match ComGuard::mta() {
        Ok(c) => c,
        Err(e) => {
            report(AudioStatus::Error { message: e });
            return;
        }
    };
    let mut retry = RETRY_MIN;
    loop {
        match session(stop, shared, &report) {
            Ok(SessionEnd::Stopped) => break,
            Ok(SessionEnd::DeviceChanged) => {
                tracing::info!("default audio device changed; restarting the capture");
                retry = RETRY_MIN;
                if stop.wait(Some(Duration::from_millis(200))) {
                    break;
                }
            }
            Err(message) => {
                tracing::warn!("audio capture failed: {message}; retrying in {retry:?}");
                shared.set(AudioFrame::default());
                report(AudioStatus::Error { message });
                if stop.wait(Some(retry)) {
                    break;
                }
                retry = (retry * 2).min(RETRY_MAX);
            }
        }
    }
    shared.set(AudioFrame::default());
}

/// Frees a `CoTaskMemAlloc`ated mix format.
struct MixFormat(*mut WAVEFORMATEX);

impl Drop for MixFormat {
    fn drop(&mut self) {
        // SAFETY: the pointer came from IAudioClient::GetMixFormat and is freed once.
        unsafe { CoTaskMemFree(Some(self.0.cast_const().cast())) };
    }
}

/// Stops the stream on every exit path of a session.
struct StopStream<'a>(&'a IAudioClient);

impl Drop for StopStream<'_> {
    fn drop(&mut self) {
        // SAFETY: stopping a started stream (or a stopped one, which is harmless).
        let _ = unsafe { self.0.Stop() };
    }
}

fn device_id(device: &IMMDevice) -> Result<String, String> {
    // SAFETY: GetId returns a CoTaskMemAlloc'ated string that is freed after copying it.
    unsafe {
        let id = device.GetId().map_err(|e| format!("GetId: {e}"))?;
        let text = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0.cast_const().cast()));
        Ok(text)
    }
}

fn friendly_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: the PROPVARIANT is cleared after use; the string returned by
    // PropVariantToStringAlloc is freed after copying it.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME).ok()?;
        let text = PropVariantToStringAlloc(&raw const value).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0.cast_const().cast()));
            s
        });
        let _ = PropVariantClear(&raw mut value);
        text.filter(|s| !s.is_empty())
    }
}

fn default_device(enumerator: &IMMDeviceEnumerator) -> Result<IMMDevice, String> {
    // SAFETY: plain COM call on a live enumerator.
    unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|e| format!("no default audio output device ({e})"))
}

fn session(stop: &Event, shared: &SharedAudio, report: &dyn Fn(AudioStatus)) -> Result<SessionEnd, String> {
    let fail = |what: &str, e: windows::core::Error| -> Result<SessionEnd, String> {
        if e.code() == AUDCLNT_E_DEVICE_INVALIDATED {
            Ok(SessionEnd::DeviceChanged)
        } else {
            Err(format!("{what}: {e}"))
        }
    };
    // SAFETY: COM is initialized on this thread (MTA) by `capture_thread`.
    let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|e| format!("MMDeviceEnumerator: {e}"))?;
    let device = default_device(&enumerator)?;
    let id = device_id(&device)?;
    let name = friendly_name(&device).unwrap_or_else(|| id.clone());
    // SAFETY: activating the audio client interface of a live device.
    let client: IAudioClient = match unsafe { device.Activate(CLSCTX_ALL, None) } {
        Ok(c) => c,
        Err(e) => return fail("IMMDevice::Activate", e),
    };
    // SAFETY: the returned format is owned by `MixFormat` and freed on drop.
    let mix = MixFormat(match unsafe { client.GetMixFormat() } {
        Ok(p) if !p.is_null() => p,
        Ok(_) => return Err("GetMixFormat returned nothing".into()),
        Err(e) => return fail("GetMixFormat", e),
    });
    // SAFETY: `mix.0` points to a WAVEFORMATEX (possibly followed by the extensible part when
    // `cbSize >= 22`); unaligned reads make no assumption about its packing.
    let (tag, channels, rate, block_align, bits, sub) = unsafe {
        let wf = std::ptr::read_unaligned(mix.0);
        let sub = if wf.wFormatTag == WAVE_FORMAT_EXTENSIBLE && wf.cbSize >= 22 {
            let ext = std::ptr::read_unaligned(mix.0.cast::<WAVEFORMATEXTENSIBLE>());
            u16::try_from(ext.SubFormat.data1 & 0xFFFF).ok()
        } else {
            None
        };
        (wf.wFormatTag, wf.nChannels, wf.nSamplesPerSec, wf.nBlockAlign, wf.wBitsPerSample, sub)
    };
    let format =
        sample_format(tag, bits, sub).ok_or_else(|| format!("unsupported mix format (tag {tag:#x}, {bits} bits)"))?;
    let channels = usize::from(channels.max(1));
    if usize::from(block_align) != format.bytes() * channels {
        return Err(format!("unsupported mix format layout ({block_align} bytes per frame)"));
    }
    // SAFETY: shared mode loopback with the mix format of the device itself; default buffer.
    if let Err(e) = unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            0,
            0,
            mix.0,
            None,
        )
    } {
        return fail("IAudioClient::Initialize", e);
    }
    let ready = Event::new().map_err(|e| format!("CreateEvent: {e}"))?;
    // SAFETY: the event outlives the stream (the stream is stopped before `ready` drops).
    if let Err(e) = unsafe { client.SetEventHandle(ready.raw()) } {
        return fail("SetEventHandle", e);
    }
    // SAFETY: plain COM call on an initialized client.
    let capture: IAudioCaptureClient = match unsafe { client.GetService() } {
        Ok(c) => c,
        Err(e) => return fail("GetService(IAudioCaptureClient)", e),
    };
    // SAFETY: as above.
    if let Err(e) = unsafe { client.Start() } {
        return fail("IAudioClient::Start", e);
    }
    let _stream = StopStream(&client);
    tracing::info!(device = %name, rate, channels, ?format, "audio capture started");
    report(AudioStatus::Running { device: name, sample_rate: rate });

    let mut analyzer = Analyzer::new(rate);
    let mut samples: Vec<f32> = Vec::with_capacity(4096);
    let mut last_push = Instant::now();
    let mut last_check = Instant::now();
    let mut published = AudioFrame::default();
    loop {
        let timeout = if analyzer.frame().is_silent() { IDLE_TIMEOUT_MS } else { ACTIVE_TIMEOUT_MS };
        let handles = [stop.raw(), ready.raw()];
        // SAFETY: both handles are owned and valid for the duration of the wait.
        let woke = unsafe { WaitForMultipleObjects(&handles, false, timeout) };
        if woke == WAIT_OBJECT_0 {
            return Ok(SessionEnd::Stopped);
        }
        let now = Instant::now();
        let signalled = woke.0 == WAIT_OBJECT_0.0 + 1;
        if !signalled && woke != WAIT_TIMEOUT {
            return Err(format!("waiting for audio failed: {}", windows::core::Error::from_thread()));
        }
        // Drain on timeouts too: if a system never signals the loopback event, capture degrades
        // to polling instead of going deaf.
        loop {
            // SAFETY: plain COM call on a started capture client.
            let packet = match unsafe { capture.GetNextPacketSize() } {
                Ok(n) => n,
                Err(e) => return fail("GetNextPacketSize", e),
            };
            if packet == 0 {
                break;
            }
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            // SAFETY: out pointers outlive the call; the buffer is released below.
            if let Err(e) = unsafe { capture.GetBuffer(&raw mut data, &raw mut frames, &raw mut flags, None, None) } {
                return fail("GetBuffer", e);
            }
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            if silent || data.is_null() {
                samples.resize(samples.len() + frames as usize, 0.0);
            } else {
                // SAFETY: GetBuffer returned `frames` frames of `block_align` bytes at `data`,
                // valid until ReleaseBuffer.
                let bytes = unsafe { std::slice::from_raw_parts(data, frames as usize * usize::from(block_align)) };
                downmix(bytes, format, channels, &mut samples);
            }
            // SAFETY: releases exactly the frames obtained above.
            if let Err(e) = unsafe { capture.ReleaseBuffer(frames) } {
                return fail("ReleaseBuffer", e);
            }
        }
        if !samples.is_empty() {
            analyzer.push(&samples);
            samples.clear();
            last_push = now;
        } else if !signalled {
            // Nothing is playing (loopback delivers no packets then): let the bands decay.
            analyzer.push_silence(now.duration_since(last_push));
            last_push = now;
        }
        let frame = analyzer.frame();
        if frame != published {
            shared.set(frame);
            published = frame;
        }
        if now.duration_since(last_check) >= DEVICE_CHECK {
            last_check = now;
            if default_device(&enumerator).and_then(|d| device_id(&d)).is_ok_and(|current| current != id) {
                return Ok(SessionEnd::DeviceChanged);
            }
        }
    }
}
