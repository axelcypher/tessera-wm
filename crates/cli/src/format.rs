//! Human readable output.

use std::fmt::Write as _;

use tessera_config::community::{CommunityStatus, format_time, relative_time};
use tessera_config::desktop_icons::DesktopIconsStatus;
use tessera_config::update::{CREDENTIAL, CREDENTIAL_COMMAND, CREDENTIAL_SOURCE, UpdateActivity, UpdateStatus};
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

/// A time as `2026-10-15 08:30 (3 h ago)`.
#[must_use]
pub fn time(t: u64, now: u64) -> String {
    format!("{} ({})", format_time(t), relative_time(t, now))
}

/// `tesserac fx rgb-status`: one block per device – its level, name and backend, the status
/// in words and where the cause lies, the error and what to check, and the timing.
#[must_use]
pub fn rgb_status(devices: &[tessera_rgb::DeviceStatus], now: u64) -> String {
    use tessera_rgb::{ConnectionState, Level};
    if devices.is_empty() {
        return "no RGB devices (RGB is disabled, or none is configured)\n".to_owned();
    }
    let mut out = String::new();
    for d in devices {
        let s = d.summary(now);
        let level = match s.level {
            Level::Ok => "ok",
            Level::Pending => "...",
            Level::Warning => "warn",
            Level::Error => "error",
            Level::Off => "off",
        };
        let mut head = format!("{level:<6}{} ({}): {}", d.name, d.backend.label(), s.title);
        if let Some(cause) = s.cause {
            let _ = write!(head, " – cause: {}", cause.label());
        } else if let Some(n) = d.led_count.filter(|_| d.state == ConnectionState::Connected) {
            let _ = write!(head, ", {n} LEDs");
        }
        let _ = writeln!(out, "{head}");
        if let Some(e) = &d.error {
            let _ = writeln!(out, "      {e}");
        }
        if s.cause.is_some() && !s.advice.is_empty() {
            let _ = writeln!(out, "      {}", s.advice);
        }
        let mut timing = d.timing(now);
        if d.state == ConnectionState::Failed && d.activity.retry_at.is_some() {
            timing.push("`tesserac fx rgb-retry` tries now".to_owned());
        }
        if !timing.is_empty() {
            let _ = writeln!(out, "      {}", timing.join(", "));
        }
    }
    out
}

/// `tesserac desktop-icons`.
#[must_use]
pub fn desktop_icons_status(s: &DesktopIconsStatus) -> String {
    let mut out = String::new();
    let state = if s.paused {
        "as Windows draws them (Tessera is paused)".to_owned()
    } else if s.hidden {
        "hidden (show-desktop-icons shows them)".to_owned()
    } else if s.auto_hidden {
        "faded out by auto-hide (move the mouse onto the desktop)".to_owned()
    } else if s.opacity < 100 && s.opacity_supported {
        format!("shown at {} %", s.opacity)
    } else {
        "shown".to_owned()
    };
    let _ = writeln!(out, "desktop icons: {state}");
    let opacity = if s.opacity_supported {
        format!("{} %", s.opacity)
    } else {
        format!("{} % configured, not available on this system (only shown and hidden)", s.opacity)
    };
    let _ = writeln!(out, "opacity:       {opacity}");
    let auto = if s.auto_hide {
        format!("after {} s without activity over the desktop", s.auto_hide_delay_ms as f64 / 1000.0)
    } else {
        "off".to_owned()
    };
    let _ = writeln!(out, "auto-hide:     {auto}");
    let now = if s.visible { format!("shown, alpha {}", s.alpha) } else { "hidden".to_owned() };
    let _ = writeln!(out, "requested:     {now}");
    if let Some(p) = &s.problem {
        let _ = writeln!(out, "problem:       {p}");
    }
    if s.locked {
        let _ = writeln!(out, "policy:        desktop_icons.hidden is locked (the commands are refused)");
    }
    out
}

