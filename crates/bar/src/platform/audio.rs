//! The volume and microphone sources: Core Audio on a dedicated MTA thread.
//!
//! The thread attaches to the default playback endpoint (volume widget) and/or the default
//! recording endpoint (microphone widget) — only to the flows a placed widget needs — and
//! registers an `IAudioEndpointVolumeCallback` on each, so level and mute changes (from any
//! application, the keyboard or the bar itself) arrive as notifications instead of being
//! polled. An `IMMNotificationClient` reports default device changes; the thread then re-attaches
//! to the new endpoint of that flow. The COM callbacks only forward data (to the mailbox) or a
//! signal (to the thread's channel): calling back into Core Audio from inside a notification can
//! deadlock.

use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, eCapture, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{PCWSTR, implement};

use super::mailbox::Mailbox;
use super::util::ComApartment;
use crate::metrics::VolumeInfo;
use crate::sources::SourceUpdate;

/// Safety net: re-read the levels this often even if no notification arrived.
const RESYNC: Duration = Duration::from_secs(60);

/// A direction of audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Flow {
    /// The default playback device (the volume widget).
    Playback,
    /// The default recording device (the microphone widget).
    Recording,
}

impl Flow {
    const fn data_flow(self) -> EDataFlow {
        match self {
            Self::Playback => eRender,
            Self::Recording => eCapture,
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::Playback => 0,
            Self::Recording => 1,
        }
    }

    /// The reading to post.
    const fn update(self, info: Option<VolumeInfo>) -> SourceUpdate {
        match self {
            Self::Playback => SourceUpdate::Volume(info),
            Self::Recording => SourceUpdate::Microphone(info),
        }
    }

    const ALL: [Self; 2] = [Self::Playback, Self::Recording];
}

/// Requests to the audio thread.
#[derive(Debug, Clone, Copy)]
pub(crate) enum AudioCmd {
    /// Change the level by this many percentage points.
    Step(Flow, i8),
    /// Toggle mute.
    ToggleMute(Flow),
    /// Set the level to this many percent (the slider popup).
    Set(Flow, u8),
    /// Which flows are needed (playback, recording).
    Flows([bool; 2]),
    /// The default device of a flow changed (sent by the notification client).
    DeviceChanged(Flow),
    /// Unregister everything and end the thread.
    Stop,
}

/// Handle of the audio thread; dropping it stops the thread.
#[derive(Debug)]
pub(crate) struct Audio {
    tx: Sender<AudioCmd>,
}

impl Audio {
    /// Starts the thread for the flows that are needed (`[playback, recording]`).
    pub(crate) fn spawn(mailbox: Arc<Mailbox>, flows: [bool; 2]) -> std::io::Result<Self> {
        // Unbounded: requests are user driven, and `Stop` must always be deliverable.
        let (tx, rx) = crossbeam_channel::unbounded();
        let device_tx = tx.clone();
        super::spawn_worker("tessera-bar-audio", Arc::clone(&mailbox), move || run(&mailbox, &rx, device_tx, flows))?;
        Ok(Self { tx })
    }

