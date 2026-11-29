//! # tessera-build
//!
//! Used by the build scripts (`build.rs`) of the five Tessera programs. [`windows_resource`]
//! embeds a Windows version resource and the Tessera icon into the executable, so that Explorer
//! (Properties → Details), software inventories and AppLocker/WDAC file rules see the product,
//! its version and the manufacturer:
//!
//! | Field | Value |
//! |---|---|
//! | `ProductName` | `Tessera` |
//! | `FileDescription` | what the program is, e.g. `Tessera window manager` |
//! | `CompanyName` | `Tessera contributors` (the manufacturer of the MSI) |
//! | `LegalCopyright` | [`COPYRIGHT`] |
//! | `ProductVersion` | the workspace version of `Cargo.toml`, prerelease label included |
//! | `FileVersion` | `major.minor.patch.build` (numeric, also the binary `FILEVERSION`) |
//! | `OriginalFilename`, `InternalName` | the file name of the program |
//!
//! `build` is the environment variable `TESSERA_BUILD_NUMBER` (the workflows pass the build
//! number, the commit count of docs/releasing.md, which is also the fourth field of the MSI
//! version), otherwise 0. A prerelease (`0.2.0-rc.1`) has the `VS_FF_PRERELEASE` flag.
//!
//! The resource script is written here and compiled with `rc.exe` of the Windows SDK (MSVC
//! targets; the MSVC toolchain needs the SDK anyway) or `windres` (GNU targets); the result is
//! linked into the program only (`cargo:rustc-link-arg-bin`). There is deliberately no
//! third-party crate for this: as a dependency of a workspace crate it would be listed in
//! `THIRD-PARTY-NOTICES.html` although nothing of it ends up in the programs.
//!
//! On other targets than Windows nothing happens. Building for an MSVC target on Windows (the
//! release builds) fails when the resource cannot be compiled; elsewhere (the GNU targets, which
//! are only used to check the Windows code, or cross builds) a missing resource compiler is a
//! warning.

#![allow(clippy::print_stdout, reason = "cargo reads the instructions of build scripts from their standard output")]

use std::env;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The product name.
pub const PRODUCT: &str = "Tessera";
/// The manufacturer, as in the MSI (`packaging/wix/Tessera.wxs`).
pub const COMPANY: &str = "Tessera contributors";
/// The copyright notice (the license is in LICENSE).
pub const COPYRIGHT: &str = "Copyright (c) Tessera contributors. MIT License.";
/// The environment variable with the build number (the fourth version field).
pub const BUILD_NUMBER_VAR: &str = "TESSERA_BUILD_NUMBER";
/// The environment variable that names the resource compiler (`rc.exe` or `windres`) to use.
pub const RC_VAR: &str = "TESSERA_RC";

/// `VS_FF_PRERELEASE` of `VS_FIXEDFILEINFO::dwFileFlags`.
const VS_FF_PRERELEASE: u32 = 0x2;

/// The four numeric fields of a Windows file version: `major.minor.patch` of the Cargo version
/// (`0.2.0-rc.1` → 0, 2, 0) and the build number (`None`: 0; larger numbers wrap at 65536; the
/// workflows refuse such numbers before they build).
///
/// # Errors
///
/// When the version is not `major.minor.patch` with fields up to 65535, or the build number is
/// not a number.
pub fn file_version(version: &str, build: Option<&str>) -> Result<[u16; 4], String> {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let fields: Vec<&str> = core.split('.').collect();
    let [major, minor, patch] = fields.as_slice() else {
        return Err(format!("version {version} is not major.minor.patch"));
    };
    let field = |s: &str| s.parse::<u16>().map_err(|_| format!("version {version}: {s} is not a number up to 65535"));
    let build = match build.map(str::trim) {
        None | Some("") => 0,
        Some(b) => {
            let n = b.parse::<u64>().map_err(|_| format!("{BUILD_NUMBER_VAR}={b} is not a number"))?;
            u16::try_from(n % 65_536).unwrap_or_default()
        }
    };
    Ok([field(major)?, field(minor)?, field(patch)?, build])
}

/// The four fields as text (`0.2.0.57`).
#[must_use]
pub fn dotted(fields: [u16; 4]) -> String {
    fields.map(|f| f.to_string()).join(".")
}

