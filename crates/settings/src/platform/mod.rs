//! Operating system specific helpers. Everything Windows specific of the settings application
//! lives in the `windows` submodule; other platforms (development builds) get simple fallbacks.

pub(crate) mod backdrop;
pub(crate) mod titlebar;
#[cfg(windows)]
mod windows;

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

/// Runs `f` (which prints command line output: `--help`, `--version`, errors) with the console
/// of the parent process attached, and detaches it again afterwards. Release builds use the GUI
/// subsystem, so the output would otherwise go nowhere; staying attached would end the settings
/// window without asking when the user presses Ctrl+C in that console or closes it.
pub fn with_parent_console<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        windows::with_parent_console(f)
    }
    #[cfg(not(windows))]
    {
        f()
    }
}

/// Whether the process has a console of its own for log output (debug builds on Windows; on
/// other platforms the terminal it was started from).
#[must_use]
pub fn has_console() -> bool {
    #[cfg(windows)]
    {
        windows::has_console()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// The number of names (hard links) of an existing file; `None` if it cannot be determined.
#[must_use]
pub fn link_count(path: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        windows::link_count(path)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|m| m.nlink())
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = path;
        None
    }
}

/// Brings the window of an already running settings instance to the front. Returns whether
/// such a window was found.
#[must_use]
pub fn activate_existing_window(title: &str) -> bool {
    #[cfg(windows)]
    {
        windows::activate_window(title, "tessera-settings.exe")
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        false
    }
}

/// Shows an error message to the user even without a console (a message box on Windows; stderr
/// elsewhere).
pub fn show_error(title: &str, text: &str) {
    #[cfg(windows)]
    {
        windows::message_box(title, text);
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{title}: {text}");
    }
}

/// An app whose icon is wanted: its executable and the full paths already known for it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IconQuery {
    /// The executable's file name in lower case, e.g. `discord.exe`.
    pub exe: String,
    /// Full paths of the executable known already (a rule's `path`, the windows the daemon
    /// reports), best first.
    pub paths: Vec<String>,
}

/// The icons of the apps `queries` at `size` pixels, keyed by the lower-case executable name.
/// The executable's full path is looked for in this order, and the first path with an icon wins:
/// the paths of the query, the running processes, the `App Paths` of the registry, the targets
/// of the Start menu's shortcuts, the installed programs (their uninstall entries) and the
/// folders of the packaged (Store) apps, whose logo stands in for a missing icon. Reads
/// files and the registry (slow on a network drive: call it on a background thread). An app
/// without such a path or icon is missing; all are missing on other platforms.
#[must_use]
pub fn app_icons(queries: &[IconQuery], size: i32) -> Vec<(String, Option<tessera_common::app_icon::IconImage>)> {
    let mut names: Vec<String> = queries.iter().map(|q| q.exe.to_lowercase()).filter(|n| !n.is_empty()).collect();
    names.sort_unstable();
    names.dedup();
    #[cfg(windows)]
    let mut found = {
        let given: PathMap =
            queries.iter().map(|q| (q.exe.to_lowercase(), q.paths.clone())).filter(|(n, _)| !n.is_empty()).collect();
        let sources: Vec<PathSource<'_>> = vec![
            Box::new(move |_| given),
            Box::new(windows::running_paths),
            Box::new(windows::registered_paths),
            Box::new(windows::start_menu_paths),
            Box::new(windows::installed_paths),
            Box::new(windows::package_paths),
        ];
        first_found(&names, sources, |p| windows::icon_of(p, size))
    };
    #[cfg(not(windows))]
    let mut found: HashMap<String, tessera_common::app_icon::IconImage> = {
        let _ = size;
        HashMap::new()
    };
    names.into_iter().map(|n| (n.clone(), found.remove(&n))).collect()
}

/// Full paths by lower-case executable name, best first.
#[cfg_attr(not(windows), allow(dead_code))]
type PathMap = HashMap<String, Vec<String>>;

/// A source of executable paths: given the names still missing, the paths it knows for them.
/// Called at most once and only while names are missing, so an expensive source costs nothing
/// once everything is found.
#[cfg_attr(not(windows), allow(dead_code))]
type PathSource<'a> = Box<dyn FnOnce(&[String]) -> PathMap + 'a>;

