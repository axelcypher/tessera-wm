//! The UI thread: the bars, the graphics resources and all widget state.
//!
//! Everything here runs on the UI thread, driven by window messages:
//!
//! * `WM_APP_MAILBOX` drains the [`Mailbox`]: window manager snapshots, source readings,
//!   configuration reloads and quit requests. Only the widget kinds affected by the drained
//!   updates are refreshed, and only bars whose views changed are redrawn.
//! * Mouse messages are hit-tested against the last frame's cell boxes and turned into widget
//!   actions (commands for the daemon, volume and media control, the power menu).
//! * Display changes (`WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE`/`SPI_SETWORKAREA`, `WM_DPICHANGED`)
//!   are debounced for 300 ms, then the displays are enumerated again and bars are created,
//!   removed or moved.
//! * AppBar notifications: `ABN_POSCHANGED` (debounced, convergent re-query) and
//!   `ABN_FULLSCREENAPP` (hide the bar while a fullscreen application covers its monitor).

use std::any::Any;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use tessera_config::bar::{BarPosition, WidgetKind};
use tessera_config::{BarConfig, LoadedConfig, Sources};
use tessera_core::{Layout, MonitorInfo, StateSnapshot};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Shell::{ABN_FULLSCREENAPP, ABN_POSCHANGED};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, KillTimer, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_POWERSETTINGCHANGE, PostQuitMessage,
    SPI_SETWORKAREA, SetTimer, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_POWERBROADCAST, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETTINGCHANGE,
    WM_TIMECHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

use super::audio::{Audio, AudioCmd, Flow};
use super::bar::Bar;
use super::gfx::{self, Device, Factories, Fonts};
use super::ipc::{self, CommandSender};
use super::mailbox::{self, Mailbox, WM_APP_MAILBOX};
use super::media::{Media, MediaCmd};
use super::poller::{Poller, PollerMsg};
use super::popup::{PopupEvent, PopupWindow};
use super::sampler::Sampler;
use super::stats::Stats;
use super::system::ActivityNotifications;
use super::tasks::{self, IconCache, TASKS_DELAY, Tasks, WM_APP_TASKS};
use super::util::{lparam_point, wheel_delta};
use super::window::{self, Deferred, WM_APP_CLOSE_POPUP, WM_APP_DISPLAY, WM_APP_DISPLAY_STATE};
use super::{appbar, exit, system, tray};
use crate::mailbox::WmStatus;
use crate::model::BarModel;
use crate::monitors;
use crate::popup::{Calendar, Popup, PopupStyle, Slider};
use crate::schedule;
use crate::shell::{Activity, FULLSCREEN_RECHECKS_MS};
use crate::sources::{self, KindSet, PollJob, PollKind, SourcePlan, SystemValues};
use crate::taskbar::{self, TaskIcon, TaskList};
use crate::widget::{Action, Context, Gesture, Level, PopupKind};
use crate::workspaces;

/// Debounce of display changes.
const DISPLAY_DEBOUNCE: Duration = Duration::from_millis(300);
/// Debounce of `ABN_POSCHANGED` notifications.
const APPBAR_DEBOUNCE: Duration = Duration::from_millis(100);
/// First retry after a lost graphics device, and the interval of further retries.
const DEVICE_RETRY_FIRST: Duration = Duration::from_millis(250);
const DEVICE_RETRY: Duration = Duration::from_secs(2);
/// First retry after drawing failed for another reason, and the longest retry interval.
const RENDER_RETRY_FIRST: Duration = Duration::from_millis(250);
const RENDER_RETRY_MAX: Duration = Duration::from_secs(10);

/// Timers of the controller window.
const TIMER_DISPLAY: usize = 1;
const TIMER_APPBAR: usize = 2;
const TIMER_DEVICE: usize = 3;
const TIMER_FULLSCREEN: usize = 4;
const TIMER_RENDER: usize = 5;
const TIMER_STATS: usize = 6;
const TIMER_POPUP: usize = 7;
const TIMER_TASKS: usize = 8;

/// Most program icons kept (the cache is emptied beyond).
const MAX_ICONS: usize = 1_024;

/// How often an open popup that could not be activated checks whether the user went elsewhere.
const POPUP_CHECK: Duration = Duration::from_millis(400);

/// Runs the bar until it is asked to exit; returns the exit code.
pub(crate) fn run(
    loaded: LoadedConfig,
    config_path: Option<PathBuf>,
    stats: Option<Duration>,
    mailbox: &Arc<Mailbox>,
) -> u8 {
    let app = match App::new(loaded, config_path, stats, mailbox) {
        Ok(app) => app,
        Err(e) => {
            tracing::error!("cannot start the bar: {e}");
            return exit::FAILURE;
        }
    };
    let controller = app.controller;
    if !window::install(app) {
        tracing::error!("the UI state is already in use");
        return exit::FAILURE;
    }
    if window::with_app(App::start).is_none() {
        tracing::error!("the UI state is not available");
        return exit::FAILURE;
    }
    // Deliver whatever the worker threads produced so far, and everything from now on.
    mailbox::set_target(mailbox, controller);
    let code = window::run_message_loop();
    // Dropped outside of the thread-local borrow (see `window::uninstall`).
    drop(window::uninstall());
    code
}

/// The application state of the UI thread.
pub(crate) struct App {
    mailbox: Arc<Mailbox>,
    instance: HINSTANCE,
    controller: HWND,
    config_path: Option<PathBuf>,
    cfg: BarConfig,
    layout_cycle: Vec<Layout>,
    factories: Factories,
    device: Option<Device>,
    fonts: Fonts,
    bars: Vec<Bar>,
    displays: Vec<MonitorInfo>,
    /// The last window manager state; kept after a disconnect for the monitor indices.
    state: Option<StateSnapshot>,
    /// The daemon is connected (the state is current).
    connected: bool,
    /// The daemon's connection status as reported by the IPC thread.
    status: WmStatus,
    /// Whether anybody can see the bars (session unlocked, display on).
    activity: Activity,
    activity_notifications: Option<ActivityNotifications>,
    /// Index of the next fullscreen re-check delay.
    fullscreen_step: usize,
    /// Delay of the next retry after drawing failed (zero while drawing works).
    render_retry: Duration,
    /// `--stats`: the measurement and its interval.
    stats: Option<(Stats, Duration)>,
    /// The open popup (calendar, slider).
    popup: Option<PopupWindow>,
    values: SystemValues,
    plan: SourcePlan,
    sampler: Option<Sampler>,
    /// The dedicated pollers (Wi-Fi, Bluetooth, brightness, GPU, weather) with their jobs.
    pollers: Vec<(PollJob, Poller)>,
    audio: Option<Audio>,
    media: Option<Media>,
    lyrics: Option<tessera_lyrics::LyricsThread>,
    commands: Option<CommandSender>,
    /// The window list of the taskbar (while a taskbar is placed).
    tasks: Option<Tasks>,
    /// A new enumeration of the windows is scheduled.
    tasks_scheduled: bool,
    /// Loaded program icons of the taskbar.
    icons: IconCache,
    /// Program icons requested and not loaded yet.
    icon_requests: HashSet<(String, u32)>,
    /// Keeps the configuration file watcher alive.
    _watcher: Option<Box<dyn Any>>,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("bars", &self.bars.len())
            .field("connected", &self.connected)
            .finish_non_exhaustive()
    }
}

