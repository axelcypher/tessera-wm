//! Starting Tessera when the user signs in: the value `Tessera` under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//!
//! `tesserac autostart` and the settings application share this code. It works on a [`RunKey`]:
//! the per user Run key of the registry ([`RegistryRunKey::run`]) or an in-memory one for tests
//! ([`MemoryRunKey`]). Reading an entry splits it like Windows does ([`Entry::parse`]), so
//! entries written by hand or by other tools (unquoted paths with spaces, `--config=<file>`)
//! are understood, and [`status`] tells whether the entry starts this installation with the
//! expected configuration file.
//!
//! When Explorer runs an entry at sign-in, it replaces `%NAME%` with the value of the
//! environment variable `NAME`, in `REG_EXPAND_SZ` and (as observed) in `REG_SZ` values alike.
//! Entries are therefore compared as Windows runs them ([`RunKey::expand`]), and [`enable`]
//! refuses a path that the replacement would change.
//!
//! Elevated autostart (needed to manage elevated windows) is done with a scheduled task; see
//! `docs/installation.md` ("Running elevated"). [`find_elevated_task`] looks for one (it only
//! reads), so that the settings application can advise against using both.

mod task;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

pub use task::{ScheduledTask, find_elevated_task};

/// Name of the registry value.
pub const VALUE_NAME: &str = "Tessera";

/// A place for login entries: named command lines that Windows runs when the user signs in.
pub trait RunKey {
    /// Whether this system has such entries (the registry: only Windows).
    fn available(&self) -> bool {
        true
    }
    /// The command line stored as `name`, as stored: `%NAME%` is not replaced (`None`: there is
    /// none).
    fn get(&self, name: &str) -> io::Result<Option<String>>;
    /// Stores `value` as `name`.
    fn set(&self, name: &str, value: &str) -> io::Result<()>;
    /// Removes `name`; a missing entry is not an error.
    fn remove(&self, name: &str) -> io::Result<()>;
    /// `command_line` as Windows runs it: `%NAME%` replaced by the value of the environment
    /// variable `NAME` (see [`expand_variables`]). Unchanged by default (no variables).
    fn expand(&self, command_line: &str) -> String {
        command_line.to_owned()
    }
}

/// A Run key of the registry below `HKEY_CURRENT_USER`. [`RegistryRunKey::run`] is the one whose
/// entries Windows starts at sign-in: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (per
/// user, no administrator rights needed). On other systems it is never available: reading finds
/// nothing, writing fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryRunKey {
    subkey: Cow<'static, str>,
}

impl RegistryRunKey {
    /// The per user Run key, below `HKEY_CURRENT_USER`.
    pub const RUN: &'static str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    /// The per user Run key, whose entries Windows starts at sign-in.
    #[must_use]
    pub const fn run() -> Self {
        Self { subkey: Cow::Borrowed(Self::RUN) }
    }

    /// Another key below `HKEY_CURRENT_USER`, used like the Run key (Windows starts nothing from
    /// it). Tests use one, so that they never touch the real entries.
    #[must_use]
    pub fn at(subkey: impl Into<String>) -> Self {
        Self { subkey: Cow::Owned(subkey.into()) }
    }

    /// The key, below `HKEY_CURRENT_USER`.
    #[must_use]
    pub fn subkey(&self) -> &str {
        &self.subkey
    }
}

impl Default for RegistryRunKey {
    fn default() -> Self {
        Self::run()
    }
}

impl RunKey for RegistryRunKey {
    fn available(&self) -> bool {
        cfg!(windows)
    }

    fn get(&self, name: &str) -> io::Result<Option<String>> {
        imp::get(&self.subkey, name)
    }

    fn set(&self, name: &str, value: &str) -> io::Result<()> {
        imp::set(&self.subkey, name, value)
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        imp::remove(&self.subkey, name)
    }

    fn expand(&self, command_line: &str) -> String {
        imp::expand(command_line)
    }
}

