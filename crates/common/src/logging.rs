//! Logging to daily rotating files in `%LOCALAPPDATA%\Tessera\logs` (and optionally stderr).
//!
//! The level comes from the configuration; the `TESSERA_LOG` environment variable overrides it
//! with a full `tracing` filter directive (e.g. `TESSERA_LOG=tessera_core=trace,info`).

use std::path::PathBuf;

use tessera_config::LogLevel;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Keeps the background log writer alive; logs are flushed when it is dropped.
#[derive(Debug)]
pub struct LogGuard {
    _file: Option<WorkerGuard>,
    /// Directory containing the log files.
    pub directory: PathBuf,
}

/// Options for [`init`].
#[derive(Debug, Clone)]
pub struct LogOptions<'a> {
    /// Name of the binary; used as log file prefix.
    pub app: &'a str,
    /// Default level when `TESSERA_LOG` is not set.
    pub level: LogLevel,
    /// Number of daily files to keep.
    pub retention_days: u32,
    /// Also write to stderr (useful for console tools and `--foreground` runs).
    pub stderr: bool,
}

fn filter(level: LogLevel) -> EnvFilter {
    EnvFilter::try_from_env("TESSERA_LOG").unwrap_or_else(|_| {
        // Dependencies stay at warn; Tessera crates use the configured level.
        EnvFilter::new(format!("warn,tessera={0},tessera_core={0},tessera_config={0},tessera_ipc={0},tessera_daemon={0},tessera_bar={0},tessera_fx={0},tessera_rgb={0},tessera_settings={0},tessera_streamdeck={0}", level.as_str()))
    })
}

/// Initializes logging. If the log directory cannot be created, logging falls back to stderr.
pub fn init(options: &LogOptions<'_>) -> LogGuard {
    let directory = tessera_config::paths::log_dir();
    let appender = std::fs::create_dir_all(&directory).ok().and_then(|()| {
        RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix(options.app)
            .filename_suffix("log")
            .max_log_files(options.retention_days.clamp(1, 365) as usize)
            .build(&directory)
            .ok()
    });
    let (file_layer, guard) = match appender {
        Some(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            (Some(tracing_subscriber::fmt::layer().with_writer(writer).with_ansi(false).with_target(true)), Some(guard))
        }
        None => (None, None),
    };
    let stderr = (options.stderr || file_layer.is_none())
        .then(|| tracing_subscriber::fmt::layer().with_writer(std::io::stderr).with_target(false));
    let _ = tracing_subscriber::registry().with(filter(options.level)).with(file_layer).with(stderr).try_init();
    LogGuard { _file: guard, directory }
}
