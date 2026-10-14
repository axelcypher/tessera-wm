//! Output that never panics.
//!
//! `println!` panics when stdout is a pipe whose reader has gone away (`tesserac schema | head`,
//! `tesserac subscribe | Select-Object -First 1`). [`outln!`] and [`out!`] return
//! [`StdoutClosed`] instead, which `main` turns into a quiet exit with code 0; other write errors
//! (a full disk) are reported as errors. [`errln!`] ignores failures to write to stderr.

use std::fmt;
use std::io::{self, Write};

/// The reader of stdout went away; the program ends quietly with exit code 0.
#[derive(Debug)]
pub(crate) struct StdoutClosed;

impl fmt::Display for StdoutClosed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("standard output was closed")
    }
}

impl std::error::Error for StdoutClosed {}

/// Whether a write error means that the reader went away. Windows reports a closed pipe as
/// `ERROR_NO_DATA` (232, "the pipe is being closed") rather than `ERROR_BROKEN_PIPE`.
pub(crate) fn is_closed_pipe(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::BrokenPipe || (cfg!(windows) && e.raw_os_error() == Some(232))
}

/// Maps a stdout write error: a closed reader becomes [`StdoutClosed`].
pub(crate) fn stdout_error(e: io::Error) -> anyhow::Error {
    if is_closed_pipe(&e) { anyhow::Error::new(StdoutClosed) } else { anyhow::Error::new(e) }
}

/// Writes to stdout (used by [`outln!`] and [`out!`]).
pub(crate) fn stdout(args: fmt::Arguments<'_>) -> anyhow::Result<()> {
    let mut lock = io::stdout().lock();
    lock.write_fmt(args).and_then(|()| lock.flush()).map_err(stdout_error)
}

/// Writes to stderr, ignoring failures (used by [`errln!`]).
pub(crate) fn stderr(args: fmt::Arguments<'_>) {
    let _ = io::stderr().lock().write_fmt(args);
}

/// `println!` that returns [`StdoutClosed`] from the enclosing function instead of panicking.
macro_rules! outln {
    ($($arg:tt)*) => {
        $crate::out::stdout(format_args!("{}\n", format_args!($($arg)*)))?
    };
}

/// `print!` that returns [`StdoutClosed`] from the enclosing function instead of panicking.
macro_rules! out {
    ($($arg:tt)*) => {
        $crate::out::stdout(format_args!($($arg)*))?
    };
}

/// `eprintln!` that ignores a closed stderr.
macro_rules! errln {
    ($($arg:tt)*) => {
        $crate::out::stderr(format_args!("{}\n", format_args!($($arg)*)))
    };
}
