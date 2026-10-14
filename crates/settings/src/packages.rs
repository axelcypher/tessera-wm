//! Wallpaper and RGB effect packages with their parameter declarations.
//!
//! The authoritative list comes from the FX service (`tesserac fx wallpapers`), which also knows
//! the built-in packages. When the service is not running, the package directories are scanned
//! and the manifests are read leniently (only for parameter hints; the service validates them).

use std::path::{Path, PathBuf};

use toml::{Table, Value};

/// Names of the packages built into `tessera-fx` (used when the service does not run).
pub const BUILTIN_WALLPAPERS: &[&str] = &["aurora", "gradient", "nebula", "plasma", "spectrum", "starfield", "waves"];
/// Names of the RGB effects built into `tessera-fx`.
pub const BUILTIN_EFFECTS: &[&str] = &["aurora", "breathing", "rainbow", "spectrum", "static", "wave"];

/// Type of a package parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamType {
    /// A decimal number.
    Float,
    /// An integer.
    Int,
    /// On/off.
    Bool,
    /// A colour (`"#rrggbb"`).
    Color,
    /// Two to four numbers.
    Vector(usize),
}

impl ParamType {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "float" => Self::Float,
            "int" => Self::Int,
            "bool" => Self::Bool,
            "color" => Self::Color,
            "vec2" => Self::Vector(2),
            "vec3" => Self::Vector(3),
            "vec4" => Self::Vector(4),
            _ => return None,
        })
    }
}

/// A parameter declared by a package.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamSpec {
    /// Identifier (the key in the configuration).
    pub id: String,
    /// Type.
    pub ty: ParamType,
    /// Default value.
    pub default: Option<Value>,
    /// Smallest value (numbers).
    pub min: Option<f64>,
    /// Largest value (numbers).
    pub max: Option<f64>,
    /// Step hint.
    pub step: Option<f64>,
    /// Label.
    pub label: String,
    /// Description.
    pub description: String,
}

/// An installed package.
#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    /// Name (folder name).
    pub name: String,
    /// One line description.
    pub description: String,
    /// Declared parameters.
    pub params: Vec<ParamSpec>,
    /// Why the package cannot be used.
    pub error: Option<String>,
}

/// The known packages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Packages {
    /// Wallpapers.
    pub wallpapers: Vec<Package>,
    /// RGB effects.
    pub effects: Vec<Package>,
    /// The lists come from the running FX service (otherwise from a directory scan).
    pub from_service: bool,
}

impl Packages {
    /// Fallback lists with only the built-in names.
    #[must_use]
    pub fn builtin() -> Self {
        let named = |names: &[&str]| {
            names
                .iter()
                .map(|n| Package { name: (*n).to_owned(), description: String::new(), params: Vec::new(), error: None })
                .collect()
        };
        Self { wallpapers: named(BUILTIN_WALLPAPERS), effects: named(BUILTIN_EFFECTS), from_service: false }
    }

    /// Looks up a wallpaper.
    #[must_use]
    pub fn wallpaper(&self, name: &str) -> Option<&Package> {
        self.wallpapers.iter().find(|p| p.name == name)
    }

    /// Looks up an effect.
    #[must_use]
    pub fn effect(&self, name: &str) -> Option<&Package> {
        self.effects.iter().find(|p| p.name == name)
    }
}

fn number(v: Option<&serde_json::Value>) -> Option<f64> {
    v.and_then(serde_json::Value::as_f64)
}

