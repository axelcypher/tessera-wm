//! The [`DeviceManager`]: configuration, rendering and status of all devices.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tessera_config::RgbConfig;
use tessera_config::fx::{RgbBackend, RgbSource};
use tracing::{error, info};

use crate::color::Calibration;
use crate::mapping::{self, AutoGeometry, CanvasFrame, DEFAULT_ASPECT};
use crate::spec::{self, DeviceSpec};
use crate::worker::{Frame, Handle, Shared, StatusKey, Timing};
use crate::{ConnectionState, DeviceStatus};

/// LED positions of one device, for diagnostics and previews.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceLeds {
    /// Device name (as in [`DeviceStatus::name`]).
    pub name: String,
    /// Backend driving the device.
    pub backend: RgbBackend,
    /// Canvas position (`[x, y]`, normalized, origin top-left) of every LED, in LED order.
    pub positions: Vec<[f32; 2]>,
    /// The geometry the device reports for itself (`layout = "auto"`), so that a preview can
    /// place its LEDs anywhere with the same code ([`tessera_config::rgb_layout`]).
    #[serde(default)]
    pub geometry: AutoGeometry,
}

/// A render target with precomputed LED positions.
#[derive(Debug)]
struct Mapped {
    name: String,
    calibration: Calibration,
    positions: Vec<[f32; 2]>,
    geometry: Arc<AutoGeometry>,
}

/// The render mapping of one worker, rebuilt when its targets, the canvas aspect or the canvas
/// frame change.
#[derive(Debug, Default)]
struct RenderMap {
    topo_gen: Option<u64>,
    aspect: f32,
    frame_gen: u64,
    targets: Vec<Mapped>,
}

impl RenderMap {
    fn sync(&mut self, shared: &Shared, aspect: f32, frame: Option<&CanvasFrame>, frame_gen: u64) {
        if self.topo_gen == Some(shared.topo_gen()) && self.aspect == aspect && self.frame_gen == frame_gen {
            return;
        }
        let (targets, generation) = shared.targets();
        self.targets = targets
            .iter()
            .map(|t| Mapped {
                name: t.name.clone(),
                calibration: t.calibration,
                positions: mapping::sample_positions(&t.placement, t.led_count, &t.geometry, aspect, frame),
                geometry: Arc::clone(&t.geometry),
            })
            .collect();
        self.topo_gen = Some(generation);
        self.aspect = aspect;
        self.frame_gen = frame_gen;
    }
}

#[derive(Debug)]
struct Worker {
    handle: Handle,
    map: RenderMap,
    /// Reused frame buffer (swapped with the worker's slot on publish).
    frame: Frame,
}

/// Owns all device connections and maps canvas colours onto LEDs.
///
/// The manager is owned by one thread (the FX service's render loop); none of its methods
/// performs I/O or waits for the network. Each connection runs on its own worker thread (see
/// the [crate documentation](crate)). Dropping the manager (or calling
/// [`shutdown`](Self::shutdown)) turns the LEDs off and stops the workers, waiting at most a
/// few seconds.
#[derive(Debug)]
pub struct DeviceManager {
    config: RgbConfig,
    timing: Timing,
    aspect: f32,
    /// How the canvas lies on the desktop (`None` while every device uses canvas coordinates).
    frame: Option<CanvasFrame>,
    /// Changes with every new `frame`, so the render maps are rebuilt.
    frame_gen: u64,
    workers: Vec<Worker>,
    /// Stopped workers that are still turning their LEDs off.
    retiring: Vec<Handle>,
    /// Devices without a worker (disabled or misconfigured), by configuration index.
    statuses: Vec<(usize, DeviceStatus)>,
    counter: Arc<AtomicU64>,
    off: bool,
}

impl Default for DeviceManager {
    /// A manager for the default (disabled) configuration.
    fn default() -> Self {
        Self::new(&RgbConfig::default())
    }
}

impl DeviceManager {
    /// Creates the manager and starts connecting to the configured devices in the background.
    #[must_use]
    pub fn new(config: &RgbConfig) -> Self {
        Self::with_timing(config, Timing::default())
    }

