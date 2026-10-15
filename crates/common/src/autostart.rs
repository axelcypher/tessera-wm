//! Starting Tessera when the user signs in: the value `Tessera` under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//!
//! `tesserac autostart` and the settings application share this code. It works on a [`RunKey`]:
//! the per user Run key of the registry ([`RegistryRunKey`]) or an in-memory one for tests
//! ([`MemoryRunKey`]). Reading an entry splits it like Windows does ([`Entry::parse`]), so
//! entries written by hand or by other tools (unquoted paths with spaces, `--config=<file>`)
//! are understood, and [`status`] tells whether the entry starts this installation with the
//! expected configuration file.
//!
//! Elevated autostart (needed to manage elevated windows) is done with a scheduled task; see
//! `docs/installation.md` ("Running elevated").

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// Name of the registry value.
pub const VALUE_NAME: &str = "Tessera";

/// A place for login entries: named command lines that Windows runs when the user signs in.
pub trait RunKey {
    /// Whether this system has such entries (the registry: only Windows).
    fn available(&self) -> bool {
        true
    }
    /// The command line stored as `name` (`None`: there is none).
    fn get(&self, name: &str) -> io::Result<Option<String>>;
    /// Stores `value` as `name`.
    fn set(&self, name: &str, value: &str) -> io::Result<()>;
    /// Removes `name`; a missing entry is not an error.
    fn remove(&self, name: &str) -> io::Result<()>;
}

/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (per user, no administrator rights
/// needed). On other systems it is never available: reading finds nothing, writing fails.
#[derive(Debug, Clone, Copy, Default)]
pub struct RegistryRunKey;

impl RunKey for RegistryRunKey {
    fn available(&self) -> bool {
        cfg!(windows)
    }

    fn get(&self, name: &str) -> io::Result<Option<String>> {
        imp::get(name)
    }

    fn set(&self, name: &str, value: &str) -> io::Result<()> {
        imp::set(name, value)
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        imp::remove(name)
    }
}

/// Login entries in memory, for tests. Clones share the entries, so a test can keep one clone
/// to look at what the code under test wrote into another.
#[derive(Debug, Clone, Default)]
pub struct MemoryRunKey {
    inner: Arc<Mutex<Memory>>,
}

#[derive(Debug, Default)]
struct Memory {
    values: BTreeMap<String, String>,
    failure: Option<String>,
    unavailable: bool,
}

impl MemoryRunKey {
    /// Entries that start with `value` stored as `name`.
    #[must_use]
    pub fn with(name: &str, value: &str) -> Self {
        let key = Self::default();
        key.lock().values.insert(name.to_owned(), value.to_owned());
        key
    }

    /// Entries of a system that has none (like the registry off Windows).
    #[must_use]
    pub fn unavailable() -> Self {
        let key = Self::default();
        key.lock().unavailable = true;
        key
    }

    /// The command line stored as `name`.
    #[must_use]
    pub fn value(&self, name: &str) -> Option<String> {
        self.lock().values.get(name).cloned()
    }

    /// Makes every following call fail with `message` (access denied), or work again (`None`).
    pub fn fail(&self, message: Option<&str>) {
        self.lock().failure = message.map(str::to_owned);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Memory> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check(&self) -> io::Result<std::sync::MutexGuard<'_, Memory>> {
        let memory = self.lock();
        match &memory.failure {
            Some(message) => Err(io::Error::new(io::ErrorKind::PermissionDenied, message.clone())),
            None => Ok(memory),
        }
    }
}

impl RunKey for MemoryRunKey {
    fn available(&self) -> bool {
        !self.lock().unavailable
    }

    fn get(&self, name: &str) -> io::Result<Option<String>> {
        Ok(self.check()?.values.get(name).cloned())
    }

    fn set(&self, name: &str, value: &str) -> io::Result<()> {
        let mut memory = self.check()?;
        if memory.unavailable {
            return Err(unsupported());
        }
        memory.values.insert(name.to_owned(), value.to_owned());
        Ok(())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        self.check()?.values.remove(name);
        Ok(())
    }
}

fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "autostart is only supported on Windows")
}