/// Parses the JSON array of `ListWallpapers` / `ListEffects`.
#[must_use]
pub fn from_service_json(v: &serde_json::Value) -> Vec<Package> {
    let mut out: Vec<Package> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let name = p.get("name")?.as_str()?.to_owned();
            let params = p
                .get("params")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    Some(ParamSpec {
                        id: s.get("id")?.as_str()?.to_owned(),
                        ty: ParamType::parse(s.get("type")?.as_str()?)?,
                        default: s.get("default").and_then(crate::value::from_json),
                        // Vector bounds may be lists; only scalar bounds are used as hints.
                        min: number(s.get("min")),
                        max: number(s.get("max")),
                        step: number(s.get("step")),
                        label: s.get("label").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
                        description: s
                            .get("description")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                    })
                })
                .collect();
            Some(Package {
                name,
                description: p.get("description").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
                params,
                error: p.get("error").and_then(serde_json::Value::as_str).map(str::to_owned),
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Reads the parameter declarations of a manifest (`wallpaper.toml` / `effect.toml`).
#[must_use]
pub fn from_manifest(name: &str, text: &str) -> Package {
    let table: Table = match toml::from_str(text) {
        Ok(t) => t,
        Err(e) => {
            return Package {
                name: name.to_owned(),
                description: String::new(),
                params: Vec::new(),
                error: Some(e.message().to_owned()),
            };
        }
    };
    let f = |t: &Table, k: &str| t.get(k).and_then(crate::value::as_f64);
    let s = |t: &Table, k: &str| t.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let params = table
        .get("params")
        .and_then(Value::as_table)
        .into_iter()
        .flatten()
        .filter_map(|(id, spec)| {
            let spec = spec.as_table()?;
            Some(ParamSpec {
                id: id.clone(),
                ty: ParamType::parse(spec.get("type")?.as_str()?)?,
                default: spec.get("default").cloned(),
                min: f(spec, "min"),
                max: f(spec, "max"),
                step: f(spec, "step"),
                label: s(spec, "label"),
                description: s(spec, "description"),
            })
        })
        .collect();
    Package { name: name.to_owned(), description: s(&table, "description"), params, error: None }
}

/// Scans package directories (highest priority first) for manifests named `manifest`.
#[must_use]
pub fn scan(dirs: &[PathBuf], manifest: &str, builtin: &[&str]) -> Vec<Package> {
    let mut out: Vec<Package> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut found: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).take(1000).collect();
        found.sort();
        for path in found {
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
            if name.starts_with('.') || out.iter().any(|p| p.name == name) {
                continue;
            }
            let file: &Path = &path.join(manifest);
            if let Ok(text) = std::fs::read_to_string(file) {
                out.push(from_manifest(&name, &text));
            }
        }
    }
    for b in builtin {
        if !out.iter().any(|p| p.name == *b) {
            out.push(Package { name: (*b).to_owned(), description: String::new(), params: Vec::new(), error: None });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_json() {
        let v = serde_json::json!([
            { "name": "plasma", "description": "Plasma", "params": [
                { "id": "speed", "type": "float", "default": 1.0, "min": 0.0, "max": 4.0, "step": 0.05, "label": "Speed" },
                { "id": "tint", "type": "color", "default": "#ff8800" },
                { "id": "odd", "type": "matrix", "default": 1 }
            ]},
            { "name": "aurora", "params": [], "error": null },
            { "description": "no name" }
        ]);
        let p = from_service_json(&v);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].name, "aurora", "sorted");
        let plasma = &p[1];
        assert_eq!(plasma.params.len(), 2, "unknown types are skipped");
        assert_eq!(plasma.params[0].ty, ParamType::Float);
        assert_eq!(plasma.params[0].max, Some(4.0));
        assert_eq!(plasma.params[1].default, Some(Value::String("#ff8800".into())));
    }

    #[test]
    fn manifests_and_scan() {
        let pkg = from_manifest(
            "hello",
            "description = \"Hi\"\n[params.speed]\ntype = \"float\"\ndefault = 1.0\nmin = 0\nmax = 2\n[params.color]\ntype = \"color\"\ndefault = \"#fff\"\n",
        );
        assert_eq!(pkg.description, "Hi");
        assert_eq!(pkg.params.len(), 2);
        assert_eq!(pkg.params[0].id, "speed", "declaration order is kept");
        assert!(from_manifest("bad", "[params").error.is_some());

        let dir = std::env::temp_dir().join(format!("tessera-settings-packages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mine")).unwrap();
        std::fs::create_dir_all(dir.join("aurora")).unwrap();
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        std::fs::write(dir.join("mine/wallpaper.toml"), "[params.x]\ntype = \"int\"\ndefault = 3\n").unwrap();
        std::fs::write(dir.join("aurora/wallpaper.toml"), "description = \"my aurora\"\n").unwrap();
        let found = scan(&[dir.clone(), dir.join("missing")], "wallpaper.toml", BUILTIN_WALLPAPERS);
        let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"mine") && names.contains(&"plasma") && !names.contains(&"empty"), "{names:?}");
        assert_eq!(found.iter().find(|p| p.name == "aurora").unwrap().description, "my aurora", "user package wins");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Packages::builtin().wallpapers.len(), BUILTIN_WALLPAPERS.len());
    }
}
