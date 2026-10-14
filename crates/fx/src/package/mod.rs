//! Wallpaper and effect packages: the manifest format, discovery, parameter handling and the
//! compiled-ready [`Program`] handed to the renderer.
//!
//! A package is a directory `<name>/` containing `wallpaper.toml` (or `effect.toml`), an HLSL
//! pixel shader (`shader.hlsl` by default) and optional PNG/JPEG textures. See
//! `docs/wallpapers.md` for the author's reference.

pub mod builtin;
pub mod files;
pub mod manifest;
pub mod params;
pub mod registry;

use std::path::{Path, PathBuf};

use serde::Serialize;

pub use manifest::{Manifest, PackageKind, ParamSpec, ParamType};
pub use registry::{Registry, SearchDir};

use crate::shader::{AssembledSource, Fnv1a, assemble};
use builtin::BuiltinPackage;

/// Where a package was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Origin {
    /// Embedded in the `tessera-fx` binary.
    #[serde(rename = "built-in")]
    Builtin,
    /// The user's configuration directory or a directory listed in `wallpaper.directories`.
    #[serde(rename = "user")]
    User,
    /// The machine wide directory (`%ProgramData%\Tessera`) or the installation directory.
    #[serde(rename = "machine")]
    Machine,
}

impl Origin {
    /// Name as shown to users.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "built-in",
            Self::User => "user",
            Self::Machine => "machine",
        }
    }
}

/// A discovered package. Invalid packages are kept (with [`Package::error`]) so that they can
/// be reported instead of silently disappearing.
#[derive(Debug, Clone)]
pub struct Package {
    /// Package name (the directory name).
    pub name: String,
    /// Wallpaper or effect.
    pub kind: PackageKind,
    /// Where it was found.
    pub origin: Origin,
    /// The package directory (`None` for built-ins).
    pub dir: Option<PathBuf>,
    /// The manifest, if it is valid.
    pub manifest: Option<Manifest>,
    /// Why the package cannot be used.
    pub error: Option<String>,
    builtin: Option<&'static BuiltinPackage>,
}

/// A texture of a [`Program`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureRef {
    /// Slot (`t0`..`t3`).
    pub slot: u32,
    /// Absolute path of the image.
    pub path: PathBuf,
}

/// Everything the renderer needs to show a package: the assembled source (or why there is
/// none), textures and the manifest flags. Immutable; a changed package yields a new program
/// with a different [`Program::hash`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Wallpaper or effect.
    pub kind: PackageKind,
    /// Package name.
    pub name: String,
    /// Where the package was found (`None` if no package of this name exists).
    pub origin: Option<Origin>,
    /// The source to compile, or the reason the package cannot be shown (the renderer then
    /// draws the fallback colour).
    pub source: Result<AssembledSource, String>,
    /// Textures by slot.
    pub textures: Vec<TextureRef>,
    /// Frame rate cap from the manifest.
    pub fps: Option<u32>,
    /// The shader uses the audio inputs.
    pub audio: bool,
    /// The shader uses the mouse position.
    pub mouse: bool,
    /// Identity of the program (source, textures and their modification times).
    pub hash: u64,
}

impl Program {
    /// A program for a package that cannot be found: the renderer shows the fallback colour
    /// and the reason is reported.
    #[must_use]
    pub fn unavailable(kind: PackageKind, name: &str, reason: String) -> Self {
        let hash = Fnv1a::default()
            .field(kind.as_str().as_bytes())
            .field(name.as_bytes())
            .field(b"unavailable")
            .field(reason.as_bytes())
            .finish();
        Self {
            kind,
            name: name.to_owned(),
            origin: None,
            source: Err(reason),
            textures: Vec::new(),
            fps: None,
            audio: false,
            mouse: false,
            hash,
        }
    }

    /// Why the program cannot run, if it cannot.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.source.as_ref().err().map(String::as_str)
    }
}