#[cfg(windows)]
mod imp {
    use std::io;

    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::HSTRING;

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn error(rc: WIN32_ERROR) -> io::Error {
        io::Error::from_raw_os_error(rc.0 as i32)
    }

    pub(super) fn set(name: &str, value: &str) -> io::Result<()> {
        let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = u32::try_from(data.len() * 2).map_err(|_| io::Error::other("command line too long"))?;
        // SAFETY: all strings are NUL terminated and outlive the call; `data` holds `bytes` bytes.
        let rc = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(RUN_KEY),
                &HSTRING::from(name),
                REG_SZ.0,
                Some(data.as_ptr().cast()),
                bytes,
            )
        };
        if rc == ERROR_SUCCESS { Ok(()) } else { Err(error(rc)) }
    }

    pub(super) fn remove(name: &str) -> io::Result<()> {
        // SAFETY: the strings outlive the call.
        let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), &HSTRING::from(name)) };
        if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(error(rc)) }
    }

    pub(super) fn get(name: &str) -> io::Result<Option<String>> {
        let mut buf = vec![0u16; 1024];
        // A longer value: once more with the size Windows reports (it may grow in between).
        for _ in 0..3 {
            let mut size = u32::try_from(buf.len() * 2).map_err(|_| io::Error::other("value too long"))?;
            // SAFETY: `buf` provides `size` writable bytes; the strings outlive the call.
            // REG_EXPAND_SZ values are expanded and returned as REG_SZ (no RRF_NOEXPAND).
            let rc = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    &HSTRING::from(RUN_KEY),
                    &HSTRING::from(name),
                    RRF_RT_REG_SZ,
                    None,
                    Some(buf.as_mut_ptr().cast()),
                    Some(&raw mut size),
                )
            };
            if rc == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            if rc == ERROR_MORE_DATA {
                buf = vec![0u16; (size as usize).div_ceil(2) + 1];
                continue;
            }
            if rc != ERROR_SUCCESS {
                return Err(error(rc));
            }
            let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            return Ok(Some(String::from_utf16_lossy(&buf[..len])));
        }
        Err(io::Error::other("the value keeps changing"))
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;

    pub(super) fn set(_name: &str, _value: &str) -> io::Result<()> {
        Err(super::unsupported())
    }

    pub(super) fn remove(_name: &str) -> io::Result<()> {
        Ok(())
    }

    pub(super) fn get(_name: &str) -> io::Result<Option<String>> {
        Ok(None)
    }
}

/// What a login entry should start: `tessera.exe` of an installation with a configuration file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The program (`tessera.exe`).
    pub exe: PathBuf,
    /// The file passed with `--config` (`None`: no `--config`, the default file).
    pub config: Option<PathBuf>,
    /// The default configuration file: an entry whose `--config` names it starts the same
    /// configuration as one without `--config`.
    pub default_config: PathBuf,
}

impl Target {
    /// `exe` with `config` (made absolute, because the entry runs in another directory).
    #[must_use]
    pub fn new(exe: PathBuf, config: Option<&Path>) -> Self {
        let config = config.map(|c| std::path::absolute(c).unwrap_or_else(|_| c.to_path_buf()));
        Self { exe, config, default_config: tessera_config::paths::config_file() }
    }

    /// `tessera.exe` next to the running program, with `config`.
    #[must_use]
    pub fn this_installation(config: Option<&Path>) -> Self {
        Self::new(crate::process::companion_path("tessera"), config)
    }

    /// Leaves `--config` out when it names the default file (the settings application passes
    /// `--config` only for another file).
    #[must_use]
    pub fn without_default_config(mut self) -> Self {
        if self.config.as_deref().is_some_and(|c| same_path(&c.to_string_lossy(), &self.default_config)) {
            self.config = None;
        }
        self
    }

