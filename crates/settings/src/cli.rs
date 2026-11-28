//! Command line of `tessera-settings`.

use std::path::PathBuf;

use clap::Parser;

/// Graphical settings of the Tessera window manager.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "tessera-settings",
    version = tessera_common::display_version(),
    about = "Graphical settings of the Tessera tiling window manager",
    long_about = "Graphical settings of the Tessera tiling window manager.\n\nEdits tessera.toml while keeping its \
                  comments and formatting. Only one instance runs per user; starting it again brings the open \
                  window to the front."
)]
pub struct Args {
    /// Edit this configuration file instead of the default one.
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,
    /// Page to open: general, layout, monitors, rules, hotkeys, appearance, bar, wallpaper, rgb,
    /// daemon, other, all, advanced.
    #[arg(long, value_name = "PAGE")]
    pub page: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        let a = Args::try_parse_from(["tessera-settings", "--config", "C:\\x\\t.toml", "--page", "rules"]).unwrap();
        assert_eq!(a.config, Some(PathBuf::from("C:\\x\\t.toml")));
        assert_eq!(a.page.as_deref(), Some("rules"));
        assert!(Args::try_parse_from(["tessera-settings", "--bogus"]).is_err());
        let help = Args::try_parse_from(["tessera-settings", "--help"]).unwrap_err();
        assert_eq!(help.kind(), clap::error::ErrorKind::DisplayHelp);
    }
}
