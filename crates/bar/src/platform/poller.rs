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
pub(crate) use crate::schedule::PollerMsg;
use crate::schedule::{Scheduler, coalesce_levels};
use crate::sources::{PollJob, PollKind, SourceUpdate};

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
    /// Starts the poller of `job`, paused if `paused` (it then takes its first reading when it
    /// is resumed).
    pub(crate) fn spawn(mailbox: &Arc<Mailbox>, job: PollJob, paused: bool) -> std::io::Result<Self> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let name = format!("tessera-bar-{}", thread_name(&job.kind));
        let mb = Arc::clone(mailbox);
        super::spawn_worker(&name, Arc::clone(mailbox), move || run(&mb, &rx, job, paused))?;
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

fn run(mailbox: &Arc<Mailbox>, rx: &Receiver<PollerMsg>, job: PollJob, paused: bool) {
    // WMI and WinRT need COM; the other probes do not mind it.
    let _com = ComApartment::multithreaded();
    let Some(mut probe) = open(&job.kind) else {
        tracing::error!(kind = ?job.kind, "no dedicated poller for this source");
        return;
    };
    poll(rx, probe.as_mut(), job, paused, |update| mailbox.post_source(update));
}

/// The loop of a poller: takes the readings when they are due and handles the control
/// messages, until the control channel is disconnected. `post` hands a changed reading to the UI.
fn poll(
    rx: &Receiver<PollerMsg>,
    probe: &mut dyn Probe,
    job: PollJob,
    paused: bool,
    mut post: impl FnMut(SourceUpdate),
) {
    let kind = job.kind.clone();
    // Paused before anything is due (V2-N3): no reading (for the weather an HTTPS request)
    // while nobody can see the bar.
    let mut schedule: Scheduler<()> =
        Scheduler::started(std::slice::from_ref(&job), None, paused, Instant::now(), |_| ());
    // A level was set and is read back next.
    let mut read_back = false;
    loop {
        let now = Instant::now();
        // Levels requested while the last one was being set are set first: reading back the
        // older one would make the widget and the slider jump back (V3-N1).
        if !(read_back && !rx.is_empty()) {
            read_back = false;
            for j in schedule.due(now) {
                let reading = probe.read(j.interval);
                if let Some(update) = reading.update
                    && j.is_new(&update)
                {
                    post(update);
                }
                j.run_after(Instant::now(), reading.next);
            }
        }
        let first = match schedule.deadline() {
            Some(d) => rx.recv_deadline(d),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let first = match first {
            Ok(msg) => msg,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // Everything queued meanwhile is handled together; of the levels only the last one is
        // set (V2-N13).
        let batch = coalesce_levels(std::iter::once(first).chain(rx.try_iter()));
        let now = Instant::now();
        for msg in batch {
            match msg {
                PollerMsg::Interval(interval) => {
                    schedule.set_plan(&[PollJob { kind: kind.clone(), interval }], None, now, |_| ());
                }
                PollerMsg::Refresh => schedule.refresh(now),
                PollerMsg::Pause(paused) => {
                    schedule.set_paused(paused, now);
                }
                PollerMsg::SetLevel(percent) => {
                    probe.set_level(percent);
                    // Read the new level back at once (it is posted even if it did not change,
                    // so that a slider snaps back to the real value).
                    schedule.refresh(Instant::now());
                    read_back = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::Sender;

    use super::*;

    /// A display whose `set_level` is slow: while it sets the first level, the user turns the
    /// wheel on (`more`).
    struct SlowDisplay {
        level: u8,
        more: Option<(Sender<PollerMsg>, Vec<u8>)>,
    }

    impl Probe for SlowDisplay {
        fn read(&mut self, interval: Duration) -> Reading {
            Reading::new(Some(SourceUpdate::Brightness(Some(self.level))), interval)
        }

        fn set_level(&mut self, percent: u8) {
            if let Some((tx, levels)) = self.more.take() {
                for level in levels {
                    tx.send(PollerMsg::SetLevel(level)).expect("the poller listens");
                }
            }
            self.level = percent;
        }
    }

    /// V3-N1: three quick wheel steps (55, 60, 65): the level set first is not read back while
    /// the newer ones wait; the widget sees 50 and then 65, never 55 again.
    #[test]
    fn read_back_waits_for_newer_levels() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut display = SlowDisplay { level: 50, more: Some((tx.clone(), vec![60, 65])) };
        tx.send(PollerMsg::SetLevel(55)).expect("the poller listens");
        drop(tx);
        let mut posted = Vec::new();
        let job = PollJob { kind: PollKind::Brightness, interval: Duration::from_secs(5) };
        poll(&rx, &mut display, job, false, |update| posted.push(update));
        assert_eq!(display.level, 65);
        assert_eq!(posted, vec![SourceUpdate::Brightness(Some(50)), SourceUpdate::Brightness(Some(65))]);
    }
}