    /// The command line stored in the entry: the quoted program followed by `--config <file>`
    /// (quoted by the Windows rules when needed).
    #[must_use]
    pub fn command_line(&self) -> String {
        let mut line = format!("\"{}\"", self.exe.display());
        if let Some(config) = &self.config {
            line.push_str(" --config ");
            line.push_str(&crate::process::quote_argument(&config.display().to_string()));
        }
        line
    }
}

/// A login entry split into the program and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The command line as stored.
    pub command_line: String,
    /// The program it starts.
    pub program: String,
    /// The arguments.
    pub args: Vec<String>,
}

/// How an entry differs from its [`Target`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mismatch {
    /// It starts another program: another installation (an old location) or another tool.
    Program(String),
    /// It starts another configuration file (`None`: the default file).
    Config(Option<String>),
}

impl Entry {
    /// Splits a command line like Windows: a quoted program ends at the next quote, an unquoted
    /// one at the first `.exe` followed by a space (Windows tries `C:\Program`, then
    /// `C:\Program Files\...`), otherwise at the first space; the arguments follow the rules of
    /// `CommandLineToArgvW`.
    #[must_use]
    pub fn parse(command_line: &str) -> Self {
        let (program, rest) = split_program(command_line.trim());
        Self { command_line: command_line.to_owned(), program: program.to_owned(), args: split_arguments(rest) }
    }

    /// The configuration file: `--config <file>`, `--config=<file>`, `-c <file>` or `-c<file>`.
    #[must_use]
    pub fn config(&self) -> Option<&str> {
        let mut args = self.args.iter();
        while let Some(arg) = args.next() {
            if arg == "--config" || arg == "-c" {
                return args.next().map(String::as_str);
            }
            if let Some(value) = arg.strip_prefix("--config=") {
                return Some(value);
            }
            if let Some(value) = arg.strip_prefix("-c") {
                return Some(value.strip_prefix('=').unwrap_or(value));
            }
        }
        None
    }

    /// How the entry differs from `target` (empty: it starts the target).
    #[must_use]
    pub fn mismatches(&self, target: &Target) -> Vec<Mismatch> {
        let mut out = Vec::new();
        if !same_path(&self.program, &target.exe) {
            out.push(Mismatch::Program(self.program.clone()));
        }
        let registered = self.config().filter(|c| !same_path(c, &target.default_config));
        let expected = target.config.as_deref().filter(|c| !same_path(&c.to_string_lossy(), &target.default_config));
        let same = match (registered, expected) {
            (None, None) => true,
            (Some(r), Some(e)) => same_path(r, e),
            _ => false,
        };
        if !same {
            out.push(Mismatch::Config(registered.map(str::to_owned)));
        }
        out
    }
}

fn split_program(line: &str) -> (&str, &str) {
    if let Some(quoted) = line.strip_prefix('"') {
        return match quoted.find('"') {
            Some(end) => (&quoted[..end], &quoted[end + 1..]),
            None => (quoted, ""),
        };
    }
    // ASCII lower case keeps the byte offsets.
    let lower = line.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find(".exe") {
        let end = from + pos + 4;
        if line[end..].chars().next().is_none_or(|c| c == ' ' || c == '\t') {
            return (&line[..end], &line[end..]);
        }
        from = end;
    }
    match line.find([' ', '\t']) {
        Some(i) => (&line[..i], &line[i..]),
        None => (line, ""),
    }
}

