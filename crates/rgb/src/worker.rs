//! Worker threads and the state they share with the [`DeviceManager`](crate::DeviceManager).
//!
//! Every connection (an OpenRGB server, a WLED controller, the Razer Chroma session) is owned
//! by one worker thread. The manager and the worker meet in [`Shared`]:
//!
//! * **manager → worker**: the device specs and settings of the worker, the newest frame (a
//!   "latest value wins" slot: publishing swaps the manager's buffer with the slot's, so frames
//!   never queue up and buffers are reused), the "all off" flag and the stop request;
//! * **worker → manager**: the connection state, what the worker discovered (controllers, LED
//!   counts, per-device errors), the derived render targets with a generation counter, and the
//!   per-device statuses.
//!
//! Targets and statuses are a pure function of the specs, the connection state and the
//! discovered state ([`derive`](fn@derive)), recomputed under the lock whenever one of them changes, so
//! both sides always see a consistent picture. Locks are only held for memory operations, never
//! across I/O, so [`DeviceManager::render`](crate::DeviceManager::render) never waits for the
//! network.
//!
//! [`run`] is the loop shared by all backends: connect, stream frames with an upper frame rate,
//! do housekeeping (keepalives, unsolicited packets), reconnect with exponential backoff.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tessera_config::fx::{RazerDevice, RgbBackend};
use tracing::{debug, error, info, warn};

use crate::color::{Calibration, Rgb};
use crate::mapping::{AutoGeometry, Placement};
use crate::openrgb::Controller;
use crate::spec::{DeviceSpec, Settings, WorkerKey};
use crate::{Activity, ConnectionState, DeviceStatus, Problem, now_ms};

/// Locks a mutex, ignoring poisoning (no code panics while holding these locks, and the data
/// stays consistent even if one did).
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Timeouts and intervals. Tests shorten them.
#[derive(Debug, Clone)]
pub(crate) struct Timing {
    /// TCP connect timeout per address.
    pub connect: Duration,
    /// Socket read/write timeout.
    pub io: Duration,
    /// How long to wait for the reply to an OpenRGB request.
    pub reply: Duration,
    /// How long to wait for the OpenRGB protocol version reply (protocol 0 servers never send one).
    pub version_reply: Duration,
    /// First reconnect delay.
    pub backoff_min: Duration,
    /// Longest reconnect delay.
    pub backoff_max: Duration,
    /// A connection that lasted this long resets the backoff.
    pub stable_after: Duration,
    /// Housekeeping interval of an idle worker.
    pub idle_tick: Duration,
    /// WLED: resend the last frame after this long without a change.
    pub wled_keepalive: Duration,
    /// Razer: heartbeat interval.
    pub razer_heartbeat: Duration,
    /// OpenRGB: wait this long after `DEVICE_LIST_UPDATED` for more updates before re-enumerating.
    pub enumerate_debounce: Duration,
    /// How long a new worker waits for its predecessor (same connection) to turn the LEDs off.
    pub predecessor: Duration,
    /// Bound for joining all workers on shutdown.
    pub shutdown: Duration,
    /// Razer Chroma SDK REST service (`http://host:port`).
    pub razer_sdk: String,
    /// WLED HTTP port (for `/json/info`).
    pub wled_http_port: u16,
    /// WLED: connect and read timeout of `/json/info` (controllers on a weak Wi-Fi link take a
    /// few seconds).
    pub wled_http: Duration,
    /// WLED: the reachability check while connected (`None`: none, as in most tests).
    pub wled_probe: Option<ProbeTiming>,
    /// Nanoleaf: UDP port of external control (60222; tests use a mock).
    pub nanoleaf_stream_port: u16,
    /// QMK, Roccat, Corsair: the HID devices (the system's; tests use simulated devices).
    pub hid_bus: crate::hid::BusHandle,
    /// QMK, Roccat, Corsair: which worker drives which HID device (one set per manager).
    pub hid_claims: crate::hid::Claims,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(1),
            io: Duration::from_secs(1),
            reply: Duration::from_secs(2),
            version_reply: Duration::from_secs(1),
            backoff_min: Duration::from_secs(1),
            backoff_max: Duration::from_secs(30),
            stable_after: Duration::from_secs(10),
            idle_tick: Duration::from_millis(500),
            wled_keepalive: Duration::from_secs(1),
            razer_heartbeat: Duration::from_secs(5),
            enumerate_debounce: Duration::from_millis(250),
            predecessor: Duration::from_secs(3),
            shutdown: Duration::from_secs(3),
            razer_sdk: crate::razer::DEFAULT_SDK.into(),
            wled_http_port: 80,
            wled_http: Duration::from_secs(3),
            wled_probe: Some(ProbeTiming::default()),
            nanoleaf_stream_port: crate::nanoleaf::STREAM_PORT,
            hid_bus: crate::hid::BusHandle::system(),
            hid_claims: crate::hid::Claims::default(),
        }
    }
}

/// When the WLED reachability check runs (see `wled::Probe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ProbeTiming {
    /// After a session starts (or the LEDs come back on): long enough for the controller to be
    /// in realtime mode.
    pub first: Duration,
    /// Between checks while the controller answers.
    pub interval: Duration,
    /// After a failed check, doubling up to `retry_max`.
    pub retry_min: Duration,
    pub retry_max: Duration,
    /// How long Tessera must have been sending before the controller is expected to be in
    /// realtime mode (`live`).
    pub grace: Duration,
}

impl Default for ProbeTiming {
    fn default() -> Self {
        Self {
            first: Duration::from_secs(4),
            interval: Duration::from_secs(30),
            retry_min: Duration::from_secs(5),
            retry_max: Duration::from_secs(60),
            grace: Duration::from_secs(3),
        }
    }
}

/// A failure: what kind of problem it is and the human-readable message shown in the status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failure {
    pub problem: Problem,
    pub message: String,
}

impl Failure {
    pub(crate) fn new(problem: Problem, message: impl Into<String>) -> Self {
        Self { problem, message: message.into() }
    }
}

/// A USB device that did not reply as expected during its handshake (the `?` of the handshakes'
/// text errors).
impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::new(Problem::NoReply, message)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// Error of a worker operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorkerError {
    /// The worker was asked to stop while waiting for I/O.
    Stopped,
    /// A failure, shown in the device status.
    Failed(Failure),
}

impl WorkerError {
    /// A failure of the device's protocol (an unexpected answer): the kind of a failure that
    /// is not classified where it is made.
    pub(crate) fn failed(message: impl Into<String>) -> Self {
        Self::Failed(Failure::new(Problem::Protocol, message))
    }

    /// A USB device that is connected but failed during a session (it stopped replying, a
    /// write failed): the reconnect then tells whether it is gone.
    pub(crate) fn no_reply(message: impl Into<String>) -> Self {
        Self::Failed(Failure::new(Problem::NoReply, message))
    }

