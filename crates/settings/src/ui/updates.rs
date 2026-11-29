//! The Updates section of the Daemon page: the version installed and the one available, a check
//! on request, the installation after a confirmation (like the update dialog of arch-tools) and
//! the `[update]` settings.
//!
//! The daemon does the work ([`tessera_ipc::Request::UpdateStatus`], `CheckForUpdate`,
//! `InstallUpdate`); the section asks for its status every two seconds while it is shown
//! ([`super::desktop_icons::StatusRefresh`]).

use eframe::egui::{self, RichText, Ui};
use tessera_config::community::{format_time, relative_time};
use tessera_config::update::{
    CREDENTIAL, CREDENTIAL_COMMAND, CREDENTIAL_SOURCE, ReleaseInfo, UpdateActivity, UpdateStatus,
};

use super::widgets::{self, Action, Ctx};
use crate::keypath::KeyPath;
use crate::worker::Job;

/// The keys of `[update]`, in the order shown.
pub(crate) const KEYS: [&str; 3] = ["enabled", "channel", "interval_hours"];

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn mib(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_048_576.0)
}

/// The line about the version available (or why none is shown).
pub(crate) fn available_line(s: &UpdateStatus, now: u64) -> String {
    match (&s.available, s.last_check) {
        (Some(r), _) => {
            let pre = if r.prerelease { " (prerelease)" } else { "" };
            format!("Tessera {}{pre} is available.", r.version)
        }
        (None, Some(t)) => {
            format!("Tessera is up to date (checked {}, {}).", format_time(t), relative_time(t, now))
        }
        (None, None) if s.activity == UpdateActivity::Checking => "Looking for a new version…".to_owned(),
        (None, None) => "Not checked yet.".to_owned(),
    }
}

/// What the updater is doing, if anything worth a line.
pub(crate) fn activity_line(s: &UpdateStatus) -> Option<String> {
    match s.activity {
        UpdateActivity::Idle => None,
        UpdateActivity::Checking => Some("Looking for a new version…".to_owned()),
        UpdateActivity::Asking => Some("The update dialog of the tray is open.".to_owned()),
        UpdateActivity::Downloading => Some(match s.total {
            Some(total) => format!("Downloading… {} of {} MiB", mib(s.downloaded), mib(total)),
            None => format!("Downloading… {} MiB", mib(s.downloaded)),
        }),
        UpdateActivity::Installing => {
            Some("The installer runs; it closes Tessera and this window and starts Tessera again.".to_owned())
        }
    }
}

/// The line about the access to the private repository after a check, and whether the token is
/// missing (then it says how to store one).
pub(crate) fn access_line(s: &UpdateStatus) -> Option<(String, bool)> {
    if s.last_check.is_none() && s.last_error.is_none() {
        return None;
    }
    Some(if s.token {
        (format!("Releases are read with the token from the credential manager ({CREDENTIAL})."), false)
    } else {
        (
            format!(
                "No token in the credential manager ({CREDENTIAL}): Tessera's repository is private, so GitHub shows \
                 its releases only with a token with read access. Castellan creates the entry from Vault \
                 ({CREDENTIAL_SOURCE}); you can also store it under Credentials or with {CREDENTIAL_COMMAND} (it asks \
                 for the token)."
            ),
            true,
        )
    })
}