impl Package {
    /// Loads and validates the package in `dir` (its name is the directory name).
    #[must_use]
    pub fn load_dir(kind: PackageKind, origin: Origin, dir: &Path) -> Self {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut package =
            Self { name: name.clone(), kind, origin, dir: Some(dir.to_path_buf()), manifest: None, error: None, builtin: None };
        let manifest_path = dir.join(kind.manifest_file());
        let text = match files::read_text(&manifest_path, files::MAX_MANIFEST_SIZE) {
            Ok(t) => t,
            Err(e) => {
                package.error = Some(e);
                return package;
            }
        };
        let manifest = match manifest::parse_manifest(&text, &name) {
            Ok(m) => m,
            Err(errors) => {
                package.error = Some(format!("{}: {}", kind.manifest_file(), errors.join("; ")));
                return package;
            }
        };
        let mut errors = Vec::new();
        if let Err(e) = files::resolve_in_package(dir, &manifest.entry) {
            errors.push(format!("entry: {e}"));
        }
        for t in &manifest.textures {
            if let Err(e) = files::resolve_in_package(dir, &t.path) {
                errors.push(format!("textures.t{}: {e}", t.slot));
            }
        }
        if errors.is_empty() {
            package.manifest = Some(manifest);
        } else {
            package.error = Some(errors.join("; "));
            package.manifest = Some(manifest);
        }
        package
    }

    /// Loads an embedded package.
    #[must_use]
    pub fn load_builtin(builtin: &'static BuiltinPackage) -> Self {
        let mut package = Self {
            name: builtin.name.to_owned(),
            kind: builtin.kind,
            origin: Origin::Builtin,
            dir: None,
            manifest: None,
            error: None,
            builtin: Some(builtin),
        };
        match manifest::parse_manifest(builtin.manifest, builtin.name) {
            Ok(m) if builtin.file(&m.entry).is_some() && m.textures.is_empty() => package.manifest = Some(m),
            Ok(_) => package.error = Some("built-in package is incomplete".into()),
            Err(e) => package.error = Some(e.join("; ")),
        }
        package
    }

