//! Human readable output.

use std::fmt::Write as _;

use tessera_core::StateSnapshot;
use tessera_core::command::CommandSpec;
use tessera_core::snapshot::WindowSnapshot;

fn window_line(w: &WindowSnapshot) -> String {
    let title: String = w.title.chars().take(70).collect();
    format!("{} {} \"{}\"", w.id, w.exe, title)
}

/// Renders the state as an indented tree.
#[must_use]
pub fn state_tree(state: &StateSnapshot) -> String {
    let mut out = String::new();
    if state.paused {
        out.push_str("PAUSED\n");
    }
    for m in &state.monitors {
        let focused = if m.index == state.focused_monitor { "  [focused]" } else { "" };
        let alias = m.alias.as_deref().map(|a| format!(" \"{a}\"")).unwrap_or_default();
        let _ = writeln!(
            out,
            "Monitor {}{alias} {} {}x{} @ {}%{focused}",
            m.index,
            m.name,
            m.rect.width,
            m.rect.height,
            m.dpi * 100 / 96
        );
        for ws in &m.workspaces {
            let mark = if ws.index == m.focused_workspace { "  [visible]" } else { "" };
            let flags = [(ws.monocle, " monocle"), (!ws.tiling, " floating-only")]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, s)| *s)
                .collect::<String>();
            let _ = writeln!(out, "  Workspace {} \"{}\" ({}{flags}){mark}", ws.index, ws.name, ws.layout);
            for (ci, c) in ws.containers.iter().enumerate() {
                for (wi, w) in c.windows.iter().enumerate() {
                    let prefix = if wi == 0 { format!("[{ci}]") } else { "   ".to_owned() };
                    let star = if ci == ws.focused_container && wi == c.focused { " *" } else { "" };
                    let _ = writeln!(out, "    {prefix} {}{star}", window_line(w));
                }
            }
            for w in &ws.floating {
                let _ = writeln!(out, "    [~] {}", window_line(w));
            }
        }
    }
    if !state.sticky.is_empty() {
        out.push_str("Sticky\n");
        for w in &state.sticky {
            let _ = writeln!(out, "    {}", window_line(w));
        }
    }
    if !state.scratchpad.is_empty() {
        out.push_str("Scratchpad\n");
        for w in &state.scratchpad {
            let _ = writeln!(out, "    {}", window_line(w));
        }
    }
    out
}

/// Renders the command reference grouped by category.
#[must_use]
pub fn command_table(commands: &[CommandSpec]) -> String {
    let mut categories: Vec<&str> = Vec::new();
    for c in commands {
        if !categories.contains(&c.category) {
            categories.push(c.category);
        }
    }
    let width = commands.iter().map(|c| c.name.len() + c.args.len() + 1).max().unwrap_or(0);
    let mut out = String::new();
    for cat in categories {
        let _ = writeln!(out, "{cat}:");
        for c in commands.iter().filter(|c| c.category == cat) {
            let usage = if c.args.is_empty() { c.name.to_owned() } else { format!("{} {}", c.name, c.args) };
            let _ = writeln!(out, "  {usage:<width$}  {}", c.description);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_empty_state_and_commands() {
        assert!(state_tree(&StateSnapshot::default()).is_empty());
        let table = command_table(tessera_core::command::COMMANDS);
        assert!(table.contains("focus <left|right|up|down>"));
        assert!(table.contains("Workspace:"));
    }
}
