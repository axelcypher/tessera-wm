//! `tesserac log`: the log directory, the end of the newest log file, or following it.

use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Result, bail};
use tessera_config::paths;

/// Lines printed before following when `-n` is not given.
const FOLLOW_CONTEXT: usize = 10;
/// How often a followed log file is checked for new content.
const POLL: Duration = Duration::from_millis(250);

/// The newest `*.log` file of a directory (by modification time, then by name: the daily files
/// of the rolling appender sort chronologically).
pub(crate) fn newest_log(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "log") && p.is_file())
        .max_by_key(|p| (p.metadata().and_then(|m| m.modified()).ok(), p.file_name().map(ToOwned::to_owned)))
}

/// The last `n` lines of a file.
fn tail(path: &Path, n: usize) -> io::Result<Vec<String>> {
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    Ok(lines[lines.len().saturating_sub(n)..].iter().map(|l| (*l).to_owned()).collect())
}

/// Copies everything that is appended to the newest log file of `dir` to `out`, switching to a
/// newer file when the log rotates. `stop` is checked before every poll. Content that existed
/// when following started is skipped (it was printed as context).
pub(crate) fn follow(dir: &Path, out: &mut dyn Write, mut stop: impl FnMut() -> bool) -> io::Result<()> {
    let mut current: Option<(PathBuf, u64)> = newest_log(dir).map(|p| {
        let len = p.metadata().map(|m| m.len()).unwrap_or(0);
        (p, len)
    });
    loop {
        if stop() {
            return Ok(());
        }
        if let Some(newest) = newest_log(dir)
            && current.as_ref().is_none_or(|(p, _)| *p != newest)
        {
            // A new file (rotation, or the first file appeared): print it from the start.
            current = Some((newest, 0));
        }
        if let Some((path, offset)) = &mut current {
            let len = path.metadata().map(|m| m.len()).unwrap_or(0);
            if len < *offset {
                // Truncated: start over.
                *offset = 0;
            }
            if len > *offset {
                let mut file = std::fs::File::open(&*path)?;
                file.seek(SeekFrom::Start(*offset))?;
                let mut chunk = Vec::new();
                let read = file.take(len - *offset).read_to_end(&mut chunk)?;
                *offset += read as u64;
                out.write_all(&chunk)?;
                out.flush()?;
            }
        }
        std::thread::sleep(POLL);
    }
}

/// `tesserac log [-n N] [--follow]`.
pub(crate) fn cmd_log(lines: Option<usize>, follow_log: bool) -> Result<()> {
    let dir = paths::log_dir();
    let newest = newest_log(&dir);
    if follow_log {
        if let Some(path) = &newest {
            for line in tail(path, lines.unwrap_or(FOLLOW_CONTEXT))? {
                println!("{line}");
            }
        } else {
            eprintln!("waiting for log files in {}", dir.display());
        }
        let mut stdout = io::stdout();
        follow(&dir, &mut stdout, || false)?;
        return Ok(());
    }
    match (lines, newest) {
        (Some(n), Some(path)) => {
            for line in tail(&path, n)? {
                println!("{line}");
            }
        }
        (Some(_), None) => bail!("no log files in {}", dir.display()),
        (None, newest) => {
            println!("{}", dir.display());
            if let Some(p) = newest {
                println!("newest: {}", p.display());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn follow_prints_new_lines_and_rotations() {
        let dir = std::env::temp_dir().join(format!("tesserac-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("tessera.2026-10-13.log");
        std::fs::write(&first, "old line\n").unwrap();
        let mut out = Vec::new();
        let mut step = 0;
        follow(&dir, &mut out, || {
            step += 1;
            match step {
                2 => {
                    let mut f = std::fs::OpenOptions::new().append(true).open(&first).unwrap();
                    writeln!(f, "new line 1").unwrap();
                }
                4 => std::fs::write(dir.join("tessera.2026-10-14.log"), "rotated line\n").unwrap(),
                _ => {}
            }
            step > 6
        })
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text, "new line 1\nrotated line\n", "existing content is skipped, rotation is followed");
        assert_eq!(tail(&first, 1).unwrap(), vec!["new line 1".to_owned()]);
        assert_eq!(newest_log(&dir).unwrap().file_name().unwrap(), "tessera.2026-10-14.log");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