    /// Sends a request (never blocks).
    pub(crate) fn send(&self, cmd: AudioCmd) {
        let _ = self.tx.send(cmd);
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        // The notification client holds a sender too, so dropping ours does not disconnect.
        let _ = self.tx.send(AudioCmd::Stop);
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    mailbox: Arc<Mailbox>,
    flow: Flow,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        // SAFETY: Core Audio passes a valid notification structure for the duration of the
        // call (or null, which is checked).
        if let Some(data) = unsafe { data.as_ref() } {
            let info = VolumeInfo::from_scalar(data.fMasterVolume, data.bMuted.as_bool());
            self.mailbox.post_source(self.flow.update(Some(info)));
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceCallback {
    tx: Sender<AudioCmd>,
}

impl IMMNotificationClient_Impl for DeviceCallback_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        // One notification per role; the bar follows the multimedia role.
        if role == eMultimedia {
            if flow == eRender {
                let _ = self.tx.try_send(AudioCmd::DeviceChanged(Flow::Playback));
            } else if flow == eCapture {
                let _ = self.tx.try_send(AudioCmd::DeviceChanged(Flow::Recording));
            }
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

/// The default endpoint of a flow with its registered callback.
struct Endpoint {
    volume: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl Endpoint {
    fn attach(enumerator: &IMMDeviceEnumerator, mailbox: &Arc<Mailbox>, flow: Flow) -> windows::core::Result<Self> {
        let callback: IAudioEndpointVolumeCallback = VolumeCallback { mailbox: Arc::clone(mailbox), flow }.into();
        // SAFETY: plain COM calls on valid interfaces; the callback stays alive in `Endpoint`
        // until it is unregistered in `Drop`.
        unsafe {
            let device = enumerator.GetDefaultAudioEndpoint(flow.data_flow(), eMultimedia)?;
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            volume.RegisterControlChangeNotify(&callback)?;
            Ok(Self { volume, callback })
        }
    }

    fn read(&self) -> Option<VolumeInfo> {
        // SAFETY: plain COM calls on a valid interface.
        unsafe {
            let scalar = self.volume.GetMasterVolumeLevelScalar().ok()?;
            let muted = self.volume.GetMute().ok()?;
            Some(VolumeInfo::from_scalar(scalar, muted.as_bool()))
        }
    }

    fn apply(&self, cmd: AudioCmd) -> windows::core::Result<()> {
        // SAFETY: plain COM calls on a valid interface; a null event context is allowed.
        unsafe {
            let set = |target: f32, raise: bool| -> windows::core::Result<()> {
                if raise && self.volume.GetMute()?.as_bool() {
                    self.volume.SetMute(false, std::ptr::null())?;
                }
                self.volume.SetMasterVolumeLevelScalar(target, std::ptr::null())
            };
            match cmd {
                AudioCmd::Step(_, delta) => {
                    let current = self.volume.GetMasterVolumeLevelScalar()?;
                    set(VolumeInfo::stepped_scalar(current, delta), delta > 0)
                }
                AudioCmd::Set(_, percent) => set(f32::from(percent.min(100)) / 100.0, percent > 0),
                AudioCmd::ToggleMute(_) => {
                    let muted = self.volume.GetMute()?.as_bool();
                    self.volume.SetMute(!muted, std::ptr::null())
                }
                AudioCmd::Flows(_) | AudioCmd::DeviceChanged(_) | AudioCmd::Stop => Ok(()),
            }
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        // SAFETY: the callback was registered on this endpoint in `attach`.
        if let Err(e) = unsafe { self.volume.UnregisterControlChangeNotify(&self.callback) } {
            tracing::debug!("UnregisterControlChangeNotify failed: {e}");
        }
    }
}

fn attach(enumerator: &IMMDeviceEnumerator, mailbox: &Arc<Mailbox>, flow: Flow) -> Option<Endpoint> {
    match Endpoint::attach(enumerator, mailbox, flow) {
        Ok(endpoint) => {
            mailbox.post_source(flow.update(endpoint.read()));
            Some(endpoint)
        }
        Err(e) => {
            // Retried every RESYNC interval: log at debug level to keep the log quiet on
            // systems without such a device.
            tracing::debug!(?flow, "no default audio device: {e}");
            mailbox.post_source(flow.update(None));
            None
        }
    }
}

/// The endpoints of the flows that are needed.
struct Endpoints {
    wanted: [bool; 2],
    attached: [Option<Endpoint>; 2],
}

impl Endpoints {
    fn sync(&mut self, enumerator: &IMMDeviceEnumerator, mailbox: &Arc<Mailbox>) {
        for flow in Flow::ALL {
            let i = flow.index();
            match (self.wanted[i], self.attached[i].is_some()) {
                (true, false) => self.attached[i] = attach(enumerator, mailbox, flow),
                (false, true) => self.attached[i] = None,
                _ => {}
            }
        }
    }

    fn reattach(&mut self, enumerator: &IMMDeviceEnumerator, mailbox: &Arc<Mailbox>, flow: Flow) {
        let i = flow.index();
        // Drop (and unregister) the old endpoint before attaching to the new one.
        self.attached[i] = None;
        if self.wanted[i] {
            self.attached[i] = attach(enumerator, mailbox, flow);
        }
    }
}

fn run(mailbox: &Arc<Mailbox>, rx: &Receiver<AudioCmd>, device_tx: Sender<AudioCmd>, flows: [bool; 2]) {
    let unavailable = || {
        for flow in Flow::ALL {
            mailbox.post_source(flow.update(None));
        }
    };
    let Some(_com) = ComApartment::multithreaded() else {
        tracing::warn!("COM is not available; the volume and microphone widgets are disabled");
        unavailable();
        return;
    };
    // SAFETY: creating the documented Core Audio enumerator.
    let enumerator: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
        Ok(e) => e,
        Err(e) => {
            tracing::warn!("Core Audio is not available ({e}); the volume and microphone widgets are disabled");
            unavailable();
            return;
        }
    };
    let client: IMMNotificationClient = DeviceCallback { tx: device_tx }.into();
    // SAFETY: the client stays alive until it is unregistered below.
    let client_registered = match unsafe { enumerator.RegisterEndpointNotificationCallback(&client) } {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("default device changes will not be tracked: {e}");
            false
        }
    };
    let mut endpoints = Endpoints { wanted: flows, attached: [None, None] };
    endpoints.sync(&enumerator, mailbox);
    loop {
        match rx.recv_timeout(RESYNC) {
            Ok(AudioCmd::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(AudioCmd::Flows(flows)) => {
                endpoints.wanted = flows;
                endpoints.sync(&enumerator, mailbox);
            }
            Ok(AudioCmd::DeviceChanged(flow)) => endpoints.reattach(&enumerator, mailbox, flow),
            Ok(cmd @ (AudioCmd::Step(flow, _) | AudioCmd::Set(flow, _) | AudioCmd::ToggleMute(flow))) => {
                match &endpoints.attached[flow.index()] {
                    Some(ep) => {
                        if let Err(e) = ep.apply(cmd) {
                            tracing::warn!(?flow, "volume change failed: {e}; re-attaching");
                            endpoints.reattach(&enumerator, mailbox, flow);
                        } else if let Some(info) = ep.read() {
                            // The notification follows, but show the result immediately.
                            mailbox.post_source(flow.update(Some(info)));
                        }
                    }
                    None => endpoints.reattach(&enumerator, mailbox, flow),
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                for flow in Flow::ALL {
                    match &endpoints.attached[flow.index()] {
                        Some(ep) => mailbox.post_source(flow.update(ep.read())),
                        None if endpoints.wanted[flow.index()] => endpoints.reattach(&enumerator, mailbox, flow),
                        None => {}
                    }
                }
            }
        }
    }
    drop(endpoints);
    if client_registered {
        // SAFETY: the client was registered above.
        if let Err(e) = unsafe { enumerator.UnregisterEndpointNotificationCallback(&client) } {
            tracing::debug!("UnregisterEndpointNotificationCallback failed: {e}");
        }
    }
}