/// Whether the Cargo version is a prerelease (`0.2.0-rc.1`; build metadata after `+` is not).
#[must_use]
pub fn is_prerelease(version: &str) -> bool {
    version.split('+').next().is_some_and(|v| v.contains('-'))
}

/// A string in a resource script: quotes are doubled, backslashes and control characters are
/// escaped as in C.
#[must_use]
pub fn rc_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\"\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What goes into the resource of one program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    /// The name of the executable without `.exe` (and of its `[[bin]]` target).
    pub binary: String,
    /// What the program is (`FileDescription`).
    pub description: String,
    /// The Cargo version (`ProductVersion`).
    pub version: String,
    /// The numeric file version.
    pub fields: [u16; 4],
    /// The icon file.
    pub icon: PathBuf,
}

/// The resource script (UTF-8) with the version resource and the icon.
#[must_use]
pub fn resource_script(res: &Resource) -> String {
    let [a, b, c, d] = res.fields;
    let flags = if is_prerelease(&res.version) { VS_FF_PRERELEASE } else { 0 };
    let strings = [
        ("CompanyName", COMPANY.to_owned()),
        ("FileDescription", res.description.clone()),
        ("FileVersion", dotted(res.fields)),
        ("InternalName", res.binary.clone()),
        ("LegalCopyright", COPYRIGHT.to_owned()),
        ("OriginalFilename", format!("{}.exe", res.binary)),
        ("ProductName", PRODUCT.to_owned()),
        ("ProductVersion", res.version.clone()),
    ];
    let mut s = String::new();
    // Writing to a String cannot fail.
    let _ = writeln!(s, "#pragma code_page(65001)");
    // The application icon: the lowest icon id is the one Explorer shows.
    let _ = writeln!(s, "1 ICON {}", rc_string(&res.icon.to_string_lossy()));
    let _ = writeln!(s, "1 VERSIONINFO");
    let _ = writeln!(s, "FILEVERSION {a},{b},{c},{d}");
    let _ = writeln!(s, "PRODUCTVERSION {a},{b},{c},{d}");
    let _ = writeln!(s, "FILEFLAGSMASK 0x3F");
    let _ = writeln!(s, "FILEFLAGS {flags:#x}");
    // VOS_NT_WINDOWS32, VFT_APP.
    let _ = writeln!(s, "FILEOS 0x40004");
    let _ = writeln!(s, "FILETYPE 0x1");
    let _ = writeln!(s, "FILESUBTYPE 0x0");
    let _ = writeln!(s, "BEGIN");
    let _ = writeln!(s, "  BLOCK \"StringFileInfo\"");
    let _ = writeln!(s, "  BEGIN");
    // Language neutral, Unicode (code page 1200).
    let _ = writeln!(s, "    BLOCK \"000004b0\"");
    let _ = writeln!(s, "    BEGIN");
    for (name, value) in strings {
        let _ = writeln!(s, "      VALUE {}, {}", rc_string(name), rc_string(&value));
    }
    let _ = writeln!(s, "    END");
    let _ = writeln!(s, "  END");
    let _ = writeln!(s, "  BLOCK \"VarFileInfo\"");
    let _ = writeln!(s, "  BEGIN");
    let _ = writeln!(s, "    VALUE \"Translation\", 0x0, 1200");
    let _ = writeln!(s, "  END");
    let _ = writeln!(s, "END");
    s
}

/// Parses an SDK version directory name such as `10.0.26100.0`.
fn sdk_version(name: &str) -> Option<Vec<u32>> {
    name.split('.').map(|p| p.parse().ok()).collect()
}

/// `rc.exe` of the newest Windows SDK below `kits` (`…\Windows Kits\10`) for the host
/// architecture `arch` (`x64`, `x86`, `arm64`).
#[must_use]
pub fn newest_rc(kits: &Path, arch: &str) -> Option<PathBuf> {
    let bin = kits.join("bin");
    let mut versions: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(&bin)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| sdk_version(&e.file_name().to_string_lossy()).map(|v| (v, e.path())))
        .collect();
    versions.sort();
    versions.into_iter().rev().map(|(_, dir)| dir.join(arch).join("rc.exe")).find(|rc| rc.is_file())
}

