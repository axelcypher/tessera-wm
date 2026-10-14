//! Package discovery.
//!
//! Directories are searched in priority order (highest first): the directories listed in
//! `wallpaper.directories` (wallpapers only), the user configuration directory, the machine
//! directory and the installation directory, followed by the built-in packages. The first
//! package with a given name wins; lower priority packages with the same name are recorded as
//! shadowed. Invalid packages are kept with their error so they can be listed — a broken
//! package never prevents discovery of the others.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tessera_config::paths;

use super::builtin::{self, BuiltinPackage};
use super::{Origin, Package, PackageKind};

/// Directories with more entries than this are truncated (defensive against pointing the
/// search path at a huge directory by mistake).
const MAX_ENTRIES_PER_DIR: usize = 1000;

/// A directory searched for packages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchDir {
    /// The directory containing package directories.
    pub path: PathBuf,
    /// Origin reported for packages found here.
    pub origin: Origin,
}

/// The standard search directories for a kind, highest priority first.
#[must_use]
pub fn search_dirs(kind: PackageKind, extra: &[PathBuf]) -> Vec<SearchDir> {
    let extra: &[PathBuf] = if kind == PackageKind::Wallpaper { extra } else { &[] };
    let user = paths::config_dir().join(kind.dir_name());
    paths::package_dirs(kind.dir_name(), extra)
        .into_iter()
        .enumerate()
        .map(|(i, path)| {
            let origin = if i < extra.len() || path == user { Origin::User } else { Origin::Machine };
            SearchDir { path, origin }
        })
        .collect()
}

/// A package together with the lower priority packages it overrides.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The package that is used.
    pub package: Arc<Package>,
    /// Origins of packages with the same name that are overridden.
    pub shadowed: Vec<Origin>,
}

/// The discovered packages of one kind.
#[derive(Debug, Clone)]
pub struct Registry {
    kind: PackageKind,
    entries: BTreeMap<String, Entry>,
}

impl Registry {
    /// Only the built-in packages.
    #[must_use]
    pub fn builtin_only(kind: PackageKind) -> Self {
        Self::scan_with(kind, &[], builtin::of_kind(kind))
    }

    /// Scans the directories and adds the built-ins.
    #[must_use]
    pub fn scan(kind: PackageKind, dirs: &[SearchDir]) -> Self {
        Self::scan_with(kind, dirs, builtin::of_kind(kind))
    }

    fn scan_with(kind: PackageKind, dirs: &[SearchDir], builtins: &'static [BuiltinPackage]) -> Self {
        let mut entries: BTreeMap<String, Entry> = BTreeMap::new();
        let mut add = |pkg: Package| match entries.get_mut(&pkg.name) {
            Some(existing) => existing.shadowed.push(pkg.origin),
            None => {
                entries.insert(pkg.name.clone(), Entry { package: Arc::new(pkg), shadowed: Vec::new() });
            }
        };
        let mut seen_dirs: Vec<PathBuf> = Vec::new();
        for dir in dirs {
            // The same directory may appear twice (e.g. an extra directory equal to the user
            // directory); scanning it again would report every package as shadowing itself.
            let canonical = dir.path.canonicalize().unwrap_or_else(|_| dir.path.clone());
            if seen_dirs.contains(&canonical) {
                continue;
            }
            seen_dirs.push(canonical);
            for pkg_dir in package_dirs_in(&dir.path, kind) {
                add(Package::load_dir(kind, dir.origin, &pkg_dir));
            }
        }
        for b in builtins {
            add(Package::load_builtin(b));
        }
        for entry in entries.values() {
            if let Some(e) = &entry.package.error {
                tracing::warn!(kind = kind.as_str(), name = %entry.package.name, origin = entry.package.origin.as_str(), "invalid package: {e}");
            }
        }
        Self { kind, entries }
    }

    /// The kind of packages in this registry.
    #[must_use]
    pub const fn kind(&self) -> PackageKind {
        self.kind
    }

    /// The package with this name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Arc<Package>> {
        self.entries.get(name).map(|e| &e.package)
    }

    /// All entries sorted by name.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    /// JSON array for `ListWallpapers` / `ListEffects`. `in_use` returns where a package is
    /// currently shown (monitor indices, or `["rgb"]`).
    #[must_use]
    pub fn list_json(&self, in_use: impl Fn(&str) -> serde_json::Value) -> serde_json::Value {
        self.entries
            .values()
            .map(|e| {
                let mut v = e.package.to_json();
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("overrides".into(), serde_json::json!(e.shadowed));
                    obj.insert("in_use".into(), in_use(&e.package.name));
                }
                v
            })
            .collect()
    }
}