    /// Creates a manager with custom timeouts (tests use short ones).
    pub(crate) fn with_timing(config: &RgbConfig, timing: Timing) -> Self {
        let mut manager = Self {
            config: config.clone(),
            timing,
            aspect: DEFAULT_ASPECT,
            frame: None,
            frame_gen: 0,
            workers: Vec::new(),
            retiring: Vec::new(),
            statuses: Vec::new(),
            counter: Arc::new(AtomicU64::new(0)),
            off: false,
        };
        manager.update_config(config);
        manager
    }

    /// Applies a changed configuration: unchanged devices keep their connection, removed ones
    /// are turned off and disconnected, new ones start connecting.
    ///
    /// Connections are identified by backend and address (OpenRGB server, WLED controller) or,
    /// for Razer, by the set of device categories. Everything else — placement, layout,
    /// calibration, frame rate, OpenRGB device matching, WLED LED count — is applied to the
    /// running connection without reconnecting. Never blocks: removed connections finish
    /// turning their LEDs off in the background.
    pub fn update_config(&mut self, config: &RgbConfig) {
        let plan = spec::plan(config);
        // Keep the workers whose connection is unchanged; retire the others first, so that a
        // replacement talking to the same peer (for USB devices: any worker of the backend) can
        // wait for its predecessors to finish. A worker whose thread ended unexpectedly (it
        // cannot, short of a bug) is replaced as well.
        let (kept, removed): (Vec<Worker>, Vec<Worker>) = std::mem::take(&mut self.workers)
            .into_iter()
            .partition(|w| !w.handle.is_finished() && plan.workers.iter().any(|p| p.key == *w.handle.key()));
        for worker in removed {
            if !worker.handle.is_finished() {
                info!("{}: removed from the configuration", worker.handle.key().label());
            }
            worker.handle.shared.request_stop();
            self.retiring.push(worker.handle);
        }
        let mut kept: Vec<Option<Worker>> = kept.into_iter().map(Some).collect();
        let mut statuses = plan.statuses;
        for wp in plan.workers {
            let specs: Arc<[DeviceSpec]> = wp.specs.into();
            if let Some(worker) =
                kept.iter_mut().find(|w| w.as_ref().is_some_and(|w| *w.handle.key() == wp.key)).and_then(Option::take)
            {
                worker.handle.shared.set_specs(specs, wp.settings);
                self.workers.push(worker);
                continue;
            }
            let predecessors: Vec<Arc<Shared>> = self
                .retiring
                .iter()
                .filter(|h| !h.is_finished() && wp.key.waits_for(h.key()))
                .map(|h| h.shared.clone())
                .collect();
            let shared = Shared::new(wp.key.clone(), specs.clone(), wp.settings, self.off, self.counter.clone());
            match Handle::spawn(shared, self.timing.clone(), predecessors) {
                Ok(handle) => {
                    self.workers.push(Worker { handle, map: RenderMap::default(), frame: Frame::default() });
                }
                Err(e) => {
                    error!("{}: cannot start a worker thread: {e}", wp.key.label());
                    statuses.extend(specs.iter().map(|s| {
                        (
                            s.index,
                            DeviceStatus {
                                name: s.name.clone(),
                                backend: wp.key.backend(),
                                state: ConnectionState::Failed,
                                led_count: None,
                                error: Some(format!("cannot start a worker thread: {e}")),
                                controller: None,
                                problem: Some(crate::Problem::Internal),
                                activity: crate::Activity::default(),
                            },
                        )
                    }));
                }
            }
        }
        self.statuses = statuses;
        self.config = config.clone();
        self.counter.fetch_add(1, Ordering::Relaxed);
        self.reap();
    }

