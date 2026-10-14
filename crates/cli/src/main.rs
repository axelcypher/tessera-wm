//! `tesserac` – the command line client of Tessera.
//!
//! Window manager commands use komorebic's syntax (`tesserac focus left`); everything else is a
//! subcommand (`tesserac state`, `tesserac migrate`, ...). Exit codes: 0 success, 1 error,
//! 2 usage error, 3 Tessera is not running.

#![allow(clippy::print_stdout, clippy::print_stderr)]

mod format;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand};
use tessera_config::migrate::{MigrationInput, ReportLevel, discover, migrate, read_custom_layouts};
use tessera_config::{Config, DEFAULT_CONFIG_TEMPLATE, paths};
use tessera_core::Command;
use tessera_core::command::{COMMANDS, join_args};
use tessera_ipc::{Client, ClientError, FxRequest, Request, Response, SERVICE_DAEMON, SERVICE_FX};

const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Parser)]
#[command(
    name = "tesserac",
    version = env!("CARGO_PKG_VERSION"),
    about = "Control the Tessera tiling window manager",
    long_about = "Control the Tessera tiling window manager.\n\nAny window manager command can be given directly, e.g.\n  tesserac focus left\n  tesserac move-to-workspace 2\n\nRun `tesserac commands` for the full list.",
    allow_external_subcommands = true,
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Sub,
}

#[derive(Debug, Subcommand)]
enum Sub {
    /// Start Tessera in the background.
    Start {
        /// Use this configuration file instead of the default one.
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Stop Tessera and restore all windows.
    Stop,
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
    /// Write the commented default configuration.
    Init {
        /// Overwrite an existing file.
        #[arg(long)]
        force: bool,
        /// Write to this path instead of the default location.
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Convert a komorebi configuration (komorebi.json, applications.json, whkdrc/komorebi.ahk,
    /// komorebi.bar.json) into tessera.toml. Files are auto-detected when not given.
    Migrate {
        #[arg(long)]
        komorebi: Option<PathBuf>,
        #[arg(long)]
        applications: Option<PathBuf>,
        #[arg(long)]
        whkd: Option<PathBuf>,
        #[arg(long)]
        ahk: Option<PathBuf>,
        #[arg(long)]
        bar: Option<PathBuf>,
        /// Output file (default: the user configuration path).
        #[arg(long)]
        output: Option<PathBuf>,
        /// Print the result instead of writing it.
        #[arg(long)]
        dry_run: bool,
        /// Overwrite an existing configuration.
        #[arg(long)]
        force: bool,
    },
    /// Show the log directory or the end of the newest log file.
    Log {
        /// Number of lines to print from the newest log file.
        #[arg(long, short = 'n')]
        lines: Option<usize>,
    },
    /// Start Tessera automatically at login.
    Autostart {
        #[command(subcommand)]
        action: AutostartAction,
    },
    /// Control animated wallpapers and RGB devices.
    Fx {
        #[command(subcommand)]
        action: FxAction,
    },
    /// Print configuration and data paths.
    Paths,
    #[command(external_subcommand)]
    External(Vec<String>),
}

#[derive(Debug, Subcommand)]
enum AutostartAction {
    Enable,
    Disable,
    Status,
}

#[derive(Debug, Subcommand)]
enum FxAction {
    /// Show the service status.
    Status,
    /// Set the wallpaper (on all monitors, or one with --monitor).
    Wallpaper {
        name: String,
        #[arg(long)]
        monitor: Option<usize>,
    },
    /// List installed wallpapers.
    Wallpapers,
    /// Set the RGB effect.
    Effect { name: String },
    /// List installed RGB effects.
    Effects,
    /// List RGB devices.
    Devices,
    /// Pause rendering.
    Pause,
    /// Resume rendering.
    Resume,
}

/// An error that maps to a specific exit code.
#[derive(Debug)]
struct NotRunning(String);

impl std::fmt::Display for NotRunning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is not running (start it with `tesserac start`)", self.0)
    }
}

impl std::error::Error for NotRunning {}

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

fn print_opt(text: Option<String>) {
    if let Some(t) = text {
        println!("{t}");
    }
}

fn run_external(args: &[String]) -> Result<()> {
    let line = join_args(args);
    let command = Command::parse(&line).map_err(|e| anyhow!("{e}"))?;
    print_opt(expect_ok(send(&Request::Command { command: command.to_string() })?)?);
    Ok(())
}

fn cmd_start(config: Option<PathBuf>) -> Result<()> {
    if Client::connect(SERVICE_DAEMON, Duration::from_millis(200)).is_ok() {
        println!("Tessera is already running");
        return Ok(());
    }
    let exe = tessera_common::process::companion_path("tessera");
    let config_arg = config.map(|c| c.display().to_string());
    let mut args: Vec<&str> = Vec::new();
    if let Some(c) = &config_arg {
        args.push("--config");
        args.push(c);
    }
    tessera_common::process::spawn_companion(&exe, &args).with_context(|| format!("cannot start {}", exe.display()))?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if Client::connect(SERVICE_DAEMON, Duration::from_millis(100)).is_ok() {
            println!("Tessera started");
            return Ok(());
        }
    }
    bail!("Tessera did not respond after starting; see the log (`tesserac log -n 50`)")
}

