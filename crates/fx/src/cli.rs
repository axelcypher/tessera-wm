//! Command line arguments: `tessera-fx [--config <path>] [--parent-pid <pid>] [--log-level <level>]`.

use std::ffi::OsString;
use std::path::PathBuf;

use tessera_config::LogLevel;

/// Parsed arguments.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Args {
    /// Explicit user configuration file.
    pub config: Option<PathBuf>,
    /// Exit when this process ends (set by the daemon when it starts FX as a companion).
    pub parent_pid: Option<u32>,
    /// Log level overriding `[daemon] log_level`.
    pub log_level: Option<LogLevel>,
}

/// What `main` should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Run the service.
    Run(Args),
    /// Print the usage text.
    Help,
    /// Print the version.
    Version,
    /// Internal: compile the HLSL source on stdin for `target` and write the result to stdout
    /// (`tessera-fx` runs itself this way to compile packages under a time and memory limit).
    CompileShader {
        /// `ps_5_0` or `vs_5_0`.
        target: String,
    },
}

/// The hidden flag of [`Command::CompileShader`].
pub const COMPILE_FLAG: &str = "--compile-shader";

/// Shader targets accepted by [`Command::CompileShader`].
pub const COMPILE_TARGETS: [&str; 2] = ["ps_5_0", "vs_5_0"];

/// Usage text.
pub const USAGE: &str = "\
tessera-fx: animated shader wallpapers and RGB effects for Tessera

USAGE:
    tessera-fx [--config <path>] [--parent-pid <pid>] [--log-level <level>]

OPTIONS:
    --config <path>       Use this configuration file instead of the default
    --parent-pid <pid>    Exit when the process with this id ends
    --log-level <level>   error, warn, info, debug or trace
    -h, --help            Print this help
    -V, --version         Print the version

Control the running service with `tesserac fx ...`; see docs/wallpapers.md.";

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

/// Parses the arguments (without the program name).
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut out = Args::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let text = arg.to_string_lossy().into_owned();
        let (flag, inline) = match text.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_owned(), Some(OsString::from(v))),
            _ => (text.clone(), None),
        };
        let mut value = |name: &str| -> Result<OsString, String> {
            inline.clone().or_else(|| iter.next()).ok_or_else(|| format!("{name} needs a value"))
        };
        match flag.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            COMPILE_FLAG => {
                let target = value(COMPILE_FLAG)?.to_string_lossy().into_owned();
                if !COMPILE_TARGETS.contains(&target.as_str()) {
                    return Err(format!("invalid shader target '{target}'"));
                }
                return Ok(Command::CompileShader { target });
            }
            "-V" | "--version" => return Ok(Command::Version),
            "--config" => {
                let v = value("--config")?;
                if v.is_empty() {
                    return Err("--config needs a path".into());
                }
                out.config = Some(PathBuf::from(v));
            }
            "--parent-pid" => {
                let v = value("--parent-pid")?;
                let s = v.to_string_lossy();
                let pid =
                    s.parse::<u32>().ok().filter(|p| *p != 0).ok_or_else(|| format!("invalid process id '{s}'"))?;
                out.parent_pid = Some(pid);
            }
            "--log-level" => out.log_level = Some(parse_level(&value("--log-level")?.to_string_lossy())?),
            other => return Err(format!("unknown argument '{other}'\n\n{USAGE}")),
        }
    }
    Ok(Command::Run(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn parses_all_options() {
        assert_eq!(p(&[]), Ok(Command::Run(Args::default())));
        assert_eq!(
            p(&["--config", "C:\\a b\\t.toml", "--parent-pid", "1234", "--log-level", "DEBUG"]),
            Ok(Command::Run(Args {
                config: Some(PathBuf::from("C:\\a b\\t.toml")),
                parent_pid: Some(1234),
                log_level: Some(LogLevel::Debug),
            }))
        );
        assert_eq!(
            p(&["--parent-pid=42", "--log-level=trace"]),
            Ok(Command::Run(Args { config: None, parent_pid: Some(42), log_level: Some(LogLevel::Trace) }))
        );
        assert_eq!(p(&["-h"]), Ok(Command::Help));
        assert_eq!(p(&["--version"]), Ok(Command::Version));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(p(&["--parent-pid"]).unwrap_err().contains("needs a value"));
        assert!(p(&["--parent-pid", "abc"]).unwrap_err().contains("invalid process id"));
        assert!(p(&["--parent-pid", "0"]).is_err());
        assert!(p(&["--log-level", "loud"]).unwrap_err().contains("invalid log level"));
        assert!(p(&["--config", ""]).is_err());
        assert!(p(&["--frobnicate"]).unwrap_err().contains("unknown argument"));
    }

    #[test]
    fn the_internal_compile_command() {
        assert_eq!(p(&["--compile-shader", "ps_5_0"]), Ok(Command::CompileShader { target: "ps_5_0".into() }));
        assert!(p(&["--compile-shader", "cs_5_0"]).unwrap_err().contains("invalid shader target"));
        assert!(p(&["--compile-shader"]).is_err());
        assert!(!USAGE.contains(COMPILE_FLAG), "internal, not advertised");
    }
}