/// Splits the arguments after the program by the rules of `CommandLineToArgvW`: `2n`
/// backslashes before a quote are `n` backslashes and the quote opens or closes a quoted part,
/// `2n + 1` are `n` backslashes and a literal quote, other backslashes are literal; `""` inside a
/// quoted part is a literal quote.
fn split_arguments(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.next_if(|c| *c == ' ' || *c == '\t').is_some() {}
        if chars.peek().is_none() {
            return args;
        }
        let mut arg = String::new();
        let mut quoted = false;
        while let Some(&c) = chars.peek() {
            match c {
                ' ' | '\t' if !quoted => break,
                '\\' => {
                    let mut n = 0;
                    while chars.next_if_eq(&'\\').is_some() {
                        n += 1;
                    }
                    if chars.peek() == Some(&'"') {
                        arg.extend(std::iter::repeat_n('\\', n / 2));
                        if n % 2 == 1 {
                            arg.push('"');
                            chars.next();
                        }
                    } else {
                        arg.extend(std::iter::repeat_n('\\', n));
                    }
                }
                '"' => {
                    chars.next();
                    if quoted && chars.next_if_eq(&'"').is_some() {
                        arg.push('"');
                    } else {
                        quoted = !quoted;
                    }
                }
                _ => {
                    arg.push(c);
                    chars.next();
                }
            }
        }
        args.push(arg);
    }
}

/// Whether `a` and `b` name the same file by the rules of Windows paths: case-insensitive, `/`
/// and `\` alike, without a `\\?\` prefix and trailing separators. (Files are not looked at: the
/// entry may name a location that no longer exists.)
#[must_use]
pub fn same_path(a: &str, b: &Path) -> bool {
    fn normalize(path: &str) -> String {
        let path = path.trim().trim_matches('"');
        let path = path.strip_prefix(r"\\?\").unwrap_or(path);
        let mut out = path.replace('/', "\\").to_lowercase();
        while out.len() > 1 && out.ends_with('\\') {
            out.pop();
        }
        out
    }
    normalize(a) == normalize(&b.to_string_lossy())
}

/// The state of the login entry compared with a [`Target`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// There is no entry.
    Disabled,
    /// The entry starts the target.
    Enabled(Entry),
    /// The entry starts something else.
    Different(Entry, Vec<Mismatch>),
}

/// The login entry, if there is one.
pub fn read(key: &dyn RunKey) -> io::Result<Option<Entry>> {
    Ok(key.get(VALUE_NAME)?.map(|line| Entry::parse(&line)))
}

/// The login entry compared with `target`.
pub fn status(key: &dyn RunKey, target: &Target) -> io::Result<Status> {
    Ok(match read(key)? {
        None => Status::Disabled,
        Some(entry) => {
            let mismatches = entry.mismatches(target);
            if mismatches.is_empty() { Status::Enabled(entry) } else { Status::Different(entry, mismatches) }
        }
    })
}

/// Writes the login entry for `target` (replacing any previous one) and returns its command
/// line.
pub fn enable(key: &dyn RunKey, target: &Target) -> io::Result<String> {
    if !key.available() {
        return Err(unsupported());
    }
    let line = target.command_line();
    key.set(VALUE_NAME, &line)?;
    Ok(line)
}