fn cmd_check(config: Option<PathBuf>) -> Result<()> {
    let loaded = tessera_config::load(config.as_deref()).map_err(|e| anyhow!("{e}"))?;
    for w in &loaded.warnings {
        println!("{w}");
    }
    if !loaded.user_file_exists {
        println!("note: {} does not exist; the defaults are used", loaded.path.display());
    }
    for f in &loaded.files {
        println!("loaded {}", f.display());
    }
    if !loaded.locked_keys.is_empty() {
        println!("locked by policy: {}", loaded.locked_keys.join(", "));
    }
    println!(
        "configuration is valid ({} warning{})",
        loaded.warnings.len(),
        if loaded.warnings.len() == 1 { "" } else { "s" }
    );
    Ok(())
}

fn cmd_init(force: bool, output: Option<PathBuf>) -> Result<()> {
    let path = output.unwrap_or_else(paths::config_file);
    if path.exists() && !force {
        bail!("{} already exists (use --force to overwrite)", path.display());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, DEFAULT_CONFIG_TEMPLATE)?;
    println!("wrote {}", path.display());
    Ok(())
}

fn read_optional(path: Option<&Path>, what: &str) -> Result<Option<String>> {
    match path {
        Some(p) => {
            let text = std::fs::read_to_string(p).with_context(|| format!("cannot read {what} {}", p.display()))?;
            println!("reading {what}: {}", p.display());
            Ok(Some(text.trim_start_matches('\u{feff}').to_owned()))
        }
        None => Ok(None),
    }
}

#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
fn cmd_migrate(
    komorebi: Option<PathBuf>,
    applications: Option<PathBuf>,
    whkd: Option<PathBuf>,
    ahk: Option<PathBuf>,
    bar: Option<PathBuf>,
    output: Option<PathBuf>,
    dry_run: bool,
    force: bool,
) -> Result<()> {
    let found = discover();
    let komorebi = komorebi.or(found.komorebi_json);
    let applications = applications.or(found.applications_json);
    let whkd = whkd.or(found.whkdrc);
    let ahk = ahk.or(found.ahk);
    let bar = bar.or(found.bar_json);
    let komorebi_json = read_optional(komorebi.as_deref(), "komorebi.json")?;
    if komorebi_json.is_none() && whkd.is_none() && ahk.is_none() && applications.is_none() {
        bail!("no komorebi configuration found; pass the files with --komorebi/--whkd/--ahk/--applications");
    }
    let custom_layouts = match (&komorebi_json, &komorebi) {
        (Some(text), Some(path)) => read_custom_layouts(text, path.parent().unwrap_or(Path::new("."))),
        _ => Default::default(),
    };
    let input = MigrationInput {
        komorebi_json,
        applications_json: read_optional(applications.as_deref(), "applications.json")?,
        whkdrc: read_optional(whkd.as_deref(), "whkdrc")?,
        ahk: if whkd.is_some() { None } else { read_optional(ahk.as_deref(), "komorebi.ahk")? },
        bar_json: read_optional(bar.as_deref(), "komorebi.bar.json")?,
        custom_layouts,
        extra_applications_json: Vec::new(),
    };
    let (config, report) = migrate(&input);
    let diagnostics = tessera_config::validate(&config);
    let body = config.to_minimal_toml().context("cannot serialize the migrated configuration")?;
    let text = format!(
        "#:schema https://raw.githubusercontent.com/axelcypher/windowmanager/main/schema/tessera.schema.json\n\
         # Migrated from komorebi by `tesserac migrate`. Values not listed here use Tessera's defaults\n\
         # (see `tesserac init --output tessera.example.toml` for a fully commented file).\n\n{body}"
    );
    // The result must be loadable.
    tessera_config::parse_str(&text, "migrated configuration").map_err(|e| anyhow!("internal error: {e}"))?;
    if dry_run {
        println!("{text}");
        println!("{}", report.to_markdown());
    } else {
        let path = output.unwrap_or_else(paths::config_file);
        if path.exists() && !force {
            bail!("{} already exists (use --force to overwrite or --output to choose another file)", path.display());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, &text)?;
        let report_path = path.with_extension("migration-report.md");
        std::fs::write(&report_path, report.to_markdown())?;
        println!("wrote {}", path.display());
        println!("wrote {}", report_path.display());
    }
    println!(
        "migrated: {}, approximated: {}, skipped: {}",
        report.count(ReportLevel::Migrated),
        report.count(ReportLevel::Approximated),
        report.count(ReportLevel::Skipped)
    );
    for d in diagnostics {
        println!("{d}");
    }
    if input_has_hotkeys(&config) {
        println!(
            "hotkeys were migrated: stop whkd/AutoHotkey before starting Tessera, or set [hotkeys] enabled = false"
        );
    }
    Ok(())
}

fn input_has_hotkeys(config: &Config) -> bool {
    !config.hotkeys.bindings.is_empty()
}