/// Sub directories of `dir` that contain a manifest of `kind`, sorted by name. Missing or
/// unreadable directories yield nothing.
fn package_dirs_in(dir: &Path, kind: PackageKind) -> Vec<PathBuf> {
    let read = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(dir = %dir.display(), "cannot read package directory: {e}");
            }
            return Vec::new();
        }
    };
    let mut out: Vec<PathBuf> = read
        .filter_map(Result::ok)
        .take(MAX_ENTRIES_PER_DIR)
        .map(|e| e.path())
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .filter(|p| p.is_dir() && p.join(kind.manifest_file()).is_file())
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::files::testutil::TempDir;

    const SHADER: &str = "float4 main(float4 p : SV_Position, float2 uv : TEXCOORD0) : SV_Target { return 1; }";

    fn write_pkg(tmp: &TempDir, base: &str, name: &str, manifest: &str) {
        tmp.write(&format!("{base}/{name}/wallpaper.toml"), manifest);
        tmp.write(&format!("{base}/{name}/shader.hlsl"), SHADER);
    }

    #[test]
    fn precedence_user_over_machine_over_builtin() {
        let tmp = TempDir::new("precedence");
        write_pkg(&tmp, "user", "aurora", "description = \"my aurora\"");
        write_pkg(&tmp, "machine", "aurora", "description = \"machine aurora\"");
        write_pkg(&tmp, "machine", "corp", "description = \"corporate\"");
        let dirs = vec![
            SearchDir { path: tmp.path().join("user"), origin: Origin::User },
            SearchDir { path: tmp.path().join("machine"), origin: Origin::Machine },
            SearchDir { path: tmp.path().join("missing"), origin: Origin::Machine },
        ];
        let reg = Registry::scan(PackageKind::Wallpaper, &dirs);
        let aurora = reg.entries().find(|e| e.package.name == "aurora").unwrap();
        assert_eq!(aurora.package.origin, Origin::User);
        assert_eq!(aurora.package.manifest.as_ref().unwrap().description, "my aurora");
        assert_eq!(aurora.shadowed, vec![Origin::Machine, Origin::Builtin]);
        assert_eq!(reg.get("corp").unwrap().origin, Origin::Machine);
        assert_eq!(reg.get("plasma").unwrap().origin, Origin::Builtin, "other built-ins stay available");
        let list = reg.list_json(|_| serde_json::json!([]));
        let first = &list.as_array().unwrap()[0];
        assert_eq!(first["name"], "aurora");
        assert_eq!(first["origin"], "user");
        assert_eq!(first["overrides"], serde_json::json!(["machine", "built-in"]));
    }

    #[test]
    fn invalid_packages_are_reported_not_fatal() {
        let tmp = TempDir::new("invalid");
        write_pkg(&tmp, "user", "broken", "unknown_key = 1");
        write_pkg(&tmp, "user", "Bad Name", "");
        write_pkg(&tmp, "user", "fine", "");
        tmp.write("user/not-a-package/readme.txt", "hi");
        tmp.write("user/.hidden/wallpaper.toml", "");
        tmp.write("user/stray-file.toml", "");
        let dirs = vec![SearchDir { path: tmp.path().join("user"), origin: Origin::User }];
        let reg = Registry::scan(PackageKind::Wallpaper, &dirs);
        assert!(reg.get("broken").unwrap().error.as_deref().unwrap().contains("unknown field"));
        assert!(reg.get("Bad Name").unwrap().error.is_some());
        assert!(reg.get("fine").unwrap().is_valid());
        assert!(reg.get("not-a-package").is_none());
        assert!(reg.get(".hidden").is_none());
        let list = reg.list_json(|_| serde_json::Value::Null);
        let broken = list.as_array().unwrap().iter().find(|p| p["name"] == "broken").unwrap();
        assert!(broken["error"].as_str().unwrap().contains("unknown field"));
    }

    #[test]
    fn an_invalid_override_still_wins() {
        // The author's broken copy must not silently fall back to the built-in: the error has
        // to be visible while they are editing it.
        let tmp = TempDir::new("override");
        write_pkg(&tmp, "user", "plasma", "fps = 0");
        let dirs = vec![SearchDir { path: tmp.path().join("user"), origin: Origin::User }];
        let reg = Registry::scan(PackageKind::Wallpaper, &dirs);
        let plasma = reg.get("plasma").unwrap();
        assert_eq!(plasma.origin, Origin::User);
        assert!(plasma.error.is_some());
    }

    #[test]
    fn duplicate_directories_are_scanned_once() {
        let tmp = TempDir::new("dupes");
        write_pkg(&tmp, "user", "mine", "");
        let d = SearchDir { path: tmp.path().join("user"), origin: Origin::User };
        let reg = Registry::scan(PackageKind::Wallpaper, &[d.clone(), d]);
        assert!(reg.entries().find(|e| e.package.name == "mine").unwrap().shadowed.is_empty());
    }

    #[test]
    fn effects_ignore_wallpaper_manifests() {
        let tmp = TempDir::new("kinds");
        write_pkg(&tmp, "effects", "wall-only", "");
        let dirs = vec![SearchDir { path: tmp.path().join("effects"), origin: Origin::User }];
        let reg = Registry::scan(PackageKind::Effect, &dirs);
        assert!(reg.get("wall-only").is_none());
        assert!(reg.get("rainbow").is_some());
    }

    #[test]
    fn standard_search_dirs() {
        let extra = vec![PathBuf::from("/extra/walls")];
        let dirs = search_dirs(PackageKind::Wallpaper, &extra);
        assert_eq!(dirs[0], SearchDir { path: extra[0].clone(), origin: Origin::User });
        assert_eq!(dirs[1].path, paths::config_dir().join("wallpapers"));
        assert_eq!(dirs[1].origin, Origin::User);
        assert!(dirs[2..].iter().all(|d| d.origin == Origin::Machine));
        let effects = search_dirs(PackageKind::Effect, &extra);
        assert_eq!(effects[0].path, paths::config_dir().join("effects"), "extra directories are for wallpapers");
    }
}