/// Removes the login entry (nothing happens when there is none).
pub fn disable(key: &dyn RunKey) -> io::Result<()> {
    key.remove(VALUE_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(config: Option<&str>) -> Target {
        Target {
            exe: PathBuf::from(r"C:\Program Files\Tessera\tessera.exe"),
            config: config.map(PathBuf::from),
            default_config: PathBuf::from(r"C:\Users\me\.config\tessera\tessera.toml"),
        }
    }

    #[cfg(windows)]
    #[test]
    fn registration_roundtrip() {
        // A private value name so that the real registration is never touched.
        let name = format!("TesseraTest{}", std::process::id());
        let key = RegistryRunKey;
        let line = target(Some(r"C:\My Files\tessera.toml")).command_line();
        key.set(&name, &line).unwrap();
        assert_eq!(key.get(&name).unwrap().as_deref(), Some(line.as_str()));
        // Longer than the first buffer.
        let long = format!("\"{}\"", "x".repeat(3000));
        key.set(&name, &long).unwrap();
        assert_eq!(key.get(&name).unwrap(), Some(long));
        key.remove(&name).unwrap();
        assert_eq!(key.get(&name).unwrap(), None);
        key.remove(&name).unwrap();
    }

    #[test]
    fn command_lines_are_quoted() {
        assert_eq!(target(None).command_line(), r#""C:\Program Files\Tessera\tessera.exe""#);
        assert_eq!(
            target(Some(r"C:\My Files\tessera.toml")).command_line(),
            r#""C:\Program Files\Tessera\tessera.exe" --config "C:\My Files\tessera.toml""#
        );
        assert_eq!(
            target(Some(r"D:\dotfiles\tessera.toml")).command_line(),
            r#""C:\Program Files\Tessera\tessera.exe" --config D:\dotfiles\tessera.toml"#
        );
        // What is written is read back unchanged.
        for config in [None, Some(r"C:\My Files\tessera.toml"), Some(r#"C:\a "b"\c\"#), Some(r"C:\O'Brien\t.toml")] {
            let t = target(config);
            let entry = Entry::parse(&t.command_line());
            assert_eq!(entry.program, t.exe.display().to_string());
            assert_eq!(entry.config(), config, "{}", t.command_line());
            assert!(entry.mismatches(&t).is_empty());
        }
    }

    #[test]
    fn enable_disable_and_status() {
        let key = MemoryRunKey::default();
        let t = target(Some(r"C:\My Files\tessera.toml"));
        assert_eq!(status(&key, &t).unwrap(), Status::Disabled);
        let line = enable(&key, &t).unwrap();
        assert_eq!(key.value(VALUE_NAME), Some(line.clone()));
        assert_eq!(status(&key, &t).unwrap(), Status::Enabled(Entry::parse(&line)));
        // Enabling again replaces the entry.
        let t2 = target(None);
        enable(&key, &t2).unwrap();
        assert_eq!(key.value(VALUE_NAME).as_deref(), Some(r#""C:\Program Files\Tessera\tessera.exe""#));
        disable(&key).unwrap();
        assert_eq!(key.value(VALUE_NAME), None);
        assert_eq!(read(&key).unwrap(), None);
        // Disabling twice is fine.
        disable(&key).unwrap();
    }

    #[test]
    fn failures_are_reported() {
        let key = MemoryRunKey::with(VALUE_NAME, r#""C:\x\tessera.exe""#);
        key.fail(Some("Access is denied."));
        let t = target(None);
        assert_eq!(status(&key, &t).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert!(enable(&key, &t).unwrap_err().to_string().contains("Access is denied"));
        assert!(disable(&key).is_err());
        key.fail(None);
        assert!(disable(&key).is_ok());
        let none = MemoryRunKey::unavailable();
        assert!(!none.available());
        assert_eq!(enable(&none, &t).unwrap_err().kind(), io::ErrorKind::Unsupported);
    }

    #[test]
    fn stale_entries_are_detected() {
        let t = target(None);
        let old = Entry::parse(r#""C:\Users\me\Downloads\tessera-0.1\tessera.exe""#);
        assert_eq!(old.mismatches(&t), [Mismatch::Program(r"C:\Users\me\Downloads\tessera-0.1\tessera.exe".into())]);
        // Case, slashes and the long path prefix do not matter.
        for same in [
            r#""c:\program files\tessera\TESSERA.EXE""#,
            r#""C:/Program Files/Tessera/tessera.exe""#,
            r#""\\?\C:\Program Files\Tessera\tessera.exe""#,
        ] {
            assert!(Entry::parse(same).mismatches(&t).is_empty(), "{same}");
        }
        // A launcher of another tool, or `tesserac start`, is another program.
        let cli = Entry::parse(r#""C:\Program Files\Tessera\tesserac.exe" start"#);
        assert_eq!(cli.mismatches(&t), [Mismatch::Program(r"C:\Program Files\Tessera\tesserac.exe".into())]);
    }

    #[test]
    fn configuration_files_are_compared() {
        let custom = target(Some(r"D:\dotfiles\tessera.toml"));
        let plain = Entry::parse(r#""C:\Program Files\Tessera\tessera.exe""#);
        assert_eq!(plain.mismatches(&custom), [Mismatch::Config(None)]);
        let other = Entry::parse(r#""C:\Program Files\Tessera\tessera.exe" --config "E:\other.toml""#);
        assert_eq!(other.mismatches(&custom), [Mismatch::Config(Some(r"E:\other.toml".into()))]);
        assert_eq!(other.mismatches(&target(None)), [Mismatch::Config(Some(r"E:\other.toml".into()))]);
        // `--config` naming the default file is the default file.
        let default =
            Entry::parse(r#""C:\Program Files\Tessera\tessera.exe" --config C:\Users\me\.config\tessera\tessera.toml"#);
        assert!(default.mismatches(&target(None)).is_empty());
        assert!(plain.mismatches(&target(Some(r"C:\Users\me\.config\tessera\TESSERA.toml"))).is_empty());
        // Both wrong.
        let both = Entry::parse(r"C:\old\tessera.exe -c E:\other.toml");
        assert_eq!(both.mismatches(&custom).len(), 2);
        // The settings application leaves out `--config` for the default file.
        let t = target(Some(r"C:\Users\me\.config\tessera\tessera.toml")).without_default_config();
        assert_eq!(t.config, None);
        let t = target(Some(r"D:\t.toml")).without_default_config();
        assert_eq!(t.config, Some(PathBuf::from(r"D:\t.toml")));
    }

    #[test]
    fn entries_of_other_tools_are_understood() {
        // Unquoted, with spaces (written by hand or by tools that do not quote).
        let e = Entry::parse(r"C:\Program Files\Tessera\tessera.exe --config C:\cfg\t.toml");
        assert_eq!(e.program, r"C:\Program Files\Tessera\tessera.exe");
        assert_eq!(e.config(), Some(r"C:\cfg\t.toml"));
        let e = Entry::parse(r"C:\Program Files\Tessera\TESSERA.EXE");
        assert_eq!(e.program, r"C:\Program Files\Tessera\TESSERA.EXE");
        assert!(e.args.is_empty());
        // A directory with ".exe" in its name.
        let e = Entry::parse(r"C:\tools.exes\tessera.exe -c x.toml");
        assert_eq!(e.program, r"C:\tools.exes\tessera.exe");
        assert_eq!(e.config(), Some("x.toml"));
        // Without .exe: up to the first space.
        let e = Entry::parse("tessera --clean");
        assert_eq!((e.program.as_str(), e.args.as_slice()), ("tessera", &["--clean".to_owned()][..]));
        // The other spellings of the option.
        assert_eq!(Entry::parse(r#""C:\t\tessera.exe" "--config=C:\a b\t.toml""#).config(), Some(r"C:\a b\t.toml"));
        assert_eq!(Entry::parse(r#""C:\t\tessera.exe" --clean -cD:\t.toml"#).config(), Some(r"D:\t.toml"));
        assert_eq!(Entry::parse(r#""C:\t\tessera.exe" --clean"#).config(), None);
        // Quotes inside arguments, a missing closing quote, surrounding space.
        assert_eq!(
            Entry::parse(r#""C:\t\tessera.exe" --config "C:\a ""b""\t.toml""#).config(),
            Some(r#"C:\a "b"\t.toml"#)
        );
        let e = Entry::parse(r#"  "C:\Program Files\Tessera\tessera.exe"#);
        assert_eq!(e.program, r"C:\Program Files\Tessera\tessera.exe");
        assert_eq!(Entry::parse(r#""C:\t\tessera.exe" --config "C:\a b"#).config(), Some(r"C:\a b"));
        assert_eq!(Entry::parse("").program, "");
    }

    #[cfg(not(windows))]
    #[test]
    fn unsupported_elsewhere() {
        let key = RegistryRunKey;
        assert!(!key.available());
        assert!(enable(&key, &target(None)).is_err());
        assert!(disable(&key).is_ok());
        assert_eq!(read(&key).unwrap(), None);
    }
}
