//! `tesserac` – the command line client of Tessera.
//!
//! Window manager commands use komorebic's syntax (`tesserac focus left`); everything else is a
//! subcommand (`tesserac state`, `tesserac migrate`, ...). komorebic's process level commands are
//! accepted as well (`start --whkd --bar`, `enable-autostart`, `quickstart`,
//! `static-config-schema`, `monitor-information`, `visible-windows`, `log`).
//!
//! Exit codes: 0 success, 1 error, 2 usage error (unknown command or invalid arguments),
//! 3 Tessera is not running.
//!
//! Output: results go to stdout, status messages and diagnostics to stderr, so that e.g.
//! `tesserac migrate --dry-run > tessera.toml` produces a clean file.

#[macro_use]
mod out;
mod format;
mod leds;
mod log;
#[cfg(test)]
mod reference;
mod usb;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args, Parser, Subcommand};
use tessera_common::autostart;
use tessera_config::community::CommunityStatus;
use tessera_config::migrate::{
    MigrationInput, ReportLevel, applications_paths, discover, discover_near, migrate, read_custom_layouts,
};
use tessera_config::update::{UpdateActivity, UpdateStatus};
use tessera_config::{Config, ConfigError, DEFAULT_CONFIG_TEMPLATE, LoadOptions, Severity, Sources, paths};
use tessera_core::Command;
use tessera_core::command::{COMMANDS, join_args};
use tessera_ipc::{Client, ClientError, FxRequest, Request, Response, SERVICE_DAEMON, SERVICE_FX};

const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Parser)]
#[command(
    name = "tesserac",
    version = tessera_common::display_version(),
    about = "Control the Tessera tiling window manager",
    long_about = "Control the Tessera tiling window manager.\n\nAny window manager command can be given directly, e.g.\n  tesserac focus left\n  tesserac move-to-workspace 2\n\nRun `tesserac commands` for the full list.\n\nExit codes: 0 success, 1 error, 2 usage error, 3 Tessera is not running.",
    allow_external_subcommands = true,
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Sub,
}

/// komorebic `start` / `enable-autostart` flags that Tessera accepts for compatibility.
#[derive(Debug, Args, Default)]
struct CompatFlags {
    /// Accepted for komorebic compatibility: hotkeys are built into Tessera (`[hotkeys]`).
    #[arg(long)]
    whkd: bool,
    /// Accepted for komorebic compatibility: hotkeys are built into Tessera (`[hotkeys]`).
    #[arg(long)]
    ahk: bool,
    /// Accepted for komorebic compatibility: the built-in bar starts when `[bar] enabled = true`.
    #[arg(long)]
    bar: bool,
    /// Accepted for komorebic compatibility; ignored.
    #[arg(long)]
    masir: bool,
}

impl CompatFlags {
    fn explain(&self) {
        if self.whkd || self.ahk {
            errln!("note: hotkeys are built into Tessera ([hotkeys] in tessera.toml); whkd/AutoHotkey are not started");
        }
        if self.bar {
            errln!("note: Tessera starts its built-in bar when [bar] enabled = true");
        }
        if self.masir {
            errln!("note: --masir is not supported and was ignored");
        }
    }
}

