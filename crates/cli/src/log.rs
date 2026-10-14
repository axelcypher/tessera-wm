//! `tesserac log`: the log directory, the end of a program's newest log file, or following it.
//!
//! Every Tessera program writes daily files `<program>.<date>.log` into the same directory (the
//! daemon `tessera.*.log`, the bar `tessera-bar.*.log`, ...). Only the files of one program are
//! considered (the daemon's by default, `--app` chooses another).

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Result, bail};
use clap::ValueEnum;
use tessera_config::paths;

/// Lines printed before following when `-n` is not given.
const FOLLOW_CONTEXT: usize = 10;
/// How often a followed log file is checked for new content.
const POLL: Duration = Duration::from_millis(250);

/// The Tessera programs that write log files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub(crate) enum App {
    /// The window manager (`tessera.exe`).
    #[default]
    Daemon,
    /// The status bar (`tessera-bar.exe`).
    Bar,
    /// The wallpaper and RGB service (`tessera-fx.exe`).
    Fx,
    /// The settings application (`tessera-settings.exe`).
    Settings,
}

impl App {
    /// The file name prefix of the program's log files.
    pub(crate) const fn prefix(self) -> &'static str {
        match self {
            Self::Daemon => "tessera",
            Self::Bar => "tessera-bar",
            Self::Fx => "tessera-fx",
            Self::Settings => "tessera-settings",
        }
    }
}

/// Whether `name` is a log file of the program with this prefix: `<prefix>.<date>.log` (the
/// daemon's prefix `tessera` must not match `tessera-bar.<date>.log`).
fn is_log_of(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|rest| rest.ends_with(".log") && !rest.contains(['/', '\\']))
}

/// The newest log file of a program (by modification time, then by name: the daily files of the
/// rolling appender sort chronologically).
pub(crate) fn newest_log(dir: &Path, app: App) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_str().is_some_and(|n| is_log_of(n, app.prefix())))
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .max_by_key(|p| (p.metadata().and_then(|m| m.modified()).ok(), p.file_name().map(ToOwned::to_owned)))
}

/// The last `n` lines of a file.
fn tail(path: &Path, n: usize) -> io::Result<Vec<String>> {
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    Ok(lines[lines.len().saturating_sub(n)..].iter().map(|l| (*l).to_owned()).collect())
}

/// Copies everything that is appended to the newest log file of `app` in `dir` to `out`,
/// switching to a newer file when the log rotates. `stop` is checked before every poll.
///
/// Content that existed when following started is skipped (it was printed as context). The read
/// position of every file is remembered, so nothing is printed twice. Errors writing to `out` are
/// returned as [`FollowError::Output`].
pub(crate) fn follow(
    dir: &Path,
    app: App,
    out: &mut dyn Write,
    mut stop: impl FnMut() -> bool,
) -> Result<(), FollowError> {
    let mut offsets: HashMap<PathBuf, u64> = HashMap::new();
    let mut current = newest_log(dir, app);
    if let Some(path) = &current {
        offsets.insert(path.clone(), path.metadata().map(|m| m.len()).unwrap_or(0));
    }
    loop {
        if stop() {
            return Ok(());
        }
        if let Some(newest) = newest_log(dir, app) {
            // A file seen for the first time (rotation, or the first file appeared) is printed
            // from its start; a file seen before continues where it was left.
            offsets.entry(newest.clone()).or_insert(0);
            current = Some(newest);
        }
        if let Some(path) = &current {
            let len = path.metadata().map(|m| m.len()).unwrap_or(0);
            let offset = offsets.entry(path.clone()).or_insert(0);
            if len < *offset {
                // Truncated: start over.
                *offset = 0;
            }
            if len > *offset {
                let mut file = std::fs::File::open(path).map_err(FollowError::Log)?;
                file.seek(SeekFrom::Start(*offset)).map_err(FollowError::Log)?;
                let mut chunk = Vec::new();
                let read = file.take(len - *offset).read_to_end(&mut chunk).map_err(FollowError::Log)?;
                *offset += read as u64;
                out.write_all(&chunk).and_then(|()| out.flush()).map_err(FollowError::Output)?;
            }
        }
        std::thread::sleep(POLL);
    }
}

/// Why following a log stopped.
#[derive(Debug)]
pub(crate) enum FollowError {
    /// The log file could not be read.
    Log(io::Error),
    /// The output could not be written (e.g. the reader of a pipe went away).
    Output(io::Error),
}

