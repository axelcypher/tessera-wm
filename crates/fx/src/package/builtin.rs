//! Packages embedded in the binary (`crates/fx/assets/{wallpapers,effects}/<name>/`), so that
//! Tessera works without installed files. A user package with the same name overrides them.

use super::manifest::PackageKind;

/// An embedded package.
#[derive(Debug)]
pub struct BuiltinPackage {
    /// Wallpaper or effect.
    pub kind: PackageKind,
    /// Package name.
    pub name: &'static str,
    /// Manifest text.
    pub manifest: &'static str,
    /// Embedded files by relative path.
    pub files: &'static [(&'static str, &'static str)],
}

impl BuiltinPackage {
    /// Content of an embedded file.
    #[must_use]
    pub fn file(&self, path: &str) -> Option<&'static str> {
        self.files.iter().find(|(p, _)| *p == path).map(|(_, text)| *text)
    }
}

macro_rules! builtin {
    ($kind:expr, $dir:literal, $name:literal, $manifest:literal) => {
        BuiltinPackage {
            kind: $kind,
            name: $name,
            manifest: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/", $dir, "/", $name, "/", $manifest)),
            files: &[(
                "shader.hlsl",
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/", $dir, "/", $name, "/shader.hlsl")),
            )],
        }
    };
}

macro_rules! wallpaper {
    ($name:literal) => {
        builtin!(PackageKind::Wallpaper, "wallpapers", $name, "wallpaper.toml")
    };
}

macro_rules! effect {
    ($name:literal) => {
        builtin!(PackageKind::Effect, "effects", $name, "effect.toml")
    };
}

/// Built-in wallpapers.
pub static WALLPAPERS: &[BuiltinPackage] = &[
    wallpaper!("aurora"),
    wallpaper!("plasma"),
    wallpaper!("waves"),
    wallpaper!("starfield"),
    wallpaper!("gradient"),
    wallpaper!("spectrum"),
    wallpaper!("nebula"),
];

/// Built-in RGB effects.
pub static EFFECTS: &[BuiltinPackage] = &[
    effect!("rainbow"),
    effect!("breathing"),
    effect!("static"),
    effect!("wave"),
    effect!("spectrum"),
    effect!("aurora"),
];

/// The built-ins of a kind.
#[must_use]
pub fn of_kind(kind: PackageKind) -> &'static [BuiltinPackage] {
    match kind {
        PackageKind::Wallpaper => WALLPAPERS,
        PackageKind::Effect => EFFECTS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::Package;

    #[test]
    fn the_configuration_knows_the_builtin_wallpapers() {
        let mut names: Vec<&str> = WALLPAPERS.iter().map(|b| b.name).collect();
        names.sort_unstable();
        assert_eq!(names, tessera_config::fx::BUILTIN_WALLPAPERS, "update tessera_config::fx::BUILTIN_WALLPAPERS");
    }

    #[test]
    fn every_builtin_is_valid_and_assembles() {
        for b in WALLPAPERS.iter().chain(EFFECTS) {
            let pkg = Package::load_builtin(b);
            assert!(pkg.is_valid(), "{} ({:?}): {:?}", b.name, b.kind, pkg.error);
            let m = pkg.manifest.as_ref().unwrap();
            assert_eq!(m.name, b.name);
            assert!(!m.description.is_empty(), "{} needs a description", b.name);
            let program = pkg.program();
            let src = program.source.as_ref().unwrap_or_else(|e| panic!("{}: {e}", b.name));
            assert!(src.text.contains("float4 main("), "{} must define main", b.name);
            assert!(src.text.contains("SV_Target"), "{}", b.name);
            // Every declared parameter is used by the shader.
            let user = b.file(&m.entry).unwrap();
            for p in &m.params {
                assert!(user.contains(&p.id), "{}: parameter {} is never used", b.name, p.id);
            }
            if user.contains("audio_") {
                assert!(m.audio, "{} reads audio inputs but does not set audio = true", b.name);
            }
            if user.contains("mouse") {
                assert!(m.mouse, "{} reads the mouse but does not set mouse = true", b.name);
            }
        }
    }

    /// Writes every assembled built-in (exactly as it is handed to `D3DCompile`) plus the
    /// internal shaders to `$TESSERA_FX_DUMP_SHADERS`, for validation with an external
    /// compiler (`dxc -T ps_6_0 -E main`, see docs/wallpapers.md). A no-op otherwise.
    #[test]
    fn dump_assembled_sources() {
        let Some(dir) = std::env::var_os("TESSERA_FX_DUMP_SHADERS") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for b in WALLPAPERS.iter().chain(EFFECTS) {
            let program = Package::load_builtin(b).program();
            let name = format!("{}-{}.hlsl", b.kind.as_str(), b.name);
            std::fs::write(dir.join(name), &program.source.unwrap().text).unwrap();
        }
        std::fs::write(dir.join("internal-fullscreen-vs.hlsl"), crate::shader::FULLSCREEN_VS).unwrap();
        std::fs::write(dir.join("internal-blit-ps.hlsl"), crate::shader::BLIT_PS).unwrap();
        std::fs::write(dir.join("internal-downsample-ps.hlsl"), crate::shader::DOWNSAMPLE_PS).unwrap();
        std::fs::write(dir.join("internal-capture-ps.hlsl"), crate::shader::CAPTURE_PS).unwrap();
        std::fs::write(dir.join("internal-trace-vs.hlsl"), crate::shader::TRACE_VS).unwrap();
        std::fs::write(dir.join("internal-trace-ps.hlsl"), crate::shader::TRACE_PS).unwrap();
        std::fs::write(dir.join("internal-trace-composite-ps.hlsl"), crate::shader::TRACE_COMPOSITE_PS).unwrap();
        std::fs::write(dir.join("internal-text-ps.hlsl"), crate::shader::TEXT_PS).unwrap();
        std::fs::write(dir.join("internal-text-moved-ps.hlsl"), crate::shader::TEXT_MOVED_PS).unwrap();
    }

    #[test]
    fn defaults_exist() {
        let config = tessera_config::Config::default();
        assert!(WALLPAPERS.iter().any(|b| b.name == config.wallpaper.default));
        assert!(EFFECTS.iter().any(|b| b.name == config.rgb.effect));
        assert_eq!(WALLPAPERS.len(), 7);
        assert_eq!(EFFECTS.len(), 6);
    }
}
