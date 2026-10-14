//! `docs/cli.md` is generated from the clap definitions of `tesserac`, so the reference lists
//! every subcommand and option exactly as the program accepts them. Regenerate it with
//! `TESSERA_BLESS=1 cargo test -p tessera-cli cli_reference`.

use std::fmt::Write as _;

use clap::{Arg, ArgAction, Command as ClapCommand, CommandFactory};

use crate::Cli;

const INTRO: &str = "# Command line reference: `tesserac`

<!-- Generated from crates/cli/src/main.rs (the clap definitions); run
     `TESSERA_BLESS=1 cargo test -p tessera-cli cli_reference` after changing them. -->

`tesserac` controls Tessera and works with its configuration. It is installed next to
`tessera.exe` (and on the `PATH` by the MSI installer).

* **Window manager commands** are given directly, in komorebic's syntax: `tesserac focus left`,
  `tesserac move-to-workspace 2`, `tesserac komorebic focus left`. The
  [command reference](commands.md) lists them all (`tesserac commands` prints the same list).
* **Subcommands** (below) start and inspect Tessera, check and migrate the configuration and
  control the wallpaper/RGB service. `tesserac <subcommand> --help` shows the help of one.
* **Output:** results go to stdout, status messages and diagnostics to stderr, so
  `tesserac migrate --dry-run > tessera.toml` writes a clean file. When the reader of stdout
  goes away (`tesserac subscribe | Select-Object -First 1`), `tesserac` ends quietly.
* **Typos** are compared with the subcommands and the window manager commands:
  `tesserac chek` answers `did you mean 'check'?`.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success. |
| 1 | Error (the daemon refused a command, an invalid configuration, a missing file, ...). |
| 2 | Usage error: unknown command or subcommand, missing or invalid arguments. |
| 3 | Tessera (or `tessera-fx` for `tesserac fx`) is not running. |
";

fn text(s: Option<&clap::builder::StyledStr>) -> String {
    s.map(ToString::to_string).unwrap_or_default()
}

/// A help text as one table cell (one line, ending with a period).
fn cell(s: &str) -> String {
    let joined = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    sentence(&joined.replace('|', "\\|"))
}

fn sentence(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() || s.ends_with(['.', '?', '!', ':']) { s.to_owned() } else { format!("{s}.") }
}

fn visible_args(cmd: &ClapCommand) -> Vec<&Arg> {
    cmd.get_arguments().filter(|a| !a.is_hide_set() && !matches!(a.get_id().as_str(), "help" | "version")).collect()
}

fn visible_subcommands(cmd: &ClapCommand) -> Vec<&ClapCommand> {
    cmd.get_subcommands().filter(|s| !s.is_hide_set() && s.get_name() != "help").collect()
}

/// `-c, --config <CONFIG>`, `--json`, `<NAME>`.
fn arg_name(arg: &Arg) -> String {
    let value = arg
        .get_value_names()
        .and_then(|names| names.first().map(ToString::to_string))
        .unwrap_or_else(|| arg.get_id().as_str().to_uppercase());
    if arg.is_positional() {
        return format!("<{value}>");
    }
    let mut name = String::new();
    if let Some(short) = arg.get_short() {
        let _ = write!(name, "-{short}, ");
    }
    if let Some(long) = arg.get_long() {
        let _ = write!(name, "--{long}");
    }
    if matches!(arg.get_action(), ArgAction::Set | ArgAction::Append) {
        let _ = write!(name, " <{value}>");
    }
    name
}

fn arg_help(arg: &Arg) -> String {
    let mut help = cell(&text(arg.get_long_help().or_else(|| arg.get_help())));
    let values: Vec<String> =
        arg.get_possible_values().iter().filter(|v| !v.is_hide_set()).map(|v| format!("`{}`", v.get_name())).collect();
    if !values.is_empty() && !matches!(arg.get_action(), ArgAction::SetTrue | ArgAction::SetFalse) {
        let _ = write!(help, " One of {}.", values.join(", "));
    }
    let defaults: Vec<String> = arg.get_default_values().iter().map(|v| format!("`{}`", v.to_string_lossy())).collect();
    if !defaults.is_empty() && !matches!(arg.get_action(), ArgAction::SetTrue | ArgAction::SetFalse) {
        let _ = write!(help, " Default: {}.", defaults.join(", "));
    }
    if arg.is_required_set() {
        help.push_str(" Required.");
    }
    help
}

fn section(out: &mut String, cmd: &mut ClapCommand, path: &str, level: usize) {
    let heading = "#".repeat(level);
    let _ = writeln!(out, "\n{heading} `{path}`\n");
    let about = text(cmd.get_long_about().or_else(|| cmd.get_about()));
    let _ = writeln!(out, "{}\n", sentence(&about));
    let usage = cmd.render_usage().to_string();
    let usage = usage.trim().trim_start_matches("Usage:").trim();
    let _ = writeln!(out, "Usage: `{usage}`");
    let aliases: Vec<&str> = cmd.get_visible_aliases().collect();
    if !aliases.is_empty() {
        let _ = writeln!(out, "\nAlso: {}", aliases.iter().map(|a| format!("`{a}`")).collect::<Vec<_>>().join(", "));
    }
    let args = visible_args(cmd);
    if !args.is_empty() {
        let _ = writeln!(out, "\n| Argument | Description |\n|---|---|");
        for arg in args {
            let _ = writeln!(out, "| `{}` | {} |", arg_name(arg), arg_help(arg));
        }
    }
    let names: Vec<String> = visible_subcommands(cmd).iter().map(|s| s.get_name().to_owned()).collect();
    for name in names {
        if let Some(sub) = cmd.find_subcommand_mut(&name) {
            section(out, sub, &format!("{path} {name}"), level + 1);
        }
    }
}

/// The Markdown reference of every subcommand and option.
pub(crate) fn render() -> String {
    let mut cli = Cli::command();
    cli.build();
    let mut out = String::from(INTRO);
    out.push_str("\n## Subcommands\n\n| Subcommand | Description |\n|---|---|\n");
    let names: Vec<String> = visible_subcommands(&cli).iter().map(|s| s.get_name().to_owned()).collect();
    for sub in visible_subcommands(&cli) {
        let name = sub.get_name();
        let _ = writeln!(out, "| [`{name}`](#tesserac-{name}) | {} |", cell(&text(sub.get_about())));
    }
    for name in names {
        if let Some(sub) = cli.find_subcommand_mut(&name) {
            section(&mut out, sub, &format!("tesserac {name}"), 2);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn cli_reference_is_current() {
        let current = super::render();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli.md");
        if std::env::var_os("TESSERA_BLESS").is_some() {
            std::fs::write(&path, &current).unwrap();
        }
        let committed = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(
            committed == current,
            "docs/cli.md is outdated: run `TESSERA_BLESS=1 cargo test -p tessera-cli cli_reference`"
        );
    }

    #[test]
    fn every_subcommand_and_option_is_documented() {
        let text = super::render();
        for name in ["start", "check", "migrate", "log", "fx", "autostart"] {
            assert!(text.contains(&format!("\n## `tesserac {name}`")), "{name}");
        }
        for option in ["--config <CONFIG>", "--dry-run", "--yasb <CONFIG.YAML>", "--app <APP>", "-n, --lines <LINES>"] {
            assert!(text.contains(&format!("| `{option}` |")), "{option}");
        }
        assert!(text.contains("### `tesserac fx wallpaper`"));
        assert!(!text.contains("--tcp-port"), "hidden options are left out");
    }
}