/// The root of the installed Windows 10/11 SDKs, from the registry (read with `reg query`, as
/// the build script has no Windows bindings), else the default location.
fn kits_root() -> Option<PathBuf> {
    let output = Command::new("reg")
        .args(["query", r"HKLM\SOFTWARE\Microsoft\Windows Kits\Installed Roots", "/v", "KitsRoot10", "/reg:32"])
        .output()
        .ok()
        .filter(|o| o.status.success());
    let from_registry = output.and_then(|o| {
        String::from_utf8_lossy(&o.stdout).lines().find_map(|line| {
            let (name, root) = line.split_once("REG_SZ")?;
            (name.trim() == "KitsRoot10").then(|| PathBuf::from(root.trim()))
        })
    });
    from_registry.or_else(|| env::var_os("ProgramFiles(x86)").map(|p| PathBuf::from(p).join("Windows Kits").join("10")))
}

/// The SDK tool directories to look in on a host architecture, best first. An ARM64 host also
/// runs the x64 tools (emulated), which are there when the ARM64 ones were not installed.
#[must_use]
pub fn rc_archs(host: &str) -> &'static [&'static str] {
    match host {
        "arm64" => &["arm64", "x64"],
        "x86" => &["x86"],
        _ => &["x64"],
    }
}

/// Finds `rc.exe`: [`RC_VAR`], the SDK of a developer prompt (`WindowsSdkVerBinPath`), the
/// newest installed SDK; for each architecture of [`rc_archs`] in turn.
fn find_rc(host: &str) -> Option<PathBuf> {
    if let Some(rc) = env::var_os(RC_VAR) {
        return Some(PathBuf::from(rc));
    }
    let archs = rc_archs(host);
    if let Some(bin) = env::var_os("WindowsSdkVerBinPath") {
        let bin = PathBuf::from(bin);
        if let Some(rc) = archs.iter().map(|arch| bin.join(arch).join("rc.exe")).find(|rc| rc.is_file()) {
            return Some(rc);
        }
    }
    let kits = kits_root()?;
    archs.iter().find_map(|arch| newest_rc(&kits, arch))
}

/// The SDK directory of the host architecture.
fn host_arch() -> &'static str {
    match env::var("HOST").unwrap_or_default().split('-').next() {
        Some("aarch64") => "arm64",
        Some("i686" | "i586") => "x86",
        _ => "x64",
    }
}