/// Whether this window runs elevated.
fn own_elevation() -> bool {
    #[cfg(windows)]
    {
        tessera_common::process::unelevated::current_process_elevated()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn open_page(ctx: &mut Ctx<'_>, url: &str) {
    if let Err(e) = crate::platform::open_path(std::path::Path::new(url)) {
        ctx.error(format!("Cannot open {url}: {e}"));
    }
}

/// The Updates section.
/// Which releases the automatic updates offer: the quick choice of the Updates page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    Off,
    Releases,
    Prereleases,
}

/// The offer the values of `[update]` make.
pub(crate) fn offer(ctx: &Ctx<'_>) -> Offer {
    let path = KeyPath::parse("update");
    let enabled = ctx.doc.effective_value(&path.key("enabled")).and_then(toml::Value::as_bool).unwrap_or(true);
    let channel = ctx.doc.effective_value(&path.key("channel")).and_then(toml::Value::as_str).unwrap_or("stable");
    match (enabled, channel) {
        (false, _) => Offer::Off,
        (true, "prerelease") => Offer::Prereleases,
        (true, _) => Offer::Releases,
    }
}

/// Sets `path` to `value`, or removes it from the file when that is what applies without it
/// (so that choosing the default does not write it).
fn set_or_reset(ctx: &mut Ctx<'_>, path: &KeyPath, value: toml::Value) {
    let inherited = ctx.doc.inherited_value(path).cloned();
    if inherited.as_ref() == Some(&value) {
        if ctx.doc.user_value(path).is_some() {
            ctx.reset(path);
        }
    } else if ctx.doc.effective_value(path) != Some(&value) {
        ctx.set(path, value);
    }
}

/// Writes the values of `offer` (one undo step).
pub(crate) fn choose(ctx: &mut Ctx<'_>, offer: Offer) {
    let path = KeyPath::parse("update");
    ctx.doc.end_edit();
    let mark = ctx.doc.undo_mark();
    match offer {
        Offer::Off => set_or_reset(ctx, &path.key("enabled"), toml::Value::Boolean(false)),
        Offer::Releases | Offer::Prereleases => {
            set_or_reset(ctx, &path.key("enabled"), toml::Value::Boolean(true));
            let channel = if offer == Offer::Releases { "stable" } else { "prerelease" };
            set_or_reset(ctx, &path.key("channel"), toml::Value::String(channel.to_owned()));
        }
    }
    ctx.doc.end_edit();
    ctx.doc.join_since(mark);
}

/// System › Updates.
pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let path = KeyPath::parse("update");
    super::kit::page_header(
        ui,
        ctx,
        super::pages::Page::Updates,
        "Tessera looks for a new version on GitHub regularly, tells you in the tray and installs it only after you confirm.",
    );
    let choices = [
        super::kit::Choice { value: Offer::Off, title: "Off", description: "Never look for new versions." },
        super::kit::Choice { value: Offer::Releases, title: "Releases", description: "Offer every new release." },
        super::kit::Choice {
            value: Offer::Prereleases,
            title: "Prereleases",
            description: "Also release candidates. Test builds are never offered.",
        },
    ];
    let locked = ctx.locked(&path.key("enabled")) || ctx.locked(&path.key("channel"));
    let current = offer(ctx);
    let paths = [path.key("enabled"), path.key("channel")];
    let picked =
        ui.add_enabled_ui(!locked, |ui| super::kit::quick_choice_at(ui, ctx, &paths, &choices, Some(&current))).inner;
    if let Some(offer) = picked {
        choose(ctx, offer);
    }
    super::kit::section_title(ui, None, "Status", None);
    super::kit::card(ui, |ui| status(ui, ctx));
    super::kit::section_at(ui, ctx, &path, "Settings", None, |ui, ctx| {
        super::generic::fields(ui, ctx, &path, &KEYS);
    });
    let status = ctx.live.update.clone();
    if let Some(version) = ctx.state.update_confirm.clone() {
        let release = status.as_ref().and_then(|s| s.available.clone()).filter(|r| r.version == version);
        match release {
            Some(r) => confirm(ui, ctx, &r, &status.as_ref().map(UpdateStatus::installed).unwrap_or_default()),
            None => ctx.state.update_confirm = None,
        }
    }
}

/// What the running Tessera says about the updates, with "Check now" and "Install".
fn status(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let running = ctx.live.running();
    let status = ctx.live.update.clone();
    {
        let Some(s) = status.as_ref().filter(|_| running) else {
            let text = if running {
                ctx.live.update_error.clone().unwrap_or_else(|| "Asking Tessera…".to_owned())
            } else {
                "Start Tessera to look for updates.".to_owned()
            };
            ui.label(RichText::new(text).weak());
            return;
        };
        ui.label(format!("Installed: Tessera {}", s.installed()));
        let available = available_line(s, unix_now());
        if s.available.is_some() {
            ui.label(RichText::new(available).strong().color(widgets::ok()));
        } else {
            ui.label(available);
        }
        if let Some(line) = activity_line(s) {
            ui.label(line);
            if s.activity == UpdateActivity::Downloading
                && let Some(total) = s.total.filter(|t| *t > 0)
            {
                ui.add(
                    egui::ProgressBar::new((s.downloaded as f32 / total as f32).clamp(0.0, 1.0)).desired_width(320.0),
                );
            }
        }
        if let Some(e) = &s.last_error {
            ui.label(RichText::new(format!("The last check failed: {e}")).color(widgets::warning()));
            ui.horizontal(|ui| {
                widgets::hint(ui, "A proxy or firewall may block it. The installers are also on the");
                if super::kit::link(ui, "release page").clicked() {
                    open_page(ctx, &s.releases_page);
                }
            });
        }
        if let Some(e) = &s.install_error {
            ui.label(RichText::new(format!("The update was not installed: {e}")).color(widgets::warning()));
        }
        match access_line(s) {
            Some((line, true)) => widgets::hint(ui, &line),
            Some((line, false)) => {
                ui.label(RichText::new(line).weak());
            }
            None => {}
        }
        let idle = matches!(s.activity, UpdateActivity::Idle);
        let refused = !s.enabled && s.locked;
        // An elevated Tessera installs only for elevated clients; it starts this window with
        // normal rights, so the tray has to do it.
        let tray_only = s.elevated && !own_elevation();
        ui.horizontal(|ui| {
            let check = ui
                .add_enabled(idle && !refused, egui::Button::new("Check now"))
                .on_hover_text("Look for a new version now (also while the automatic checks are off).");
            if check.clicked() {
                ctx.act(Action::Job(Job::CheckForUpdate));
            }
            if let Some(r) = &s.available {
                if s.installable {
                    let install = ui
                        .add_enabled(
                            idle && !refused && !tray_only,
                            egui::Button::new(format!("Install {}…", r.version)),
                        )
                        .on_disabled_hover_text(if tray_only {
                            "Tessera runs elevated: install the update from its tray menu."
                        } else {
                            "Not now: an update is being checked or installed, or the policy switched updates off."
                        });
                    if install.clicked() {
                        ctx.state.update_confirm = Some(r.version.clone());
                    }
                } else if ui
                    .button("Open the release page")
                    .on_hover_text("This copy was not installed with the installer and cannot update itself.")
                    .clicked()
                {
                    open_page(ctx, &r.page);
                }
                if s.installable && super::kit::link(ui, "Release page").clicked() {
                    open_page(ctx, &r.page);
                }
            }
        });
        if refused {
            widgets::hint(ui, "The machine policy switched the updates off.");
        } else if tray_only && s.available.is_some() && s.installable {
            widgets::hint(ui, "Tessera runs elevated: install the update from its tray menu.");
        }
    }
}