/// What `found` gives for the first path of each name (in the order of the sources, then of the
/// paths of a source) for which it gives something. Each path is tried once.
#[cfg_attr(not(windows), allow(dead_code))]
fn first_found<T>(
    names: &[String],
    sources: Vec<PathSource<'_>>,
    mut found: impl FnMut(&str) -> Option<T>,
) -> HashMap<String, T> {
    let mut out: HashMap<String, T> = HashMap::new();
    let mut tried: HashSet<String> = HashSet::new();
    for source in sources {
        let missing: Vec<String> = names.iter().filter(|n| !out.contains_key(*n)).cloned().collect();
        if missing.is_empty() {
            break;
        }
        let mut paths = source(&missing);
        for name in missing {
            for path in paths.remove(&name).unwrap_or_default() {
                if !tried.insert(path.to_lowercase()) {
                    continue;
                }
                if let Some(v) = found(&path) {
                    out.insert(name, v);
                    break;
                }
            }
        }
    }
    out
}

/// The file path in a registry value or shortcut field that names a file and maybe more: the
/// quoted part of `"C:\a b\x.exe" --flag`, or the path before the icon index of `C:\x.exe,0`.
/// `None` when nothing is left.
#[cfg_attr(not(windows), allow(dead_code))]
fn path_in(value: &str) -> Option<String> {
    let v = value.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    let path = if let Some(rest) = v.strip_prefix('"') {
        rest.split('"').next().unwrap_or_default()
    } else {
        match v.rsplit_once(',') {
            Some((p, index)) if index.trim().trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) => p,
            _ => v,
        }
    };
    let path = path.trim();
    (!path.is_empty()).then(|| path.to_owned())
}