fn cmd_log(lines: Option<usize>) -> Result<()> {
    let dir = paths::log_dir();
    let newest = std::fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    match (lines, newest) {
        (Some(n), Some(entry)) => {
            let text = std::fs::read_to_string(entry.path())?;
            let all: Vec<&str> = text.lines().collect();
            for line in &all[all.len().saturating_sub(n)..] {
                println!("{line}");
            }
        }
        (Some(_), None) => bail!("no log files in {}", dir.display()),
        (None, newest) => {
            println!("{}", dir.display());
            if let Some(e) = newest {
                println!("newest: {}", e.path().display());
            }
        }
    }
    Ok(())
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Sub::Start { config } => cmd_start(config),
        Sub::Stop => {
            print_opt(expect_ok(send(&Request::Command { command: "stop".into() })?)?);
            Ok(())
        }
        Sub::Ping => {
            print_opt(expect_ok(send(&Request::Ping)?)?);
            Ok(())
        }
        Sub::State { json } => match send(&Request::State)? {
            Response::State { state } if json => {
                println!("{}", serde_json::to_string_pretty(&state)?);
                Ok(())
            }
            Response::State { state } => {
                print!("{}", format::state_tree(&state));
                Ok(())
            }
            other => expect_ok(other).map(print_opt),
        },
        Sub::Query { what } => {
            if what == "list" {
                for q in tessera_core::wm::QUERIES {
                    println!("{q}");
                }
                return Ok(());
            }
            print_opt(expect_ok(send(&Request::Query { what })?)?);
            Ok(())
        }
        Sub::Subscribe { fx } => {
            let client = connect(if fx { SERVICE_FX } else { SERVICE_DAEMON })?;
            let subscription =
                if fx { client.subscribe(&FxRequest::Subscribe)? } else { client.subscribe(&Request::Subscribe)? };
            for n in subscription {
                println!("{}", serde_json::to_string(&n?)?);
            }
            Ok(())
        }
        Sub::Commands => {
            print!("{}", format::command_table(COMMANDS));
            Ok(())
        }
        Sub::Check { config } => cmd_check(config),
        Sub::Schema => {
            println!("{}", Config::json_schema());
            Ok(())
        }
        Sub::Init { force, output } => cmd_init(force, output),
        Sub::Migrate { komorebi, applications, whkd, ahk, bar, output, dry_run, force } => {
            cmd_migrate(komorebi, applications, whkd, ahk, bar, output, dry_run, force)
        }
        Sub::Log { lines } => cmd_log(lines),
        Sub::Autostart { action } => {
            match action {
                AutostartAction::Enable => {
                    let exe = tessera_common::process::companion_path("tessera");
                    tessera_common::autostart::enable(&exe)?;
                    println!("Tessera starts at login ({})", exe.display());
                }
                AutostartAction::Disable => {
                    tessera_common::autostart::disable()?;
                    println!("autostart disabled");
                }
                AutostartAction::Status => match tessera_common::autostart::current() {
                    Some(cmd) => println!("enabled: {cmd}"),
                    None => println!("disabled"),
                },
            }
            Ok(())
        }
        Sub::Fx { action } => {
            let request = match action {
                FxAction::Status => FxRequest::Status,
                FxAction::Wallpaper { name, monitor } => FxRequest::SetWallpaper { monitor, name },
                FxAction::Wallpapers => FxRequest::ListWallpapers,
                FxAction::Effect { name } => FxRequest::SetEffect { name },
                FxAction::Effects => FxRequest::ListEffects,
                FxAction::Devices => FxRequest::ListDevices,
                FxAction::Pause => FxRequest::SetPaused { paused: true },
                FxAction::Resume => FxRequest::SetPaused { paused: false },
            };
            print_opt(send_fx(&request)?);
            Ok(())
        }
        Sub::Paths => {
            println!("config:   {}", paths::config_file().display());
            println!("data:     {}", paths::data_dir().display());
            println!("logs:     {}", paths::log_dir().display());
            println!("session:  {}", paths::session_file().display());
            if let Some(p) = paths::machine_defaults_file() {
                println!("defaults: {}", p.display());
            }
            if let Some(p) = paths::machine_policy_file() {
                println!("policy:   {}", p.display());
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
        Err(e) => {
            eprintln!("error: {e:#}");
            if e.downcast_ref::<NotRunning>().is_some() { ExitCode::from(3) } else { ExitCode::FAILURE }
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

    #[test]
    fn external_commands_are_parsed() {
        let cli = Cli::try_parse_from(["tesserac", "focus", "left"]).unwrap();
        let Sub::External(args) = cli.command else { panic!("expected an external command") };
        assert_eq!(Command::parse(&join_args(&args)).unwrap(), Command::Focus(tessera_core::Direction::Left));
        let cli = Cli::try_parse_from(["tesserac", "focus-named-workspace", "my web"]).unwrap();
        let Sub::External(args) = cli.command else { panic!("expected an external command") };
        assert_eq!(Command::parse(&join_args(&args)).unwrap(), Command::FocusNamedWorkspace("my web".into()));
    }
}