/// A command line for messages: paths as they are written (the `Debug` format of [`Command`]
/// doubles every backslash), arguments with spaces in quotes.
fn describe(command: &Command) -> String {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|a| {
            let a = a.to_string_lossy();
            if a.contains(' ') { format!("\"{a}\"") } else { a.into_owned() }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn run(command: &mut Command) -> Result<(), String> {
    let output = command.output().map_err(|e| format!("cannot run {}: {e}", describe(command)))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} failed ({}): {}{}",
            describe(command),
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

/// A canonical Windows path without the `\\?\` prefix, which `rc.exe` does not understand:
/// `\\?\C:\…` becomes `C:\…` and `\\?\UNC\server\share\…` (a network share, also a mapped
/// network drive, which `canonicalize` resolves to it) becomes `\\server\share\…`. Other paths
/// are returned as they are.
#[must_use]
pub fn without_verbatim_prefix(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

/// Compiles `script` and returns the file to link (a `.res` for link.exe, a COFF object for the
/// GNU linker).
fn compile(script: &Path, out_dir: &Path, binary: &str, msvc: bool) -> Result<PathBuf, String> {
    if msvc {
        let rc = find_rc(host_arch()).ok_or_else(|| format!("rc.exe of the Windows SDK not found (set {RC_VAR})"))?;
        let res = out_dir.join(format!("{binary}.res"));
        run(Command::new(&rc).arg("/nologo").arg("/fo").arg(&res).arg(script))?;
        Ok(res)
    } else {
        let windres = env::var_os(RC_VAR).map_or_else(
            || {
                let target = env::var("TARGET").unwrap_or_default();
                let host = env::var("HOST").unwrap_or_default();
                // Cross builds use the MinGW tool of the target.
                if host == target { "windres".into() } else { format!("{}-w64-mingw32-windres", target_arch(&target)) }
            },
            |p| p.to_string_lossy().into_owned(),
        );
        let obj = out_dir.join(format!("{binary}_res.o"));
        run(Command::new(windres).arg("--input").arg(script).arg("--output-format=coff").arg("--output").arg(&obj))?;
        Ok(obj)
    }
}

fn target_arch(target: &str) -> &str {
    target.split('-').next().unwrap_or("x86_64")
}

/// Embeds the version resource and the icon into the program `binary` (the name of its
/// `[[bin]]` target and executable) with the given description. Call it from `build.rs`.
///
/// # Errors
///
/// When the version cannot be expressed as a file version, or the resource cannot be compiled
/// for an MSVC target on Windows.
pub fn windows_resource(binary: &str, description: &str) -> Result<(), String> {
    println!("cargo:rerun-if-env-changed={BUILD_NUMBER_VAR}");
    println!("cargo:rerun-if-env-changed={RC_VAR}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let var = |name: &str| env::var(name).map_err(|e| format!("{name}: {e}"));
    let manifest = PathBuf::from(var("CARGO_MANIFEST_DIR")?);
    let icon = manifest.join("../../packaging/tessera.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon = icon.canonicalize().map_err(|e| format!("{}: {e}", icon.display()))?;
    let icon = without_verbatim_prefix(&icon);

    let version = var("CARGO_PKG_VERSION")?;
    let fields = file_version(&version, env::var(BUILD_NUMBER_VAR).ok().as_deref())?;
    let res = Resource { binary: binary.to_owned(), description: description.to_owned(), version, fields, icon };
    let out_dir = PathBuf::from(var("OUT_DIR")?);
    let script = out_dir.join(format!("{binary}.rc"));
    std::fs::write(&script, resource_script(&res)).map_err(|e| format!("{}: {e}", script.display()))?;

    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    match compile(&script, &out_dir, binary, msvc) {
        Ok(file) => {
            println!("cargo:rustc-link-arg-bin={binary}={}", file.display());
            Ok(())
        }
        Err(e) if msvc && cfg!(windows) => Err(format!("cannot compile the version resource of {binary}.exe: {e}")),
        Err(e) => {
            println!("cargo:warning=no version resource for {binary}.exe: {e}");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_version_comes_from_the_cargo_version_and_the_build_number() {
        assert_eq!(file_version("0.1.0", None), Ok([0, 1, 0, 0]));
        assert_eq!(file_version("0.2.0-rc.1", Some("57")), Ok([0, 2, 0, 57]));
        assert_eq!(file_version("1.2.3+meta", Some(" 4 ")), Ok([1, 2, 3, 4]));
        assert_eq!(file_version("1.2.3", Some("")), Ok([1, 2, 3, 0]));
        // Wraps at 65536 (the workflows refuse such build numbers before they build).
        assert_eq!(file_version("1.2.3", Some("65537")), Ok([1, 2, 3, 1]));
        assert_eq!(dotted([0, 2, 0, 57]), "0.2.0.57");
    }

    #[test]
    fn versions_that_do_not_fit_are_errors() {
        assert!(file_version("1.2", None).is_err());
        assert!(file_version("1.2.3.4", None).is_err());
        assert!(file_version("1.70000.0", None).is_err());
        assert!(file_version("1.x.0", None).is_err());
        assert!(file_version("1.2.3", Some("abc")).is_err());
    }

    #[test]
    fn prereleases_are_flagged() {
        assert!(is_prerelease("0.2.0-rc.1"));
        assert!(!is_prerelease("0.2.0"));
        assert!(!is_prerelease("0.2.0+build-5"), "build metadata is not a prerelease");
    }

    #[test]
    fn strings_are_escaped_for_the_resource_compiler() {
        assert_eq!(rc_string(r"C:\Program Files\x.ico"), r#""C:\\Program Files\\x.ico""#);
        assert_eq!(rc_string(r#"say "hi""#), r#""say ""hi""""#);
        assert_eq!(rc_string("a\nb"), r#""a\nb""#);
        assert_eq!(rc_string("© Ünïcode"), "\"© Ünïcode\"");
    }

    fn resource(version: &str) -> Resource {
        Resource {
            binary: "tessera".into(),
            description: "Tessera window manager".into(),
            version: version.into(),
            fields: [0, 2, 0, 57],
            icon: PathBuf::from(r"C:\src\packaging\tessera.ico"),
        }
    }

    #[test]
    fn the_script_has_every_field() {
        let script = resource_script(&resource("0.2.0"));
        for line in [
            "#pragma code_page(65001)",
            r#"1 ICON "C:\\src\\packaging\\tessera.ico""#,
            "FILEVERSION 0,2,0,57",
            "PRODUCTVERSION 0,2,0,57",
            "FILEFLAGS 0x0",
            r#"VALUE "ProductName", "Tessera""#,
            r#"VALUE "ProductVersion", "0.2.0""#,
            r#"VALUE "FileVersion", "0.2.0.57""#,
            r#"VALUE "FileDescription", "Tessera window manager""#,
            r#"VALUE "CompanyName", "Tessera contributors""#,
            r#"VALUE "LegalCopyright", "Copyright (c) Tessera contributors. MIT License.""#,
            r#"VALUE "OriginalFilename", "tessera.exe""#,
            r#"VALUE "InternalName", "tessera""#,
            r#"VALUE "Translation", 0x0, 1200"#,
        ] {
            assert!(script.lines().any(|l| l.trim() == line), "missing {line:?} in\n{script}");
        }
        let count = |word: &str| script.lines().filter(|l| l.trim() == word).count();
        assert_eq!(count("BEGIN"), 4);
        assert_eq!(count("END"), 4, "balanced blocks");
    }

    #[test]
    fn a_prerelease_has_the_prerelease_flag() {
        let script = resource_script(&resource("0.2.0-rc.1"));
        assert!(script.lines().any(|l| l == "FILEFLAGS 0x2"), "{script}");
        assert!(script.contains(r#"VALUE "ProductVersion", "0.2.0-rc.1""#));
    }

    /// P7v3-N3: a crate on a network share (or a mapped network drive) has a canonical path
    /// with `\\?\UNC\`; it must stay a UNC path, not become the relative path `UNC\…`.
    #[test]
    fn the_verbatim_prefix_is_removed() {
        let plain = |p: &str| without_verbatim_prefix(Path::new(p)).to_string_lossy().into_owned();
        assert_eq!(plain(r"\\?\C:\src\packaging\tessera.ico"), r"C:\src\packaging\tessera.ico");
        assert_eq!(plain(r"\\?\UNC\server\share\src\tessera.ico"), r"\\server\share\src\tessera.ico");
        assert_eq!(
            plain(r"\\?\UNC\wsl.localhost\Ubuntu\home\me\tessera.ico"),
            r"\\wsl.localhost\Ubuntu\home\me\tessera.ico"
        );
        assert_eq!(plain(r"C:\src\tessera.ico"), r"C:\src\tessera.ico");
        assert_eq!(plain(r"\\server\share\tessera.ico"), r"\\server\share\tessera.ico");
        assert_eq!(plain("/home/me/tessera.ico"), "/home/me/tessera.ico");
    }

    /// P7v3-N5: an ARM64 host falls back to the x64 tools of the SDK.
    #[test]
    fn arm64_hosts_fall_back_to_the_x64_tools() {
        assert_eq!(rc_archs("arm64"), ["arm64", "x64"]);
        assert_eq!(rc_archs("x64"), ["x64"]);
        assert_eq!(rc_archs("x86"), ["x86"]);
    }

    /// P7v3-N5: failed commands are shown with the paths as they are written.
    #[test]
    fn commands_are_described_without_doubled_backslashes() {
        let mut command = Command::new(r"C:\Program Files (x86)\Windows Kits\10\bin\x64\rc.exe");
        command.arg("/nologo").arg("/fo").arg(r"C:\out\tessera.res");
        assert_eq!(
            describe(&command),
            r#""C:\Program Files (x86)\Windows Kits\10\bin\x64\rc.exe" /nologo /fo C:\out\tessera.res"#
        );
    }

    #[test]
    fn the_newest_sdk_is_used() {
        let dir = std::env::temp_dir().join(format!("tessera-build-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for version in ["10.0.19041.0", "10.0.22621.0", "10.0.26100.0"] {
            let arch = dir.join("bin").join(version).join("x64");
            assert!(std::fs::create_dir_all(&arch).is_ok());
            // The newest kit has no x64 tools: the next older one is taken.
            if version != "10.0.26100.0" {
                assert!(std::fs::write(arch.join("rc.exe"), b"").is_ok());
            }
        }
        assert!(std::fs::create_dir_all(dir.join("bin").join("x64")).is_ok());
        let rc = newest_rc(&dir, "x64");
        assert_eq!(rc, Some(dir.join("bin").join("10.0.22621.0").join("x64").join("rc.exe")));
        assert_eq!(newest_rc(&dir, "arm64"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