/// `%NAME%` replaced by the value `var` gives for `NAME` (unknown names stay as they are).
#[cfg_attr(not(windows), allow(dead_code))]
fn expand_vars(text: &str, var: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%').filter(|end| *end > 0).and_then(|end| var(&after[..end]).map(|v| (end, v))) {
            Some((end, v)) => {
                out.push_str(&v);
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The lower-case file name of a path (`\` or `/` separated).
#[cfg_attr(not(windows), allow(dead_code))]
fn file_name_lower(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase()
}

/// The executable a Squirrel launcher starts (`Update.exe --processStart "App.exe"`, as the
/// shortcuts of Discord and others do), in lower case.
#[cfg_attr(not(windows), allow(dead_code))]
fn process_start_arg(args: &str) -> Option<String> {
    let rest = args.split("--processStart").nth(1)?.trim_start();
    let name = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => rest.split_whitespace().next()?,
    };
    (!name.is_empty()).then(|| name.to_lowercase())
}

/// Squirrel's version folders (`app-1.0.9`, `app-1.0.10`, …), newest first.
#[cfg_attr(not(windows), allow(dead_code))]
fn newest_first(mut folders: Vec<String>) -> Vec<String> {
    let version = |f: &String| -> Vec<u64> {
        f.get(4..).unwrap_or_default().split('.').map(|p| p.parse().unwrap_or(0)).collect()
    };
    folders.sort_by_key(|f| std::cmp::Reverse(version(f)));
    folders
}

/// The logo a package manifest (`AppxManifest.xml`) names for its application `exe` (a file
/// name, compared ignoring case): its `Square44x44Logo` (the one of the app list), else its
/// `Square150x150Logo`, relative to the package folder.
#[cfg_attr(not(windows), allow(dead_code))]
fn manifest_logo(manifest: &str, exe: &str) -> Option<String> {
    let attr = |text: &str, name: &str| -> Option<String> {
        let start = text.find(&format!(" {name}=\""))? + name.len() + 3;
        text[start..].split('"').next().map(str::to_owned)
    };
    manifest.split("<Application ").skip(1).find_map(|app| {
        let app = app.split("</Application>").next().unwrap_or(app);
        let head = app.split('>').next().unwrap_or_default();
        let executable = attr(head, "Executable")?;
        if !file_name_lower(&executable).eq_ignore_ascii_case(exe) {
            return None;
        }
        attr(app, "Square44x44Logo").or_else(|| attr(app, "Square150x150Logo")).filter(|l| !l.is_empty())
    })
}

/// The best file for a package logo `logo` (e.g. `Assets\App.png`) among the files `files` of
/// its folder, for `size` pixels: a `targetsize` variant not below `size` (unplated preferred,
/// the smallest), else the largest `scale` variant, else the largest smaller `targetsize`, else
/// the logo itself. High contrast variants are skipped.
#[cfg_attr(not(windows), allow(dead_code))]
fn best_logo(logo: &str, files: &[String], size: u32) -> Option<String> {
    let name = logo.rsplit(['\\', '/']).next()?.to_lowercase();
    let (stem, ext) = name.rsplit_once('.')?;
    let number =
        |q: &str, key: &str| q.split('_').find_map(|p| p.strip_prefix(key)).and_then(|n| n.parse::<u32>().ok());
    files
        .iter()
        .filter_map(|f| {
            let lower = f.to_lowercase();
            let qualifiers = lower.strip_prefix(stem)?.strip_suffix(ext)?.strip_suffix('.')?;
            let qualifiers = match qualifiers.strip_prefix('.') {
                Some(q) => q,
                None if qualifiers.is_empty() => "",
                None => return None,
            };
            if qualifiers.contains("contrast-") {
                return None;
            }
            let rank = if let Some(n) = number(qualifiers, "targetsize-") {
                let plated = !qualifiers.contains("unplated") || qualifiers.contains("lightunplated");
                if n >= size { (0, u32::from(plated), n - size) } else { (2, u32::from(plated), size - n) }
            } else if let Some(n) = number(qualifiers, "scale-") {
                (1, 0, 1000u32.saturating_sub(n))
            } else {
                (3, 0, 0)
            };
            Some((rank, f.clone()))
        })
        .min_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, f)| f)
}

/// The drives of this PC (`C:\`, `D:\`, …), from the drive letters Windows has in use; the
/// drives are not accessed, so a disconnected network drive does not block. Empty elsewhere.
#[must_use]
pub fn drives() -> Vec<String> {
    #[cfg(windows)]
    let mask = windows::logical_drives();
    #[cfg(not(windows))]
    let mask = 0u32;
    drive_names(mask)
}

/// The drive names of a bit mask of drive letters (bit 0: `A:`).
fn drive_names(mask: u32) -> Vec<String> {
    (b'A'..=b'Z')
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, l)| format!("{}:\\", char::from(l)))
        .collect()
}

/// Lets the user choose an existing file in the system's "Open" dialog, on a background thread
/// (the window keeps drawing). The answer arrives on the returned channel: the file, `None`
/// when cancelled, or why the dialog cannot be shown (always on other platforms).
#[must_use]
pub fn pick_file(
    title: &str,
    label: &str,
    extensions: &'static [&'static str],
) -> std::sync::mpsc::Receiver<Result<Option<std::path::PathBuf>, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (title, label) = (title.to_owned(), label.to_owned());
    let spawned = std::thread::Builder::new().name("file-dialog".into()).spawn(move || {
        #[cfg(windows)]
        let result = windows::open_file_dialog(&title, &label, extensions);
        #[cfg(not(windows))]
        let result = {
            let _ = (title, label, extensions);
            Err("choosing a file needs Windows; type the path instead".to_owned())
        };
        let _ = tx.send(result);
    });
    if let Err(e) = spawned {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(Err(format!("cannot show the file dialog: {e}")));
        return rx;
    }
    rx
}

/// [`pick_file`] for one or more files: the files chosen (none when cancelled).
#[must_use]
pub fn pick_files(
    title: &str,
    label: &str,
    extensions: &'static [&'static str],
) -> std::sync::mpsc::Receiver<Result<Vec<std::path::PathBuf>, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (title, label) = (title.to_owned(), label.to_owned());
    let spawned = std::thread::Builder::new().name("file-dialog".into()).spawn(move || {
        #[cfg(windows)]
        let result = windows::open_files_dialog(&title, &label, extensions);
        #[cfg(not(windows))]
        let result = {
            let _ = (title, label, extensions);
            Err("choosing files needs Windows".to_owned())
        };
        let _ = tx.send(result);
    });
    if let Err(e) = spawned {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(Err(format!("cannot show the file dialog: {e}")));
        return rx;
    }
    rx
}

/// Opens a folder or file with the system file manager / default application.
pub fn open_path(path: &Path) -> io::Result<()> {
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(path).spawn().map(drop)
}

/// The Windows Credential Manager for the area "Credentials" ([`crate::credentials`]): asks
/// whether a generic credential exists and writes one (user `latinum`, the value in UTF-16LE).
/// Values are never read. Elsewhere every call fails.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemCredentials;

impl crate::credentials::CredentialStore for SystemCredentials {
    fn exists(&self, target: &str) -> Result<bool, String> {
        #[cfg(windows)]
        {
            windows::credential_exists(target)
        }
        #[cfg(not(windows))]
        {
            let _ = target;
            Err("the Windows Credential Manager is only available on Windows".to_owned())
        }
    }

    fn write(&self, target: &str, value: &crate::credentials::SecretValue) -> Result<(), String> {
        #[cfg(windows)]
        {
            windows::write_credential(target, value)
        }
        #[cfg(not(windows))]
        {
            let _ = (target, value);
            Err("the Windows Credential Manager is only available on Windows".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn drive_names_of_a_mask() {
        assert_eq!(super::drive_names(0b1100), ["C:\\", "D:\\"]);
        assert_eq!(super::drive_names(1 << 25), ["Z:\\"]);
        assert!(super::drive_names(0).is_empty());
    }

    use super::{
        PathMap, PathSource, best_logo, expand_vars, first_found, manifest_logo, newest_first, path_in,
        process_start_arg,
    };

    fn map(entries: &[(&str, &[&str])]) -> PathMap {
        entries.iter().map(|(n, ps)| ((*n).to_owned(), ps.iter().map(|p| (*p).to_owned()).collect())).collect()
    }

    #[test]
    fn the_first_source_with_a_usable_path_wins() {
        let names = vec!["a.exe".to_owned(), "b.exe".to_owned(), "c.exe".to_owned()];
        let asked = std::cell::RefCell::new(Vec::new());
        let sources: Vec<PathSource<'_>> = vec![
            Box::new(|_| map(&[("a.exe", &[r"C:\rule\a.exe"]), ("b.exe", &[r"C:\gone\b.exe"])])),
            Box::new(|missing| {
                asked.borrow_mut().push(missing.to_vec());
                map(&[("a.exe", &[r"C:\other\a.exe"]), ("b.exe", &[r"C:\GONE\b.exe", r"C:\run\b.exe"])])
            }),
            Box::new(|missing| {
                asked.borrow_mut().push(missing.to_vec());
                PathMap::new()
            }),
        ];
        let mut tried = Vec::new();
        let found = first_found(&names, sources, |p| {
            tried.push(p.to_owned());
            (!p.contains("gone") && !p.contains("GONE")).then(|| p.to_owned())
        });
        assert_eq!(found.get("a.exe").map(String::as_str), Some(r"C:\rule\a.exe"), "the rule's path first");
        assert_eq!(found.get("b.exe").map(String::as_str), Some(r"C:\run\b.exe"), "the next usable path");
        assert_eq!(found.get("c.exe"), None);
        assert_eq!(*asked.borrow(), [vec!["b.exe".to_owned(), "c.exe".to_owned()], vec!["c.exe".to_owned()]]);
        assert_eq!(tried, [r"C:\rule\a.exe", r"C:\gone\b.exe", r"C:\run\b.exe"], "each path once, ignoring case");

        let called = std::cell::Cell::new(false);
        let sources: Vec<PathSource<'_>> = vec![
            Box::new(|_| map(&[("a.exe", &[r"C:\a.exe"])])),
            Box::new(|_| {
                called.set(true);
                PathMap::new()
            }),
        ];
        let found = first_found(&names[..1], sources, |p| Some(p.to_owned()));
        assert_eq!(found.len(), 1);
        assert!(!called.get(), "no further source once everything is found");
    }

    #[test]
    fn paths_in_registry_values() {
        assert_eq!(path_in(r#""C:\Program Files\X\x.exe" --flag"#).as_deref(), Some(r"C:\Program Files\X\x.exe"));
        assert_eq!(path_in(r"C:\X\x.exe,0").as_deref(), Some(r"C:\X\x.exe"));
        assert_eq!(path_in(r"C:\X\x.exe,-101").as_deref(), Some(r"C:\X\x.exe"));
        assert_eq!(path_in(r#""C:\X\x.exe",0"#).as_deref(), Some(r"C:\X\x.exe"));
        assert_eq!(path_in("C:\\X\\x.exe\0").as_deref(), Some(r"C:\X\x.exe"));
        assert_eq!(path_in(r"C:\a,b\x.exe").as_deref(), Some(r"C:\a,b\x.exe"), "a comma in the path");
        assert_eq!(path_in("  "), None);
    }

    #[test]
    fn variables_are_expanded() {
        let var = |n: &str| (n.eq_ignore_ascii_case("LOCALAPPDATA")).then(|| r"C:\Users\u\AppData\Local".to_owned());
        assert_eq!(expand_vars(r"%LocalAppData%\Discord\app.ico", var), r"C:\Users\u\AppData\Local\Discord\app.ico");
        assert_eq!(expand_vars(r"%NOPE%\x.exe", var), r"%NOPE%\x.exe");
        assert_eq!(expand_vars("100% sure", var), "100% sure");
        assert_eq!(expand_vars("%%", var), "%%");
    }

    #[test]
    fn squirrel_launchers() {
        assert_eq!(process_start_arg(r#"--processStart "Discord.exe""#).as_deref(), Some("discord.exe"));
        assert_eq!(process_start_arg("--processStart Slack.exe --process-start-args x").as_deref(), Some("slack.exe"));
        assert_eq!(process_start_arg("--other"), None);
        let folders = vec!["app-1.0.9".to_owned(), "app-1.0.10".to_owned(), "app-0.9".to_owned()];
        assert_eq!(newest_first(folders), ["app-1.0.10", "app-1.0.9", "app-0.9"]);
    }

    #[test]
    fn the_logo_of_a_packaged_app() {
        let manifest = r#"<Package><Applications>
            <Application Id="Other" Executable="Other.exe" EntryPoint="x">
              <uap:VisualElements Square44x44Logo="Assets\Other.png" />
            </Application>
            <Application Id="App" Executable="Sub\Photos.exe" EntryPoint="y">
              <uap:VisualElements DisplayName="Photos" Square150x150Logo="Assets\Big.png"
                Square44x44Logo="Assets\AppList.png" />
            </Application>
            <Application Id="Tile" Executable="Tile.exe"><uap:VisualElements Square150x150Logo="Assets\Tile.png"/></Application>
        </Applications></Package>"#;
        assert_eq!(manifest_logo(manifest, "photos.exe").as_deref(), Some(r"Assets\AppList.png"));
        assert_eq!(manifest_logo(manifest, "Other.exe").as_deref(), Some(r"Assets\Other.png"));
        assert_eq!(manifest_logo(manifest, "tile.exe").as_deref(), Some(r"Assets\Tile.png"), "the tile logo");
        assert_eq!(manifest_logo(manifest, "none.exe"), None);

        let files: Vec<String> = [
            "AppList.png",
            "AppList.scale-100.png",
            "AppList.scale-200.png",
            "AppList.targetsize-32.png",
            "AppList.targetsize-48.png",
            "AppList.targetsize-48_altform-unplated.png",
            "AppList.targetsize-48_altform-lightunplated.png",
            "AppList.targetsize-256_altform-unplated.png",
            "AppList.targetsize-48_contrast-black.png",
            "AppListBig.png",
        ]
        .map(str::to_owned)
        .to_vec();
        let best = |files: &[String]| best_logo(r"Assets\AppList.png", files, 48);
        assert_eq!(best(&files).as_deref(), Some("AppList.targetsize-48_altform-unplated.png"));
        assert_eq!(best(&files[..5]).as_deref(), Some("AppList.targetsize-48.png"));
        assert_eq!(best(&files[..4]).as_deref(), Some("AppList.scale-200.png"), "a scale below the size loses");
        assert_eq!(best(&files[..1]).as_deref(), Some("AppList.png"));
        assert_eq!(best(&files[9..]), None, "another logo");
    }
}