    /// A failure of the given kind.
    pub(crate) fn problem(problem: Problem, message: impl Into<String>) -> Self {
        Self::Failed(Failure::new(problem, message))
    }

    /// The same failure with another message (`edit` gets the old one).
    pub(crate) fn map_message(self, edit: impl FnOnce(String) -> String) -> Self {
        match self {
            Self::Failed(f) => Self::Failed(Failure { problem: f.problem, message: edit(f.message) }),
            stopped @ Self::Stopped => stopped,
        }
    }
}

impl From<String> for WorkerError {
    fn from(message: String) -> Self {
        Self::failed(message)
    }
}

impl From<Failure> for WorkerError {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

impl fmt::Display for WorkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stopped => f.write_str("stopped"),
            Self::Failed(m) => m.fmt(f),
        }
    }
}

/// The kind of problem when matching USB devices were found but none could be opened and set up
/// (`kinds`: the problem with each): the configuration if one did not fit it (a `layout_file`),
/// another program if one is held, "not found" if all went away meanwhile, otherwise the device
/// did not reply.
pub(crate) fn found_but_failed(kinds: &[Problem]) -> Problem {
    if kinds.contains(&Problem::Config) {
        Problem::Config
    } else if kinds.contains(&Problem::InUse) {
        Problem::InUse
    } else if !kinds.is_empty() && kinds.iter().all(|k| *k == Problem::NotFound) {
        Problem::NotFound
    } else {
        Problem::NoReply
    }
}

/// The kind of problem an I/O error of a USB device means: the device is gone (unplugged,
/// switched off), another program holds it or access is denied, or it does not reply.
pub(crate) fn usb_problem(e: &std::io::Error) -> Problem {
    use std::io::ErrorKind;
    // Windows: ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_DEVICE_NOT_CONNECTED,
    // ERROR_NO_SUCH_DEVICE; ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_BUSY. A device that
    // rejects a report (ERROR_GEN_FAILURE) is there, but does not reply as expected.
    match e.raw_os_error() {
        Some(2 | 3 | 1167 | 433) => return Problem::NotFound,
        Some(5 | 32 | 170) => return Problem::InUse,
        _ => {}
    }
    match e.kind() {
        ErrorKind::NotFound | ErrorKind::NotConnected | ErrorKind::BrokenPipe => Problem::NotFound,
        ErrorKind::PermissionDenied | ErrorKind::ResourceBusy => Problem::InUse,
        ErrorKind::Unsupported => Problem::Internal,
        _ => Problem::NoReply,
    }
}

/// One frame for a worker: the colours of all its targets, concatenated in target order.
#[derive(Debug, Clone, Default)]
pub(crate) struct Frame {
    /// Generation of the targets the frame was rendered for. Workers drop frames rendered for
    /// an outdated topology.
    pub topo_gen: u64,
    pub colors: Vec<Rgb>,
}

/// Where the colours of a target go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sink {
    /// LEDs `offset..offset + led_count` of controller `controller` (index in the enumeration).
    /// `zone` is set when the device is restricted to that zone (index in the controller); such
    /// devices are updated with `UPDATEZONELEDS`, leaving the controller's other zones alone.
    OpenRgb { controller: usize, offset: usize, zone: Option<u32> },
    /// LEDs `start..start + led_count` of a WLED strip of `strip` LEDs: the whole strip, or one
    /// zone (segment) of it.
    Wled { start: usize, strip: usize },
    /// One Razer device category.
    Razer(RazerDevice),
    /// All panels of a Nanoleaf controller.
    Nanoleaf,
    /// A Govee light (one colour).
    Govee,
    /// Every LED of a QMK keyboard.
    Qmk,
    /// Every LED of a HID device with a fixed layout (a Roccat mouse, a Corsair cooler).
    Hid,
    /// A D_LED header or fixed zones of a Gigabyte RGB Fusion 2 controller.
    Fusion2(crate::fusion2::Part),
}

/// Something the manager renders: a device with a known LED count.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Target {
    pub name: String,
    pub placement: Placement,
    pub calibration: Calibration,
    pub led_count: usize,
    pub geometry: Arc<AutoGeometry>,
    pub sink: Sink,
}

/// Identifies a status entry of a worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusKey {
    /// A configured device (index in `RgbConfig::devices`).
    Configured(usize),
    /// An automatically added OpenRGB controller (order of appearance).
    Auto(usize),
    /// An OpenRGB controller of a device that a native backend drives: not added, reported
    /// (order of appearance).
    Native(usize),
}

/// A device status as kept by a worker.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub key: StatusKey,
    pub status: DeviceStatus,
}

/// State of the connection itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    pub state: ConnectionState,
    pub error: Option<String>,
    /// The kind of problem `error` describes.
    pub problem: Option<Problem>,
}

impl Link {
    /// A connection without a problem.
    #[cfg(test)]
    pub(crate) const fn connected() -> Self {
        Self { state: ConnectionState::Connected, error: None, problem: None }
    }

    /// A failed connection.
    #[cfg(test)]
    pub(crate) fn failed(problem: Problem, error: &str) -> Self {
        Self { state: ConnectionState::Failed, error: Some(error.into()), problem: Some(problem) }
    }
}

/// What a worker learned from its peer.
#[derive(Debug, Clone, Default)]
pub(crate) enum Discovered {
    /// Nothing yet.
    #[default]
    Nothing,
    /// The controllers of the last OpenRGB enumeration (kept while reconnecting).
    OpenRgb(Arc<[Controller]>),
    /// The LED count WLED reported (`/json/info`), with zones also its segments (`/json/si`).
    Wled(crate::wled::Strip),
    /// Razer devices whose last update failed, with the reason.
    Razer(Vec<(RazerDevice, String)>),
    /// The panels of a Nanoleaf controller (in LED order).
    Nanoleaf(Arc<[crate::nanoleaf::Panel]>),
    /// The QMK keyboard found, with its LED positions.
    Qmk(Arc<crate::qmk::Keyboard>),
    /// The Roccat mouse or Corsair cooler found, with its LED positions.
    Hid(Arc<crate::hid::Found>),
    /// The Gigabyte RGB Fusion 2 controller found, with the zones of its board.
    Fusion2(Arc<crate::fusion2::Found>),
}

/// Targets and statuses derived from specs, link and discovered state.
#[derive(Debug, Default)]
pub(crate) struct Derived {
    pub targets: Vec<Target>,
    pub statuses: Vec<Entry>,
}