/// `tesserac update status`.
#[must_use]
pub fn update_status(s: &UpdateStatus, now: u64) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "installed:  Tessera {}", s.installed());
    let checks = match (s.enabled, s.locked) {
        (true, _) => format!("on, every {} h ({} channel)", s.interval_hours, s.channel),
        (false, true) => "off (disabled by the machine policy)".to_owned(),
        (false, false) => format!("off ([update] enabled = false; {} channel)", s.channel),
    };
    let _ = writeln!(out, "checks:     {checks}");
    let available = match &s.available {
        Some(r) => format!("Tessera {}{} ({})", r.version, if r.prerelease { ", a prerelease" } else { "" }, r.page),
        None if s.last_check.is_some() => "none, Tessera is up to date".to_owned(),
        None => "unknown (not checked yet)".to_owned(),
    };
    let _ = writeln!(out, "available:  {available}");
    let never = || "never".to_owned();
    let _ = writeln!(out, "last check: {}", s.last_check.map_or_else(never, |t| time(t, now)));
    let next = match (s.activity, s.next_check) {
        (UpdateActivity::Checking, _) => "running".to_owned(),
        (_, Some(t)) => time(t.max(now), now),
        (_, None) if s.enabled => "unknown (the updater is not running)".to_owned(),
        (_, None) => "none".to_owned(),
    };
    let _ = writeln!(out, "next check: {next}");
    if s.last_check.is_some() || s.last_error.is_some() {
        let access = if s.token {
            format!("token from the credential manager ({CREDENTIAL})")
        } else {
            format!(
                "without sign-in (no token in the credential manager as {CREDENTIAL}; Castellan creates it from Vault \
                 ({CREDENTIAL_SOURCE}), or store one with `{CREDENTIAL_COMMAND}`, which asks for it)"
            )
        };
        let _ = writeln!(out, "access:     {access}");
    }
    match s.activity {
        UpdateActivity::Asking => {
            let _ = writeln!(out, "activity:   the update dialog is open");
        }
        UpdateActivity::Downloading => {
            let total = s.total.map(|t| format!(" of {:.1} MiB", t as f64 / 1_048_576.0)).unwrap_or_default();
            let _ = writeln!(out, "activity:   downloading, {:.1} MiB{total}", s.downloaded as f64 / 1_048_576.0);
        }
        UpdateActivity::Installing => {
            let _ = writeln!(out, "activity:   the installer runs");
        }
        UpdateActivity::Idle | UpdateActivity::Checking => {}
    }
    if let Some(e) = &s.last_error {
        let _ = writeln!(out, "last error: {e}");
    }
    if let Some(e) = &s.install_error {
        let _ = writeln!(out, "install:    {e}");
    }
    if s.available.is_some() && !s.installable {
        let _ = writeln!(
            out,
            "note:       this copy was not installed with the installer; download the new version from the release page"
        );
    }
    if let Some(r) = &s.available
        && !r.notes.is_empty()
    {
        let _ = writeln!(out, "\n{}", r.notes);
    }
    out
}