    /// Whether the package can be shown.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.error.is_none() && self.manifest.is_some()
    }

    fn read_entry(&self, manifest: &Manifest) -> Result<String, String> {
        if let Some(b) = self.builtin {
            return b.file(&manifest.entry).map(str::to_owned).ok_or_else(|| "built-in shader missing".to_owned());
        }
        let dir = self.dir.as_deref().ok_or("package has no directory")?;
        let path = files::resolve_in_package(dir, &manifest.entry)?;
        files::read_text(&path, files::MAX_SHADER_SIZE)
    }

    /// Reads the shader and builds the program. Problems are stored in [`Program::source`]
    /// rather than returned, because an invalid package still occupies its monitor (with the
    /// fallback colour) and must be reported.
    #[must_use]
    pub fn program(&self) -> Program {
        let mut hash = Fnv1a::default();
        hash.field(self.kind.as_str().as_bytes()).field(self.name.as_bytes()).field(self.origin.as_str().as_bytes());
        let mut textures = Vec::new();
        let source = match (&self.manifest, &self.error) {
            (Some(m), None) => self.read_entry(m).map(|user| assemble(&m.params, &m.entry, &user)),
            (_, Some(e)) => Err(e.clone()),
            (None, None) => Err("package has no manifest".to_owned()),
        };
        let source = source.and_then(|s| {
            let (Some(m), Some(dir)) = (&self.manifest, &self.dir) else { return Ok(s) };
            for t in &m.textures {
                let path = files::resolve_in_package(dir, &t.path).map_err(|e| format!("textures.t{}: {e}", t.slot))?;
                hash.field(&t.slot.to_le_bytes()).field(path.to_string_lossy().as_bytes());
                hash.field(&files::fingerprint(&path).to_le_bytes());
                textures.push(TextureRef { slot: t.slot, path });
            }
            Ok(s)
        });
        match &source {
            Ok(s) => hash.field(b"ok").field(s.text.as_bytes()),
            Err(e) => hash.field(b"err").field(e.as_bytes()),
        };
        let m = self.manifest.as_ref();
        Program {
            kind: self.kind,
            name: self.name.clone(),
            origin: Some(self.origin),
            source,
            textures,
            fps: m.and_then(|m| m.fps),
            audio: m.is_some_and(|m| m.audio),
            mouse: m.is_some_and(|m| m.mouse),
            hash: hash.finish(),
        }
    }

    /// Files whose modification should trigger a hot reload (empty for built-ins).
    #[must_use]
    pub fn watch_files(&self) -> Vec<PathBuf> {
        let Some(dir) = &self.dir else { return Vec::new() };
        let mut out = vec![dir.join(self.kind.manifest_file())];
        if let Some(m) = &self.manifest {
            for rel in std::iter::once(&m.entry).chain(m.textures.iter().map(|t| &t.path)) {
                let mut p = dir.clone();
                p.extend(rel.split('/'));
                out.push(p);
            }
        }
        out
    }

    /// The package as listed by `ListWallpapers` / `ListEffects`.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        let m = self.manifest.as_ref();
        serde_json::json!({
            "name": self.name,
            "description": m.map(|m| m.description.as_str()).unwrap_or_default(),
            "author": m.map(|m| m.author.as_str()).unwrap_or_default(),
            "version": m.map(|m| m.version.as_str()).unwrap_or_default(),
            "origin": self.origin,
            "path": self.dir.as_ref().map(|d| d.display().to_string()),
            "audio": m.is_some_and(|m| m.audio),
            "mouse": m.is_some_and(|m| m.mouse),
            "fps": m.and_then(|m| m.fps),
            "params": m.map(|m| m.params.iter().map(ParamSpec::to_json).collect::<Vec<_>>()).unwrap_or_default(),
            "error": self.error,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::files::testutil::TempDir;
    use super::*;

    #[test]
    fn program_of_a_directory_package() {
        let tmp = TempDir::new("program");
        tmp.write("demo/wallpaper.toml", "[params.speed]\ntype = \"float\"\ndefault = 1\n");
        tmp.write("demo/shader.hlsl", "float4 main(float4 p : SV_Position, float2 uv : TEXCOORD0) : SV_Target { return speed; }");
        let pkg = Package::load_dir(PackageKind::Wallpaper, Origin::User, &tmp.path().join("demo"));
        assert!(pkg.is_valid(), "{:?}", pkg.error);
        let program = pkg.program();
        let src = program.source.as_ref().unwrap();
        assert!(src.text.contains("#define speed params[0].x"));
        assert!(src.text.contains("return speed;"));
        assert_eq!(pkg.watch_files().len(), 2);

        // Editing the shader changes the identity; an identical re-read does not.
        assert_eq!(pkg.program().hash, program.hash);
        tmp.write("demo/shader.hlsl", "// changed");
        assert_ne!(pkg.program().hash, program.hash);
    }

    #[test]
    fn missing_shader_is_an_error() {
        let tmp = TempDir::new("noshader");
        tmp.write("demo/wallpaper.toml", "entry = \"missing.hlsl\"");
        let pkg = Package::load_dir(PackageKind::Wallpaper, Origin::User, &tmp.path().join("demo"));
        assert!(!pkg.is_valid());
        assert!(pkg.error.as_deref().unwrap().contains("missing.hlsl"));
        assert!(pkg.program().source.is_err());
        assert_eq!(pkg.to_json()["error"].as_str().map(|s| s.contains("entry")), Some(true));
    }

    #[test]
    fn textures_must_exist() {
        let tmp = TempDir::new("tex");
        tmp.write("demo/effect.toml", "[textures.t1]\npath = \"noise.png\"");
        tmp.write("demo/shader.hlsl", "x");
        let pkg = Package::load_dir(PackageKind::Effect, Origin::User, &tmp.path().join("demo"));
        assert!(pkg.error.as_deref().unwrap().contains("textures.t1"));
        tmp.write("demo/noise.png", "not really a png");
        let pkg = Package::load_dir(PackageKind::Effect, Origin::User, &tmp.path().join("demo"));
        assert!(pkg.is_valid());
        let program = pkg.program();
        assert_eq!(program.textures.len(), 1);
        assert_eq!(program.textures[0].slot, 1);
        assert_eq!(pkg.watch_files().len(), 3);
    }
}