impl App {
    fn new(
        loaded: LoadedConfig,
        config_path: Option<PathBuf>,
        stats: Option<Duration>,
        mailbox: &Arc<Mailbox>,
    ) -> Result<Self, String> {
        // SAFETY: the handle of the executable module of this process; no preconditions.
        let module = unsafe { GetModuleHandleW(None) }.map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let instance = HINSTANCE(module.0);
        window::register_class(instance).map_err(|e| format!("cannot register the window class: {e}"))?;
        let controller =
            window::create_controller(instance).map_err(|e| format!("cannot create the controller window: {e}"))?;
        let factories = Factories::new().map_err(|e| format!("Direct2D/DirectWrite are not available: {e}"))?;
        let locked = loaded.runtime_locked_keys();
        let cfg = loaded.config.bar;
        let fonts = Fonts::new(&factories.dwrite, &cfg).map_err(|e| format!("cannot create the text format: {e}"))?;
        let device = match Device::new(&factories) {
            Ok(device) => Some(device),
            Err(e) => {
                tracing::warn!("no graphics device yet ({e}); retrying");
                None
            }
        };
        let commands = match CommandSender::spawn(Arc::clone(mailbox)) {
            Ok(c) => Some(c),
            Err(e) => {
                tracing::error!("cannot start the command thread; clicks will not reach the daemon: {e}");
                None
            }
        };
        if let Err(e) = ipc::spawn_subscriber(Arc::clone(mailbox)) {
            tracing::error!("cannot start the IPC thread; window manager widgets stay empty: {e}");
        }
        let watcher = watch_config(config_path.as_deref(), Arc::clone(mailbox), locked);
        Ok(Self {
            mailbox: Arc::clone(mailbox),
            instance,
            controller,
            config_path,
            layout_cycle: loaded.config.layout.cycle,
            cfg,
            factories,
            device,
            fonts,
            bars: Vec::new(),
            displays: Vec::new(),
            state: None,
            connected: false,
            status: WmStatus::Connecting,
            activity: Activity::default(),
            activity_notifications: Some(ActivityNotifications::register(controller)),
            fullscreen_step: 0,
            render_retry: Duration::ZERO,
            stats: stats.map(|interval| (Stats::new(), interval)),
            popup: None,
            values: SystemValues::default(),
            plan: SourcePlan::default(),
            sampler: None,
            pollers: Vec::new(),
            audio: None,
            media: None,
            lyrics: None,
            commands,
            tasks: None,
            tasks_scheduled: false,
            icons: IconCache::new(),
            icon_requests: HashSet::new(),
            _watcher: watcher,
        })
    }

    /// Starts the data sources and creates the bars.
    fn start(&mut self) {
        log_model_warnings(&self.cfg);
        // The lock notifications only report changes: a bar started in a locked session starts
        // its sources paused (V2-N18).
        if system::session_locked() == Some(true) {
            tracing::debug!("the session is locked; the sources start paused");
            let _ = self.activity.set_locked(true);
        }
        if self.device.is_none() {
            self.schedule(TIMER_DEVICE, DEVICE_RETRY);
        }
        if let Some((_, interval)) = &self.stats {
            tracing::info!(target: "tessera_bar::stats", "logging the resource use every {} s", interval.as_secs());
            self.schedule(TIMER_STATS, *interval);
        }
        self.refresh_displays();
        tracing::debug!(config = ?self.config_path, "bar started");
    }

    /// Handles a message of one of our windows. `None` means default processing.
    pub(crate) fn handle(
        &mut self,
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        deferred: &mut Option<Deferred>,
    ) -> Option<LRESULT> {
        if hwnd == self.controller {
            return self.controller_message(msg, wparam, lparam);
        }
        if self.popup.as_ref().is_some_and(|p| p.hwnd == hwnd) {
            return self.popup_message(msg, wparam, lparam);
        }
        let index = self.bars.iter().position(|b| b.hwnd == hwnd)?;
        self.bar_message(index, msg, wparam, lparam, deferred)
    }

