//! Embeds the Windows version resource and the icon into `tessera.exe` (see `tessera-build`).

fn main() -> Result<(), String> {
    tessera_build::windows_resource("tessera", "Tessera window manager")
}
