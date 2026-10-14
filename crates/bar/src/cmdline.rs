//! Building the Windows command line of a `custom` widget's process and finding its program.
//!
//! The command of a custom widget is split with Tessera's tokenizer (Windows quoting rules, like
//! `exec`) and started with `CreateProcessW`, so the program is resolved and the arguments are
//! quoted here:
//!
//! * [`resolve_program`] searches a bare program name like the Rust standard library does: in
//!   the directory of the bar, the system directory, the Windows directory and then `PATH`,
//!   appending `.exe` to names without an extension. The current directory is never searched.
//!   Batch files are refused (their arguments would be parsed by `cmd.exe` with different
//!   rules): they must be started with `cmd /c`.
//! * [`command_line`] quotes the arguments so that the program's C runtime
//!   (`CommandLineToArgvW` rules) gets exactly the tokens back.

use std::path::{Path, PathBuf};

/// Appends `arg` to `out`, quoted when needed, following the rules of `CommandLineToArgvW`:
/// backslashes are literal unless they precede a quote, so they are doubled before a quote and
/// at the end of a quoted argument.
pub fn quote_arg(arg: &str, out: &mut String) {
    let needs_quotes = arg.is_empty() || arg.contains([' ', '\t', '\n', '\u{b}', '"']);
    if !needs_quotes {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            if c == '"' {
                // 2n + 1 backslashes before a literal quote.
                out.extend(std::iter::repeat_n('\\', backslashes + 1));
            }
            backslashes = 0;
        }
        out.push(c);
    }
    // Trailing backslashes are doubled so that the closing quote stays a quote.
    out.extend(std::iter::repeat_n('\\', backslashes));
    out.push('"');
}

/// The command line for `program` and `args`. The program name is always quoted (it is parsed
/// without escapes, so it must not contain a quote, which [`resolve_program`] guarantees for
/// resolved paths).
#[must_use]
pub fn command_line(program: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(program.len() + 2 + args.iter().map(|a| a.len() + 3).sum::<usize>());
    out.push('"');
    out.push_str(program);
    out.push('"');
    for arg in args {
        out.push(' ');
        quote_arg(arg, &mut out);
    }
    out
}

fn has_separator(program: &str) -> bool {
    program.contains(['\\', '/', ':'])
}

fn extension(program: &str) -> Option<String> {
    Path::new(program).extension().map(|e| e.to_string_lossy().to_ascii_lowercase())
}

/// Finds the program of a command line. `dirs` are searched in order for a bare name;
/// `is_file` tells whether a path is an existing file.
///
/// # Errors
///
/// A description of the problem: an empty name, a quote in the name, a batch file, or a
/// program that was not found.
pub fn resolve_program(program: &str, dirs: &[PathBuf], is_file: impl Fn(&Path) -> bool) -> Result<PathBuf, String> {
    let program = program.trim();
    if program.is_empty() {
        return Err("empty command line".to_owned());
    }
    if program.contains('"') {
        return Err(format!("invalid program name '{program}'"));
    }
    let ext = extension(program);
    if matches!(ext.as_deref(), Some("bat" | "cmd")) {
        return Err(format!("'{program}' is a batch file; start it with `cmd /c {program}`"));
    }
    let candidates = |base: PathBuf| -> Vec<PathBuf> {
        if ext.is_some() {
            vec![base]
        } else {
            let mut with_exe = base.into_os_string();
            with_exe.push(".exe");
            vec![PathBuf::from(with_exe)]
        }
    };
    if has_separator(program) {
        let path = PathBuf::from(program);
        if is_file(&path) {
            return Ok(path);
        }
        return candidates(path.clone())
            .into_iter()
            .find(|p| is_file(p))
            .ok_or_else(|| format!("'{program}' was not found"));
    }
    dirs.iter()
        .flat_map(|dir| candidates(dir.join(program)))
        .find(|p| is_file(p))
        .ok_or_else(|| format!("'{program}' was not found on PATH"))
}