/// The confirmation, like arch-tools' update dialog: the version, its notes, "Later" and
/// "Install now".
fn confirm(ui: &mut Ui, ctx: &mut Ctx<'_>, release: &ReleaseInfo, current: &str) {
    let mut close = false;
    egui::Modal::new(egui::Id::new("update-confirm")).show(ui.ctx(), |ui| {
        ui.set_max_width(520.0);
        ui.heading(format!("Install {}?", release.name));
        ui.label(format!("Installed is Tessera {current}."));
        if !release.notes.is_empty() {
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                ui.label(RichText::new(&release.notes).monospace());
            });
        }
        ui.label(
            "Tessera downloads the installer, checks it against the release's checksums and starts it. Windows asks \
             for administrator rights; the installer closes Tessera, its bar, effects and this window, and starts \
             Tessera again. Save your changes first.",
        );
        ui.horizontal(|ui| {
            if ui.button("Install now").clicked() {
                ctx.act(Action::Job(Job::InstallUpdate { version: release.version.clone() }));
                close = true;
            }
            if ui.button("Later").clicked() {
                close = true;
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
    });
    if close {
        ctx.state.update_confirm = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_say_what_is_known() {
        let mut s = UpdateStatus { current: "0.2.0".into(), ..UpdateStatus::default() };
        assert_eq!(available_line(&s, 100), "Not checked yet.");
        s.activity = UpdateActivity::Checking;
        assert_eq!(available_line(&s, 100), "Looking for a new version…");
        s.last_check = Some(40);
        assert!(available_line(&s, 100).starts_with("Tessera is up to date (checked "));
        s.available = Some(ReleaseInfo { version: "0.3.0-rc.1".into(), prerelease: true, ..ReleaseInfo::default() });
        assert_eq!(available_line(&s, 100), "Tessera 0.3.0-rc.1 (prerelease) is available.");
        s.activity = UpdateActivity::Idle;
        assert_eq!(activity_line(&s), None);
        s.activity = UpdateActivity::Downloading;
        s.downloaded = 1_048_576;
        s.total = Some(4 * 1_048_576);
        assert_eq!(activity_line(&s).as_deref(), Some("Downloading… 1.0 of 4.0 MiB"));
        s.activity = UpdateActivity::Installing;
        assert!(activity_line(&s).is_some_and(|l| l.contains("installer")));
    }

    #[test]
    fn the_access_line_says_how_to_store_a_token() {
        let mut s = UpdateStatus::default();
        assert_eq!(access_line(&s), None, "before the first check");
        s.last_error = Some("status 404".into());
        let Some((line, true)) = access_line(&s) else { panic!("the token is missing") };
        assert!(line.contains("cmdkey /generic:latinum/github/releases /user:latinum"), "{line}");
        assert!(line.contains("apps/extern/github/latinum-releases-read#TOKEN"), "{line}");
        s.token = true;
        assert!(access_line(&s).is_some_and(|(l, missing)| !missing && l.contains(CREDENTIAL)));
    }

    /// Every key of `[update]` is shown.
    #[test]
    fn the_section_shows_every_key() {
        let schema = crate::schema::Schema::new(crate::backend::config::schema_json());
        let Some(crate::schema::Kind::Object { fields, .. }) =
            schema.node_at(&KeyPath::parse("update"), None).map(|n| n.non_null().kind())
        else {
            panic!("[update] is a table");
        };
        let names: Vec<&str> = fields.iter().map(|(n, _)| *n).collect();
        assert_eq!(names.len(), KEYS.len(), "{names:?}");
        for k in KEYS {
            assert!(names.contains(&k), "update.{k}");
        }
    }
}