    /// Samples the canvas for every LED and hands the frame to the device workers.
    ///
    /// `sample(x, y)` returns the sRGB colour (`0.0..=1.0` per channel, as shown on screen) of
    /// the canvas at normalized coordinates (`0.0..=1.0`, origin top-left). `brightness`
    /// (`0.0..=1.0`) is applied on top of the configured global and per-device brightness,
    /// followed by gamma and white point calibration. Never blocks.
    ///
    /// `sample` is called exactly once per LED of every connected device; devices that are not
    /// connected are skipped. Workers send at most `RgbConfig::fps` frames per second and skip
    /// devices whose colours did not change. Calling `render` also ends [`all_off`](Self::all_off).
    ///
    /// With `source = "off"` nothing is sampled and the LEDs are kept off, as by
    /// [`all_off`](Self::all_off).
    pub fn render(&mut self, sample: &dyn Fn(f32, f32) -> [f32; 3], brightness: f32) {
        if self.config.source == RgbSource::Off {
            if !self.off {
                self.all_off();
            }
            self.reap();
            return;
        }
        if self.off {
            self.off = false;
            for worker in &self.workers {
                worker.handle.shared.clear_off();
            }
        }
        let global = self.config.brightness;
        for worker in &mut self.workers {
            let shared = &worker.handle.shared;
            if !shared.is_active() {
                continue;
            }
            worker.map.sync(shared, self.aspect, self.frame.as_ref(), self.frame_gen);
            if worker.map.targets.is_empty() {
                continue;
            }
            let frame = &mut worker.frame;
            frame.topo_gen = worker.map.topo_gen.unwrap_or_default();
            frame.colors.clear();
            for target in &worker.map.targets {
                let b = target.calibration.total_brightness(global, brightness);
                let c = &target.calibration;
                frame.colors.extend(target.positions.iter().map(|&[x, y]| c.apply(sample(x, y), b)));
            }
            shared.publish(frame);
        }
        self.reap();
    }

    /// Current status of every device: the configured devices in configuration order, followed
    /// by OpenRGB controllers that were added automatically and those left out because a native
    /// backend drives the device (`disabled`, with a warning as the error).
    #[must_use]
    pub fn devices(&self) -> Vec<DeviceStatus> {
        let mut configured = self.statuses.clone();
        let mut automatic = Vec::new();
        for worker in &self.workers {
            for entry in worker.handle.shared.statuses() {
                match entry.key {
                    StatusKey::Configured(index) => configured.push((index, entry.status)),
                    StatusKey::Auto(_) | StatusKey::Native(_) => automatic.push(entry.status),
                }
            }
        }
        configured.sort_by_key(|(index, _)| *index);
        configured.into_iter().map(|(_, status)| status).chain(automatic).collect()
    }

    /// Turns every LED off (used when the session locks, the displays sleep, the PC suspends or
    /// `source = "off"`).
    ///
    /// The LEDs stay off until the next [`render`](Self::render), without further traffic:
    /// WLED gets black with the "no timeout" realtime value (so it does not return to its own
    /// effect, even while the PC sleeps), OpenRGB devices keep the black they were sent, and only
    /// the Razer session keeps its heartbeat (Synapse would otherwise take the devices back).
    /// Idle workers do not wake up until something changes. Never blocks; see
    /// [`wait_off`](Self::wait_off).
    pub fn all_off(&mut self) {
        self.off = true;
        for worker in &self.workers {
            worker.handle.shared.set_off();
        }
    }

    /// Waits until every connected device has been sent the black of the last
    /// [`all_off`](Self::all_off), at most `timeout`. Returns `false` if some device did not
    /// confirm in time. Used right before the PC suspends, when the workers may be frozen any
    /// moment.
    pub fn wait_off(&self, timeout: std::time::Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut all = true;
        for worker in &self.workers {
            all &= worker.handle.shared.wait_off_delivered(deadline);
        }
        all
    }

    /// Tells the devices that the PC woke up from standby. Controllers that may have been reset
    /// meanwhile and then show their own lighting until they are set up again (USB devices:
    /// QMK keyboards, Roccat mice, Corsair coolers, HyperX microphones, Gigabyte Fusion 2
    /// controllers) are opened and set up anew, and get the last frame (or black, while the
    /// LEDs are off) again. Network devices keep their connection. Never blocks.
    pub fn resumed(&self) {
        for worker in &self.workers {
            if worker.handle.key().is_usb() {
                worker.handle.shared.request_reopen();
            }
        }
    }

