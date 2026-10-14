//! Dedicated poller threads: one per source with expensive, slow or apartment bound state
//! (see [`PollKind::dedicated`]): the Wi-Fi connection, Bluetooth, the display brightness, the
//! GPU counters and the weather.
//!
//! Every poller owns its probe (the WLAN handle, the performance counter query, the WMI
//! connection, the HTTP session), created on the thread itself after it joined the
//! multithreaded COM apartment, and a one-job [`Scheduler`] that it shares the logic of the
//! sampler with (de-duplication of readings, pausing, refresh). A slow reading (a hanging HTTP
//! request, a WMI call that takes a second) therefore only delays its own source. A poller
//! starts when the first widget of its kind is placed and stops (its thread ends after the
//! current reading) when the last one is removed: the UI thread drops the [`Poller`], which
//! disconnects the control channel.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use super::mailbox::Mailbox;
use super::util::ComApartment;
use super::{bluetooth, brightness, gpu, weather, wifi};
use crate::schedule::Scheduler;
use crate::sources::{PollJob, PollKind, SourceUpdate};

/// Messages to a poller thread.
#[derive(Debug)]
pub(crate) enum PollerMsg {
    /// Another interval.
    Interval(Duration),
    /// Take a reading now.
    Refresh,
    /// Pause (nobody can see the bar) or resume.
    Pause(bool),
    /// Set the level of the source (brightness) in percent.
    SetLevel(u8),
}

/// A reading of a probe.
pub(crate) struct Reading {
    /// The update to post (posted only if it differs from the last one).
    pub(crate) update: Option<SourceUpdate>,
    /// Delay of the next reading (normally the interval).
    pub(crate) next: Duration,
}

impl Reading {
    /// A reading followed by the next one after `next`.
    pub(crate) const fn new(update: Option<SourceUpdate>, next: Duration) -> Self {
        Self { update, next }
    }
}

/// The source behind a poller.
pub(crate) trait Probe {
    /// Takes a reading; `interval` is the configured interval.
    fn read(&mut self, interval: Duration) -> Reading;

    /// Sets the level of the source; only the brightness has one.
    fn set_level(&mut self, _percent: u8) {}
}

/// Handle of a poller thread; dropping it stops the thread.
#[derive(Debug)]
pub(crate) struct Poller {
    tx: Sender<PollerMsg>,
}

impl Poller {
    /// Starts the poller of `job`, paused if `paused`.
    pub(crate) fn spawn(mailbox: &Arc<Mailbox>, job: PollJob, paused: bool) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        if paused {
            let _ = tx.send(PollerMsg::Pause(true));
        }
        let name = format!("tessera-bar-{}", thread_name(&job.kind));
        let mb = Arc::clone(mailbox);
        super::spawn_worker(&name, Arc::clone(mailbox), move || run(&mb, &rx, job))?;
        Ok(Self { tx })
    }

    /// Sends a message.
    pub(crate) fn send(&self, msg: PollerMsg) {
        let _ = self.tx.send(msg);
    }
}

fn thread_name(kind: &PollKind) -> &'static str {
    match kind {
        PollKind::Wifi => "wifi",
        PollKind::Bluetooth => "bluetooth",
        PollKind::Brightness => "brightness",
        PollKind::Gpu => "gpu",
        PollKind::Weather(_) => "weather",
        _ => "poller",
    }
}

/// The probe of a source.
fn open(kind: &PollKind) -> Option<Box<dyn Probe>> {
    Some(match kind {
        PollKind::Wifi => Box::new(wifi::WifiProbe::new()),
        PollKind::Bluetooth => Box::new(bluetooth::BluetoothProbe),
        PollKind::Brightness => Box::new(brightness::BrightnessProbe::new()),
        PollKind::Gpu => Box::new(gpu::GpuProbe::new()),
        PollKind::Weather(query) => Box::new(weather::WeatherProbe::new(query.clone())),
        _ => return None,
    })
}

fn run(mailbox: &Arc<Mailbox>, rx: &Receiver<PollerMsg>, job: PollJob) {
    // WMI and WinRT need COM; the other probes do not mind it.
    let _com = ComApartment::multithreaded();
    let Some(mut probe) = open(&job.kind) else {
        tracing::error!(kind = ?job.kind, "no dedicated poller for this source");
        return;
    };
    let kind = job.kind.clone();
    let mut schedule: Scheduler<()> = Scheduler::new();
    schedule.set_plan(std::slice::from_ref(&job), None, Instant::now(), |_| ());
    loop {
        let now = Instant::now();
        for j in schedule.due(now) {
            let reading = probe.read(j.interval);
            if let Some(update) = reading.update
                && j.is_new(&update)
            {
                mailbox.post_source(update);
            }
            j.run_after(Instant::now(), reading.next);
        }
        let msg = match schedule.deadline() {
            Some(d) => rx.recv_deadline(d),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let now = Instant::now();
        match msg {
            Ok(PollerMsg::Interval(interval)) => {
                schedule.set_plan(&[PollJob { kind: kind.clone(), interval }], None, now, |_| ());
            }
            Ok(PollerMsg::Refresh) => schedule.refresh(now),
            Ok(PollerMsg::Pause(paused)) => {
                schedule.set_paused(paused, now);
            }
            Ok(PollerMsg::SetLevel(percent)) => {
                probe.set_level(percent);
                // Read the new level back at once (it is posted even if it did not change, so
                // that a slider snaps back to the real value).
                schedule.refresh(now);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