/// Replaces `%NAME%` in `text` like Windows (`ExpandEnvironmentStringsW`); `lookup` gives the
/// value of a variable (Windows ignores the case of names). An unknown name stays as it is, and
/// its closing `%` may open the next name: `a%b%PATH%` keeps `a%b` and replaces `%PATH%`. `%%`
/// and a `%` without a partner stay as they are.
#[must_use]
pub fn expand_variables(text: &str, mut lookup: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        match if name.is_empty() { None } else { lookup(name) } {
            Some(value) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                out.push_str(name);
                rest = &after[end..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Login entries in memory, for tests. Clones share the entries, so a test can keep one clone
/// to look at what the code under test wrote into another. Its environment variables are only
/// those given with [`MemoryRunKey::set_variable`].
#[derive(Debug, Clone, Default)]
pub struct MemoryRunKey {
    inner: Arc<Mutex<Memory>>,
}

#[derive(Debug, Default)]
struct Memory {
    values: BTreeMap<String, String>,
    /// Environment variables by lower case name.
    variables: BTreeMap<String, String>,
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

    /// Defines the environment variable `name` (in any case) for [`RunKey::expand`].
    pub fn set_variable(&self, name: &str, value: &str) {
        self.lock().variables.insert(name.to_lowercase(), value.to_owned());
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

    fn expand(&self, command_line: &str) -> String {
        let memory = self.lock();
        expand_variables(command_line, |name| memory.variables.get(&name.to_lowercase()).cloned())
    }
}

fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "autostart is only supported on Windows")
}

#[cfg(windows)]
mod imp {
    use std::io;

    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR};
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::HSTRING;

    fn error(rc: WIN32_ERROR) -> io::Error {
        io::Error::from_raw_os_error(rc.0 as i32)
    }

    pub(super) fn set(subkey: &str, name: &str, value: &str) -> io::Result<()> {
        set_typed(subkey, name, value, REG_SZ)
    }

    fn set_typed(subkey: &str, name: &str, value: &str, kind: REG_VALUE_TYPE) -> io::Result<()> {
        let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = u32::try_from(data.len() * 2).map_err(|_| io::Error::other("command line too long"))?;
        // SAFETY: all strings are NUL terminated and outlive the call; `data` holds `bytes` bytes.
        let rc = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(subkey),
                &HSTRING::from(name),
                kind.0,
                Some(data.as_ptr().cast()),
                bytes,
            )
        };
        if rc == ERROR_SUCCESS { Ok(()) } else { Err(error(rc)) }
    }

    pub(super) fn remove(subkey: &str, name: &str) -> io::Result<()> {
        // SAFETY: the strings outlive the call.
        let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(subkey), &HSTRING::from(name)) };
        if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(error(rc)) }
    }

    pub(super) fn get(subkey: &str, name: &str) -> io::Result<Option<String>> {
        let mut buf = vec![0u16; 1024];
        // As stored: a REG_EXPAND_SZ is not expanded here. `expand` replaces `%NAME%` in both
        // types, as Explorer does when it runs the entry.
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
        // A longer value: once more with the size Windows reports (it may grow in between).
        for _ in 0..3 {
            let mut size = u32::try_from(buf.len() * 2).map_err(|_| io::Error::other("value too long"))?;
            // SAFETY: `buf` provides `size` writable bytes; the strings outlive the call.
            let rc = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    &HSTRING::from(subkey),
                    &HSTRING::from(name),
                    flags,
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

    /// `text` with `%NAME%` replaced from the environment of this process by Windows itself
    /// (`ExpandEnvironmentStringsW`). If that fails, `text` is returned unchanged.
    pub(super) fn expand(text: &str) -> String {
        if !text.contains('%') {
            return text.to_owned();
        }
        let source = HSTRING::from(text);
        let mut buf = vec![0u16; text.len() + 256];
        for _ in 0..3 {
            // SAFETY: `source` is NUL terminated and outlives the call; Windows writes at most
            // `buf.len()` characters into `buf`.
            let needed = unsafe { ExpandEnvironmentStringsW(&source, Some(&mut buf)) } as usize;
            if needed == 0 {
                break;
            }
            if needed <= buf.len() {
                let len = buf[..needed].iter().position(|c| *c == 0).unwrap_or(needed);
                return String::from_utf16_lossy(&buf[..len]);
            }
            buf = vec![0u16; needed];
        }
        text.to_owned()
    }

    /// Test helpers: values of another type and the private keys of the tests.
    #[cfg(test)]
    pub(super) mod testing {
        use std::io;

        use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
        use windows::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, REG_EXPAND_SZ, RegCloseKey, RegDeleteKeyW, RegOpenKeyExW,
            RegQueryInfoKeyW,
        };
        use windows::core::HSTRING;

        use super::error;

        /// Stores `value` as a `REG_EXPAND_SZ`.
        pub(crate) fn set_expandable(subkey: &str, name: &str, value: &str) -> io::Result<()> {
            super::set_typed(subkey, name, value, REG_EXPAND_SZ)
        }

        /// The number of subkeys and values of `subkey` (`None`: it does not exist).
        pub(crate) fn contents(subkey: &str) -> io::Result<Option<(u32, u32)>> {
            let mut key = HKEY::default();
            // SAFETY: the string outlives the call; `key` receives a handle that is closed below.
            let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(subkey), None, KEY_READ, &raw mut key) };
            if rc == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            if rc != ERROR_SUCCESS {
                return Err(error(rc));
            }
            let (mut keys, mut values) = (0u32, 0u32);
            // SAFETY: `key` is open; the counts are written into the two locals.
            let rc = unsafe {
                RegQueryInfoKeyW(
                    key,
                    None,
                    None,
                    None,
                    Some(&raw mut keys),
                    None,
                    None,
                    Some(&raw mut values),
                    None,
                    None,
                    None,
                    None,
                )
            };
            // SAFETY: `key` was opened above and is not used afterwards.
            let _ = unsafe { RegCloseKey(key) };
            if rc == ERROR_SUCCESS { Ok(Some((keys, values))) } else { Err(error(rc)) }
        }

        /// Deletes `subkey` with its values (it must not have subkeys); a missing key is fine.
        pub(crate) fn delete_key(subkey: &str) -> io::Result<()> {
            // SAFETY: the string outlives the call.
            let rc = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(subkey)) };
            if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(error(rc)) }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;

    pub(super) fn set(_subkey: &str, _name: &str, _value: &str) -> io::Result<()> {
        Err(super::unsupported())
    }

    pub(super) fn remove(_subkey: &str, _name: &str) -> io::Result<()> {
        Ok(())
    }

    pub(super) fn get(_subkey: &str, _name: &str) -> io::Result<Option<String>> {
        Ok(None)
    }

    pub(super) fn expand(text: &str) -> String {
        text.to_owned()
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
    /// The command line as stored (from [`read`]: before `%NAME%` is replaced).
    pub command_line: String,
    /// The program it starts (from [`read`]: as Windows runs it, `%NAME%` replaced).
    pub program: String,
    /// The arguments (like `program`).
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
/// and `\` alike, without trailing separators and without the long path prefix (`\\?\C:\…` is
/// `C:\…`, `\\?\UNC\server\share\…` is `\\server\share\…`). (Files are not looked at: the entry
/// may name a location that no longer exists.)
#[must_use]
pub fn same_path(a: &str, b: &Path) -> bool {
    fn normalize(path: &str) -> String {
        let mut out = path.trim().trim_matches('"').replace('/', "\\").to_lowercase();
        if let Some(share) = out.strip_prefix(r"\\?\unc\") {
            out = format!(r"\\{share}");
        } else if let Some(local) = out.strip_prefix(r"\\?\") {
            out = local.to_owned();
        }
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

/// The login entry, if there is one: the command line as stored, split as Windows runs it
/// (`%NAME%` replaced, see [`RunKey::expand`]).
pub fn read(key: &dyn RunKey) -> io::Result<Option<Entry>> {
    Ok(key.get(VALUE_NAME)?.map(|line| {
        let mut entry = Entry::parse(&key.expand(&line));
        entry.command_line = line;
        entry
    }))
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
///
/// A path that contains `%NAME%` of a defined environment variable is refused
/// ([`io::ErrorKind::InvalidInput`]): Windows would replace it when it runs the entry, so the
/// entry would start another file (a `%` cannot be escaped there).
pub fn enable(key: &dyn RunKey, target: &Target) -> io::Result<String> {
    if !key.available() {
        return Err(unsupported());
    }
    let line = target.command_line();
    if key.expand(&line) != line {
        let mut names = Vec::new();
        // The same scan as Windows', asking the key for one variable at a time.
        let _ = expand_variables(&line, |name| {
            let alone = format!("%{name}%");
            let value = key.expand(&alone);
            (value != alone).then(|| {
                names.push(alone);
                value
            })
        });
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Windows would replace {} in the path with the value of the environment variable when it runs \
                 the entry at sign-in, so the entry would start another file; use a path without it",
                if names.is_empty() { "%…%".to_owned() } else { names.join(", ") }
            ),
        ));
    }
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

    /// The registry tests work in private keys `HKCU\Software\Tessera\Test-<name>-<pid>`, never
    /// in the Run key (whose entries Windows would start at the next sign-in).
    #[cfg(windows)]
    mod registry {
        use super::*;
        use crate::autostart::imp::testing;

        const PARENT: &str = r"Software\Tessera";

        /// A private key used like the Run key. Dropping it deletes it, also when the test fails
        /// (the panic unwinds through the drop), and `Software\Tessera` when nothing is left in it.
        struct TestKey(RegistryRunKey);

        impl TestKey {
            fn subkey(name: &str) -> String {
                format!(r"{PARENT}\Test-{name}-{}", std::process::id())
            }

            fn new(name: &str) -> Self {
                let key = RegistryRunKey::at(Self::subkey(name));
                assert!(key.subkey().starts_with(r"Software\Tessera\Test-"), "{}", key.subkey());
                // Left over by a killed run with the same process id.
                testing::delete_key(key.subkey()).unwrap();
                Self(key)
            }
        }

        impl std::ops::Deref for TestKey {
            type Target = RegistryRunKey;

            fn deref(&self) -> &RegistryRunKey {
                &self.0
            }
        }

        impl Drop for TestKey {
            fn drop(&mut self) {
                if let Err(e) = testing::delete_key(self.0.subkey()) {
                    eprintln!("cannot delete HKCU\\{}: {e}", self.0.subkey());
                }
                // Not while another test still has its key there (that test deletes it then).
                if testing::contents(PARENT).ok().flatten() == Some((0, 0)) {
                    let _ = testing::delete_key(PARENT);
                }
            }
        }

        #[test]
        fn registration_roundtrip() {
            assert_eq!(RegistryRunKey::run().subkey(), r"Software\Microsoft\Windows\CurrentVersion\Run");
            let key = TestKey::new("roundtrip");
            let name = "TesseraTest";
            let line = target(Some(r"C:\My Files\tessera.toml")).command_line();
            key.set(name, &line).unwrap();
            assert_eq!(key.get(name).unwrap().as_deref(), Some(line.as_str()));
            assert_eq!(RegistryRunKey::run().get(name).unwrap(), None, "the Run key is not touched");
            // Longer than the first buffer.
            let long = format!("\"{}\"", "x".repeat(3000));
            key.set(name, &long).unwrap();
            assert_eq!(key.get(name).unwrap(), Some(long));
            key.remove(name).unwrap();
            assert_eq!(key.get(name).unwrap(), None);
            key.remove(name).unwrap();

            // Enabling, the status and disabling in the test key.
            let t = target(Some(r"D:\dotfiles\tessera.toml"));
            let written = enable(&*key, &t).unwrap();
            assert_eq!(status(&*key, &t).unwrap(), Status::Enabled(Entry::parse(&written)));
            disable(&*key).unwrap();
            assert_eq!(status(&*key, &t).unwrap(), Status::Disabled);

            let subkey = key.subkey().to_owned();
            assert!(testing::contents(&subkey).unwrap().is_some());
            drop(key);
            assert_eq!(testing::contents(&subkey).unwrap(), None, "the test key is deleted");
        }

        /// P6v5-N3: `%NAME%` is read as stored, in `REG_SZ` and `REG_EXPAND_SZ` values, and
        /// replaced once when the entry is compared.
        #[test]
        fn variables_in_entries_are_replaced_once() {
            let key = TestKey::new("variables");
            let root = std::env::var("SystemRoot").unwrap();
            let t = Target {
                exe: PathBuf::from(format!(r"{root}\Tessera\tessera.exe")),
                config: Some(PathBuf::from(format!(r"{root}\t.toml"))),
                default_config: PathBuf::from(r"C:\Users\me\.config\tessera\tessera.toml"),
            };
            let stored = r#""%SystemRoot%\Tessera\tessera.exe" --config %SYSTEMROOT%\t.toml"#;
            for expandable in [false, true] {
                if expandable {
                    testing::set_expandable(key.subkey(), VALUE_NAME, stored).unwrap();
                } else {
                    key.set(VALUE_NAME, stored).unwrap();
                }
                assert_eq!(key.get(VALUE_NAME).unwrap().as_deref(), Some(stored), "as stored");
                let entry = read(&*key).unwrap().unwrap();
                assert_eq!(entry.command_line, stored);
                assert_eq!(entry.program, t.exe.display().to_string());
                assert_eq!(entry.config(), Some(format!(r"{root}\t.toml").as_str()));
                assert!(matches!(status(&*key, &t).unwrap(), Status::Enabled(_)), "REG_EXPAND_SZ: {expandable}");
            }
            // A path with a defined variable is refused, and nothing is written.
            disable(&*key).unwrap();
            let odd = Target { config: Some(PathBuf::from(r"C:\%SystemRoot%\t.toml")), ..t };
            let e = enable(&*key, &odd).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
            assert!(e.to_string().contains("%SystemRoot%"), "{e}");
            assert_eq!(key.get(VALUE_NAME).unwrap(), None);
        }

        /// P6v5-N4: the key of a failing test is deleted as well.
        #[test]
        fn the_test_key_is_deleted_when_a_test_fails() {
            let subkey = TestKey::subkey("failing");
            let outcome = std::panic::catch_unwind(|| {
                let key = TestKey::new("failing");
                key.set("TesseraTest", r#""C:\Program Files\Tessera\tessera.exe""#).unwrap();
                assert!(testing::contents(key.subkey()).unwrap().is_some());
                // Like a failing assertion, without printing a panic message.
                std::panic::resume_unwind(Box::new("a failing assertion"));
            });
            assert!(outcome.is_err());
            assert_eq!(testing::contents(&subkey).unwrap(), None);
        }

        /// The model of the replacement used by [`MemoryRunKey`] is the one of Windows.
        #[test]
        fn variables_are_replaced_like_windows() {
            let env = |name: &str| std::env::var(name).ok();
            for text in [
                r"%SystemRoot%\x",
                "%systemroot%",
                "a%b%SystemRoot%",
                "%%",
                "%",
                "%%%",
                "100% & 50%",
                "%nope%%SystemRoot%",
                "%SystemRoot",
                "x%%SystemRoot%%y",
                "% SystemRoot%",
                "%a%%b%",
                r#""%ProgramFiles%\Tessera\tessera.exe" --config %USERPROFILE%\t.toml"#,
                "%TESSERA_SURELY_UNDEFINED%",
            ] {
                assert_eq!(expand_variables(text, env), imp::expand(text), "{text}");
            }
        }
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

    /// P6v5-N1: the long UNC form `\\?\UNC\server\share\…` is `\\server\share\…`.
    #[test]
    fn long_unc_paths_are_the_same_path() {
        let share = Path::new(r"\\server\share\Tessera\tessera.exe");
        for same in [
            r"\\?\UNC\server\share\Tessera\tessera.exe",
            r"\\?\unc\SERVER\share\Tessera\tessera.exe",
            r"//?/UNC/server/share/Tessera/tessera.exe",
            r"\\server\share\Tessera\tessera.exe\",
        ] {
            assert!(same_path(same, share), "{same}");
        }
        for other in [r"\\?\UNC\server\other\Tessera\tessera.exe", r"\\?\C:\server\share\Tessera\tessera.exe"] {
            assert!(!same_path(other, share), "{other}");
        }
        assert!(same_path(
            r"\\?\C:\Program Files\Tessera\tessera.exe",
            Path::new(r"C:\Program Files\Tessera\tessera.exe")
        ));

        // An installation and a configuration file on a share, written in the long form.
        let t = Target {
            exe: share.to_path_buf(),
            config: Some(PathBuf::from(r"\\server\share\cfg\tessera.toml")),
            default_config: PathBuf::from(r"\\server\home\me\.config\tessera\tessera.toml"),
        };
        let entry = Entry::parse(
            r#""\\?\UNC\server\share\Tessera\tessera.exe" --config \\?\UNC\server\share\cfg\tessera.toml"#,
        );
        assert!(entry.mismatches(&t).is_empty(), "{:?}", entry.mismatches(&t));
        let default = Entry::parse(
            r#""\\?\UNC\server\share\Tessera\tessera.exe" -c \\?\UNC\server\home\me\.config\tessera\tessera.toml"#,
        );
        assert!(default.mismatches(&Target { config: None, ..t }).is_empty());
    }

    /// `%NAME%` is replaced like Windows does (checked against Windows in
    /// `registry::variables_are_replaced_like_windows`).
    #[test]
    fn variables_are_replaced() {
        let env = |name: &str| name.eq_ignore_ascii_case("x").then(|| "X".to_owned());
        for (text, expanded) in [
            ("%x%", "X"),
            ("%X%\\%x%", "X\\X"),
            ("a%b%x%", "a%bX"),
            ("%%", "%%"),
            ("%", "%"),
            ("%%%", "%%%"),
            ("100% & 50%", "100% & 50%"),
            ("%nope%%x%", "%nope%X"),
            ("%x", "%x"),
            ("y%%x%%y", "y%X%y"),
            ("% x%", "% x%"),
            ("", ""),
            ("C:\\Ä 🎉 %x% Ö", "C:\\Ä 🎉 X Ö"),
        ] {
            assert_eq!(expand_variables(text, env), expanded, "{text}");
        }
    }

    /// P6v5-N3: entries with `%NAME%` (written by scripts or other tools, `REG_SZ` or
    /// `REG_EXPAND_SZ`) are compared as Windows runs them, and shown as stored.
    #[test]
    fn entries_with_variables_are_compared_as_windows_runs_them() {
        let t = Target {
            exe: PathBuf::from(r"C:\Users\me\AppData\Local\Programs\Tessera\tessera.exe"),
            config: Some(PathBuf::from(r"C:\Users\me\dotfiles\tessera.toml")),
            default_config: PathBuf::from(r"C:\Users\me\.config\tessera\tessera.toml"),
        };
        let stored = r#""%LOCALAPPDATA%\Programs\Tessera\tessera.exe" --config "%UserProfile%\dotfiles\tessera.toml""#;
        let key = MemoryRunKey::with(VALUE_NAME, stored);
        // Without the variables (another account, or none defined) it starts something else.
        assert!(matches!(status(&key, &t).unwrap(), Status::Different(_, m) if m.len() == 2));
        key.set_variable("LocalAppData", r"C:\Users\me\AppData\Local");
        key.set_variable("USERPROFILE", r"C:\Users\me");
        let Status::Enabled(entry) = status(&key, &t).unwrap() else { panic!("{:?}", status(&key, &t)) };
        assert_eq!(entry.command_line, stored, "shown as stored");
        assert_eq!(entry.program, t.exe.display().to_string());
        // An unknown variable stays as it is.
        key.set(VALUE_NAME, r#""%NOPE%\Programs\Tessera\tessera.exe""#).unwrap();
        assert!(matches!(
            status(&key, &t).unwrap(),
            Status::Different(_, m) if m[0] == Mismatch::Program(r"%NOPE%\Programs\Tessera\tessera.exe".into())
        ));
        // The default file named through a variable is the default file.
        key.set(
            VALUE_NAME,
            r#""%LOCALAPPDATA%\Programs\Tessera\tessera.exe" -c %USERPROFILE%\.config\tessera\tessera.toml"#,
        )
        .unwrap();
        assert!(matches!(status(&key, &Target { config: None, ..t }).unwrap(), Status::Enabled(_)));
    }

    /// P6v5-N3: a path that Windows would change when it runs the entry is refused; a `%` that is
    /// not part of a defined variable is written as it is.
    #[test]
    fn paths_that_windows_would_change_are_refused() {
        let key = MemoryRunKey::default();
        key.set_variable("USERNAME", "me");
        let odd = target(Some(r"C:\Users\%USERNAME%\tessera.toml"));
        let e = enable(&key, &odd).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        assert!(e.to_string().contains("%USERNAME%"), "{e}");
        assert_eq!(key.value(VALUE_NAME), None, "nothing is written");
        // In the program as well (several names are listed).
        let both = Target { exe: PathBuf::from(r"C:\%username%\tessera.exe"), ..odd };
        let e = enable(&key, &both).unwrap_err();
        assert!(e.to_string().contains("%username%, %USERNAME%"), "{e}");

        for fine in [r"C:\100% sure\tessera.toml", r"C:\%NOPE%\t.toml", r"C:\a%b%c\t.toml", r"C:\%%\t.toml"] {
            let t = target(Some(fine));
            let line = enable(&key, &t).unwrap();
            assert_eq!(key.value(VALUE_NAME), Some(line));
            assert!(matches!(status(&key, &t).unwrap(), Status::Enabled(_)), "{fine}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn unsupported_elsewhere() {
        let key = RegistryRunKey::run();
        assert!(!key.available());
        assert!(enable(&key, &target(None)).is_err());
        assert!(disable(&key).is_ok());
        assert_eq!(read(&key).unwrap(), None);
        assert_eq!(key.expand("%PATH%"), "%PATH%");
    }
}