/// The directories of the `PATH` variable (empty entries are skipped, quotes removed).
#[must_use]
pub fn split_path(path: &str) -> Vec<PathBuf> {
    path.split(';').map(|p| p.trim().trim_matches('"')).filter(|p| !p.is_empty()).map(PathBuf::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses a command line argument the way `CommandLineToArgvW` does (for the arguments
    /// after the program name).
    fn parse_args(line: &str) -> Vec<String> {
        let mut args = Vec::new();
        let mut chars = line.chars().peekable();
        loop {
            while chars.peek().is_some_and(|c| *c == ' ' || *c == '\t') {
                chars.next();
            }
            if chars.peek().is_none() {
                return args;
            }
            let mut arg = String::new();
            let mut quoted = false;
            loop {
                let mut backslashes = 0;
                while chars.peek() == Some(&'\\') {
                    chars.next();
                    backslashes += 1;
                }
                match chars.peek() {
                    Some('"') => {
                        arg.extend(std::iter::repeat_n('\\', backslashes / 2));
                        chars.next();
                        if backslashes % 2 == 1 {
                            arg.push('"');
                        } else if quoted && chars.peek() == Some(&'"') {
                            chars.next();
                            arg.push('"');
                        } else {
                            quoted = !quoted;
                        }
                    }
                    other => {
                        arg.extend(std::iter::repeat_n('\\', backslashes));
                        match other {
                            None => break,
                            Some(' ' | '\t') if !quoted => break,
                            Some(c) => {
                                arg.push(*c);
                                chars.next();
                            }
                        }
                    }
                }
            }
            args.push(arg);
        }
    }

    #[test]
    fn arguments_survive_the_round_trip() {
        let samples = [
            "plain",
            "",
            "with space",
            "tab\there",
            "quote\"inside",
            "trailing\\",
            "trailing space\\",
            "C:\\Program Files\\",
            "\\\\server\\share",
            "a\\\\\"b",
            "\"",
            "\\\"",
            "-Command (Get-Process).Count",
            "ünïcödé ✓",
        ];
        for s in samples {
            let mut line = String::new();
            quote_arg(s, &mut line);
            assert_eq!(parse_args(&line), [s], "{s:?} → {line:?}");
        }
        let args: Vec<String> = samples.iter().map(|s| (*s).to_owned()).collect();
        let line = command_line("C:\\Windows\\System32\\cmd.exe", &args);
        let rest = line.strip_prefix("\"C:\\Windows\\System32\\cmd.exe\" ").unwrap();
        assert_eq!(parse_args(rest), args);
        assert_eq!(command_line("x.exe", &[]), "\"x.exe\"");
    }

    #[test]
    fn programs_are_found_like_the_standard_library_finds_them() {
        let exists = |p: &Path| {
            let p = p.to_string_lossy().replace('/', "\\");
            [
                "C:\\Windows\\System32\\cmd.exe",
                "C:\\Tools\\curl.exe",
                "C:\\Tools\\tool.com",
                "D:\\scripts\\job.exe",
                "D:\\scripts\\run",
            ]
            .contains(&p.as_str())
        };
        let dirs = [PathBuf::from("C:\\Windows\\System32"), PathBuf::from("C:\\Tools")];
        let r = |p: &str| resolve_program(p, &dirs, exists).map(|p| p.to_string_lossy().replace('/', "\\"));
        assert_eq!(r("cmd").unwrap(), "C:\\Windows\\System32\\cmd.exe");
        assert_eq!(r("cmd.exe").unwrap(), "C:\\Windows\\System32\\cmd.exe");
        assert_eq!(r("curl").unwrap(), "C:\\Tools\\curl.exe", "PATH order");
        assert_eq!(r("tool.com").unwrap(), "C:\\Tools\\tool.com", "an extension is kept");
        assert!(r("tool").is_err(), "only .exe is appended");
        assert_eq!(r("D:\\scripts\\job").unwrap(), "D:\\scripts\\job.exe");
        assert_eq!(r("D:\\scripts\\run").unwrap(), "D:\\scripts\\run", "an existing path is used as is");
        assert!(r("missing").unwrap_err().contains("not found"));
        assert!(r("deploy.bat").unwrap_err().contains("cmd /c"));
        assert!(r("C:\\x\\Deploy.CMD").unwrap_err().contains("batch"));
        assert!(r("  ").is_err());
        assert!(r("a\"b").is_err());
    }

    #[test]
    fn path_variable() {
        assert_eq!(
            split_path("C:\\a;;\"C:\\Program Files\\b\" ; C:\\c;"),
            [PathBuf::from("C:\\a"), PathBuf::from("C:\\Program Files\\b"), PathBuf::from("C:\\c")]
        );
    }
}
