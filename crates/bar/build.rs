//! Embeds the Windows version resource and the icon into `tessera-bar.exe` (see `tessera-build`).

fn main() -> Result<(), String> {
    tessera_build::windows_resource("tessera-bar", "Tessera status bar")
}