/// Computes targets and statuses (pure; called under the lock).
fn derive(key: &WorkerKey, specs: &[DeviceSpec], settings: &Settings, link: &Link, discovered: &Discovered) -> Derived {
    match key {
        WorkerKey::OpenRgb { host, port } => {
            crate::openrgb::derive(&crate::net::peer(host, *port), specs, settings, link, discovered)
        }
        WorkerKey::Wled { .. } => crate::wled::derive(specs, link, discovered),
        WorkerKey::Razer { .. } => crate::razer::derive(specs, link, discovered),
        WorkerKey::Nanoleaf { .. } => crate::nanoleaf::derive(specs, link, discovered),
        WorkerKey::Govee { .. } => crate::govee::derive(specs, link),
        WorkerKey::Qmk { .. } => crate::qmk::derive(specs, link, discovered),
        WorkerKey::Roccat { .. } => crate::hid::derive(RgbBackend::Roccat, specs, link, discovered),
        WorkerKey::CorsairHydro { .. } => crate::hid::derive(RgbBackend::CorsairHydro, specs, link, discovered),
        WorkerKey::HyperxMic { .. } => crate::hid::derive(RgbBackend::HyperxMic, specs, link, discovered),
        WorkerKey::GigabyteFusion2 { .. } => crate::fusion2::derive(specs, link, discovered),
    }
}

#[derive(Debug)]
struct Inner {
    // manager → worker
    specs: Arc<[DeviceSpec]>,
    settings: Settings,
    specs_gen: u64,
    frame: Frame,
    fresh: bool,
    off: bool,
    off_seq: u64,
    /// Requests to open the device anew (the PC woke up; see [`Shared::request_reopen`]).
    reopen_seq: u64,
    stop: bool,
    // worker → manager
    /// The `off_seq` whose black the backend has delivered (see [`Shared::wait_off_delivered`]).
    off_delivered: u64,
    link: Link,
    /// When `link` got its state and problem (ms since the Unix epoch).
    link_since: u64,
    /// Failed connection attempts in a row, and when the next one is due.
    attempts: u32,
    retry_at: Option<u64>,
    /// Requests to try again now ("Retry now", see [`Shared::request_retry`]).
    retry_seq: u64,
    /// Devices that never answer a frame (WLED): when the device last answered the
    /// reachability check.
    answered: Option<u64>,
    discovered: Discovered,
    targets: Arc<[Target]>,
    topo_gen: u64,
    statuses: Vec<Entry>,
    /// The device-specific error last logged as a warning, per device. A device failing the same
    /// way again (for example after every reconnect) is logged at debug level only.
    warned: Vec<(StatusKey, String)>,
    exited: bool,
}

/// A log line produced under the lock and emitted after releasing it.
enum Log {
    Debug(String),
    Warn(String),
}

fn emit(logs: Vec<Log>) {
    for log in logs {
        match log {
            Log::Debug(m) => debug!("{m}"),
            Log::Warn(m) => warn!("{m}"),
        }
    }
}

/// State shared between the manager and one worker.
#[derive(Debug)]
pub(crate) struct Shared {
    key: WorkerKey,
    label: String,
    inner: Mutex<Inner>,
    /// Wakes the worker (new frame, off, specs, stop).
    wake: Condvar,
    /// Signals the worker's exit and the delivery of "off" (black).
    exit: Condvar,
    /// Lock-free mirror of `Inner::stop`, polled inside blocking I/O loops.
    stop: AtomicBool,
    /// The worker is connected; the manager only samples for active workers.
    active: AtomicBool,
    /// Lock-free mirror of `Inner::topo_gen`.
    topo_gen: AtomicU64,
    /// Global status change counter.
    counter: Arc<AtomicU64>,
    /// Iterations of the streaming loop (each one ends in a wait): a measure of wakeups.
    loops: AtomicU64,
    /// When a frame was last handed to the backend without an error (ms since the Unix epoch;
    /// 0 = never). Kept out of the lock: it changes with every frame.
    last_frame: AtomicU64,
}

impl Shared {
    pub(crate) fn new(
        key: WorkerKey,
        specs: Arc<[DeviceSpec]>,
        settings: Settings,
        off: bool,
        counter: Arc<AtomicU64>,
    ) -> Arc<Self> {
        let label = key.label();
        let shared = Self {
            key,
            label,
            inner: Mutex::new(Inner {
                specs,
                settings,
                specs_gen: 0,
                frame: Frame::default(),
                fresh: false,
                off,
                off_seq: 0,
                reopen_seq: 0,
                stop: false,
                off_delivered: 0,
                link: Link { state: ConnectionState::Connecting, error: None, problem: None },
                link_since: now_ms(),
                attempts: 0,
                retry_at: None,
                retry_seq: 0,
                answered: None,
                discovered: Discovered::Nothing,
                targets: Arc::new([]),
                topo_gen: 0,
                statuses: Vec::new(),
                warned: Vec::new(),
                exited: false,
            }),
            wake: Condvar::new(),
            exit: Condvar::new(),
            stop: AtomicBool::new(false),
            active: AtomicBool::new(false),
            topo_gen: AtomicU64::new(0),
            counter,
            loops: AtomicU64::new(0),
            last_frame: AtomicU64::new(0),
        };
        let logs = {
            let mut inner = lock(&shared.inner);
            shared.refresh(&mut inner)
        };
        emit(logs);
        Arc::new(shared)
    }

    pub(crate) fn key(&self) -> &WorkerKey {
        &self.key
    }

    /// Re-derives targets and statuses after a change. Returns the log lines to emit once the
    /// lock is released.
    fn refresh(&self, inner: &mut Inner) -> Vec<Log> {
        let derived = derive(&self.key, &inner.specs, &inner.settings, &inner.link, &inner.discovered);
        if inner.targets[..] != derived.targets[..] {
            inner.targets = derived.targets.into();
            inner.topo_gen += 1;
            self.topo_gen.store(inner.topo_gen, Ordering::Release);
        }
        let mut logs = Vec::new();
        if inner.statuses != derived.statuses {
            for entry in &derived.statuses {
                let new = &entry.status;
                let old = inner.statuses.iter().find(|o| o.key == entry.key).map(|o| &o.status);
                if old.is_some_and(|o| o.state == new.state && o.error == new.error) {
                    continue;
                }
                let warned = inner.warned.iter().position(|(k, _)| *k == entry.key);
                match &new.error {
                    // Connection errors are logged once per connection (see `Ctx::set_link`),
                    // not once per device. A disabled entry with an error is a warning (an
                    // OpenRGB controller of a natively driven device).
                    Some(e)
                        if matches!(new.state, ConnectionState::Failed | ConnectionState::Disabled)
                            && inner.link.error.as_ref() != Some(e) =>
                    {
                        match warned {
                            Some(i) if inner.warned[i].1 == *e => {
                                logs.push(Log::Debug(format!("RGB device '{}': {e}", new.name)));
                            }
                            Some(i) => {
                                logs.push(Log::Warn(format!("RGB device '{}': {e}", new.name)));
                                inner.warned[i].1.clone_from(e);
                            }
                            None => {
                                logs.push(Log::Warn(format!("RGB device '{}': {e}", new.name)));
                                inner.warned.push((entry.key, e.clone()));
                            }
                        }
                    }
                    _ => {
                        if new.state == ConnectionState::Connected
                            && new.error.is_none()
                            && let Some(i) = warned
                        {
                            // Recovered: the next failure is news again.
                            inner.warned.swap_remove(i);
                        }
                        logs.push(Log::Debug(format!("RGB device '{}': {:?}", new.name, new.state)));
                    }
                }
            }
            inner.statuses = derived.statuses;
            self.counter.fetch_add(1, Ordering::Relaxed);
        }
        logs
    }

