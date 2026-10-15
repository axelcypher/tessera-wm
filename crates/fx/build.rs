//! Embeds the Windows version resource and the icon into `tessera-fx.exe` (see `tessera-build`).

fn main() -> Result<(), String> {
    tessera_build::windows_resource("tessera-fx", "Tessera wallpapers and RGB lighting")
}
