//! The volume source: Core Audio on a dedicated MTA thread.
//!
//! The thread registers an `IAudioEndpointVolumeCallback` on the default render endpoint, so
//! volume and mute changes (from any application, the keyboard or the bar itself) arrive as
//! notifications instead of being polled. An `IMMNotificationClient` reports default device
//! changes; the thread then re-attaches to the new endpoint. The COM callbacks only forward
//! data (to the mailbox) or a signal (to the thread's channel): calling back into Core Audio
//! from inside a notification can deadlock.

use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{PCWSTR, implement};

use super::mailbox::Mailbox;
use super::util::ComApartment;
use crate::metrics::VolumeInfo;
use crate::sources::SourceUpdate;

/// Safety net: re-read the volume this often even if no notification arrived.
const RESYNC: Duration = Duration::from_secs(60);

/// Requests to the audio thread.
#[derive(Debug, Clone, Copy)]
pub(crate) enum AudioCmd {
    /// Change the volume by this many percentage points.
    Step(i8),
    /// Toggle mute.
    ToggleMute,
    /// Set the volume to this many percent (the slider popup).
    Set(u8),
    /// The default device changed (sent by the notification client).
    DeviceChanged,
    /// Unregister everything and end the thread.
    Stop,
}

/// Handle of the audio thread; dropping it stops the thread.
#[derive(Debug)]
pub(crate) struct Audio {
    tx: Sender<AudioCmd>,
}

impl Audio {
    pub(crate) fn spawn(mailbox: Arc<Mailbox>) -> std::io::Result<Self> {
        // Unbounded: requests are user driven, and `Stop` must always be deliverable.
        let (tx, rx) = crossbeam_channel::unbounded();
        let device_tx = tx.clone();
        super::spawn_worker("tessera-bar-audio", Arc::clone(&mailbox), move || run(&mailbox, &rx, device_tx))?;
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
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        // SAFETY: Core Audio passes a valid notification structure for the duration of the
        // call (or null, which is checked).
        if let Some(data) = unsafe { data.as_ref() } {
            let info = VolumeInfo::from_scalar(data.fMasterVolume, data.bMuted.as_bool());
            self.mailbox.post_source(SourceUpdate::Volume(Some(info)));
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

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, _role: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        if flow == eRender {
            let _ = self.tx.try_send(AudioCmd::DeviceChanged);
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

/// The default endpoint with its registered callback.
struct Endpoint {
    volume: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl Endpoint {
    fn attach(enumerator: &IMMDeviceEnumerator, mailbox: &Arc<Mailbox>) -> windows::core::Result<Self> {
        let callback: IAudioEndpointVolumeCallback = VolumeCallback { mailbox: Arc::clone(mailbox) }.into();
        // SAFETY: plain COM calls on valid interfaces; the callback stays alive in `Endpoint`
        // until it is unregistered in `Drop`.
        unsafe {
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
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
            match cmd {
                AudioCmd::Step(delta) => {
                    let current = self.volume.GetMasterVolumeLevelScalar()?;
                    let target = VolumeInfo::stepped_scalar(current, delta);
                    if self.volume.GetMute()?.as_bool() && delta > 0 {
                        self.volume.SetMute(false, std::ptr::null())?;
                    }
                    self.volume.SetMasterVolumeLevelScalar(target, std::ptr::null())
                }
                AudioCmd::ToggleMute => {
                    let muted = self.volume.GetMute()?.as_bool();
                    self.volume.SetMute(!muted, std::ptr::null())
                }
                AudioCmd::Set(percent) => {
                    let target = f32::from(percent.min(100)) / 100.0;
                    if self.volume.GetMute()?.as_bool() && percent > 0 {
                        self.volume.SetMute(false, std::ptr::null())?;
                    }
                    self.volume.SetMasterVolumeLevelScalar(target, std::ptr::null())
                }
                AudioCmd::DeviceChanged | AudioCmd::Stop => Ok(()),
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

fn attach(enumerator: &IMMDeviceEnumerator, mailbox: &Arc<Mailbox>) -> Option<Endpoint> {
    match Endpoint::attach(enumerator, mailbox) {
        Ok(endpoint) => {
            mailbox.post_source(SourceUpdate::Volume(endpoint.read()));
            Some(endpoint)
        }
        Err(e) => {
            // Retried every RESYNC interval: log at debug level to keep the log quiet on
            // systems without any output device.
            tracing::debug!("no default audio output device: {e}");
            mailbox.post_source(SourceUpdate::Volume(None));
            None
        }
    }
}

fn run(mailbox: &Arc<Mailbox>, rx: &Receiver<AudioCmd>, device_tx: Sender<AudioCmd>) {
    let Some(_com) = ComApartment::multithreaded() else {
        tracing::warn!("COM is not available; the volume widget is disabled");
        mailbox.post_source(SourceUpdate::Volume(None));
        return;
    };
    // SAFETY: creating the documented Core Audio enumerator.
    let enumerator: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
        Ok(e) => e,
        Err(e) => {
            tracing::warn!("Core Audio is not available ({e}); the volume widget is disabled");
            mailbox.post_source(SourceUpdate::Volume(None));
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
    let mut endpoint = attach(&enumerator, mailbox);
    loop {
        match rx.recv_timeout(RESYNC) {
            Ok(AudioCmd::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(AudioCmd::DeviceChanged) => {
                // Drop (and unregister) the old endpoint before attaching to the new one.
                drop(endpoint.take());
                endpoint = attach(&enumerator, mailbox);
            }
            Ok(cmd) => match &endpoint {
                Some(ep) => {
                    if let Err(e) = ep.apply(cmd) {
                        tracing::warn!("volume change failed: {e}; re-attaching");
                        drop(endpoint.take());
                        endpoint = attach(&enumerator, mailbox);
                    } else if let Some(info) = ep.read() {
                        // The notification follows, but show the result immediately.
                        mailbox.post_source(SourceUpdate::Volume(Some(info)));
                    }
                }
                None => endpoint = attach(&enumerator, mailbox),
            },
            Err(RecvTimeoutError::Timeout) => match &endpoint {
                Some(ep) => mailbox.post_source(SourceUpdate::Volume(ep.read())),
                None => endpoint = attach(&enumerator, mailbox),
            },
        }
    }
    drop(endpoint);
    if client_registered {
        // SAFETY: the client was registered above.
        if let Err(e) = unsafe { enumerator.UnregisterEndpointNotificationCallback(&client) } {
            tracing::debug!("UnregisterEndpointNotificationCallback failed: {e}");
        }
    }
}
