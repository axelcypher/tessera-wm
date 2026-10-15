//! Embeds the Windows version resource and the icon into `tessera-settings.exe` (see `tessera-build`).

fn main() -> Result<(), String> {
    tessera_build::windows_resource("tessera-settings", "Tessera settings")
}