    // ----- manager side -----

    /// Hands a frame to the worker, replacing any frame it has not picked up yet. The caller
    /// gets the previous slot buffer back for reuse.
    pub(crate) fn publish(&self, frame: &mut Frame) {
        {
            let mut inner = lock(&self.inner);
            std::mem::swap(&mut inner.frame, frame);
            inner.fresh = true;
            inner.off = false;
        }
        self.wake.notify_one();
    }

    /// Turns all LEDs of this worker off until the next frame.
    pub(crate) fn set_off(&self) {
        {
            let mut inner = lock(&self.inner);
            inner.off = true;
            inner.off_seq += 1;
            inner.fresh = false;
        }
        self.wake.notify_one();
    }

    /// Leaves the "off" state without a frame (for workers that are not rendered right now).
    /// The worker wakes once, so that a backend can react to it in its `tick` (WLED hands a strip
    /// without zones back).
    pub(crate) fn clear_off(&self) {
        lock(&self.inner).off = false;
        self.wake.notify_one();
    }

    /// Replaces the device specs and settings (no reconnect).
    pub(crate) fn set_specs(&self, specs: Arc<[DeviceSpec]>, settings: Settings) {
        let logs = {
            let mut inner = lock(&self.inner);
            if inner.specs == specs && inner.settings == settings {
                return;
            }
            inner.specs = specs;
            inner.settings = settings;
            inner.specs_gen += 1;
            self.refresh(&mut inner)
        };
        self.wake.notify_one();
        emit(logs);
    }

    /// Asks the worker to drop its session and open the device anew, as after a reconnect
    /// (without handing it back first): the PC woke up and the device may have been reset.
    pub(crate) fn request_reopen(&self) {
        lock(&self.inner).reopen_seq += 1;
        self.wake.notify_one();
    }

    /// Asks the worker to turn its LEDs off, disconnect and exit.
    pub(crate) fn request_stop(&self) {
        self.stop.store(true, Ordering::Release);
        lock(&self.inner).stop = true;
        self.wake.notify_one();
    }

