//! Command line of `tessera-bar`.
//!
//! ```text
//! tessera-bar [--config <path>] [--parent-pid <pid>] [--log-level <level>] [--stats <seconds>]
//! ```

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use tessera_config::LogLevel;

/// Usage text printed by `--help`.
pub const USAGE: &str = "\
tessera-bar: the status bar of the Tessera window manager

Usage: tessera-bar [OPTIONS]

Options:
      --config <PATH>       Configuration file (default: the standard tessera.toml)
      --parent-pid <PID>    Exit when this process terminates (used by the daemon)
      --log-level <LEVEL>   error | warn | info | debug | trace (default: [daemon] log_level)
      --stats <SECONDS>     Log the bar's memory and CPU use every SECONDS seconds (at least 10)
  -h, --help                Print this help
  -V, --version             Print the version
";

/// Options of a normal run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// Explicit configuration file.
    pub config: Option<PathBuf>,
    /// Process whose termination ends the bar.
    pub parent_pid: Option<u32>,
    /// Log level overriding the configuration.
    pub log_level: Option<LogLevel>,
    /// Interval of the resource use log lines (`--stats`).
    pub stats: Option<Duration>,
}

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// Run the bar.
    Run(Options),
    /// Print the usage.
    Help,
    /// Print the version.
    Version,
}

fn parse_level(s: &str) -> Result<LogLevel, String> {
    match s.to_ascii_lowercase().as_str() {
        "error" => Ok(LogLevel::Error),
        "warn" | "warning" => Ok(LogLevel::Warn),
        "info" => Ok(LogLevel::Info),
        "debug" => Ok(LogLevel::Debug),
        "trace" => Ok(LogLevel::Trace),
        _ => Err(format!("invalid log level '{s}' (expected error, warn, info, debug or trace)")),
    }
}

fn parse_stats(s: &str) -> Result<Duration, String> {
    let min = crate::stats::MIN_INTERVAL.as_secs();
    match s.parse::<u64>() {
        Ok(secs) if secs >= min => Ok(Duration::from_secs(secs)),
        _ => Err(format!("invalid --stats interval '{s}' (expected a number of seconds, at least {min})")),
    }
}

fn parse_pid(s: &str) -> Result<u32, String> {
    match s.parse::<u32>() {
        Ok(0) | Err(_) => Err(format!("invalid process id '{s}'")),
        Ok(pid) => Ok(pid),
    }
}

/// Parses the arguments (without the program name).
pub fn parse<I>(args: I) -> Result<Invocation, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let arg_str = arg.to_str().ok_or_else(|| format!("invalid argument {arg:?}"))?.to_owned();
        let (flag, inline) = match arg_str.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_owned(), Some(OsString::from(v))),
            _ => (arg_str.clone(), None),
        };
        let mut value = |name: &str| -> Result<OsString, String> {
            inline.clone().or_else(|| args.next()).ok_or_else(|| format!("{name} needs a value"))
        };
        let text = |v: OsString, name: &str| v.into_string().map_err(|v| format!("invalid value {v:?} for {name}"));
        match flag.as_str() {
            "-h" | "--help" => return Ok(Invocation::Help),
            "-V" | "--version" => return Ok(Invocation::Version),
            "--config" => {
                let v = value("--config")?;
                if v.is_empty() {
                    return Err("--config needs a path".into());
                }
                options.config = Some(PathBuf::from(v));
            }
            "--parent-pid" => options.parent_pid = Some(parse_pid(&text(value("--parent-pid")?, "--parent-pid")?)?),
            "--log-level" => options.log_level = Some(parse_level(&text(value("--log-level")?, "--log-level")?)?),
            "--stats" => options.stats = Some(parse_stats(&text(value("--stats")?, "--stats")?)?),
            other => return Err(format!("unknown argument '{other}' (see --help)")),
        }
    }
    Ok(Invocation::Run(options))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Invocation, String> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn parses_all_options() {
        assert_eq!(p(&[]).unwrap(), Invocation::Run(Options::default()));
        let inv = p(&["--config", "C:\\cfg\\t.toml", "--parent-pid", "1234", "--log-level", "DEBUG"]).unwrap();
        assert_eq!(
            inv,
            Invocation::Run(Options {
                config: Some(PathBuf::from("C:\\cfg\\t.toml")),
                parent_pid: Some(1234),
                log_level: Some(LogLevel::Debug),
                stats: None,
            })
        );
        let inv = p(&["--config=a=b.toml", "--parent-pid=7"]).unwrap();
        assert_eq!(
            inv,
            Invocation::Run(Options {
                config: Some(PathBuf::from("a=b.toml")),
                parent_pid: Some(7),
                log_level: None,
                stats: None
            })
        );
        assert_eq!(
            p(&["--log-level", "x", "-h"]).unwrap_err(),
            "invalid log level 'x' (expected error, warn, info, debug or trace)"
        );
        assert_eq!(p(&["-h"]).unwrap(), Invocation::Help);
        let Invocation::Run(o) = p(&["--stats", "60"]).unwrap() else { panic!("not a run") };
        assert_eq!(o.stats, Some(Duration::from_secs(60)));
        assert_eq!(p(&["--version"]).unwrap(), Invocation::Version);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(p(&["--config"]).is_err());
        assert!(p(&["--config="]).is_err());
        assert!(p(&["--parent-pid", "0"]).is_err());
        assert!(p(&["--parent-pid", "-1"]).is_err());
        assert!(p(&["--parent-pid", "abc"]).is_err());
        assert!(p(&["--bogus"]).is_err());
        assert!(p(&["--stats", "5"]).unwrap_err().contains("at least 10"));
        assert!(p(&["--stats", "x"]).is_err());
        assert!(p(&["positional"]).is_err());
    }
}