    fn popup_message(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let event = self.popup.as_mut()?.handle(msg, wparam, lparam)?;
        match event {
            PopupEvent::None => {}
            PopupEvent::Close => {
                // Closed after this message: destroying a window inside its own activation
                // change is not reliable.
                // SAFETY: posting to our own window has no memory safety preconditions.
                let _ = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                        Some(self.controller),
                        WM_APP_CLOSE_POPUP,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
            PopupEvent::SetLevel(level, value) => self.set_level(level, value),
            PopupEvent::ToggleMute(level) => self.toggle_mute(level),
        }
        self.render();
        Some(LRESULT(0))
    }

    /// Opens the popup of a widget, or closes it when it is already open.
    fn toggle_popup(&mut self, index: usize, widget: usize, kind: PopupKind) {
        let Some(bar) = self.bars.get(index) else { return };
        let owner = (bar.hwnd, widget);
        if self.popup.take().is_some_and(|p| p.owner == owner) {
            return;
        }
        let content = match kind {
            PopupKind::Calendar => {
                let Some(cfg) = bar.model.widgets().get(widget).map(|w| w.config()) else { return };
                let today = Local::now().date_naive();
                Popup::Calendar(Calendar::new(
                    today,
                    cfg.week_start.unwrap_or_default(),
                    cfg.week_numbers.unwrap_or(false),
                ))
            }
            PopupKind::Level(level) => {
                let step = bar.model.widgets().get(widget).and_then(|w| w.config().step);
                Popup::Slider(Slider::new(level, self.level_reading(level), step))
            }
            PopupKind::PowerMenu => return,
        };
        let Some(anchor) = bar.widget_screen_rect(widget) else { return };
        let below = bar.cfg.position == BarPosition::Top;
        let style = PopupStyle::from_bar(&bar.cfg);
        let opened = PopupWindow::open(
            self.instance,
            owner,
            content,
            style,
            bar.target.dpi,
            anchor,
            bar.screen_rect(),
            bar.target.rect,
            below,
        );
        match opened {
            Ok(p) => {
                self.popup = Some(p);
                self.schedule(TIMER_POPUP, POPUP_CHECK);
                self.render();
            }
            Err(e) => tracing::warn!("cannot open the popup: {e}"),
        }
    }

    /// The current value and muted state of a level.
    fn level_reading(&self, level: Level) -> Option<(u8, bool)> {
        match level {
            Level::Volume => self.values.volume.map(|v| (v.percent, v.muted)),
            Level::Microphone => self.values.microphone.map(|v| (v.percent, v.muted)),
            Level::Brightness => self.values.brightness.map(|b| (b, false)),
        }
    }

    /// Updates an open popup after a refresh of `kinds`.
    fn update_popup(&mut self, kinds: KindSet) {
        let Some(level) = self.popup.as_ref().and_then(|p| match p.content() {
            Popup::Slider(s) => Some(s.level),
            Popup::Calendar(_) => None,
        }) else {
            if kinds.contains(tessera_config::bar::WidgetKind::Clock)
                && let Some(p) = &mut self.popup
            {
                let today = Local::now().date_naive();
                p.update(|c| match c {
                    Popup::Calendar(cal) => cal.set_today(today),
                    Popup::Slider(_) => false,
                });
            }
            return;
        };
        let reading = self.level_reading(level);
        if let Some(p) = &mut self.popup {
            p.update(|c| match c {
                Popup::Slider(s) => s.set_reading(reading),
                Popup::Calendar(_) => false,
            });
        }
    }

    fn set_level(&mut self, level: Level, value: u8) {
        match level {
            Level::Volume => self.audio_command(AudioCmd::Set(Flow::Playback, value)),
            Level::Microphone => self.audio_command(AudioCmd::Set(Flow::Recording, value)),
            Level::Brightness => {
                let value = value.min(100);
                if !self.pollers.iter().any(|(job, _)| job.kind == PollKind::Brightness) {
                    tracing::debug!("no brightness source to set");
                    return;
                }
                self.poller_send(&PollKind::Brightness, PollerMsg::SetLevel(value));
                // Setting the brightness through WMI can take a while: the new value is shown at
                // once and further wheel steps start from it; the poller reads the real value
                // back after setting it (V2-N13).
                if self.values.brightness != Some(value) {
                    self.values.brightness = Some(value);
                    self.refresh(KindSet::of(tessera_config::bar::WidgetKind::Brightness));
                }
            }
        }
    }

    fn step_level(&mut self, level: Level, delta: i8) {
        match level {
            Level::Volume => self.audio_command(AudioCmd::Step(Flow::Playback, delta)),
            Level::Microphone => self.audio_command(AudioCmd::Step(Flow::Recording, delta)),
            Level::Brightness => {
                let Some(current) = self.values.brightness else { return };
                let target = (i16::from(current) + i16::from(delta)).clamp(0, 100);
                self.set_level(level, u8::try_from(target).unwrap_or(current));
            }
        }
    }

    fn toggle_mute(&self, level: Level) {
        match level {
            Level::Volume => self.audio_command(AudioCmd::ToggleMute(Flow::Playback)),
            Level::Microphone => self.audio_command(AudioCmd::ToggleMute(Flow::Recording)),
            Level::Brightness => {}
        }
    }

    fn controller_message(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_APP_MAILBOX => self.drain(),
            WM_TIMER => self.on_timer(wparam.0),
            WM_DISPLAYCHANGE | WM_APP_DISPLAY => self.schedule(TIMER_DISPLAY, DISPLAY_DEBOUNCE),
            WM_SETTINGCHANGE => {
                if wparam.0 == SPI_SETWORKAREA.0 as usize {
                    self.schedule(TIMER_DISPLAY, DISPLAY_DEBOUNCE);
                }
                return None;
            }
            WM_WTSSESSION_CHANGE => {
                match u32::try_from(wparam.0).unwrap_or(0) {
                    WTS_SESSION_LOCK => self.on_activity(|a| a.set_locked(true)),
                    WTS_SESSION_UNLOCK => self.on_activity(|a| a.set_locked(false)),
                    _ => {}
                }
                return Some(LRESULT(0));
            }
            WM_APP_DISPLAY_STATE => self.on_activity(|a| a.set_display_on(wparam.0 != 0)),
            WM_APP_CLOSE_POPUP => self.popup = None,
            WM_APP_TASKS => self.schedule_tasks(),
            WM_POWERBROADCAST if u32::try_from(wparam.0).unwrap_or(0) == PBT_POWERSETTINGCHANGE => {
                // SAFETY: the lParam of the PBT_POWERSETTINGCHANGE notification being handled.
                if let Some(on) = unsafe { system::display_state(lparam) } {
                    self.on_activity(|a| a.set_display_on(on));
                }
                return Some(LRESULT(1));
            }
            WM_POWERBROADCAST => {
                let event = u32::try_from(wparam.0).unwrap_or(0);
                if event == PBT_APMRESUMEAUTOMATIC || event == PBT_APMRESUMESUSPEND {
                    tracing::info!("resumed from sleep");
                    if let Some(s) = &self.sampler {
                        s.refresh();
                    }
                    for (_, poller) in &self.pollers {
                        poller.send(PollerMsg::Refresh);
                    }
                    self.schedule(TIMER_DISPLAY, DISPLAY_DEBOUNCE);
                }
                return Some(LRESULT(1));
            }
            WM_TIMECHANGE => {
                // The clock re-aligns its ticks to the new time.
                if let Some(s) = &self.sampler {
                    s.refresh();
                }
            }
            m if m != 0 && m == window::taskbar_created() => self.on_taskbar_created(),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn bar_message(
        &mut self,
        index: usize,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        deferred: &mut Option<Deferred>,
    ) -> Option<LRESULT> {
        let (x, _) = lparam_point(lparam);
        match msg {
            WM_LBUTTONDOWN => self.press(index, Gesture::Left, x),
            WM_RBUTTONDOWN => self.press(index, Gesture::Right, x),
            WM_MBUTTONDOWN => self.press(index, Gesture::Middle, x),
            WM_LBUTTONUP => self.release(index, Gesture::Left, x, deferred),
            WM_RBUTTONUP => self.release(index, Gesture::Right, x, deferred),
            WM_MBUTTONUP => self.release(index, Gesture::Middle, x, deferred),
            WM_MOUSEMOVE => {
                if self.bars.get_mut(index).is_some_and(|b| b.hover(x)) {
                    self.render();
                }
            }
            WM_MOUSELEAVE => {
                if self.bars.get_mut(index).is_some_and(Bar::hover_leave) {
                    self.render();
                }
            }
            WM_MOUSEWHEEL => self.wheel(index, wparam, lparam, deferred),
            WM_DPICHANGED | WM_APP_DISPLAY => self.schedule(TIMER_DISPLAY, DISPLAY_DEBOUNCE),
            appbar::WM_APP_APPBAR => self.on_appbar(index, wparam, lparam),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // ----------------------------------------------------------------------------------------
    // Timers
    // ----------------------------------------------------------------------------------------

    /// Starts (or restarts, which debounces) a one-shot timer of the controller window.
    fn schedule(&self, id: usize, delay: Duration) {
        let ms = u32::try_from(delay.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: a timer of our own window without callback (it posts WM_TIMER).
        if unsafe { SetTimer(Some(self.controller), id, ms, None) } == 0 {
            tracing::warn!("SetTimer failed: {}", windows::core::Error::from_thread());
        }
    }

    fn on_timer(&mut self, id: usize) {
        // The timers are one-shot: stop the periodic Win32 timer first.
        // SAFETY: a timer of our own window; killing an unknown timer fails harmlessly.
        let _ = unsafe { KillTimer(Some(self.controller), id) };
        match id {
            TIMER_DISPLAY => self.refresh_displays(),
            TIMER_APPBAR => {
                let mut moved = false;
                for bar in &mut self.bars {
                    moved |= bar.requery();
                }
                if moved {
                    self.render();
                }
            }
            TIMER_DEVICE => self.recreate_device(),
            TIMER_FULLSCREEN => {
                for bar in &mut self.bars {
                    bar.recheck_fullscreen();
                }
                self.schedule_fullscreen_recheck();
                self.render();
            }
            TIMER_RENDER => {
                for bar in &mut self.bars {
                    bar.dirty = true;
                }
                self.render();
            }
            TIMER_TASKS => {
                self.tasks_scheduled = false;
                self.update_tasks();
            }
            TIMER_POPUP => match &self.popup {
                Some(p) if p.should_close() => self.popup = None,
                Some(_) => self.schedule(TIMER_POPUP, POPUP_CHECK),
                None => {}
            },
            TIMER_STATS => {
                if let Some((stats, interval)) = &mut self.stats {
                    stats.log();
                    let interval = *interval;
                    self.schedule(TIMER_STATS, interval);
                }
            }
            _ => {}
        }
    }

    /// Schedules the next fullscreen re-check while a bar needs them (see
    /// [`FULLSCREEN_RECHECKS_MS`]).
    fn schedule_fullscreen_recheck(&mut self) {
        if !self.bars.iter().any(Bar::fullscreen_pending) {
            self.fullscreen_step = 0;
            return;
        }
        if let Some(ms) = FULLSCREEN_RECHECKS_MS.get(self.fullscreen_step) {
            self.fullscreen_step += 1;
            self.schedule(TIMER_FULLSCREEN, Duration::from_millis(*ms));
        }
    }

    /// Applies a change of the session lock or display state: polling pauses while nobody can
    /// see the bars (P4-N14) and everything is sampled again when they become visible.
    fn on_activity(&mut self, change: impl FnOnce(&mut Activity) -> Option<bool>) {
        let Some(active) = change(&mut self.activity) else { return };
        tracing::debug!(active, "session activity changed");
        if let Some(s) = &self.sampler {
            s.pause(!active);
        }
        for (_, poller) in &self.pollers {
            poller.send(PollerMsg::Pause(!active));
        }
        if let Some(media) = &self.media {
            media.pause(!active);
        }
        if let Some(lyrics) = &self.lyrics {
            lyrics.pause(!active);
        }
    }

    /// Sends a message to the poller of a source (if it runs).
    fn poller_send(&self, kind: &PollKind, msg: PollerMsg) {
        match self.pollers.iter().find(|(job, _)| job.kind == *kind) {
            Some((_, poller)) => poller.send(msg),
            None => tracing::debug!(?kind, "no poller for {msg:?}"),
        }
    }

    /// Starts, retimes and stops the dedicated pollers; the values of stopped ones are
    /// forgotten.
    fn update_pollers(&mut self, wanted: &[PollJob]) {
        let running: Vec<PollJob> = self.pollers.iter().map(|(job, _)| job.clone()).collect();
        let diff = schedule::diff(&running, wanted);
        for kind in &diff.stop {
            // Dropping the handle disconnects the channel; the thread ends after its reading.
            self.pollers.retain(|(job, _)| job.kind != *kind);
            self.values.forget(kind);
            tracing::debug!(?kind, "poller stopped");
        }
        for job in diff.retime {
            if let Some(entry) = self.pollers.iter_mut().find(|(j, _)| j.kind == job.kind) {
                entry.1.send(PollerMsg::Interval(job.interval));
                entry.0 = job;
            }
        }
        let paused = !self.activity.active();
        for job in diff.start {
            match Poller::spawn(&self.mailbox, job.clone(), paused) {
                Ok(poller) => {
                    tracing::debug!(kind = ?job.kind, "poller started");
                    self.pollers.push((job, poller));
                }
                Err(e) => tracing::error!(kind = ?job.kind, "cannot start a poller thread: {e}"),
            }
        }
    }

    /// Records the daemon's connection status.
    fn on_status(&mut self, status: WmStatus) {
        if status != self.status {
            tracing::debug!(?status, "window manager status");
            self.status = status;
        }
    }

    // ----------------------------------------------------------------------------------------
    // Mailbox
    // ----------------------------------------------------------------------------------------

    fn drain(&mut self) {
        let pending = self.mailbox.take();
        if let Some((code, reason)) = pending.quit {
            tracing::info!(code, "exiting: {reason}");
            // SAFETY: no preconditions; ends the message loop of this thread.
            unsafe { PostQuitMessage(i32::from(code)) };
            return;
        }
        if let Some(config) = pending.config {
            self.on_config(config);
        }
        let mut kinds = KindSet::EMPTY;
        if let Some(status) = pending.status {
            self.on_status(status);
            kinds = kinds.union(KindSet::WINDOW_MANAGER);
        }
        if let Some(snapshot) = pending.snapshot {
            self.on_snapshot(snapshot);
            kinds = kinds.union(KindSet::WINDOW_MANAGER);
            // Managed windows may have been hidden or shown.
            self.schedule_tasks();
        }
        if !pending.icons.is_empty() {
            self.on_icons(pending.icons);
        }
        for (key, update) in pending.sources {
            if self.values.apply(update) {
                kinds.insert(key.kind());
            }
        }
        if !kinds.is_empty() {
            self.refresh(kinds);
        }
    }

    fn on_snapshot(&mut self, snapshot: Option<Box<StateSnapshot>>) {
        match snapshot {
            Some(state) => {
                if !self.connected {
                    tracing::info!(monitors = state.monitors.len(), "window manager state received");
                }
                // The window manager's monitor indices and names decide which monitors
                // `bar.monitors` selects and which overrides apply. Most events (focus, windows,
                // workspaces) leave them as they are, and then there is nothing to reconcile
                // (V2-N19).
                let reassigned = !monitors::same_assignment(self.state.as_ref(), &state);
                self.state = Some(*state);
                self.connected = true;
                if reassigned {
                    self.reconcile();
                }
            }
            None => {
                if self.connected {
                    tracing::info!("disconnected from the window manager");
                }
                // The state is kept for the monitor indices, so the assignment does not change;
                // the widgets see no state.
                self.connected = false;
            }
        }
    }

    fn on_config(&mut self, result: Result<Box<LoadedConfig>, String>) {
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(e) => {
                tracing::warn!("the changed configuration is invalid; keeping the previous one:\n{e}");
                return;
            }
        };
        let LoadedConfig { config, warnings, .. } = *loaded;
        if !config.bar.enabled {
            tracing::info!("the bar was disabled in the configuration; exiting");
            self.mailbox.request_quit(exit::OK, "disabled in the configuration");
            return;
        }
        if config.bar == self.cfg && config.layout.cycle == self.layout_cycle {
            tracing::debug!("configuration reloaded; nothing changed for the bar");
            return;
        }
        tracing::info!("configuration reloaded");
        for w in &warnings {
            tracing::warn!("{w}");
        }
        self.popup = None;
        self.cfg = config.bar;
        self.layout_cycle = config.layout.cycle;
        log_model_warnings(&self.cfg);
        match Fonts::new(&self.factories.dwrite, &self.cfg) {
            Ok(fonts) => self.fonts = fonts,
            Err(e) => tracing::warn!("cannot apply the new fonts; keeping the previous ones: {e}"),
        }
        // Every bar gets its new effective configuration; bars whose window settings changed
        // get new windows.
        self.reconcile();
    }

    // ----------------------------------------------------------------------------------------
    // Sources, refresh and rendering
    // ----------------------------------------------------------------------------------------

    /// Starts, reconfigures or stops the data sources for the widgets of the current bars
    /// (nothing runs for a widget that is not placed on a bar of a connected monitor).
    fn update_sources(&mut self) {
        let mut plan = sources::plan_all(self.bars.iter().map(|b| &b.cfg));
        if plan.clock_seconds.is_some() {
            // Keep the resolution of the formats currently shown.
            plan.clock_seconds = self.clock_needs_seconds().or(plan.clock_seconds);
        }
        if plan == self.plan && self.sampler.is_some() {
            return;
        }
        match &self.sampler {
            Some(sampler) => sampler.set_plan(plan.clone()),
            None => match Sampler::spawn(Arc::clone(&self.mailbox), plan.clone(), !self.activity.active()) {
                Ok(s) => self.sampler = Some(s),
                Err(e) => tracing::error!("cannot start the sampler thread: {e}"),
            },
        }
        self.update_pollers(&plan.dedicated);
        let flows = [plan.volume, plan.microphone];
        if flows.iter().any(|f| *f) {
            match &self.audio {
                Some(audio) => {
                    if [self.plan.volume, self.plan.microphone] != flows {
                        audio.send(AudioCmd::Flows(flows));
                    }
                }
                None => match Audio::spawn(Arc::clone(&self.mailbox), flows) {
                    Ok(a) => self.audio = Some(a),
                    Err(e) => tracing::error!("cannot start the audio thread: {e}"),
                },
            }
        } else {
            self.audio = None;
        }
        if !plan.volume {
            self.values.volume = None;
        }
        if !plan.microphone {
            self.values.microphone = None;
        }
        if plan.taskbar && self.tasks.is_none() {
            self.tasks = Some(Tasks::start(self.controller, &self.mailbox));
            self.tasks_scheduled = false;
            self.schedule_tasks();
        } else if !plan.taskbar && self.tasks.take().is_some() {
            self.values.tasks = None;
            self.icons.clear();
            self.icon_requests.clear();
        }
        match plan.media {
            Some(interval) => match &self.media {
                Some(media) => {
                    if self.plan.media != Some(interval) {
                        media.send(MediaCmd::Interval(interval));
                    }
                }
                None => match Media::spawn(Arc::clone(&self.mailbox), interval, !self.activity.active()) {
                    Ok(m) => self.media = Some(m),
                    Err(e) => tracing::error!("cannot start the media thread: {e}"),
                },
            },
            None => {
                if self.media.take().is_some() {
                    self.values.media = None;
                }
            }
        }
        match &plan.lyrics {
            Some(lyrics) => {
                // The values of queries no widget uses any more go.
                self.values.lyrics.retain(|q, _| lyrics.queries.contains(q));
                match &self.lyrics {
                    Some(thread) => {
                        if self.plan.lyrics.as_ref() != Some(lyrics) {
                            thread.plan(lyrics.clone());
                        }
                    }
                    None => {
                        match super::lyrics::spawn(Arc::clone(&self.mailbox), lyrics.clone(), !self.activity.active()) {
                            Ok(l) => self.lyrics = Some(l),
                            Err(e) => tracing::error!("cannot start the lyrics thread: {e}"),
                        }
                    }
                }
            }
            None => {
                self.lyrics = None;
                self.values.lyrics.clear();
            }
        }
        self.plan = plan;
    }

    fn clock_needs_seconds(&self) -> Option<bool> {
        self.bars.iter().filter_map(|b| b.model.clock_needs_seconds()).reduce(|a, b| a || b)
    }

    /// Tells the sampler when the shown clock formats need another tick resolution.
    fn update_clock_resolution(&mut self) {
        let Some(seconds) = self.clock_needs_seconds() else { return };
        if self.plan.clock_seconds != Some(seconds) {
            tracing::debug!(seconds, "clock resolution changed");
            self.plan.clock_seconds = Some(seconds);
            if let Some(s) = &self.sampler {
                s.set_plan(self.plan.clone());
            }
        }
    }

    /// Refreshes the widgets of the given kinds on every bar and redraws the bars that changed.
    fn refresh(&mut self, kinds: KindSet) {
        let now = Local::now().fixed_offset();
        let state = if self.connected { self.state.as_ref() } else { None };
        for bar in &mut self.bars {
            let ctx = Context {
                values: &self.values,
                state,
                monitor: state.and_then(|s| workspaces::find_monitor(s, &bar.target.id)),
                now,
                layout_cycle: &self.layout_cycle,
                offline: self.status == WmStatus::Offline,
            };
            if bar.model.refresh(&ctx, kinds) {
                bar.dirty = true;
            }
            bar.recheck_fullscreen();
        }
        self.update_clock_resolution();
        self.update_popup(kinds);
        if kinds.contains(WidgetKind::Taskbar) {
            self.request_icons();
        }
        self.render();
    }

    // ----------------------------------------------------------------------------------------
    // Taskbar
    // ----------------------------------------------------------------------------------------

    /// Enumerates the windows again after a short delay (once, however often it is asked).
    fn schedule_tasks(&mut self) {
        if self.tasks.is_some() && !self.tasks_scheduled {
            self.tasks_scheduled = true;
            self.schedule(TIMER_TASKS, TASKS_DELAY);
        }
    }

    /// Enumerates the windows and refreshes the taskbars if they changed.
    fn update_tasks(&mut self) {
        let Some(tasks) = &mut self.tasks else { return };
        let managed = match (&self.state, self.connected) {
            (Some(state), true) => taskbar::managed_windows(state),
            _ => HashSet::new(),
        };
        let (fresh, foreground) = tasks.enumerate(&managed);
        let previous = self.values.tasks.as_ref().map_or(&[][..], |t| t.windows.as_slice());
        let list = TaskList { windows: taskbar::merge(previous, fresh), foreground };
        if self.values.tasks.as_ref() != Some(&list) {
            self.values.tasks = Some(list);
            self.refresh(KindSet::of(WidgetKind::Taskbar));
        }
    }

    /// Asks for the program icons the taskbar buttons show and that are not loaded yet.
    fn request_icons(&mut self) {
        let Some(tasks) = &self.tasks else { return };
        for bar in &self.bars {
            for (key, exe, window, px) in bar.wanted_icons() {
                let id = (key.to_owned(), px);
                if self.icons.contains_key(&id) || self.icon_requests.contains(&id) {
                    continue;
                }
                if tasks.request_icon(key, exe, window, px) {
                    self.icon_requests.insert(id);
                } else {
                    // Never loaded: the placeholder stays.
                    self.icons.insert(id, None);
                }
            }
        }
    }

    /// Stores loaded icons and redraws the bars with a taskbar.
    fn on_icons(&mut self, icons: Vec<TaskIcon>) {
        if self.tasks.is_none() {
            return;
        }
        // Bounded by the programs seen in a session; a burst of new programs does not grow it
        // without limit.
        if self.icons.len() > MAX_ICONS {
            self.icons.clear();
        }
        for icon in icons {
            let id = (icon.key, icon.px);
            self.icon_requests.remove(&id);
            self.icons.insert(id, icon.image);
        }
        for bar in self.bars.iter_mut().filter(|b| b.has_taskbar()) {
            bar.dirty = true;
        }
        self.render();
    }

    /// Draws every dirty, visible bar. A lost device is recreated; any other failure is retried
    /// with a growing delay (the bar keeps its last frame meanwhile), and only the first failure
    /// of a series is logged as a warning.
    fn render(&mut self) {
        let Some(device) = &self.device else { return };
        let mut lost = false;
        let mut failed = false;
        for bar in self.bars.iter_mut().filter(|b| b.dirty && b.visible()) {
            match bar.render(device, &self.fonts, &self.icons) {
                Ok(()) => {}
                Err(e) if gfx::is_device_lost(&e) => {
                    tracing::warn!("the graphics device was lost ({e}); recreating it");
                    lost = true;
                    break;
                }
                Err(e) => {
                    if self.render_retry.is_zero() && !gfx::is_retryable(&e) {
                        tracing::warn!(monitor = %bar.target.id, "drawing the bar failed: {e}; retrying");
                    } else {
                        tracing::debug!(monitor = %bar.target.id, "drawing the bar failed: {e}; retrying");
                    }
                    failed = true;
                }
            }
        }
        if !lost && let Some(popup) = &mut self.popup {
            match popup.render(device, &self.fonts) {
                Ok(()) => {}
                Err(e) if gfx::is_device_lost(&e) => lost = true,
                Err(e) => {
                    tracing::debug!("drawing the popup failed: {e}; closing it");
                    self.popup = None;
                }
            }
        }
        if lost {
            // The surfaces release their composition targets (and commit the old composition
            // device) before the device itself goes away, so that the windows are free for the
            // targets of the new device (P4-N8).
            for bar in &mut self.bars {
                bar.release_surface();
            }
            if let Some(popup) = &mut self.popup {
                popup.release_surface();
            }
            self.device = None;
            self.schedule(TIMER_DEVICE, DEVICE_RETRY_FIRST);
        } else if failed {
            self.render_retry = if self.render_retry.is_zero() {
                RENDER_RETRY_FIRST
            } else {
                (self.render_retry * 2).min(RENDER_RETRY_MAX)
            };
            self.schedule(TIMER_RENDER, self.render_retry);
        } else if !self.render_retry.is_zero() && self.bars.iter().all(|b| !b.dirty || !b.visible()) {
            tracing::info!("drawing works again");
            self.render_retry = Duration::ZERO;
        }
    }

    fn recreate_device(&mut self) {
        match Device::new(&self.factories) {
            Ok(device) => {
                tracing::info!("graphics device created");
                self.device = Some(device);
                for bar in &mut self.bars {
                    bar.release_surface();
                }
                self.render();
            }
            Err(e) => {
                tracing::warn!("cannot create the graphics device ({e}); retrying");
                self.schedule(TIMER_DEVICE, DEVICE_RETRY);
            }
        }
    }

    // ----------------------------------------------------------------------------------------
    // Monitors
    // ----------------------------------------------------------------------------------------

    fn refresh_displays(&mut self) {
        // The popup's position belongs to the old arrangement.
        self.popup = None;
        self.displays = tessera_common::display::monitors();
        tracing::debug!(displays = self.displays.len(), "displays enumerated");
        if self.displays.is_empty() {
            tracing::warn!("no active display found; waiting for a display change");
        }
        self.reconcile();
    }

    /// Creates, removes and moves bars so that every selected monitor has exactly one with its
    /// effective configuration (`[bar]` and the matching `[[bar.overrides]]`), and starts or
    /// stops the data sources accordingly.
    fn reconcile(&mut self) {
        let targets = monitors::select(&monitors::resolve(&self.displays, self.state.as_ref()), &self.cfg.monitors);
        self.bars.retain(|b| targets.iter().any(|t| t.id == b.target.id));
        let mut changed = false;
        for target in targets {
            let cfg = self.cfg.for_monitor(&target.facts());
            if let Some(i) = self.bars.iter().position(|b| b.target.id == target.id) {
                if !self.bars[i].needs_new_window(&cfg) {
                    let bar = &mut self.bars[i];
                    bar.retarget(target);
                    changed |= bar.set_config(cfg);
                    continue;
                }
                tracing::info!(monitor = %target.id, "recreating the bar window for the new configuration");
                // Dropped (and unregistered) before its successor reserves the same band.
                self.bars.remove(i);
            }
            let (model, _) = BarModel::new(&cfg);
            match Bar::create(self.instance, target, cfg, model) {
                Ok(bar) => {
                    self.bars.push(bar);
                    changed = true;
                }
                Err(e) => tracing::error!("cannot create a bar window: {e}"),
            }
        }
        self.bars.sort_by_key(|b| b.target.index);
        // A popup whose bar went away or got other widgets is closed.
        if changed || self.popup.as_ref().is_some_and(|p| !self.bars.iter().any(|b| b.hwnd == p.owner.0)) {
            self.popup = None;
        }
        self.update_sources();
        if changed {
            self.refresh(KindSet::ALL);
        } else {
            self.render();
        }
    }

    fn on_taskbar_created(&mut self) {
        tracing::info!("Explorer restarted; registering the bars again");
        for bar in &mut self.bars {
            bar.reregister();
        }
        self.render();
    }

    fn on_appbar(&mut self, index: usize, wparam: WPARAM, lparam: LPARAM) {
        let notification = u32::try_from(wparam.0).unwrap_or(u32::MAX);
        if notification == ABN_POSCHANGED {
            self.schedule(TIMER_APPBAR, APPBAR_DEBOUNCE);
        } else if notification == ABN_FULLSCREENAPP {
            let Some(bar) = self.bars.get_mut(index).filter(|b| b.cfg.hide_on_fullscreen) else { return };
            bar.fullscreen_notice(lparam.0 != 0);
            // The fullscreen window may cover the monitor only shortly after the notice.
            self.fullscreen_step = 0;
            self.schedule_fullscreen_recheck();
            // A bar shown again may have missed changes while it was hidden.
            self.render();
        }
    }

    // ----------------------------------------------------------------------------------------
    // Input
    // ----------------------------------------------------------------------------------------

    fn press(&mut self, index: usize, gesture: Gesture, x: i32) {
        if let Some(bar) = self.bars.get_mut(index) {
            let hit = bar.cell_at(x);
            bar.clicks.press(gesture, hit);
            // A click elsewhere on a bar closes the popup (its own widget toggles it).
            let owner = hit.map(|(w, _)| (bar.hwnd, w));
            if self.popup.as_ref().is_some_and(|p| Some(p.owner) != owner) {
                self.popup = None;
            }
        }
    }

    fn release(&mut self, index: usize, gesture: Gesture, x: i32, deferred: &mut Option<Deferred>) {
        let Some(bar) = self.bars.get_mut(index) else { return };
        let hit = bar.cell_at(x);
        if let Some((widget, cell)) = bar.clicks.release(gesture, hit) {
            self.activate(index, gesture, widget, Some(cell), deferred);
        }
    }

    fn wheel(&mut self, index: usize, wparam: WPARAM, lparam: LPARAM, deferred: &mut Option<Deferred>) {
        let Some(bar) = self.bars.get_mut(index) else { return };
        // WM_MOUSEWHEEL carries screen coordinates.
        let (x, y) = lparam_point(lparam);
        let mut point = POINT { x, y };
        // SAFETY: our own window and a valid point.
        if !unsafe { ScreenToClient(bar.hwnd, &raw mut point) }.as_bool() {
            return;
        }
        let widget = bar.widget_at(point.x);
        let steps = bar.wheel.add(widget, wheel_delta(wparam));
        let Some(widget) = widget else { return };
        let gesture = if steps > 0 { Gesture::ScrollUp } else { Gesture::ScrollDown };
        for _ in 0..steps.unsigned_abs() {
            self.activate(index, gesture, widget, None, deferred);
        }
    }

    /// Runs the action of `gesture` on a widget.
    fn activate(
        &mut self,
        index: usize,
        gesture: Gesture,
        widget: usize,
        cell: Option<usize>,
        deferred: &mut Option<Deferred>,
    ) {
        let Some(bar) = self.bars.get(index) else { return };
        let Some(w) = bar.model.widgets().get(widget) else { return };
        let state = if self.connected { self.state.as_ref() } else { None };
        let ctx = Context {
            values: &self.values,
            state,
            monitor: state.and_then(|s| workspaces::find_monitor(s, &bar.target.id)),
            now: Local::now().fixed_offset(),
            layout_cycle: &self.layout_cycle,
            offline: self.status == WmStatus::Offline,
        };
        let kind = w.kind();
        let action = w.action(gesture, cell, &ctx);
        tracing::debug!(widget = w.name(), ?gesture, ?action, "widget action");
        self.run_action(index, (widget, cell), kind, action, deferred);
    }

    /// Runs an action of a widget.
    fn run_action(
        &mut self,
        index: usize,
        (widget, cell): (usize, Option<usize>),
        kind: tessera_config::bar::WidgetKind,
        action: Action,
        deferred: &mut Option<Deferred>,
    ) {
        match action {
            Action::None => {}
            Action::Commands(commands) => self.send_commands(commands),
            Action::ToggleAlt => {
                if let Some(w) = self.bars.get_mut(index).and_then(|b| b.model.widget_mut(widget)) {
                    w.toggle_alt();
                }
                self.refresh(KindSet::of(kind));
            }
            Action::Step(level, delta) => self.step_level(level, delta),
            Action::ToggleMute(level) => self.toggle_mute(level),
            Action::MediaPlayPause => self.media_command(MediaCmd::PlayPause),
            Action::MediaNext => self.media_command(MediaCmd::Next),
            Action::MediaPrevious => self.media_command(MediaCmd::Previous),
            Action::Popup(PopupKind::PowerMenu) => {
                let Some(bar) = self.bars.get(index) else { return };
                let items = bar.model.widgets().get(widget).and_then(|w| w.config().menu.as_deref());
                let entries = crate::power::menu(items, &super::power::capabilities());
                let upwards = bar.cfg.position == BarPosition::Bottom;
                let anchor = bar.menu_anchor(widget, None, bar.cfg.position);
                *deferred = Some(Deferred::PowerMenu { owner: self.controller, anchor, upwards, entries });
            }
            Action::Popup(popup) => self.toggle_popup(index, widget, popup),
            Action::Refresh => {
                if let Some(s) = &self.sampler {
                    s.refresh();
                }
                for (job, poller) in &self.pollers {
                    if job.kind.widget_kind() == kind {
                        poller.send(PollerMsg::Refresh);
                    }
                }
            }
            Action::ShowHiddenIcons => tray::show_hidden_icons(),
            Action::ActivateWindow(id) => tasks::activate(id),
            Action::MinimizeWindow(id) => tasks::minimize(id),
            Action::WindowMenu(entries) => {
                let Some(bar) = self.bars.get(index) else { return };
                let upwards = bar.cfg.position == BarPosition::Bottom;
                let anchor = bar.menu_anchor(widget, cell, bar.cfg.position);
                *deferred = Some(Deferred::WindowMenu { owner: self.controller, anchor, upwards, entries });
            }
            Action::Many(actions) => {
                for a in actions {
                    self.run_action(index, (widget, cell), kind, a, deferred);
                }
            }
        }
    }

    /// Runs the action of the chosen entry of a window menu (after the menu closed).
    pub(crate) fn run_window_choice(&mut self, action: Action) {
        match action {
            Action::Commands(commands) => self.send_commands(commands),
            Action::ActivateWindow(id) => tasks::activate(id),
            other => tracing::debug!(?other, "a window menu entry has no window action"),
        }
    }

    /// Sends commands to the daemon (on the command thread).
    pub(crate) fn send_commands(&self, commands: Vec<tessera_core::Command>) {
        match &self.commands {
            Some(sender) => sender.send(commands),
            None => tracing::warn!("cannot run {commands:?}: the command thread is not running"),
        }
    }

    fn audio_command(&self, cmd: AudioCmd) {
        match &self.audio {
            Some(audio) => audio.send(cmd),
            None => tracing::debug!("no audio source for {cmd:?}"),
        }
    }

    fn media_command(&self, cmd: MediaCmd) {
        match &self.media {
            Some(media) => media.send(cmd),
            None => tracing::debug!("no media source for {cmd:?}"),
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some((stats, _)) = &mut self.stats {
            stats.finish();
        }
        self.popup = None;
        // Bars first: their AppBar registrations are removed before anything else stops.
        self.bars.clear();
        self.audio = None;
        self.media = None;
        self.lyrics = None;
        self.sampler = None;
        self.pollers.clear();
        self.commands = None;
        // Unregistered while the controller window still exists.
        self.activity_notifications = None;
        // SAFETY: the controller window was created by `App::new` on this thread.
        let _ = unsafe { DestroyWindow(self.controller) };
    }
}

/// Logs the problems of the widgets of `[bar]` and of every override (each once).
fn log_model_warnings(cfg: &BarConfig) {
    let mut configs = vec![BarConfig { overrides: Vec::new(), ..cfg.clone() }];
    for o in &cfg.overrides {
        let mut c = configs[0].clone();
        o.apply(&mut c);
        configs.push(c);
    }
    let mut warnings: Vec<String> = configs.iter().flat_map(|c| BarModel::new(c).1).collect();
    warnings.sort();
    warnings.dedup();
    for w in warnings {
        tracing::warn!("{w}");
    }
}

/// Watches the configuration files; a change loads the configuration on the watcher thread
/// and hands the result to the UI thread. Like the daemon, a configuration that cannot be
/// applied completely keeps the running one, unless the machine policy now locks more than it
/// (`locked`: the runtime locked keys of the running configuration): then what can be applied
/// is applied with the policy's locks (fail closed).
fn watch_config(path: Option<&Path>, mailbox: Arc<Mailbox>, locked: Vec<String>) -> Option<Box<dyn Any>> {
    let sources = Sources::standard(path);
    let files: Vec<PathBuf> =
        [sources.machine_defaults, Some(sources.user), sources.policy].into_iter().flatten().collect();
    let explicit = path.map(Path::to_path_buf);
    let running = std::sync::Mutex::new(locked);
    let watched = tessera_config::watch::watch_files(&files, move || {
        let (loaded, error) = tessera_config::load_with_fallback(explicit.as_deref());
        let mut running = running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let result = loaded.into_reload(error.clone(), &running);
        if let Ok(loaded) = &result {
            if let Some(e) = error {
                tracing::error!("the machine policy locks more settings; applying what can be applied:\n{e}");
            }
            *running = loaded.runtime_locked_keys();
        }
        mailbox.post_config(result.map(Box::new));
    });
    match watched {
        Ok(watcher) => Some(Box::new(watcher)),
        Err(e) => {
            tracing::warn!("configuration changes will not be applied automatically: {e}");
            None
        }
    }
}