    /// "Retry now": the connections of the named device (`None`: of every device that has a
    /// problem) try again at once. A failed connection skips the rest of its wait and starts its
    /// backoff over; a working one is opened anew (a WLED controller is checked again). Returns
    /// how many connections were asked. Never blocks.
    pub fn retry(&self, device: Option<&str>) -> usize {
        let mut asked = 0;
        for worker in &self.workers {
            let shared = &worker.handle.shared;
            let wanted = match device {
                Some(name) => shared.serves(name),
                None => shared.has_problem(),
            };
            if wanted {
                shared.request_retry();
                asked += 1;
            }
        }
        if asked > 0 {
            info!("RGB: retrying {asked} connection(s) now");
        }
        asked
    }

    /// Turns all LEDs off, closes every connection (WLED gets a final frame that hands the
    /// strip back after one second, the Razer session is deleted) and joins the worker threads,
    /// waiting at most about three seconds in total. Dropping the manager does the same.
    pub fn shutdown(mut self) {
        self.stop_all();
    }

    /// A counter that changes whenever any device status may have changed; poll it to push
    /// [`devices`](Self::devices) to clients only when needed.
    #[must_use]
    pub fn status_generation(&self) -> u64 {
        self.counter.load(Ordering::Relaxed)
    }

    /// Sets the aspect ratio (width / height) of the canvas `render` samples; the default is
    /// 16:9. Only `ring` layouts depend on it: their LEDs are spread evenly along the physical
    /// perimeter of the device rectangle.
    pub fn set_canvas_aspect(&mut self, aspect: f32) {
        self.aspect = if aspect.is_finite() && aspect > 0.0 { aspect.clamp(0.1, 10.0) } else { DEFAULT_ASPECT };
    }

    /// Sets how the canvas `render` samples lies on the desktop, once a device is placed in
    /// desktop coordinates (`position`): its desktop rectangle, the rectangle canvas
    /// coordinates refer to and where it shows a picture. `None` (the default) keeps the
    /// canvas coordinates of every device as they are. The LED positions are computed again
    /// only when the frame changes.
    pub fn set_canvas_frame(&mut self, frame: Option<&CanvasFrame>) {
        if self.frame.as_ref() != frame {
            self.frame = frame.cloned();
            self.frame_gen = self.frame_gen.wrapping_add(1);
        }
    }

    /// The canvas position of every LED of every device that has a known LED count.
    pub fn led_positions(&mut self) -> Vec<DeviceLeds> {
        let mut out = Vec::new();
        for worker in &mut self.workers {
            worker.map.sync(&worker.handle.shared, self.aspect, self.frame.as_ref(), self.frame_gen);
            let backend = worker.handle.key().backend();
            out.extend(worker.map.targets.iter().map(|t| DeviceLeds {
                name: t.name.clone(),
                backend,
                positions: t.positions.clone(),
                geometry: (*t.geometry).clone(),
            }));
        }
        out
    }

    /// The shared state of every running worker (tests observe wakeups through it).
    #[cfg(test)]
    pub(crate) fn shared_states(&self) -> Vec<Arc<crate::worker::Shared>> {
        self.workers.iter().map(|w| w.handle.shared.clone()).collect()
    }

    /// Joins retired workers that have finished.
    fn reap(&mut self) {
        if self.retiring.iter().any(Handle::is_finished) {
            let (done, running): (Vec<Handle>, Vec<Handle>) = self.retiring.drain(..).partition(Handle::is_finished);
            self.retiring = running;
            for handle in done {
                handle.join(Instant::now());
            }
        }
    }

    fn stop_all(&mut self) {
        let handles: Vec<Handle> = self.workers.drain(..).map(|w| w.handle).chain(self.retiring.drain(..)).collect();
        if handles.is_empty() {
            return;
        }
        for handle in &handles {
            handle.shared.request_stop();
        }
        let deadline = Instant::now() + self.timing.shutdown;
        for handle in handles {
            handle.join(deadline);
        }
        self.counter.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for DeviceManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}