/// `tesserac log [-n N] [--follow] [--app APP]`.
pub(crate) fn cmd_log(lines: Option<usize>, follow_log: bool, app: App) -> Result<()> {
    let dir = paths::log_dir();
    let newest = newest_log(&dir, app);
    if follow_log {
        if let Some(path) = &newest {
            for line in tail(path, lines.unwrap_or(FOLLOW_CONTEXT))? {
                outln!("{line}");
            }
        } else {
            errln!("waiting for {} log files in {}", app.prefix(), dir.display());
        }
        let mut stdout = io::stdout();
        return match follow(&dir, app, &mut stdout, || false) {
            Ok(()) => Ok(()),
            Err(FollowError::Output(e)) => Err(crate::out::stdout_error(e)),
            Err(FollowError::Log(e)) => Err(e.into()),
        };
    }
    match (lines, newest) {
        (Some(n), Some(path)) => {
            for line in tail(&path, n)? {
                outln!("{line}");
            }
        }
        (Some(_), None) => bail!("no {} log files in {}", app.prefix(), dir.display()),
        (None, newest) => {
            outln!("{}", dir.display());
            if let Some(p) = newest {
                outln!("newest: {}", p.display());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    fn append(path: &Path, text: &str) {
        let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        writeln!(f, "{text}").unwrap();
    }

    #[test]
    fn follow_prints_new_lines_and_rotations() {
        let dir = std::env::temp_dir().join(format!("tesserac-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("tessera.2026-10-13.log");
        std::fs::write(&first, "old line\n").unwrap();
        let mut out = Vec::new();
        let mut step = 0;
        follow(&dir, App::Daemon, &mut out, || {
            step += 1;
            match step {
                2 => append(&first, "new line 1"),
                4 => std::fs::write(dir.join("tessera.2026-10-14.log"), "rotated line\n").unwrap(),
                _ => {}
            }
            step > 6
        })
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text, "new line 1\nrotated line\n", "existing content is skipped, rotation is followed");
        assert_eq!(tail(&first, 1).unwrap(), vec!["new line 1".to_owned()]);
        assert_eq!(newest_log(&dir, App::Daemon).unwrap().file_name().unwrap(), "tessera.2026-10-14.log");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_programs_logs_are_not_followed() {
        // N7 (phase 2, attempt 2): the bar and the FX service write into the same directory.
        let dir = std::env::temp_dir().join(format!("tesserac-log-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let daemon = dir.join("tessera.2026-10-14.log");
        let bar = dir.join("tessera-bar.2026-10-14.log");
        std::fs::write(&daemon, "daemon-old\n").unwrap();
        std::fs::write(&bar, "bar-old\n").unwrap();
        let mut out = Vec::new();
        let mut step = 0;
        follow(&dir, App::Daemon, &mut out, || {
            step += 1;
            match step {
                2 => append(&bar, "bar-new"),
                3 => append(&daemon, "daemon-new"),
                4 => append(&bar, "bar-newer"),
                _ => {}
            }
            step > 6
        })
        .unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "daemon-new\n");
        assert_eq!(newest_log(&dir, App::Bar).unwrap(), bar);
        assert_eq!(newest_log(&dir, App::Daemon).unwrap(), daemon);
        assert!(is_log_of("tessera-fx.2026-10-14.log", App::Fx.prefix()));
        assert!(!is_log_of("tessera-fx.2026-10-14.log", App::Daemon.prefix()));
        assert!(!is_log_of("tessera.txt", App::Daemon.prefix()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_seen_before_is_not_printed_again() {
        let dir = std::env::temp_dir().join(format!("tesserac-log-offsets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let older = dir.join("tessera.2026-10-13.log");
        let newer = dir.join("tessera.2026-10-14.log");
        std::fs::write(&older, "a\n").unwrap();
        let mut out = Vec::new();
        let mut step = 0;
        follow(&dir, App::Daemon, &mut out, || {
            step += 1;
            match step {
                2 => std::fs::write(&newer, "b\n").unwrap(),
                // The older file becomes the newest again (e.g. a clock change).
                4 => {
                    std::thread::sleep(Duration::from_millis(20));
                    append(&older, "c");
                }
                _ => {}
            }
            step > 6
        })
        .unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "b\nc\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