/// `tesserac rules community`.
#[must_use]
pub fn community_status(s: &CommunityStatus, now: u64) -> String {
    let mut out = String::new();
    let state = match (s.enabled, s.locked) {
        (true, _) => "enabled",
        (false, true) => "disabled by the machine policy",
        (false, false) => "disabled ([community_rules] enabled = false)",
    };
    let _ = writeln!(out, "community rules: {state}");
    let _ = writeln!(out, "source:          {}", s.url);
    let excluded = if s.excluded > 0 { format!(", {} excluded", s.excluded) } else { String::new() };
    let preparing = if s.preparing { " (being updated)" } else { "" };
    let _ = writeln!(out, "rules:           {} from {} applications{excluded}{preparing}", s.rules, s.entries);
    let never = || "never".to_owned();
    let _ = writeln!(out, "downloaded:      {}", s.downloaded_at.map_or_else(never, |t| time(t, now)));
    let _ = writeln!(out, "last check:      {}", s.last_check.map_or_else(never, |t| time(t, now)));
    let next = if s.checking {
        "running".to_owned()
    } else if !s.enabled {
        "none".to_owned()
    } else {
        s.next_check.map_or_else(|| "unknown (the updater is not running)".to_owned(), |t| time(t.max(now), now))
    };
    let _ = writeln!(out, "next check:      {next} (every {} h)", s.interval_hours);
    if let Some(e) = &s.last_error {
        let at = s.last_error_at.map(|t| format!(" ({})", time(t, now))).unwrap_or_default();
        let _ = writeln!(out, "last error:      {e}{at}");
    }
    let _ = writeln!(out, "cache:           {}", s.cache_file);
    if !s.skipped.is_empty() {
        let _ = writeln!(out, "not converted:   {}", s.skipped.len());
        for line in &s.skipped {
            let _ = writeln!(out, "  - {line}");
        }
    }
    if !s.overridden.is_empty() {
        let _ = writeln!(out, "overridden:      {} (your rules win)", s.overridden.len());
        for o in &s.overridden {
            let _ =
                writeln!(out, "  - {}: {} -> {}; your rule {} -> {}", o.entry, o.conditions, o.effect, o.by, o.instead);
        }
    }
    if !s.uncovered.is_empty() {
        let _ = writeln!(out, "still ignored:   {} (for some windows of your rules)", s.uncovered.len());
        for u in &s.uncovered {
            let _ = writeln!(
                out,
                "  - {}: {} -> ignore; your rule {} does not look at the {} (add it to manage these windows)",
                u.entry,
                u.conditions,
                u.by,
                u.missing.join(" and ")
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_update_status() {
        let mut s = UpdateStatus {
            current: "0.2.0".into(),
            enabled: true,
            interval_hours: 6,
            installable: true,
            releases_page: tessera_config::update::RELEASES_PAGE.into(),
            ..UpdateStatus::default()
        };
        let text = update_status(&s, 1000);
        assert!(text.contains("installed:  Tessera 0.2.0\n"), "{text}");
        s.build = Some(25);
        assert!(update_status(&s, 1000).contains("installed:  Tessera 0.2.0 (build 25)\n"));
        s.build = None;
        assert!(text.contains("on, every 6 h (stable channel)"), "{text}");
        assert!(text.contains("unknown (not checked yet)"), "{text}");
        assert!(!text.contains("access:"), "{text}");
        s.last_check = Some(900);
        let text = update_status(&s, 1000);
        assert!(text.contains("none, Tessera is up to date"), "{text}");
        assert!(text.contains("access:     without sign-in (no token") && text.contains("cmdkey /generic:"), "{text}");
        assert!(text.contains("apps/extern/github/latinum-releases-read#TOKEN"), "{text}");
        s.token = true;
        let text = update_status(&s, 1000);
        assert!(text.contains("access:     token from the credential manager (latinum/github/releases)"), "{text}");
        s.available = Some(tessera_config::update::ReleaseInfo {
            version: "0.2.1".into(),
            page: "https://github.com/axelcypher/tessera-wm/releases/tag/v0.2.1".into(),
            notes: "Faster tiling".into(),
            ..Default::default()
        });
        s.activity = UpdateActivity::Downloading;
        s.downloaded = 1_048_576;
        s.total = Some(2 * 1_048_576);
        s.installable = false;
        s.enabled = false;
        s.locked = true;
        let text = update_status(&s, 1000);
        assert!(text.contains("available:  Tessera 0.2.1 (https://github.com/"), "{text}");
        assert!(text.contains("downloading, 1.0 MiB of 2.0 MiB"), "{text}");
        assert!(text.contains("disabled by the machine policy"), "{text}");
        assert!(text.contains("not installed with the installer"), "{text}");
        assert!(
            text.ends_with(
                "Faster tiling
"
            ),
            "{text}"
        );
    }

    #[test]
    fn renders_empty_state_and_commands() {
        assert!(state_tree(&StateSnapshot::default()).is_empty());
        let table = command_table(tessera_core::command::COMMANDS);
        assert!(table.contains("focus <left|right|up|down>"));
        assert!(table.contains("Workspace:"));
    }

    #[test]
    fn renders_the_desktop_icons_status() {
        let mut s = DesktopIconsStatus {
            opacity: 40,
            auto_hide: true,
            auto_hide_delay_ms: 5000,
            visible: true,
            alpha: 102,
            opacity_supported: true,
            ..DesktopIconsStatus::default()
        };
        let text = desktop_icons_status(&s);
        assert!(text.starts_with("desktop icons: shown at 40 %\n"), "{text}");
        assert!(text.contains("after 5 s without activity"), "{text}");
        s.opacity_supported = false;
        s.problem = Some("refused".into());
        s.auto_hidden = true;
        s.locked = true;
        let text = desktop_icons_status(&s);
        assert!(text.contains("faded out by auto-hide"), "{text}");
        assert!(text.contains("not available on this system") && text.contains("problem:       refused"), "{text}");
        assert!(text.contains("locked"), "{text}");
    }

    #[test]
    fn renders_the_community_status() {
        let now = 1_700_000_000;
        let s = CommunityStatus {
            enabled: true,
            url: "https://example.com/applications.json".into(),
            interval_hours: 24,
            last_check: Some(now - 3600 * 3),
            downloaded_at: Some(now - 86_400 * 2),
            next_check: Some(now + 3600 * 21),
            entries: 226,
            rules: 360,
            excluded: 8,
            skipped: vec!["Odd.weird: unknown category".into()],
            overridden: vec![tessera_config::community::Overridden {
                entry: "Zoom".into(),
                conditions: "exe = \"Zoom.exe\"".into(),
                effect: "ignore".into(),
                by: "exe = \"zoom.exe\"".into(),
                instead: "manage".into(),
            }],
            uncovered: vec![tessera_config::community::Uncovered {
                entry: "IntelliJ IDEA".into(),
                conditions: "class = \"SunAwtDialog\"".into(),
                by: "IDE".into(),
                missing: vec!["class".into()],
            }],
            preparing: true,
            last_error: Some("timed out".into()),
            last_error_at: Some(now - 60),
            ..CommunityStatus::default()
        };
        let text = community_status(&s, now);
        assert!(text.starts_with("community rules: enabled\n"), "{text}");
        assert!(text.contains("rules:           360 from 226 applications, 8 excluded (being updated)"), "{text}");
        assert!(text.contains("overridden:      1 (your rules win)"), "{text}");
        assert!(
            text.contains("  - Zoom: exe = \"Zoom.exe\" -> ignore; your rule exe = \"zoom.exe\" -> manage"),
            "{text}"
        );
        assert!(text.contains("still ignored:   1 (for some windows of your rules)"), "{text}");
        assert!(
            text.contains(
                "  - IntelliJ IDEA: class = \"SunAwtDialog\" -> ignore; your rule IDE does not look at the class \
                 (add it to manage these windows)"
            ),
            "{text}"
        );
        assert!(text.contains("(3 h ago)") && text.contains("(2 days ago)") && text.contains("(in 21 h) (every 24 h)"));
        assert!(text.contains("last error:      timed out"), "{text}");
        assert!(text.contains("  - Odd.weird: unknown category"), "{text}");
        let off = CommunityStatus { enabled: false, locked: true, ..CommunityStatus::default() };
        let text = community_status(&off, now);
        assert!(text.contains("disabled by the machine policy") && text.contains("next check:      none"), "{text}");
        assert!(text.contains("downloaded:      never"), "{text}");
    }

    #[test]
    fn renders_the_rgb_status() {
        use tessera_rgb::{Activity, ConnectionState, DeviceStatus, Problem};
        let now = 10_000_000;
        let device = |name: &str, state, problem: Option<Problem>, error: Option<&str>| DeviceStatus {
            name: name.into(),
            backend: tessera_config::fx::RgbBackend::Wled,
            state,
            led_count: Some(31),
            error: error.map(str::to_owned),
            controller: None,
            problem,
            activity: Activity::default(),
        };
        assert!(rgb_status(&[], now).starts_with("no RGB devices"));
        let mut fine = device("Desk", ConnectionState::Connected, None, None);
        fine.activity = Activity { since: Some(now - 120_000), last_frame: Some(now - 10), ..Activity::default() };
        let mut silent = device(
            "Regal",
            ConnectionState::Connected,
            Some(Problem::Unreachable),
            Some("Tessera sends its frames, but WLED 10.3.0.253:21324 does not answer"),
        );
        silent.activity = Activity {
            since: Some(now - 180_000),
            last_frame: Some(now),
            answered: Some(now - 300_000),
            ..Activity::default()
        };
        let mut gone = device("Cooler", ConnectionState::Failed, Some(Problem::NotFound), Some("no cooler found"));
        gone.backend = tessera_config::fx::RgbBackend::CorsairHydro;
        gone.activity =
            Activity { since: Some(now - 5000), attempts: 4, retry_at: Some(now + 12_000), ..Activity::default() };
        let off = device("Spare", ConnectionState::Disabled, None, None);
        let text = rgb_status(&[fine, silent, gone, off], now);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "ok    Desk (WLED): Connected, 31 LEDs");
        assert_eq!(lines[1], "      since 2 min, last frame now");
        assert_eq!(lines[2], "warn  Regal (WLED): Not answering – cause: network or device – not Tessera");
        assert_eq!(lines[3], "      Tessera sends its frames, but WLED 10.3.0.253:21324 does not answer");
        assert!(lines[4].starts_with("      Tessera keeps sending, but the device does not answer"), "{text}");
        assert_eq!(lines[5], "      since 3 min, last frame now, last answer 5 min ago");
        assert_eq!(
            lines[6],
            "error Cooler (Corsair Hydro): Not found – cause: the device or its settings – not Tessera"
        );
        assert!(
            text.contains(
                "since 5 s, no frame yet, 4 failed attempts, next attempt in 12 s, `tesserac fx rgb-retry` tries now"
            ),
            "{text}"
        );
        assert_eq!(lines.last(), Some(&"off   Spare (WLED): Disabled"));
    }
}