    /// Waits until the worker thread has exited or `deadline` passes.
    pub(crate) fn wait_exited(&self, deadline: Instant) -> bool {
        let mut inner = lock(&self.inner);
        loop {
            if inner.exited {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            inner = self.exit.wait_timeout(inner, deadline - now).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Waits until the backend delivered the current "all off" request (or there is nothing it
    /// could deliver: the worker is not connected, not off, or gone). Returns `false` if
    /// `deadline` passed first.
    pub(crate) fn wait_off_delivered(&self, deadline: Instant) -> bool {
        let mut inner = lock(&self.inner);
        loop {
            if !inner.off || inner.exited || inner.off_delivered >= inner.off_seq || !self.is_active() {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            inner = self.exit.wait_timeout(inner, deadline - now).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// How often the streaming loop went to sleep so far (tests check that idle workers do
    /// not wake up).
    #[cfg(test)]
    pub(crate) fn loops(&self) -> u64 {
        self.loops.load(Ordering::Relaxed)
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    pub(crate) fn topo_gen(&self) -> u64 {
        self.topo_gen.load(Ordering::Acquire)
    }

    /// The current targets and their generation.
    pub(crate) fn targets(&self) -> (Arc<[Target]>, u64) {
        let inner = lock(&self.inner);
        (inner.targets.clone(), inner.topo_gen)
    }

    /// The current device statuses, with the timing of the connection.
    pub(crate) fn statuses(&self) -> Vec<Entry> {
        let inner = lock(&self.inner);
        let activity = Activity {
            since: Some(inner.link_since),
            last_frame: match self.last_frame.load(Ordering::Relaxed) {
                0 => None,
                t => Some(t),
            },
            attempts: inner.attempts,
            retry_at: inner.retry_at,
            answered: inner.answered,
        };
        inner
            .statuses
            .iter()
            .map(|e| {
                let mut e = e.clone();
                e.status.activity = activity;
                e
            })
            .collect()
    }

    /// Asks the worker to try again now: a failed connection skips the rest of its wait (and
    /// starts over with the shortest one), a working one is opened anew.
    pub(crate) fn request_retry(&self) {
        lock(&self.inner).retry_seq += 1;
        self.wake.notify_one();
    }

    /// Whether the connection failed or one of its devices has a problem (disabled entries
    /// aside).
    pub(crate) fn has_problem(&self) -> bool {
        let inner = lock(&self.inner);
        inner.link.state == ConnectionState::Failed
            || inner.link.problem.is_some()
            || inner.statuses.iter().any(|e| e.status.state != ConnectionState::Disabled && e.status.error.is_some())
    }

    /// The names of the devices this worker reports.
    pub(crate) fn serves(&self, name: &str) -> bool {
        lock(&self.inner).statuses.iter().any(|e| e.status.name == name)
    }
}

/// What the worker should send next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Content {
    /// The frame in the worker's buffer.
    Frame,
    /// Black on every LED.
    Off,
}

/// The worker's handle on its [`Shared`] state.
#[derive(Debug)]
pub(crate) struct Ctx {
    shared: Arc<Shared>,
    pub timing: Timing,
    seen_specs: u64,
    /// The `reopen_seq` the current session started with.
    seen_reopen: u64,
    /// The `retry_seq` last acted on.
    seen_retry: u64,
    /// `(off_seq, topo_gen)` for which black was last handed out.
    seen_off: Option<(u64, u64)>,
    /// The connection error last logged as a warning. The same error after a reconnect (a
    /// flapping connection) is logged at debug level until a connection has been stable.
    warned: Option<String>,
    /// "Connected" was logged since the last warning.
    announced: bool,
    /// Failed attempts in a row. A connection that fails again before it was stable
    /// ([`Timing::stable_after`]) does not end the row (a flapping connection).
    attempts: u32,
    /// When the current row of failures began (ms since the Unix epoch): the `since` of the
    /// status while it lasts, also across the short connections of a flapping one.
    episode: Option<u64>,
}

impl Ctx {
    pub(crate) fn new(shared: Arc<Shared>, timing: Timing) -> Self {
        Self {
            shared,
            timing,
            seen_specs: 0,
            seen_reopen: 0,
            seen_retry: 0,
            seen_off: None,
            warned: None,
            announced: false,
            attempts: 0,
            episode: None,
        }
    }

    /// Whether a stop was requested.
    pub(crate) fn stopping(&self) -> bool {
        self.shared.stop.load(Ordering::Acquire)
    }

    /// The stop flag, for I/O loops that cannot hold the context.
    pub(crate) fn stop_flag(&self) -> &AtomicBool {
        &self.shared.stop
    }

    /// Updates the connection state. Each change is logged once, and a connection error is
    /// logged as a warning only when it differs from the last one: a server that stays
    /// unreachable, or a connection that keeps failing the same way, does not flood the log.
    ///
    /// A connected worker may have a problem nevertheless (`failure` with `Connected`: a WLED
    /// controller that does not answer the reachability check); that is the backend's to log.
    pub(crate) fn set_link(&mut self, state: ConnectionState, failure: Option<Failure>) {
        let (problem, error) = match failure {
            Some(f) => (Some(f.problem), Some(f.message)),
            None => (None, None),
        };
        let logs = {
            let mut inner = lock(&self.shared.inner);
            if inner.link.state == state && inner.link.error == error && inner.link.problem == problem {
                return;
            }
            if inner.link.state != state || inner.link.problem != problem {
                inner.link_since = now_ms();
            }
            inner.link = Link { state, error: error.clone(), problem };
            self.shared.refresh(&mut inner)
        };
        let label = &self.shared.label;
        match (state, error) {
            (ConnectionState::Connected, _) if !self.announced => {
                info!("{label}: connected");
                self.announced = true;
            }
            (ConnectionState::Failed, Some(e)) if self.warned.as_ref() != Some(&e) => {
                warn!("{label}: {e}");
                self.warned = Some(e);
                self.announced = false;
            }
            (state, Some(e)) => debug!("{label}: {state:?}: {e}"),
            (state, None) => debug!("{label}: {state:?}"),
        }
        emit(logs);
    }

    /// The current connection proved stable: the next failure is logged as a warning again.
    fn connection_stable(&mut self) {
        self.warned = None;
    }

    /// A failed attempt: counts it, reports the failure and when the next attempt is due. While
    /// a row of failures lasts (a flapping connection included), the status keeps the time it
    /// began.
    fn failed_attempt(&mut self, failure: Failure, retry_at: u64) {
        self.attempts = self.attempts.saturating_add(1);
        self.set_attempts(self.attempts, Some(retry_at));
        self.set_link(ConnectionState::Failed, Some(failure));
        let mut inner = lock(&self.shared.inner);
        match self.episode {
            Some(began) => inner.link_since = began,
            None => self.episode = Some(inner.link_since),
        }
    }

    /// The connection is open (`problem`: one the backend carries over, see
    /// [`Backend::carried_problem`]). The count of failed attempts stays until it is stable.
    fn connected_now(&mut self, problem: Option<Failure>) {
        self.set_attempts(self.attempts, None);
        self.set_link(ConnectionState::Connected, problem);
    }

    /// The connection proved stable: the next failure starts a new row (and is logged as a
    /// warning again).
    fn mark_stable(&mut self) {
        if self.attempts > 0 || self.episode.is_some() {
            self.attempts = 0;
            self.episode = None;
            self.set_attempts(0, None);
        }
        self.connection_stable();
    }

    /// Records the failed attempts in a row and when the next one is due (`None` once
    /// connected). Shown in the status; changes no state.
    fn set_attempts(&self, attempts: u32, retry_at: Option<u64>) {
        let mut inner = lock(&self.shared.inner);
        inner.attempts = attempts;
        inner.retry_at = retry_at;
    }

    /// Records that a frame (or black) was handed to the device without an error.
    fn frame_delivered(&self) {
        self.shared.last_frame.store(now_ms(), Ordering::Relaxed);
    }

    /// Records that the device answered its reachability check (WLED).
    pub(crate) fn set_answered(&self, at: u64) {
        lock(&self.shared.inner).answered = Some(at);
    }

    /// Waits before the next connection attempt: `Some(false)` once `deadline` passed,
    /// `Some(true)` early for "Retry now", `None` on a stop request.
    fn backoff_wait(&mut self, deadline: Instant) -> Option<bool> {
        let mut inner = lock(&self.shared.inner);
        loop {
            if inner.stop {
                return None;
            }
            if inner.retry_seq != self.seen_retry {
                self.seen_retry = inner.retry_seq;
                return Some(true);
            }
            let now = Instant::now();
            if now >= deadline {
                return Some(false);
            }
            inner = self.shared.wake.wait_timeout(inner, deadline - now).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Publishes what the worker discovered.
    pub(crate) fn set_discovered(&self, discovered: Discovered) {
        let logs = {
            let mut inner = lock(&self.shared.inner);
            inner.discovered = discovered;
            self.shared.refresh(&mut inner)
        };
        emit(logs);
    }

    /// The discovered state (cloned).
    pub(crate) fn discovered(&self) -> Discovered {
        lock(&self.shared.inner).discovered.clone()
    }

    /// Marks the worker as connected (the manager starts sampling for it) or not.
    pub(crate) fn set_active(&self, active: bool) {
        self.shared.active.store(active, Ordering::Release);
        if !active {
            // Nothing can be delivered any more: release `wait_off_delivered`.
            let _guard = lock(&self.shared.inner);
            self.shared.exit.notify_all();
        }
    }

    /// Records that the backend delivered the black of the "all off" request taken last.
    fn off_sent(&self) {
        let Some((seq, _)) = self.seen_off else { return };
        let mut inner = lock(&self.shared.inner);
        inner.off_delivered = inner.off_delivered.max(seq);
        drop(inner);
        self.shared.exit.notify_all();
    }

    /// Whether the LEDs are off and the black was handed out for the current request and
    /// topology: nothing is left to send until the next frame.
    fn quiet(&self) -> bool {
        let inner = lock(&self.shared.inner);
        inner.off && !inner.fresh && self.seen_off == Some((inner.off_seq, inner.topo_gen))
    }

    /// The current targets and their generation.
    pub(crate) fn targets(&self) -> (Arc<[Target]>, u64) {
        self.shared.targets()
    }

    /// Whether "all off" is asked for right now.
    pub(crate) fn off_requested(&self) -> bool {
        lock(&self.shared.inner).off
    }

    /// The current device specs.
    pub(crate) fn specs(&self) -> Arc<[DeviceSpec]> {
        lock(&self.shared.inner).specs.clone()
    }

    /// OpenRGB on this PC: the configured devices native backends drive (`Settings::native`).
    pub(crate) fn native(&self) -> Arc<[crate::spec::NativeDevice]> {
        lock(&self.shared.inner).settings.native.clone()
    }

    /// Minimum time between two frames (from `RgbConfig::fps`).
    pub(crate) fn frame_interval(&self) -> Duration {
        lock(&self.shared.inner).settings.frame_interval()
    }

    /// Sleeps until `deadline`; returns `false` early when a stop is requested.
    pub(crate) fn sleep_until(&self, deadline: Instant) -> bool {
        let mut inner = lock(&self.shared.inner);
        loop {
            if inner.stop {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            inner = self.shared.wake.wait_timeout(inner, deadline - now).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Waits until `deadline` (`None` = no timeout), a stop request, a specs change, a reopen
    /// request or (with `accept_frames`) new content to send.
    fn wait(&self, deadline: Option<Instant>, accept_frames: bool) {
        let mut inner = lock(&self.shared.inner);
        loop {
            // Also once when "off" ended without a frame (`seen_off` is cleared by `take`).
            let content = inner.fresh
                || (inner.off && self.seen_off != Some((inner.off_seq, inner.topo_gen)))
                || (!inner.off && self.seen_off.is_some());
            let reopen = inner.reopen_seq != self.seen_reopen || inner.retry_seq != self.seen_retry;
            if inner.stop || inner.specs_gen != self.seen_specs || reopen || (accept_frames && content) {
                return;
            }
            inner = match deadline {
                None => self.shared.wake.wait(inner).unwrap_or_else(PoisonError::into_inner),
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return;
                    }
                    self.shared.wake.wait_timeout(inner, deadline - now).unwrap_or_else(PoisonError::into_inner).0
                }
            };
        }
    }

    /// Takes the next content to send: black once per "all off" request and topology, or the
    /// newest frame (swapped into `buf`).
    fn take(&mut self, buf: &mut Frame) -> Option<Content> {
        let mut inner = lock(&self.shared.inner);
        if inner.off {
            let mark = (inner.off_seq, inner.topo_gen);
            if self.seen_off == Some(mark) {
                return None;
            }
            self.seen_off = Some(mark);
            return Some(Content::Off);
        }
        self.seen_off = None;
        if !inner.fresh {
            return None;
        }
        inner.fresh = false;
        std::mem::swap(&mut inner.frame, buf);
        Some(Content::Frame)
    }

    /// Whether the specs changed since the last call.
    fn specs_changed(&mut self) -> bool {
        let generation = lock(&self.shared.inner).specs_gen;
        let changed = generation != self.seen_specs;
        self.seen_specs = generation;
        changed
    }

    /// Whether the device should be opened anew (see [`Shared::request_reopen`]), also for
    /// "Retry now" ([`Shared::request_retry`]).
    fn reopen_requested(&self) -> bool {
        let inner = lock(&self.shared.inner);
        inner.reopen_seq != self.seen_reopen || inner.retry_seq != self.seen_retry
    }

    /// Forgets what was sent on the previous connection.
    fn new_session(&mut self) {
        self.seen_off = None;
        // A session opened now is set up anew already, and is the retry asked for.
        let inner = lock(&self.shared.inner);
        self.seen_reopen = inner.reopen_seq;
        self.seen_retry = inner.retry_seq;
    }
}

/// A device protocol driven by [`run`].
pub(crate) trait Backend {
    /// An open connection.
    type Session;

    /// Connects, performs the handshake and publishes discovered state.
    fn open(&mut self, ctx: &mut Ctx) -> Result<Self::Session, WorkerError>;

    /// Sends a frame (`Some`) or black (`None`) to every target. Implementations skip devices
    /// whose colours did not change and frames rendered for an outdated topology.
    fn send(&mut self, session: &mut Self::Session, ctx: &mut Ctx, frame: Option<&Frame>) -> Result<(), WorkerError>;

    /// Housekeeping: keepalives, unsolicited input, reacting to changed specs.
    fn tick(&mut self, session: &mut Self::Session, ctx: &mut Ctx, specs_changed: bool) -> Result<(), WorkerError>;

    /// When `tick` has work to do next, if earlier than the idle tick.
    fn next_tick(&self, session: &Self::Session) -> Option<Instant>;

    /// Turns the LEDs off (or hands them back) and disconnects; called on stop.
    fn close(&mut self, session: Self::Session, ctx: &mut Ctx);

    /// Cleans up after a failed session.
    fn abort(&mut self, session: Self::Session, ctx: &mut Ctx) {
        let _ = (session, ctx);
    }

    /// A problem a new session starts with, until the backend knows better (WLED: the last
    /// verdict of its reachability check, so that a reconnect does not look like a success).
    fn carried_problem(&self) -> Option<Failure> {
        None
    }
}

/// Exponential reconnect delay.
#[derive(Debug)]
struct Backoff {
    next: Duration,
    min: Duration,
    max: Duration,
}

impl Backoff {
    fn new(min: Duration, max: Duration) -> Self {
        Self { next: min, min, max: max.max(min) }
    }

    fn next(&mut self) -> Duration {
        let delay = self.next;
        self.next = (self.next * 2).min(self.max);
        delay
    }

    fn reset(&mut self) {
        self.next = self.min;
    }
}

/// The worker loop: connect, stream, reconnect with backoff, until stopped.
pub(crate) fn run<B: Backend>(mut backend: B, mut ctx: Ctx) {
    let mut backoff = Backoff::new(ctx.timing.backoff_min, ctx.timing.backoff_max);
    let mut frame = Frame::default();
    let mut have_frame = false;
    while !ctx.stopping() {
        let mut session = match backend.open(&mut ctx) {
            Ok(session) => session,
            Err(WorkerError::Stopped) => break,
            Err(WorkerError::Failed(e)) => {
                if wait(&mut ctx, &mut backoff, e) {
                    continue;
                }
                break;
            }
        };
        let since = Instant::now();
        ctx.new_session();
        ctx.connected_now(backend.carried_problem());
        ctx.set_active(true);
        let result = stream(&mut backend, &mut session, &mut ctx, &mut frame, &mut have_frame, since);
        ctx.set_active(false);
        match result {
            Ok(Ended::Reopen) => {
                // The device may have been reset (the PC woke up): open and set it up anew. It
                // is not handed back first, and the last frame follows right away.
                debug!("{}: opening the device anew", ctx.shared.label);
                drop(session);
                // As after a failure: a session that ran long enough starts over with the
                // shortest wait, not the one left from the start-up.
                if since.elapsed() >= ctx.timing.stable_after {
                    backoff.reset();
                    ctx.mark_stable();
                }
            }
            Ok(Ended::Stopped) | Err(WorkerError::Stopped) => {
                backend.close(session, &mut ctx);
                return;
            }
            Err(WorkerError::Failed(e)) => {
                backend.abort(session, &mut ctx);
                if since.elapsed() >= ctx.timing.stable_after {
                    backoff.reset();
                    ctx.mark_stable();
                }
                if !wait(&mut ctx, &mut backoff, e) {
                    break;
                }
            }
        }
    }
}

/// Reports a failed attempt and waits before the next one (the backoff, ended early by "Retry
/// now", which also starts the backoff over). `false` when the worker is to stop.
fn wait(ctx: &mut Ctx, backoff: &mut Backoff, failure: Failure) -> bool {
    let delay = backoff.next();
    let due = now_ms().saturating_add(u64::try_from(delay.as_millis()).unwrap_or(u64::MAX));
    ctx.failed_attempt(failure, due);
    match ctx.backoff_wait(Instant::now() + delay) {
        None => false,
        Some(retry) => {
            if retry {
                debug!("{}: retrying now", ctx.shared.label);
                backoff.reset();
            }
            true
        }
    }
}

/// Why [`stream`] ended without an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// A stop was requested.
    Stopped,
    /// The device is to be opened anew ([`Shared::request_reopen`]).
    Reopen,
}

/// Streams frames over an open session until it fails, a stop is requested or the device is to
/// be opened anew.
fn stream<B: Backend>(
    backend: &mut B,
    session: &mut B::Session,
    ctx: &mut Ctx,
    frame: &mut Frame,
    have_frame: &mut bool,
    since: Instant,
) -> Result<Ended, WorkerError> {
    // A frame received before a reconnect is sent again right away (render may be paused).
    let mut resend = *have_frame;
    let mut next_send = Instant::now();
    let mut stable = false;
    loop {
        if ctx.stopping() {
            return Ok(Ended::Stopped);
        }
        if !stable && since.elapsed() >= ctx.timing.stable_after {
            // A working connection ends the row of failures, also while it keeps running.
            ctx.mark_stable();
            stable = true;
        }
        if ctx.reopen_requested() {
            return Ok(Ended::Reopen);
        }
        let specs_changed = ctx.specs_changed();
        backend.tick(session, ctx, specs_changed)?;

        let now = Instant::now();
        if now >= next_send {
            let content = match ctx.take(frame) {
                Some(content) => Some(content),
                None if resend => Some(Content::Frame),
                None => None,
            };
            if let Some(content) = content {
                resend = false;
                match content {
                    Content::Frame => {
                        *have_frame = true;
                        backend.send(session, ctx, Some(frame))?;
                        ctx.frame_delivered();
                    }
                    Content::Off => {
                        backend.send(session, ctx, None)?;
                        ctx.frame_delivered();
                        ctx.off_sent();
                    }
                }
                next_send = now + ctx.frame_interval();
            }
        }

        let now = Instant::now();
        // While the LEDs are off and the black was sent, nothing happens until the next frame
        // (or the backend's own keepalive): no periodic housekeeping wakeups.
        let mut deadline = (!ctx.quiet()).then(|| now + ctx.timing.idle_tick);
        if let Some(at) = backend.next_tick(session) {
            deadline = Some(deadline.map_or(at, |d| d.min(at)));
        }
        let accept_frames = now >= next_send;
        if !accept_frames {
            deadline = Some(deadline.map_or(next_send, |d| d.min(next_send)));
        }
        ctx.shared.loops.fetch_add(1, Ordering::Relaxed);
        // Never spin, even if a backend reports work that is already due.
        ctx.wait(deadline.map(|d| d.max(now + Duration::from_millis(1))), accept_frames);
    }
}

/// Marks the worker as exited when its thread ends (also on panic).
struct ExitGuard(Arc<Shared>);

impl Drop for ExitGuard {
    fn drop(&mut self) {
        let shared = &self.0;
        shared.active.store(false, Ordering::Release);
        let panicked = std::thread::panicking();
        let logs = {
            let mut inner = lock(&shared.inner);
            let logs = if panicked {
                inner.link = Link {
                    state: ConnectionState::Failed,
                    error: Some("internal error: the device worker stopped unexpectedly (see the log)".into()),
                    problem: Some(Problem::Internal),
                };
                inner.link_since = now_ms();
                shared.refresh(&mut inner)
            } else {
                Vec::new()
            };
            inner.exited = true;
            logs
        };
        shared.exit.notify_all();
        if panicked {
            error!("{}: worker thread panicked", shared.label);
        }
        emit(logs);
    }
}

/// A running worker thread.
#[derive(Debug)]
pub(crate) struct Handle {
    pub shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Handle {
    /// Starts a worker. `predecessors` are stopping workers it must not overlap with (the same
    /// connection, or a USB device they may hold); the new one waits (bounded) until they have
    /// turned the LEDs off and let go, so they cannot interleave frames.
    pub(crate) fn spawn(shared: Arc<Shared>, timing: Timing, predecessors: Vec<Arc<Shared>>) -> std::io::Result<Self> {
        let ctx = Ctx::new(shared.clone(), timing);
        let thread =
            std::thread::Builder::new().name(shared.key.thread_name()).spawn(move || worker_main(ctx, predecessors))?;
        Ok(Self { shared, thread: Some(thread) })
    }

    pub(crate) fn key(&self) -> &WorkerKey {
        self.shared.key()
    }

    /// Whether the thread has ended.
    pub(crate) fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Joins the thread if it exits before `deadline`; otherwise detaches it.
    pub(crate) fn join(mut self, deadline: Instant) -> bool {
        if !self.shared.wait_exited(deadline) {
            warn!("{}: worker did not stop in time; detaching it", self.shared.label);
            return false;
        }
        if let Some(thread) = self.thread.take() {
            // The exit flag is set by the thread's last statement, so this returns promptly.
            // Its result only reports a panic, which the exit guard has logged already.
            let _ = thread.join();
        }
        true
    }
}

fn worker_main(ctx: Ctx, predecessors: Vec<Arc<Shared>>) {
    let _guard = ExitGuard(ctx.shared.clone());
    let deadline = Instant::now() + ctx.timing.predecessor;
    for previous in predecessors {
        while !ctx.stopping() && Instant::now() < deadline {
            if previous.wait_exited((Instant::now() + Duration::from_millis(50)).min(deadline)) {
                break;
            }
        }
    }
    match ctx.shared.key.clone() {
        WorkerKey::OpenRgb { host, port } => run(crate::openrgb::OpenRgb::new(host, port), ctx),
        WorkerKey::Wled { host, port } => run(crate::wled::Wled::new(host, port), ctx),
        WorkerKey::Razer { .. } => run(crate::razer::Razer::new(), ctx),
        WorkerKey::Nanoleaf { host, port, token } => run(crate::nanoleaf::Nanoleaf::new(host, port, token.0), ctx),
        WorkerKey::Govee { host, port } => run(crate::govee::Govee::new(host, port), ctx),
        WorkerKey::Qmk { select, .. } => run(crate::qmk::Qmk::new(select), ctx),
        WorkerKey::Roccat { select } => run(crate::roccat::Roccat::new(select), ctx),
        WorkerKey::CorsairHydro { select } => run(crate::corsair::CorsairHydro::new(select), ctx),
        WorkerKey::HyperxMic { select } => run(crate::hyperx::HyperxMic::new(select), ctx),
        WorkerKey::GigabyteFusion2 { select, .. } => run(crate::fusion2::Fusion2::new(select), ctx),
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use tracing::Level;

    use super::*;
    use crate::color::Calibration;
    use crate::mapping::Rect;
    use crate::openrgb::protocol::{self, testing::TestController};

    /// Records the events emitted on the current thread.
    #[derive(Clone, Default)]
    struct Recorder(Arc<Mutex<Vec<(Level, String)>>>);

    impl Recorder {
        fn take(&self, level: Level) -> Vec<String> {
            let mut events = lock(&self.0);
            let taken = events.iter().filter(|(l, _)| *l == level).map(|(_, m)| m.clone()).collect();
            events.clear();
            taken
        }
    }

    struct Message<'a>(&'a mut String);

    impl tracing::field::Visit for Message<'_> {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
            if field.name() == "message" {
                let _ = write!(self.0, "{value:?}");
            }
        }
    }

    impl tracing::Subscriber for Recorder {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut message = String::new();
            event.record(&mut Message(&mut message));
            lock(&self.0).push((*event.metadata().level(), message));
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    fn ctx(key: WorkerKey, specs: Vec<DeviceSpec>) -> Ctx {
        let settings = Settings { fps: 30, ..Settings::default() };
        let shared = Shared::new(key, specs.into(), settings, false, Arc::new(AtomicU64::new(0)));
        Ctx::new(shared, Timing::default())
    }

    #[test]
    fn repeated_failures_are_warned_once() {
        crate::test_tracing::install();
        let recorder = Recorder::default();
        tracing::subscriber::with_default(recorder.clone(), || {
            let mut ctx = ctx(WorkerKey::Wled { host: "10.0.0.2".into(), port: 21324 }, Vec::new());
            let failed = |e: &str| (ConnectionState::Failed, Some(Failure::new(Problem::Refused, e)));
            let connected = (ConnectionState::Connected, None);
            for (state, error) in [failed("refused"), failed("refused"), connected.clone()] {
                ctx.set_link(state, error);
            }
            assert_eq!(recorder.take(Level::WARN), ["WLED 10.0.0.2:21324: refused"]);
            // A flapping connection: the same error and the reconnects are not news.
            for (state, error) in [failed("refused"), connected.clone(), failed("refused"), connected.clone()] {
                ctx.set_link(state, error);
            }
            assert!(recorder.take(Level::WARN).is_empty());
            // A different error is; so is the same error once a connection had been stable.
            ctx.set_link(ConnectionState::Failed, Some(Failure::new(Problem::Unreachable, "timeout")));
            assert_eq!(recorder.take(Level::WARN), ["WLED 10.0.0.2:21324: timeout"]);
            ctx.set_link(ConnectionState::Connected, None);
            assert_eq!(recorder.take(Level::INFO), ["WLED 10.0.0.2:21324: connected"]);
            ctx.connection_stable();
            ctx.set_link(ConnectionState::Failed, Some(Failure::new(Problem::Unreachable, "timeout")));
            assert_eq!(recorder.take(Level::WARN).len(), 1);
        });
    }

    #[test]
    fn device_errors_are_warned_once_across_reconnects() {
        crate::test_tracing::install();
        let recorder = Recorder::default();
        tracing::subscriber::with_default(recorder.clone(), || {
            let spec = DeviceSpec {
                index: 0,
                name: "Ghost".into(),
                placement: Placement::new(Rect::new(0.0, 0.0, 1.0, 1.0), Default::default(), false),
                calibration: Calibration::NEUTRAL,
                matcher: "nothing".into(),
                zone: None,
                led_count: None,
                razer: None,
                token: None,
                hid_match: None,
                layout_file: None,
            };
            let mut ctx = ctx(WorkerKey::OpenRgb { host: "127.0.0.1".into(), port: 6742 }, vec![spec]);
            let blob = TestController::new("Strip", &[("A", 3)]).encode(3);
            let controller = Controller::new(protocol::parse_controller_data(&blob, 3).unwrap());
            ctx.set_discovered(Discovered::OpenRgb(Arc::new([controller])));
            ctx.set_link(ConnectionState::Connected, None);
            let warnings = recorder.take(Level::WARN);
            assert_eq!(warnings.len(), 1);
            assert!(warnings[0].starts_with("RGB device 'Ghost': no controller"), "{warnings:?}");
            ctx.set_link(ConnectionState::Failed, Some(Failure::new(Problem::Unreachable, "lost")));
            ctx.set_link(ConnectionState::Connected, None);
            assert_eq!(recorder.take(Level::WARN), ["OpenRGB server 127.0.0.1:6742: lost"]);
            assert_eq!(ctx.shared.statuses()[0].status.state, ConnectionState::Failed);
        });
    }

    #[test]
    fn usb_errors_name_their_kind() {
        use std::io::{Error, ErrorKind};
        // Windows: unplugged, access denied / sharing violation, a rejected report.
        assert_eq!(usb_problem(&Error::from_raw_os_error(1167)), Problem::NotFound);
        assert_eq!(usb_problem(&Error::from_raw_os_error(2)), Problem::NotFound);
        assert_eq!(usb_problem(&Error::from_raw_os_error(5)), Problem::InUse);
        assert_eq!(usb_problem(&Error::from_raw_os_error(32)), Problem::InUse);
        assert_eq!(usb_problem(&Error::from_raw_os_error(31)), Problem::NoReply);
        assert_eq!(usb_problem(&Error::new(ErrorKind::NotFound, "the device is not connected")), Problem::NotFound);
        assert_eq!(usb_problem(&Error::new(ErrorKind::PermissionDenied, "no")), Problem::InUse);
        assert_eq!(usb_problem(&Error::new(ErrorKind::TimedOut, "slow")), Problem::NoReply);
    }

    #[test]
    fn a_new_message_of_the_same_kind_keeps_the_time() {
        let mut ctx = ctx(WorkerKey::Wled { host: "10.0.0.2".into(), port: 21324 }, Vec::new());
        ctx.set_link(ConnectionState::Failed, Some(Failure::new(Problem::Unreachable, "timeout")));
        let since = lock(&ctx.shared.inner).link_since;
        std::thread::sleep(Duration::from_millis(5));
        ctx.set_link(ConnectionState::Failed, Some(Failure::new(Problem::Unreachable, "host unreachable")));
        assert_eq!(lock(&ctx.shared.inner).link_since, since);
        std::thread::sleep(Duration::from_millis(5));
        ctx.set_link(ConnectionState::Failed, Some(Failure::new(Problem::Refused, "refused")));
        assert!(lock(&ctx.shared.inner).link_since > since, "another kind of problem");
        // The statuses carry the timing.
        ctx.set_attempts(3, Some(42));
        ctx.frame_delivered();
        let a = ctx.shared.statuses();
        assert!(a.is_empty(), "no specs, no statuses");
    }

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let mut b = Backoff::new(Duration::from_secs(1), Duration::from_secs(30));
        let delays: Vec<u64> = (0..8).map(|_| b.next().as_secs()).collect();
        assert_eq!(delays, [1, 2, 4, 8, 16, 30, 30, 30]);
        b.reset();
        assert_eq!(b.next(), Duration::from_secs(1));
    }
}
