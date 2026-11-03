//! Embeds the Windows version resource and the icon into `tesserac.exe` (see `tessera-build`).

fn main() -> Result<(), String> {
    tessera_build::windows_resource("tesserac", "Tessera command line client")
}
