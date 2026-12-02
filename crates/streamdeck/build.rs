//! Embeds the Windows version resource and the icon into `tessera-streamdeck.exe` (see
//! `tessera-build`).

fn main() -> Result<(), String> {
    tessera_build::windows_resource("tessera-streamdeck", "Tessera Stream Deck plugin")
}