#[derive(Debug, Subcommand)]
enum Sub {
    /// Start Tessera in the background.
    Start {
        /// Use this configuration file instead of the default one.
        #[arg(long, short)]
        config: Option<PathBuf>,
        /// Enable focus follows mouse after starting (komorebic --ffm).
        #[arg(long)]
        ffm: bool,
        /// Do not restore the window arrangement of the previous run (komorebic --clean-state).
        #[arg(long, alias = "clean")]
        clean_state: bool,
        /// Accepted for komorebic compatibility; Tessera always loads its configuration first.
        #[arg(long, hide = true)]
        await_configuration: bool,
        /// Accepted for komorebic compatibility; Tessera has no TCP interface.
        #[arg(long, hide = true)]
        tcp_port: Option<u16>,
        #[command(flatten)]
        compat: CompatFlags,
    },
    /// Stop Tessera and restore all windows.
    Stop {
        #[command(flatten)]
        compat: CompatFlags,
    },
    /// Check whether Tessera is running.
    Ping,
    /// Print the window manager state.
    State {
        /// Print JSON instead of a tree.
        #[arg(long)]
        json: bool,
    },
    /// Answer a question about the state (e.g. `focused-workspace-name`).
    Query {
        /// What to query; run with `list` to see all keys.
        what: String,
    },
    /// Print state change notifications as JSON lines until interrupted.
    Subscribe {
        /// Subscribe to the wallpaper/RGB service instead of the window manager.
        #[arg(long)]
        fx: bool,
    },
    /// List all window manager commands.
    Commands,
    /// Validate the configuration.
    Check {
        /// Configuration file to check (default: the user configuration).
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Print the JSON schema of the configuration file.
    Schema,
    /// Print the JSON schema of the configuration file (komorebic compatible name).
    StaticConfigSchema,
    /// Write the commented default configuration.
    Init {
        /// Overwrite an existing file.
        #[arg(long)]
        force: bool,
        /// Write to this path instead of the default location.
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Create a configuration and show the next steps (komorebic compatible).
    Quickstart,
    /// Convert a komorebi configuration (komorebi.json, applications.json, whkdrc/komorebi.ahk,
    /// komorebi.bar.json or a yasb bar) into tessera.toml. Files are auto-detected when not given.
    Migrate(Box<MigrateArgs>),
    /// Show the log directory, the end of the newest log file, or follow it.
    Log {
        /// Number of lines to print from the newest log file.
        #[arg(long, short = 'n')]
        lines: Option<usize>,
        /// Keep printing new log lines until interrupted (like `tail -f`).
        #[arg(long, short = 'f')]
        follow: bool,
        /// Whose log: the window manager (default), the bar, the wallpaper/RGB service or the
        /// settings application.
        #[arg(long, value_enum, default_value_t)]
        app: log::App,
    },
    /// Start Tessera automatically at login.
    Autostart {
        #[command(subcommand)]
        action: AutostartAction,
    },
    /// Start Tessera automatically at login: `autostart enable` under its komorebic name.
    EnableAutostart {
        /// Start with this configuration file.
        #[arg(long, short)]
        config: Option<PathBuf>,
        /// Accepted for komorebic compatibility: set general.focus_follows_mouse in tessera.toml.
        #[arg(long)]
        ffm: bool,
        #[command(flatten)]
        compat: CompatFlags,
    },
    /// Do not start Tessera at login: `autostart disable` under its komorebic name.
    DisableAutostart,
    /// Print the connected monitors with the identifiers used by `[monitors.match]`. Works without
    /// a running Tessera.
    MonitorInformation {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print the windows on the visible workspaces of every monitor as JSON.
    VisibleWindows,
    /// Control animated wallpapers and RGB devices.
    Fx {
        #[command(subcommand)]
        action: FxAction,
    },
    /// Window rules: the status and update of komorebi's community application rules.
    Rules {
        #[command(subcommand)]
        action: RulesAction,
    },
    /// Show what Tessera does with the desktop icons: opacity, hidden, auto-hide, and why the
    /// opacity cannot be changed if so. `toggle-desktop-icons`, `show-desktop-icons` and
    /// `hide-desktop-icons` change it.
    DesktopIcons {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// New versions of Tessera: the status of the automatic updates, a check now, and the
    /// installation of the version found.
    Update {
        #[command(subcommand)]
        action: UpdateAction,
    },
    /// Print configuration and data paths.
    Paths,
    #[command(external_subcommand)]
    External(Vec<String>),
}

#[derive(Debug, Args)]
struct MigrateArgs {
    /// komorebi.json (default: auto-detected).
    #[arg(long)]
    komorebi: Option<PathBuf>,
    /// applications.json (default: app_specific_configuration_path of komorebi.json, then the
    /// directory of komorebi.json).
    #[arg(long)]
    applications: Option<PathBuf>,
    /// whkdrc.
    #[arg(long)]
    whkd: Option<PathBuf>,
    /// komorebi.ahk (ignored when a whkdrc is migrated).
    #[arg(long)]
    ahk: Option<PathBuf>,
    /// komorebi.bar.json.
    #[arg(long)]
    bar: Option<PathBuf>,
    /// yasb's config.yaml: migrates the yasb bar (instead of komorebi.bar.json).
    #[arg(long, value_name = "CONFIG.YAML")]
    yasb: Option<PathBuf>,
    /// yasb's styles.css (default: styles.css next to config.yaml).
    #[arg(long, value_name = "STYLES.CSS", requires = "yasb")]
    yasb_styles: Option<PathBuf>,
    /// Output file (default: the user configuration path).
    #[arg(long)]
    output: Option<PathBuf>,
    /// Print the result to stdout instead of writing it.
    #[arg(long)]
    dry_run: bool,
    /// Print the migration report (Markdown) to stderr.
    #[arg(long)]
    report: bool,
    /// Overwrite an existing configuration, and write the result even if it is invalid.
    #[arg(long)]
    force: bool,
}

#[derive(Debug, Subcommand)]
enum AutostartAction {
    /// Start Tessera at login.
    Enable {
        /// Start with this configuration file.
        #[arg(long, short)]
        config: Option<PathBuf>,
    },
    /// Do not start Tessera at login.
    Disable,
    /// Show whether Tessera starts at login.
    Status,
}

#[derive(Debug, Subcommand)]
enum RulesAction {
    /// Show the status of the community application rules: whether they are enabled, the last
    /// and the next check, the number of applications and rules, entries that could not be
    /// converted, community rules your own rules override, community `ignore`s that still apply
    /// to some windows of your rules and the last error.
    Community {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Check for a new version of the community application rules now and wait for the result.
    Update,
}

#[derive(Debug, Subcommand)]
enum UpdateAction {
    /// Show the installed version, the version available (with its release notes), the last
    /// and the next check and the last error.
    Status {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Look for a new version now and wait for the result (also while the automatic checks are
    /// off).
    Check,
    /// Download the version found, verify it against the release's SHA256SUMS.txt and install it.
    /// Asks first unless --yes is given. Windows asks for administrator rights; the installer
    /// closes Tessera and starts it again.
    Install {
        /// Do not ask.
        #[arg(long, short)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
enum FxAction {
    /// Show the service status.
    Status,
    /// Set the wallpaper (on all monitors, or one with --monitor).
    Wallpaper {
        /// Name of the wallpaper package.
        name: String,
        /// Only this monitor.
        #[arg(long)]
        monitor: Option<usize>,
    },
    /// List installed wallpapers.
    Wallpapers,
    /// Set the RGB effect.
    Effect {
        /// Name of the effect package.
        name: String,
    },
    /// List installed RGB effects.
    Effects,
    /// List RGB devices.
    Devices {
        /// Draw where the LEDs of every device sit on the canvas (a text preview of the layout).
        #[arg(long, conflicts_with = "positions")]
        leds: bool,
        /// Include the canvas position of every LED (`leds: [[x, y], ...]`, 0-1 from the
        /// top-left corner).
        #[arg(long)]
        positions: bool,
    },
    /// Show the status of every RGB device: working or not, why, and whether the cause is the
    /// network or the device, another program, the configuration or Tessera.
    RgbStatus {
        /// Print JSON (as `devices`, without LED positions).
        #[arg(long)]
        json: bool,
    },
    /// Let an RGB device try to connect again now instead of waiting for its next attempt.
    RgbRetry {
        /// The device's name (as `rgb-status` shows it); without it, every device with a problem.
        device: Option<String>,
    },
    /// List the USB and HID devices of this PC (vendor:product id, usage page, interfaces, name)
    /// and the RGB devices among them that Tessera recognises. Works without a running Tessera
    /// (Windows only); send the output when asking for support for a device.
    UsbDevices {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Pause rendering.
    Pause,
    /// Resume rendering.
    Resume,
}

/// An error that maps to exit code 3.
#[derive(Debug)]
struct NotRunning(String);

impl std::fmt::Display for NotRunning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match tessera_ipc::current_namespace() {
            None => write!(f, "{} is not running (start it with `tesserac start`)", self.0),
            // `tesserac start` would not help: a Tessera started without the variable may well
            // run, outside this namespace.
            Some(_) => write!(
                f,
                "{} is not running{}; unset the variable to reach a Tessera started without it",
                self.0,
                tessera_ipc::namespace_note()
            ),
        }
    }
}

impl std::error::Error for NotRunning {}

/// An error that maps to exit code 2 (unknown command, invalid arguments).
#[derive(Debug)]
struct UsageError(String);

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

fn connect(service: &str) -> Result<Client> {
    Client::connect(service, TIMEOUT).map_err(|e| match e {
        ClientError::NotRunning { .. } => {
            anyhow!(NotRunning(if service == SERVICE_FX { "tessera-fx".into() } else { "Tessera".into() }))
        }
        other => anyhow!(other),
    })
}

fn expect_ok(response: Response) -> Result<Option<String>> {
    match response {
        Response::Ok { message } => Ok(message),
        Response::Text { text } => Ok(Some(text)),
        Response::Json { value } => Ok(Some(serde_json::to_string_pretty(&value)?)),
        Response::Error { message } => bail!(message),
        Response::Pong { version, .. } => Ok(Some(format!("Tessera {version} is running"))),
        Response::State { state } => Ok(Some(serde_json::to_string_pretty(&state)?)),
    }
}

fn send(request: &Request) -> Result<Response> {
    let mut client = connect(SERVICE_DAEMON)?;
    Ok(client.request(request)?)
}

fn send_fx(request: &FxRequest) -> Result<Option<String>> {
    let mut client = connect(SERVICE_FX)?;
    expect_ok(client.request(request)?)
}

/// `tesserac fx devices`: the device list, with the LED positions (`--positions`) or as a
/// drawing of the layout (`--leds`).
fn cmd_fx_devices(leds: bool, positions: bool) -> Result<()> {
    let mut client = connect(SERVICE_FX)?;
    let value = match client.request(&FxRequest::ListDevices)? {
        Response::Json { value } => value,
        other => return print_opt(expect_ok(other)?),
    };
    if leds {
        outln!("{}", leds::preview(&value));
    } else {
        let value = if positions { value } else { leds::without_positions(value) };
        outln!("{}", serde_json::to_string_pretty(&value)?);
    }
    Ok(())
}

/// `tesserac fx rgb-status`: the status of every RGB device in words (or as JSON).
fn cmd_fx_rgb_status(json: bool) -> Result<()> {
    let mut client = connect(SERVICE_FX)?;
    let value = match client.request(&FxRequest::ListDevices)? {
        Response::Json { value } => leds::without_positions(value),
        other => return print_opt(expect_ok(other)?),
    };
    if json {
        outln!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        let devices: Vec<tessera_rgb::DeviceStatus> =
            serde_json::from_value(value).context("unexpected device list from the FX service")?;
        out!("{}", format::rgb_status(&devices, tessera_rgb::now_ms()));
    }
    Ok(())
}

/// `tesserac desktop-icons`.
fn cmd_desktop_icons(json: bool) -> Result<()> {
    let value = match send(&Request::DesktopIcons)? {
        Response::Json { value } => value,
        other => {
            expect_ok(other)?;
            bail!("unexpected answer from Tessera")
        }
    };
    if json {
        outln!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        out!("{}", format::desktop_icons_status(&serde_json::from_value(value)?));
    }
    Ok(())
}

/// What the recovery list says Tessera changed on the desktop icons (field `desktop_icons`, in
/// the format the daemon writes and reads, see [`tessera_common::desktop::IconChanges`]).
fn listed_icon_changes(recovery: &serde_json::Value) -> tessera_common::desktop::IconChanges {
    recovery.get("desktop_icons").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

/// `tesserac stop` while Tessera does not run: undoes what an instance which crashed (or was
/// killed) changed on the desktop icons (translucent, hidden), as its recovery list says. Its
/// windows are restored by the next start.
fn restore_left_desktop_icons() {
    let Ok(text) = std::fs::read_to_string(paths::recovery_file()) else { return };
    let changes = serde_json::from_str::<serde_json::Value>(&text).map(|v| listed_icon_changes(&v)).unwrap_or_default();
    #[cfg(not(windows))]
    let _ = changes;
    #[cfg(windows)]
    if changes.any() {
        use tessera_common::desktop::{RestoreOutcome, restore_icon_view};
        match restore_icon_view(1000, changes) {
            RestoreOutcome::Restored { .. } => {
                errln!("note: gave the desktop icons back their normal look (Tessera had stopped without doing so)")
            }
            RestoreOutcome::NotResponding => {
                errln!("note: Explorer does not respond; the desktop icons are restored when Tessera starts")
            }
            RestoreOutcome::Unchanged | RestoreOutcome::NotFound => {}
        }
    }
}

/// The daemon's status of the community rules.
fn community_status() -> Result<CommunityStatus> {
    match send(&Request::CommunityRules)? {
        Response::Json { value } => Ok(serde_json::from_value(value)?),
        other => {
            expect_ok(other)?;
            bail!("unexpected answer from Tessera")
        }
    }
}

fn cmd_rules_community(json: bool) -> Result<()> {
    let status = community_status()?;
    if json {
        outln!("{}", serde_json::to_string_pretty(&status)?);
    } else {
        out!("{}", format::community_status(&status, unix_now()));
    }
    Ok(())
}

/// How long `tesserac rules update` waits for the check (a request ends after at most two
/// minutes: a deadline of 90 seconds plus the timeout of one step).
const UPDATE_TIMEOUT: Duration = Duration::from_secs(150);

fn cmd_rules_update() -> Result<()> {
    let before = community_status()?.checks;
    if let Some(message) = expect_ok(send(&Request::UpdateCommunityRules)?)? {
        errln!("{message}");
    }
    let deadline = std::time::Instant::now() + UPDATE_TIMEOUT;
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let status = community_status()?;
        if status.checks > before && !status.checking && !status.preparing {
            if let Some(e) = &status.last_error {
                bail!("the check failed: {e} (the last good version stays in use)");
            }
            let when = status.downloaded_at.map(|t| format!(", downloaded {}", format::time(t, unix_now())));
            outln!(
                "community rules: {} rules from {} applications{}",
                status.rules,
                status.entries,
                when.unwrap_or_default()
            );
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            bail!("the check has not finished yet; see `tesserac rules community` later");
        }
    }
}

/// The daemon's status of the automatic updates.
fn update_status() -> Result<UpdateStatus> {
    match send(&Request::UpdateStatus)? {
        Response::Json { value } => Ok(serde_json::from_value(value)?),
        other => {
            expect_ok(other)?;
            bail!("unexpected answer from Tessera")
        }
    }
}

fn cmd_update_status(json: bool) -> Result<()> {
    let status = update_status()?;
    if json {
        outln!("{}", serde_json::to_string_pretty(&status)?);
    } else {
        out!("{}", format::update_status(&status, unix_now()));
    }
    Ok(())
}

fn cmd_update_check() -> Result<()> {
    let status = update_status()?;
    // A check that runs already finishes first; ours is the one after it.
    let before = status.checks + u64::from(status.activity == UpdateActivity::Checking);
    expect_ok(send(&Request::CheckForUpdate)?)?;
    let deadline = std::time::Instant::now() + UPDATE_TIMEOUT;
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let status = update_status()?;
        if status.checks > before && status.activity != UpdateActivity::Checking {
            if let Some(e) = &status.last_error {
                bail!("the check failed: {e}\nthe installers are also on {}", status.releases_page);
            }
            match &status.available {
                Some(r) => outln!(
                    "Tessera {} is available (installed: {}): {}\ninstall it with `tesserac update install`",
                    r.version,
                    status.installed(),
                    r.page
                ),
                None => outln!("Tessera {} is up to date ({} channel)", status.installed(), status.channel),
            }
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            bail!("the check has not finished yet; see `tesserac update status` later");
        }
    }
}

/// Asks on the terminal; `false` without one.
fn ask(question: &str) -> Result<bool> {
    use std::io::{BufRead as _, IsTerminal as _, Write as _};
    if !std::io::stdin().is_terminal() {
        return Ok(false);
    }
    eprint!("{question} [y/N] ");
    std::io::stderr().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    Ok(matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"))
}

fn cmd_update_install(yes: bool) -> Result<()> {
    let status = update_status()?;
    let Some(release) = status.available.clone() else {
        bail!("no update is available (`tesserac update check` looks for one)");
    };
    if !status.installable {
        bail!(
            "this copy of Tessera was not installed with the installer and cannot update itself; download version {} \
             from {}",
            release.version,
            release.page
        );
    }
    #[cfg(windows)]
    if status.elevated && !tessera_common::process::unelevated::current_process_elevated() {
        bail!(
            "Tessera runs elevated and installs updates only for elevated clients: run tesserac from an elevated \
             terminal, or use the tray menu"
        );
    }
    if !yes {
        errln!("{} is available (installed: {}).", release.name, status.installed());
        if !release.notes.is_empty() {
            errln!("\n{}\n", release.notes);
        }
        errln!("Windows asks for administrator rights; the installer closes Tessera and starts it again.");
        if !ask(&format!("Install Tessera {} now?", release.version))? {
            bail!("not installed (confirm with --yes when there is no terminal to ask on)");
        }
    }
    let before = status.installs;
    if let Some(message) = expect_ok(send(&Request::InstallUpdate { version: release.version.clone() })?)? {
        errln!("{message}");
    }
    let deadline = std::time::Instant::now() + INSTALL_TIMEOUT;
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let status = update_status()?;
        if status.activity == UpdateActivity::Installing {
            outln!("the installer of Tessera {} runs; it closes Tessera and starts it again", release.version);
            return Ok(());
        }
        // Finished: the request was carried out (`installs` counts it).
        if status.installs > before {
            if let Some(e) = status.install_error {
                bail!("the update was not installed: {e}");
            }
            outln!("Tessera {} was installed", release.version);
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            bail!("the download has not finished yet; see `tesserac update status` later");
        }
    }
}

/// How long `tesserac update install` waits for the download (the updater gives up after
/// 15 minutes).
const INSTALL_TIMEOUT: Duration = Duration::from_secs(16 * 60);

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn cmd_usb_devices(json: bool) -> Result<()> {
    let hid = tessera_rgb::hid_devices().context("cannot list the HID devices")?;
    let usb = tessera_rgb::usb_devices().unwrap_or_else(|e| {
        errln!("cannot list the USB devices: {e}");
        Vec::new()
    });
    if json {
        outln!("{}", serde_json::to_string_pretty(&usb::json(&hid, &usb))?);
    } else {
        outln!("{}", usb::report(&hid, &usb));
    }
    Ok(())
}

fn print_opt(text: Option<String>) -> Result<()> {
    if let Some(t) = text {
        outln!("{t}");
    }
    Ok(())
}

/// Parses a window manager command; errors are usage errors with a hint to the command list.
/// An unknown name is compared with the window manager commands **and** `tesserac`'s own
/// subcommands, so that `tesserac chek` suggests `check`.
fn parse_command(line: &str) -> Result<Command> {
    Command::parse(line).map_err(|e| {
        if let Some(name) = e.message.strip_prefix("unknown command '").and_then(|rest| rest.split('\'').next()) {
            return anyhow!(UsageError(unknown_command_message(name)));
        }
        let message = e.message.replace("(run `tesserac help` for a list)", "(run `tesserac commands` for the list)");
        let hint = if message.contains("tesserac commands") {
            String::new()
        } else {
            "\nrun `tesserac commands` for the list of commands".to_owned()
        };
        anyhow!(UsageError(format!("{message}{hint}")))
    })
}

/// The message for a name that is neither a subcommand nor a window manager command, with the
/// most similar of both.
fn unknown_command_message(name: &str) -> String {
    use clap::CommandFactory;
    let cli = Cli::command();
    let subcommands = cli
        .get_subcommands()
        .filter(|s| !s.is_hide_set() && s.get_name() != "help")
        .flat_map(|s| std::iter::once(s.get_name()).chain(s.get_all_aliases()));
    let commands = COMMANDS.iter().map(|c| c.name);
    // On a tie the subcommand wins: `tesserac` subcommands are listed first.
    let best = subcommands
        .chain(commands)
        .map(|candidate| (edit_distance(&name.to_lowercase(), candidate), candidate))
        .min_by_key(|(distance, _)| *distance);
    let hint = "run `tesserac --help` for the subcommands and `tesserac commands` for the window manager commands";
    match best {
        Some((distance, candidate)) if distance <= 3 && distance < name.chars().count() => {
            format!("unknown command '{name}' (did you mean '{candidate}'?)\n{hint}")
        }
        _ => format!("unknown command '{name}'\n{hint}"),
    }
}

/// Levenshtein distance (for suggestions).
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut current = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            current[j + 1] = (previous[j] + cost).min(previous[j + 1] + 1).min(current[j] + 1);
        }
        previous = current;
    }
    previous[b.len()]
}

/// An explicitly given configuration file must exist: a typo must not silently mean "no
/// configuration".
fn explicit_config(config: Option<PathBuf>) -> Result<Option<PathBuf>> {
    match config {
        Some(path) if !path.is_file() => {
            let what = if path.exists() { "is not a file" } else { "does not exist" };
            bail!("the configuration file {} {what}", path.display())
        }
        other => Ok(other),
    }
}

fn run_external(args: &[String]) -> Result<()> {
    let command = parse_command(&join_args(args))?;
    print_opt(expect_ok(send(&Request::Command { command: command.to_string() })?)?)?;
    Ok(())
}

fn cmd_start(config: Option<PathBuf>, ffm: bool, clean: bool, compat: &CompatFlags) -> Result<()> {
    compat.explain();
    let config = explicit_config(config)?;
    if Client::connect(SERVICE_DAEMON, Duration::from_millis(200)).is_ok() {
        errln!("Tessera is already running");
        return Ok(());
    }
    let exe = tessera_common::process::companion_path("tessera");
    let config_arg = config.map(|c| std::path::absolute(&c).unwrap_or(c).display().to_string());
    let mut args: Vec<&str> = Vec::new();
    if let Some(c) = &config_arg {
        args.push("--config");
        args.push(c);
    }
    if clean {
        args.push("--clean");
    }
    tessera_common::process::spawn_companion(&exe, &args).with_context(|| format!("cannot start {}", exe.display()))?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if Client::connect(SERVICE_DAEMON, Duration::from_millis(100)).is_ok() {
            errln!("Tessera started");
            if ffm {
                print_opt(expect_ok(send(&Request::Command { command: "focus-follows-mouse enable".into() })?)?)?;
            }
            return Ok(());
        }
    }
    if tessera_ipc::current_namespace().is_some() {
        bail!("{}", start_failed_in_namespace(&tessera_ipc::namespace_note()))
    }
    bail!("Tessera did not respond after starting; see the log (`tesserac log -n 50`)")
}

/// The message of a `tesserac start` in an IPC namespace (`note` names it) that got no answer.
/// Only one Tessera runs per user: one started without the variable keeps the new one from
/// starting.
fn start_failed_in_namespace(note: &str) -> String {
    format!(
        "Tessera did not respond after starting{note}; one started without the variable may be running \
         already (only one runs per user), see the log (`tesserac log -n 50`)"
    )
}

fn cmd_check(config: Option<PathBuf>) -> Result<()> {
    let config = explicit_config(config)?;
    let loaded = match tessera_config::load(config.as_deref()) {
        Ok(loaded) => loaded,
        Err(e) => {
            // Say what Tessera runs with until the problem is fixed.
            let (_, message) = tessera_config::load_with_fallback(config.as_deref());
            bail!("{}", message.unwrap_or_else(|| e.to_string()));
        }
    };
    for w in &loaded.warnings {
        outln!("{w}");
    }
    if !loaded.user_file_exists {
        outln!("note: {} does not exist; the defaults are used", loaded.path.display());
    }
    for f in &loaded.files {
        outln!("loaded {}", f.display());
    }
    if !loaded.locked_keys.is_empty() {
        outln!("locked by policy: {}", loaded.locked_keys.join(", "));
    }
    if !loaded.appended_keys.is_empty() {
        outln!("extended by policy (runtime changes are refused): {}", loaded.appended_keys.join(", "));
    }
    outln!(
        "configuration is valid ({} warning{})",
        loaded.warnings.len(),
        if loaded.warnings.len() == 1 { "" } else { "s" }
    );
    Ok(())
}

fn cmd_init(force: bool, output: Option<PathBuf>) -> Result<PathBuf> {
    let path = output.unwrap_or_else(paths::config_file);
    if path.exists() && !force {
        bail!("{} already exists (use --force to overwrite)", path.display());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, DEFAULT_CONFIG_TEMPLATE)?;
    errln!("wrote {}", path.display());
    Ok(path)
}

fn cmd_quickstart() -> Result<()> {
    let path = paths::config_file();
    if path.exists() {
        errln!("{} already exists; it was not changed", path.display());
    } else {
        cmd_init(false, None)?;
    }
    let found = discover();
    if found.komorebi_json.is_some() || found.whkdrc.is_some() || found.ahk.is_some() {
        errln!("a komorebi configuration was found: convert it with `tesserac migrate` (see docs/migration.md)");
    }
    errln!(
        "next steps:\n  1. edit {} (or keep the defaults)\n  2. tesserac check\n  3. tesserac start\n  4. tesserac enable-autostart (optional)",
        path.display()
    );
    Ok(())
}

/// Reads a komorebi file (UTF-8 or UTF-16).
fn read_optional(path: Option<&Path>, what: &str, why: &str) -> Result<Option<String>> {
    let Some(p) = path else { return Ok(None) };
    let bytes = std::fs::read(p).with_context(|| format!("cannot read {what} {}", p.display()))?;
    let text = tessera_config::decode_text(&bytes).map_err(|e| anyhow!("{}: {e}", p.display()))?;
    errln!("reading {what}: {}{why}", p.display());
    Ok(Some(text))
}

/// Which komorebi files are migrated, and why.
struct MigrationFiles {
    komorebi: Option<(PathBuf, &'static str)>,
    applications: Vec<(PathBuf, &'static str)>,
    whkd: Option<(PathBuf, &'static str)>,
    ahk: Option<(PathBuf, &'static str)>,
    bar: Option<(PathBuf, &'static str)>,
}

const GIVEN: &str = "";
const FOUND: &str = " (auto-detected)";
const NEXT_TO: &str = " (next to komorebi.json)";
const REFERENCED: &str = " (app_specific_configuration_path)";

/// Resolves the files to migrate: explicit arguments, then the files referenced by or next to
/// the given komorebi.json, then the standard locations. When komorebi.json was given explicitly,
/// applications.json and komorebi.bar.json are never taken from the standard locations.
fn migration_files(args: &MigrateArgs, komorebi_text: Option<&str>) -> MigrationFiles {
    let found = discover();
    let explicit = args.komorebi.is_some();
    let komorebi =
        args.komorebi.clone().map(|p| (p, GIVEN)).or_else(|| found.komorebi_json.clone().map(|p| (p, FOUND)));
    let near = komorebi.as_ref().map(|(p, _)| discover_near(p)).unwrap_or_default();
    let base = komorebi.as_ref().and_then(|(p, _)| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let pick = |given: &Option<PathBuf>, near: Option<PathBuf>, standard: Option<PathBuf>, allow_standard: bool| {
        given
            .clone()
            .map(|p| (p, GIVEN))
            .or_else(|| near.map(|p| (p, NEXT_TO)))
            .or_else(|| standard.filter(|_| allow_standard).map(|p| (p, FOUND)))
    };
    let applications = if let Some(a) = &args.applications {
        vec![(a.clone(), GIVEN)]
    } else {
        let referenced: Vec<(PathBuf, &str)> = komorebi_text
            .map(|t| applications_paths(t, &base))
            .unwrap_or_default()
            .into_iter()
            .filter(|p| {
                let exists = p.is_file();
                if !exists {
                    errln!("warning: {} (app_specific_configuration_path) does not exist", p.display());
                }
                exists
            })
            .map(|p| (p, REFERENCED))
            .collect();
        if referenced.is_empty() {
            pick(&None, near.applications_json.clone(), found.applications_json.clone(), !explicit)
                .into_iter()
                .collect()
        } else {
            referenced
        }
    };
    MigrationFiles {
        komorebi,
        applications,
        whkd: pick(&args.whkd, near.whkdrc.clone(), found.whkdrc.clone(), true),
        ahk: pick(&args.ahk, near.ahk.clone(), found.ahk.clone(), true),
        // A migrated yasb bar replaces komorebi-bar: komorebi.bar.json is only read when given.
        bar: if args.yasb.is_some() {
            args.bar.clone().map(|p| (p, GIVEN))
        } else {
            pick(&args.bar, near.bar_json.clone(), found.bar_json.clone(), !explicit)
        },
    }
}

/// yasb's files: `config.yaml` and its stylesheet (given, or `styles.css` next to it).
fn yasb_files(args: &MigrateArgs) -> Result<(Option<String>, Option<String>)> {
    let Some(config) = &args.yasb else { return Ok((None, None)) };
    let yaml = read_optional(Some(config), "yasb config.yaml", GIVEN)?
        .with_context(|| format!("{} does not exist", config.display()))?;
    let styles = match &args.yasb_styles {
        Some(path) => Some(
            read_optional(Some(path), "yasb styles.css", GIVEN)?
                .with_context(|| format!("{} does not exist", path.display()))?,
        ),
        None => {
            let next_to = config.with_file_name("styles.css");
            if next_to.is_file() {
                read_optional(Some(&next_to), "yasb styles.css", " (next to config.yaml)")?
            } else {
                None
            }
        }
    };
    Ok((Some(yaml), styles))
}

/// Validates a migrated configuration that is to be written to `path`, like `tesserac check` will
/// see it: with the machine defaults and policy on top. Returns the errors that stop the
/// migration — errors of the migrated file itself and conflicts with valid machine files — and,
/// separately, a problem of the machine files themselves (`defaults.toml` or `policy.toml` broken
/// on their own): that is not the migration's fault and must not stop it. Warnings are printed.
fn validate_migration(path: &Path, text: &str) -> (Vec<String>, Option<String>) {
    let messages = |e: ConfigError| -> Vec<String> {
        match e {
            ConfigError::Invalid(diagnostics) => diagnostics.iter().map(ToString::to_string).collect(),
            e => vec![e.to_string()],
        }
    };
    let alone = Sources { machine_defaults: None, user: path.to_path_buf(), policy: None };
    if let Err(e) = tessera_config::load_from_str(&alone, text, &LoadOptions::standard()) {
        return (messages(e), None);
    }
    let standard = Sources::standard(Some(path));
    match tessera_config::load_from_str(&standard, text, &LoadOptions::standard()) {
        Ok(loaded) => {
            for w in loaded.warnings.iter().filter(|w| w.severity == Severity::Warning) {
                errln!("{w}");
            }
            (Vec::new(), None)
        }
        // The machine files fail without any user file: their problem, reported separately.
        Err(e) if tessera_config::load_from_str(&standard, "", &LoadOptions::standard()).is_err() => {
            (Vec::new(), Some(e.to_string()))
        }
        Err(e) => {
            let mut errors = vec!["the migrated configuration conflicts with the machine configuration:".to_owned()];
            errors.extend(messages(e));
            (errors, None)
        }
    }
}

fn cmd_migrate(args: &MigrateArgs) -> Result<()> {
    let komorebi_path =
        args.komorebi.clone().map(|p| (p, GIVEN)).or_else(|| discover().komorebi_json.map(|p| (p, FOUND)));
    let komorebi_json = match &komorebi_path {
        Some((p, why)) => read_optional(Some(p), "komorebi.json", why)?,
        None => None,
    };
    let files = migration_files(args, komorebi_json.as_deref());
    let (yasb_config, yasb_styles) = yasb_files(args)?;
    if komorebi_json.is_none()
        && files.whkd.is_none()
        && files.ahk.is_none()
        && files.applications.is_empty()
        && yasb_config.is_none()
    {
        bail!("no komorebi configuration found; pass the files with --komorebi/--whkd/--ahk/--applications/--yasb");
    }
    let custom_layouts = match (&komorebi_json, &files.komorebi) {
        (Some(text), Some((path, _))) => read_custom_layouts(text, path.parent().unwrap_or(Path::new("."))),
        _ => Default::default(),
    };
    let mut applications = Vec::new();
    for (path, why) in &files.applications {
        applications.extend(read_optional(Some(path), "applications.json", why)?);
    }
    let whkdrc = match &files.whkd {
        Some((p, why)) => read_optional(Some(p), "whkdrc", why)?,
        None => None,
    };
    let ahk = match (&files.ahk, &whkdrc) {
        (Some((p, why)), None) => read_optional(Some(p), "komorebi.ahk", why)?,
        _ => None,
    };
    let bar_json = match &files.bar {
        Some((p, why)) => read_optional(Some(p), "komorebi.bar.json", why)?,
        None => None,
    };
    let hotkey_file = files.whkd.as_ref().filter(|_| whkdrc.is_some()).or(files.ahk.as_ref()).map(|(p, _)| p.clone());
    let mut applications = applications.into_iter();
    let input = MigrationInput {
        komorebi_json,
        applications_json: applications.next(),
        extra_applications_json: applications.collect(),
        whkdrc,
        ahk,
        bar_json,
        yasb_config,
        yasb_styles,
        custom_layouts,
    };
    let origin = match (input.yasb_config.is_some(), input.komorebi_json.is_some() || input.whkdrc.is_some()) {
        (true, true) => "komorebi and yasb",
        (true, false) => "yasb",
        (false, _) => "komorebi",
    };
    let (config, report) = migrate(&input);
    let body = config.to_minimal_toml().context("cannot serialize the migrated configuration")?;
    let text = format!(
        "#:schema https://raw.githubusercontent.com/axelcypher/windowmanager/HEAD/schema/tessera.schema.json\n\
         # Migrated from {origin} by `tesserac migrate`. Values not listed here use Tessera's defaults\n\
         # (see `tesserac init --output tessera.example.toml` for a fully commented file).\n\n{body}"
    );
    let path = args.output.clone().unwrap_or_else(paths::config_file);
    let (errors, machine_problems) = validate_migration(&path, &text);
    errln!(
        "migrated: {}, approximated: {}, skipped: {}",
        report.count(ReportLevel::Migrated),
        report.count(ReportLevel::Approximated),
        report.count(ReportLevel::Skipped)
    );
    if args.report {
        errln!("{}", report.to_markdown());
    }
    match (report.hotkey_bindings, &hotkey_file) {
        (Some(0), Some(file)) => errln!(
            "warning: {} produced no hotkey bindings; Tessera's default bindings were used instead (see the report)",
            file.display()
        ),
        (Some(_), _) => errln!(
            "hotkeys were migrated: stop whkd/AutoHotkey before starting Tessera, or set [hotkeys] enabled = false"
        ),
        (None, _) => {}
    }
    for e in &errors {
        errln!("{e}");
    }
    if let Some(problem) = &machine_problems {
        errln!(
            "warning: the machine configuration (defaults.toml or policy.toml) has a problem of its own; the \
             migrated configuration is valid. Until an administrator fixes it, Tessera applies what it can (a \
             policy that cannot be applied locks the settings it names):\n{problem}"
        );
    }
    if args.dry_run {
        out!("{text}");
        if !errors.is_empty() {
            bail!("the migrated configuration is invalid (see the errors above)");
        }
        return Ok(());
    }
    if !errors.is_empty() && !args.force {
        bail!("the migrated configuration is invalid and was not written (fix the errors above, or use --force)");
    }
    if path.exists() && !args.force {
        bail!("{} already exists (use --force to overwrite or --output to choose another file)", path.display());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, &text)?;
    let report_path = path.with_extension("migration-report.md");
    std::fs::write(&report_path, report.to_markdown())?;
    errln!("wrote {}", path.display());
    errln!("wrote {} (read it: it lists everything that was approximated or skipped)", report_path.display());
    if !errors.is_empty() {
        bail!(
            "the configuration was written with --force but is invalid; Tessera will not load it until the errors are fixed"
        );
    }
    Ok(())
}

fn cmd_autostart_enable(config: Option<PathBuf>) -> Result<()> {
    let config = explicit_config(config)?;
    let target = autostart::Target::this_installation(config.as_deref());
    autostart::enable(&autostart::RegistryRunKey::run(), &target)?;
    outln!("Tessera starts at login ({})", target.exe.display());
    note_elevated_task();
    Ok(())
}

/// `autostart status`: the entry as stored; on stderr, whether it starts another `tessera.exe`
/// than the one of this installation (an old install location, compared like the switch of the
/// settings application) and the elevated scheduled task.
fn cmd_autostart_status() -> Result<()> {
    let target = autostart::Target::this_installation(None);
    match autostart::status(&autostart::RegistryRunKey::run(), &target)? {
        autostart::Status::Disabled => outln!("disabled"),
        autostart::Status::Enabled(entry) => {
            outln!("enabled: {}", entry.command_line);
            note_elevated_task();
        }
        autostart::Status::Different(entry, mismatches) => {
            outln!("enabled: {}", entry.command_line);
            if let Some(line) = other_program_note(&entry, &mismatches, &target) {
                errln!("{line}");
            }
            note_elevated_task();
        }
    }
    Ok(())
}

/// The note about an entry that starts another program than `tessera.exe` of this installation.
/// Another configuration file is not pointed out: `autostart enable --config` registers one on
/// purpose.
fn other_program_note(
    entry: &autostart::Entry,
    mismatches: &[autostart::Mismatch],
    target: &autostart::Target,
) -> Option<String> {
    let program = mismatches.iter().find_map(|m| match m {
        autostart::Mismatch::Program(program) => Some(program),
        autostart::Mismatch::Config(_) => None,
    })?;
    let enable = match entry.config() {
        Some(config) => {
            format!("tesserac autostart enable --config {}", tessera_common::process::quote_argument(config))
        }
        None => "tesserac autostart enable".to_owned(),
    };
    Some(format!(
        "note: the entry starts {program} (an old install location?), not this installation ({}); `{enable}` updates it",
        target.exe.display()
    ))
}

/// Points out the scheduled task of "Running elevated" (docs/installation.md) next to the login
/// entry; the Task Scheduler is only read. With both, a second Tessera starts at sign-in, and
/// whichever starts first stays, possibly without administrator rights.
fn note_elevated_task() {
    match autostart::find_elevated_task() {
        Ok(search) => {
            if let Some(line) = elevated_task_note(&search) {
                errln!("{line}");
            }
        }
        Err(e) => errln!("note: cannot look for a scheduled task that starts Tessera elevated: {e}"),
    }
}

/// The note about the elevated scheduled task while the login entry exists.
fn elevated_task_note(search: &autostart::TaskSearch) -> Option<String> {
    const ADVICE: &str = "remove the login entry with `tesserac autostart disable`";
    if let Some(task) = &search.elevated {
        return Some(format!(
            "note: the scheduled task {} also starts Tessera elevated when you sign in; with both, Tessera may start \
             without administrator rights: {ADVICE}",
            task.path
        ));
    }
    let unknown = search.unknown();
    (!unknown.is_empty()).then(|| {
        format!(
            "note: scheduled tasks that cannot be read: {}; if one of them starts Tessera elevated when you sign in, \
             {ADVICE}",
            unknown.join(", ")
        )
    })
}

fn cmd_monitor_information(json: bool) -> Result<()> {
    let mut monitors = tessera_common::display::monitors();
    // The order used by [[monitors]] entries without `match`: left to right, then top to bottom.
    monitors.sort_by_key(|m| (m.rect.x, m.rect.y, m.id.clone()));
    if json {
        outln!("{}", serde_json::to_string_pretty(&monitors)?);
        return Ok(());
    }
    if monitors.is_empty() {
        errln!("no monitors found (monitor information is only available on Windows)");
        return Ok(());
    }
    for (i, m) in monitors.iter().enumerate() {
        outln!("Monitor {i}{}: {}", if m.primary { " (primary)" } else { "" }, m.name);
        outln!("  id:        {}", m.id);
        outln!("  serial:    {}", if m.serial.is_empty() { "-" } else { &m.serial });
        outln!(
            "  position:  {},{} {}x{} (work area {}x{})",
            m.rect.x,
            m.rect.y,
            m.rect.width,
            m.rect.height,
            m.work_area.width,
            m.work_area.height
        );
        outln!("  scale:     {}%", m.dpi * 100 / 96);
        let matcher = if m.serial.is_empty() { format!("id = {:?}", m.id) } else { format!("serial = {:?}", m.serial) };
        outln!("  tessera:   [[monitors]] match = {{ {matcher} }}");
    }
    Ok(())
}

fn visible_windows(state: &tessera_core::StateSnapshot) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for m in &state.monitors {
        let mut list = Vec::new();
        if let Some(ws) = m.workspaces.get(m.focused_workspace) {
            for (ci, c) in ws.containers.iter().enumerate() {
                if ws.monocle && ci != ws.focused_container {
                    continue;
                }
                list.extend(c.windows.get(c.focused).cloned());
            }
            list.extend(ws.floating.iter().cloned());
        }
        out.insert(m.id.clone(), serde_json::to_value(list).unwrap_or_default());
    }
    serde_json::Value::Object(out)
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Sub::Start { config, ffm, clean_state, await_configuration: _, tcp_port, compat } => {
            if tcp_port.is_some() {
                errln!("note: --tcp-port is not supported (use the named pipe, see docs/ipc.md)");
            }
            cmd_start(config, ffm, clean_state, &compat)
        }
        Sub::Stop { compat: _ } => match send(&Request::Command { command: "stop".into() }) {
            Ok(response) => print_opt(expect_ok(response)?),
            Err(e) => {
                if e.downcast_ref::<NotRunning>().is_some() {
                    restore_left_desktop_icons();
                }
                Err(e)
            }
        },
        Sub::Ping => {
            print_opt(expect_ok(send(&Request::Ping)?)?)?;
            Ok(())
        }
        Sub::State { json } => match send(&Request::State)? {
            Response::State { state } if json => {
                outln!("{}", serde_json::to_string_pretty(&state)?);
                Ok(())
            }
            Response::State { state } => {
                out!("{}", format::state_tree(&state));
                Ok(())
            }
            other => expect_ok(other).and_then(print_opt),
        },
        Sub::VisibleWindows => match send(&Request::State)? {
            Response::State { state } => {
                outln!("{}", serde_json::to_string_pretty(&visible_windows(&state))?);
                Ok(())
            }
            other => expect_ok(other).and_then(print_opt),
        },
        Sub::Query { what } => {
            if what == "list" {
                for q in tessera_core::wm::QUERIES {
                    outln!("{q}");
                }
                return Ok(());
            }
            print_opt(expect_ok(send(&Request::Query { what })?)?)?;
            Ok(())
        }
        Sub::Subscribe { fx } => {
            let client = connect(if fx { SERVICE_FX } else { SERVICE_DAEMON })?;
            let subscription =
                if fx { client.subscribe(&FxRequest::Subscribe)? } else { client.subscribe(&Request::Subscribe)? };
            for n in subscription {
                outln!("{}", serde_json::to_string(&n?)?);
            }
            Ok(())
        }
        Sub::Commands => {
            out!("{}", format::command_table(COMMANDS));
            Ok(())
        }
        Sub::Check { config } => cmd_check(config),
        Sub::Schema | Sub::StaticConfigSchema => {
            outln!("{}", Config::json_schema());
            Ok(())
        }
        Sub::Init { force, output } => cmd_init(force, output).map(drop),
        Sub::Quickstart => cmd_quickstart(),
        Sub::Migrate(args) => cmd_migrate(&args),
        Sub::Log { lines, follow, app } => log::cmd_log(lines, follow, app),
        Sub::Autostart { action } => {
            match action {
                AutostartAction::Enable { config } => cmd_autostart_enable(config)?,
                AutostartAction::Disable => {
                    autostart::disable(&autostart::RegistryRunKey::run())?;
                    outln!("autostart disabled");
                }
                AutostartAction::Status => cmd_autostart_status()?,
            }
            Ok(())
        }
        Sub::EnableAutostart { config, ffm, compat } => {
            compat.explain();
            if ffm {
                errln!("note: set general.focus_follows_mouse = true in tessera.toml to enable focus follows mouse");
            }
            cmd_autostart_enable(config)
        }
        Sub::DisableAutostart => {
            autostart::disable(&autostart::RegistryRunKey::run())?;
            outln!("autostart disabled");
            Ok(())
        }
        Sub::MonitorInformation { json } => cmd_monitor_information(json),
        Sub::Fx { action } => {
            let request = match action {
                FxAction::Status => FxRequest::Status,
                FxAction::Wallpaper { name, monitor } => FxRequest::SetWallpaper { monitor, name },
                FxAction::Wallpapers => FxRequest::ListWallpapers,
                FxAction::Effect { name } => FxRequest::SetEffect { name },
                FxAction::Effects => FxRequest::ListEffects,
                FxAction::Devices { leds, positions } => return cmd_fx_devices(leds, positions),
                FxAction::RgbStatus { json } => return cmd_fx_rgb_status(json),
                FxAction::RgbRetry { device } => FxRequest::RgbRetry { device },
                FxAction::UsbDevices { json } => return cmd_usb_devices(json),
                FxAction::Pause => FxRequest::SetPaused { paused: true },
                FxAction::Resume => FxRequest::SetPaused { paused: false },
            };
            print_opt(send_fx(&request)?)?;
            Ok(())
        }
        Sub::Rules { action } => match action {
            RulesAction::Community { json } => cmd_rules_community(json),
            RulesAction::Update => cmd_rules_update(),
        },
        Sub::DesktopIcons { json } => cmd_desktop_icons(json),
        Sub::Update { action } => match action {
            UpdateAction::Status { json } => cmd_update_status(json),
            UpdateAction::Check => cmd_update_check(),
            UpdateAction::Install { yes } => cmd_update_install(yes),
        },
        Sub::Paths => {
            outln!("config:   {}", paths::config_file().display());
            outln!("data:     {}", paths::data_dir().display());
            outln!("logs:     {}", paths::log_dir().display());
            outln!("session:  {}", paths::session_file().display());
            if let Some(p) = paths::machine_defaults_file() {
                outln!("defaults: {}", p.display());
            }
            if let Some(p) = paths::machine_policy_file() {
                outln!("policy:   {}", p.display());
            }
            Ok(())
        }
        Sub::External(args) => run_external(&args),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader of the output went away (`tesserac schema | head`): nothing left to do.
        Err(e) if e.downcast_ref::<out::StdoutClosed>().is_some() => ExitCode::SUCCESS,
        Err(e) => {
            errln!("error: {e:#}");
            if e.downcast_ref::<NotRunning>().is_some() {
                ExitCode::from(3)
            } else if e.downcast_ref::<UsageError>().is_some() {
                ExitCode::from(2)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    /// P2v6-N1 (adopted from `review-tests/phase-2-attempt-6-cli.rs`, which checked the source
    /// text): the message of a failed start in a namespace has no run of spaces.
    #[test]
    fn the_start_message_in_a_namespace_has_no_run_of_spaces() {
        let message = start_failed_in_namespace(" (IPC namespace \"dev\")");
        assert!(!message.contains("  "), "{message}");
        assert!(message.contains("(only one runs per user)"), "{message}");
    }

    #[test]
    fn the_listed_desktop_icon_changes_are_read_in_both_formats() {
        use tessera_common::desktop::IconChanges;
        let read = |text: &str| listed_icon_changes(&serde_json::from_str(text).unwrap());
        assert_eq!(read(r#"{"version":1,"hidden":[]}"#), IconChanges::default());
        assert_eq!(read(r#"{"version":1,"desktop_icons":true}"#), IconChanges::ALL);
        assert_eq!(
            read(r#"{"version":1,"desktop_icons":{"layered":false,"hidden":true}}"#),
            IconChanges { layered: false, hidden: true }
        );
    }

    #[test]
    fn external_commands_are_parsed() {
        let cli = Cli::try_parse_from(["tesserac", "focus", "left"]).unwrap();
        let Sub::External(args) = cli.command else { panic!("expected an external command") };
        assert_eq!(Command::parse(&join_args(&args)).unwrap(), Command::Focus(tessera_core::Direction::Left));
        let cli = Cli::try_parse_from(["tesserac", "focus-named-workspace", "my web"]).unwrap();
        let Sub::External(args) = cli.command else { panic!("expected an external command") };
        assert_eq!(Command::parse(&join_args(&args)).unwrap(), Command::FocusNamedWorkspace("my web".into()));
    }

    #[test]
    fn komorebic_process_commands_are_accepted() {
        for args in [
            &["tesserac", "start", "--whkd", "--bar", "--ffm", "--clean-state", "--await-configuration"][..],
            &["tesserac", "start", "-c", "x.toml", "--ahk", "--masir", "--tcp-port", "4000"],
            &["tesserac", "stop", "--whkd", "--bar"],
            &["tesserac", "enable-autostart", "--config", "x.toml", "--whkd", "--bar", "--ffm"],
            &["tesserac", "disable-autostart"],
            &["tesserac", "autostart", "enable", "-c", "x.toml"],
            &["tesserac", "quickstart"],
            &["tesserac", "static-config-schema"],
            &["tesserac", "monitor-information"],
            &["tesserac", "visible-windows"],
            &["tesserac", "log", "--follow"],
            &["tesserac", "log", "-f", "-n", "20"],
        ] {
            let cli = Cli::try_parse_from(args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
            assert!(!matches!(cli.command, Sub::External(_)), "{args:?} is a subcommand");
        }
    }

    #[test]
    fn parse_errors_are_usage_errors_with_a_hint() {
        let err = parse_command("fokus left").unwrap_err();
        assert!(err.downcast_ref::<UsageError>().is_some());
        let text = err.to_string();
        assert!(text.contains("did you mean 'focus'") && text.contains("tesserac commands"), "{text}");
        let text = parse_command("zzzzzz").unwrap_err().to_string();
        assert!(text.contains("tesserac commands") && !text.contains("tesserac help"), "{text}");
        assert!(!text.contains("did you mean"), "nothing is similar: {text}");
        // Wrong arguments of a known command keep the parser's message.
        let text = parse_command("focus sideways").unwrap_err().to_string();
        assert!(text.contains("sideways") && text.contains("tesserac commands"), "{text}");
    }

    #[test]
    fn subcommand_typos_suggest_subcommands() {
        // N9 (phase 2, attempt 2): `chek` suggested the window manager command `exec`.
        for (typo, expected) in
            [("chek", "did you mean 'check'"), ("migrte", "did you mean 'migrate'"), ("CHECK", "did you mean 'check'")]
        {
            let text = parse_command(typo).unwrap_err().to_string();
            assert!(text.contains(expected), "{typo}: {text}");
        }
        let text = parse_command("retil").unwrap_err().to_string();
        assert!(text.contains("did you mean 'retile'"), "{text}");
        assert_eq!(edit_distance("chek", "check"), 1);
    }

    /// P6v7-N1: `autostart status` compares the entry with this installation, like the switch of
    /// the settings application: another program is pointed out (with the command that updates
    /// it, keeping the configuration file), another configuration file is not.
    #[test]
    fn an_entry_of_another_installation_is_pointed_out() {
        use autostart::{MemoryRunKey, Status, Target, VALUE_NAME};
        let target = Target {
            exe: r"C:\Program Files\Tessera\tessera.exe".into(),
            config: None,
            default_config: r"C:\Users\me\.config\tessera\tessera.toml".into(),
        };
        let status = |line: &str| autostart::status(&MemoryRunKey::with(VALUE_NAME, line), &target).unwrap();
        let note = |line: &str| match status(line) {
            Status::Different(entry, mismatches) => other_program_note(&entry, &mismatches, &target),
            _ => None,
        };
        assert!(matches!(status(r#""C:\Program Files\Tessera\tessera.exe""#), Status::Enabled(_)));
        assert_eq!(note(r#""C:\Program Files\Tessera\tessera.exe" --config D:\t.toml"#), None, "a chosen file");
        assert_eq!(
            note(r#""C:\Old\tessera.exe""#).as_deref(),
            Some(
                r"note: the entry starts C:\Old\tessera.exe (an old install location?), not this installation (C:\Program Files\Tessera\tessera.exe); `tesserac autostart enable` updates it"
            )
        );
        let line = note(r#""C:\Old\tessera.exe" --config "D:\My Files\t.toml""#).unwrap_or_default();
        assert!(line.ends_with(r#"`tesserac autostart enable --config "D:\My Files\t.toml"` updates it"#), "{line}");
    }

    /// P6v6-N2: `autostart enable` and `status` point out the elevated scheduled task, and tasks
    /// that cannot be read, like the switch of the settings application.
    #[test]
    fn the_elevated_task_is_pointed_out() {
        use autostart::{ScheduledTask, TaskSearch};
        assert_eq!(elevated_task_note(&TaskSearch::default()), None);
        let task = ScheduledTask { path: r"\Tessera".into(), ..ScheduledTask::default() };
        let unreadable = vec![r"\Other".to_owned()];
        let note = elevated_task_note(&TaskSearch { elevated: Some(task), unreadable: unreadable.clone() });
        let note = note.unwrap_or_default();
        assert!(note.starts_with(r"note: the scheduled task \Tessera also starts Tessera elevated"), "{note}");
        assert!(note.ends_with("`tesserac autostart disable`") && !note.contains(r"\Other"), "{note}");
        let note = elevated_task_note(&TaskSearch { elevated: None, unreadable }).unwrap_or_default();
        assert!(note.starts_with(r"note: scheduled tasks that cannot be read: \Other; if one of them"), "{note}");
    }

    #[test]
    fn explicit_configuration_files_must_exist() {
        // N8 (phase 2, attempt 2): a typo in --config must not mean "no configuration".
        let missing = std::env::temp_dir().join(format!("tesserac-missing-{}.toml", std::process::id()));
        let err = explicit_config(Some(missing.clone())).unwrap_err().to_string();
        assert!(err.contains("does not exist"), "{err}");
        let err = explicit_config(Some(std::env::temp_dir())).unwrap_err().to_string();
        assert!(err.contains("is not a file"), "{err}");
        assert!(explicit_config(None).unwrap().is_none());
    }

    #[test]
    fn visible_windows_follow_stacks_and_monocle() {
        use tessera_core::snapshot::{ContainerSnapshot, MonitorSnapshot, WindowSnapshot, WorkspaceSnapshot};
        let w = |id: u64| WindowSnapshot {
            id: tessera_core::WindowId(id),
            title: format!("w{id}"),
            exe: "a.exe".into(),
            class: "c".into(),
        };
        let ws = WorkspaceSnapshot {
            index: 0,
            name: "1".into(),
            layout: tessera_core::Layout::Bsp,
            monocle: false,
            tiling: true,
            focused_container: 1,
            containers: vec![
                ContainerSnapshot { windows: vec![w(1), w(2)], focused: 1 },
                ContainerSnapshot { windows: vec![w(3)], focused: 0 },
            ],
            floating: vec![w(4)],
        };
        let mut state = tessera_core::StateSnapshot::default();
        state.monitors.push(MonitorSnapshot {
            index: 0,
            id: "MON0".into(),
            name: "m".into(),
            alias: None,
            rect: tessera_core::Rect::new(0, 0, 10, 10),
            work_area: tessera_core::Rect::new(0, 0, 10, 10),
            dpi: 96,
            focused_workspace: 0,
            workspaces: vec![ws.clone()],
        });
        let ids = |v: &serde_json::Value| -> Vec<String> {
            v["MON0"].as_array().unwrap().iter().map(|w| w["title"].as_str().unwrap().to_owned()).collect()
        };
        assert_eq!(ids(&visible_windows(&state)), vec!["w2", "w3", "w4"]);
        state.monitors[0].workspaces[0].monocle = true;
        assert_eq!(ids(&visible_windows(&state)), vec!["w3", "w4"]);
    }
}
