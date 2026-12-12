//! The credentials of the status tiles under the rule shared by the Latinum applications (Scry,
//! Tessera, Cavea, Castellan): standard entries, the app list for Castellan and the checks that
//! go with them.
//!
//! **Tessera reads secrets only from the Windows Credential Manager** (and from environment
//! variables), never from Vault. Castellan, which holds the Vault login, fills the Credential
//! Manager from Vault using the *app list* every Latinum application keeps
//! (`%LOCALAPPDATA%\Latinum\credentials\<app>.json`, [`app_list`]).
//!
//! * **Naming rule:** a field of a KV secret in Vault is read from the entry
//!   `<mount>/<path>/<FIELD>` ([`VaultSource::target`]); Vault
//!   `apps/server/argocd/api-tessera#TOKEN` → entry `apps/server/argocd/api-tessera/TOKEN`
//!   (user `latinum`, the value as the password). The only exception is the update token,
//!   [`UPDATE_TOKEN_TARGET`].
//! * **Standard:** a credential field of a status tile that is left empty reads the entry of its
//!   kind's standard path ([`DEFAULTS`], the one place to change them). The standard is applied
//!   when the tile is fetched ([`tile_auth`]) and never written into the configuration.
//! * **`vault:` references** name another field in Vault; they are read the same way.
//! * **`credman:` names under the naming rule** (`apps/<path>/<FIELD>`,
//!   [`VaultSource::from_rule_target`]) count as the `vault:` reference they stand for
//!   (`credman:apps/x/api/TOKEN` as `vault:apps/x/api#TOKEN`): they are read from that entry, in
//!   the app list with that source, and conflict like `vault:` references. One that names exactly
//!   the field's standard entry counts as the empty field (the standard). Every other `credman:`
//!   name and every `env:` reference is kept by hand and is not in the app list.
//! * **App list:** exactly the entries the enabled tiles read through a standard, a `vault:`
//!   reference or a `credman:` name under the rule, and always the update token ([`needed`],
//!   [`app_list`]). The daemon writes it
//!   ([`write_app_list`]); the settings application lists the same entries and stores a value
//!   only for one of them. The Stream Deck plugin keeps a list of its own for the tiles it offers,
//!   enabled or not ([`tile_needed`], [`app_list_of`]).
//!
//! Entry names in the Credential Manager ignore case: fields whose entries differ only in case
//! but come from different Vault fields, or that name the update token's entry, are a
//! [`Conflict`]. The configuration check reports each of them as an error, and none of them is in
//! the app list.
//!
//! Why the app list can be trusted: it lives in the user's own profile and only names entries of
//! the same user's Credential Manager; whoever can change it can already read and write those
//! entries. Which Vault fields Castellan may read is decided by its Vault policy, not by the list.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Config;
use crate::secret::{MAX_RULE_TARGET, SecretRef, VaultSource, is_rule_segment};
use crate::widget::{WallpaperWidget, WidgetKind};

/// The Vault mount of every standard path.
pub const MOUNT: &str = "apps";
/// The name of this application in its app list (and of the file, `tessera.json`).
pub const APP: &str = "tessera";
/// The display name of this application in its app list.
pub const DISPLAY_NAME: &str = "Tessera";
/// The user name of the entries written under the shared rule (by Castellan or by hand).
pub const CREDMAN_USER: &str = "latinum";
/// The entry of the update token: the one name outside the rule.
pub const UPDATE_TOKEN_TARGET: &str = crate::update::CREDENTIAL;
/// The Vault field of the update token: mount, path and field.
pub const UPDATE_TOKEN_SOURCE: (&str, &str, &str) = ("apps", "extern/github/latinum-releases-read", "TOKEN");
/// The placeholder in a standard path for the name of the tile.
pub const NAME_PLACEHOLDER: &str = "{name}";
/// The version of the app list format.
pub const FORMAT: u32 = 1;
/// The most entries of an app list.
pub const MAX_ENTRIES: usize = 128;
/// The largest app list in bytes.
pub const MAX_BYTES: usize = 64 * 1024;
/// The longest `purpose` of an entry (characters).
pub const MAX_PURPOSE: usize = 200;
/// The longest `displayName` (characters).
pub const MAX_DISPLAY_NAME: usize = 40;
/// The name of the app list file.
pub const APP_LIST_FILE: &str = "tessera.json";
/// The pause before the one repeated attempt to write the app list.
pub const RETRY_PAUSE: Duration = Duration::from_millis(250);

/// The standard path of a kind of status tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindDefaults {
    /// The kind.
    pub kind: WidgetKind,
    /// The path below [`MOUNT`]; [`NAME_PLACEHOLDER`] stands for the name of the tile.
    pub path: &'static str,
    /// Configuration key → field in Vault.
    pub fields: &'static [(&'static str, &'static str)],
    /// The system answers only with these credentials: a missing standard entry is an error of
    /// the tile. Otherwise the tile asks without them, as without credentials before.
    pub required: bool,
}

/// The standard paths of the status tiles (mount [`MOUNT`]), confirmed for the homelab on
/// 2026-11-29. `glances` has none.
pub const DEFAULTS: [KindDefaults; 6] = [
    KindDefaults {
        kind: WidgetKind::ArgoCd,
        path: "server/argocd/api-tessera",
        fields: &[("token", "TOKEN")],
        required: true,
    },
    KindDefaults {
        kind: WidgetKind::Kubernetes,
        path: "server/{name}/api-tessera",
        fields: &[("token", "TOKEN")],
        required: true,
    },
    KindDefaults {
        kind: WidgetKind::Komodo,
        path: "server/komodo/api-tessera",
        fields: &[("api_key", "API_KEY"), ("api_secret", "API_SECRET")],
        required: true,
    },
    KindDefaults {
        kind: WidgetKind::Gatus,
        path: "server/gatus/api-tessera",
        fields: &[("token", "TOKEN")],
        required: false,
    },
    KindDefaults {
        kind: WidgetKind::BackupUi,
        path: "server/backup-ui/api-tessera",
        fields: &[("username", "USERNAME"), ("password", "PASSWORD")],
        required: false,
    },
    KindDefaults {
        kind: WidgetKind::CrontabUi,
        path: "server/crontab-ui/api-tessera",
        fields: &[("username", "USERNAME"), ("password", "PASSWORD")],
        required: false,
    },
];

/// The standard of a kind, if it has one.
#[must_use]
pub fn kind_defaults(kind: WidgetKind) -> Option<&'static KindDefaults> {
    DEFAULTS.iter().find(|d| d.kind == kind)
}

/// The standard path (with [`NAME_PLACEHOLDER`]) and the Vault field of a key, if it has one.
#[must_use]
pub fn field_default(kind: WidgetKind, key: &str) -> Option<(&'static str, &'static str)> {
    let d = kind_defaults(kind)?;
    d.fields.iter().find(|(k, _)| *k == key).map(|(_, field)| (d.path, *field))
}

/// The standard source of `key` of a tile of `kind` named `name`: `None` when the kind has no
/// standard for the key, or the path needs the name and `name` cannot be a path segment (empty,
/// `.`, `..`, other characters than `[A-Za-z0-9_.-]`).
#[must_use]
pub fn default_source(kind: WidgetKind, name: &str, key: &str) -> Option<VaultSource> {
    let (path, field) = field_default(kind, key)?;
    if path.contains(NAME_PLACEHOLDER) && !is_rule_segment(name) {
        return None;
    }
    VaultSource::new(MOUNT, &path.replace(NAME_PLACEHOLDER, name), field)
}

/// The standard source of `key` of the tile `w` ([`standard_name`] fills [`NAME_PLACEHOLDER`]).
#[must_use]
pub fn standard_source(w: &WallpaperWidget, key: &str) -> Option<VaultSource> {
    default_source(w.kind, &standard_name(w), key)
}

/// The name that fills [`NAME_PLACEHOLDER`] for the tile `w`: its written `name`, else the name
/// the tile shows from the host of its `url` (`k3s-a` of `https://k3s-a.example.internal:6443`,
/// as [`WallpaperWidget::tile_name`]). An address (IP) gives none (empty): it names no system.
#[must_use]
pub fn standard_name(w: &WallpaperWidget) -> String {
    let name = w.name.trim();
    if !name.is_empty() {
        return name.to_owned();
    }
    let host = crate::widget::url_host(&w.url);
    if host.starts_with('[') || host.parse::<std::net::IpAddr>().is_ok() {
        return String::new();
    }
    host.split('.').next().unwrap_or_default().to_owned()
}

/// Whether the kind's standard path needs the tile's name (`kubernetes`).
#[must_use]
pub fn needs_name(kind: WidgetKind) -> bool {
    kind_defaults(kind).is_some_and(|d| d.path.contains(NAME_PLACEHOLDER))
}

/// A credential a tile reads.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Credential {
    /// Its key in the configuration (`token`, `username`, `password`, `api_key`, `api_secret`).
    pub key: &'static str,
    /// Where it is read: as written in the file (a `credman:` name under the naming rule as the
    /// `vault:` reference it stands for), or the standard entry as a `vault:` reference.
    pub reference: SecretRef,
    /// The field is empty (or names its standard entry as `credman:`) and reads its standard entry.
    pub standard: bool,
}

impl Credential {
    /// A field written in the file: a `credman:` name under the naming rule is read as the
    /// `vault:` reference it stands for ([`VaultSource::from_rule_target`]).
    fn written(key: &'static str, reference: &SecretRef) -> Self {
        let reference = match reference {
            SecretRef::CredMan(name) => {
                VaultSource::from_rule_target(name).map_or_else(|| reference.clone(), SecretRef::Vault)
            }
            other => other.clone(),
        };
        Self { key, reference, standard: false }
    }

    fn standard(key: &'static str, source: VaultSource) -> Self {
        Self { key, reference: SecretRef::Vault(source), standard: true }
    }

    /// The Vault field of a standard entry, a `vault:` reference or a `credman:` name under the
    /// naming rule (`None`: other `credman:` names, `env:`).
    #[must_use]
    pub const fn source(&self) -> Option<&VaultSource> {
        self.reference.vault()
    }
}

/// The user of HTTP basic authentication.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BasicUser {
    /// Written in the configuration (`username`).
    Name(String),
    /// Read from the standard entry (`username` left empty).
    Entry(Credential),
}

/// How a tile authenticates its requests (the `Authorization` header).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Authorization {
    /// Without credentials.
    #[default]
    None,
    /// `Authorization: Bearer <token>`.
    Bearer(Credential),
    /// HTTP basic authentication.
    Basic {
        /// The user.
        user: BasicUser,
        /// The password.
        password: Credential,
    },
}

/// The credentials of a status tile, with the standards applied ([`tile_auth`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct TileAuth {
    /// The `Authorization` header.
    pub authorization: Authorization,
    /// `komodo`: the API key and the API secret.
    pub api_keys: Option<(Credential, Credential)>,
    /// A missing standard entry is an error (`kubernetes`, `argocd`, `komodo`); otherwise the
    /// tile asks without that authentication (unless half of it is written, see
    /// [`Self::may_skip`]).
    pub required: bool,
}

impl TileAuth {
    /// Every credential the tile reads, in the order of the requests' headers.
    #[must_use]
    pub fn credentials(&self) -> Vec<&Credential> {
        let mut out = Vec::new();
        match &self.authorization {
            Authorization::None => {}
            Authorization::Bearer(token) => out.push(token),
            Authorization::Basic { user, password } => {
                if let BasicUser::Entry(c) = user {
                    out.push(c);
                }
                out.push(password);
            }
        }
        if let Some((key, secret)) = &self.api_keys {
            out.push(key);
            out.push(secret);
        }
        out
    }

    /// Whether a missing value of `c` leaves the tile without that authentication instead of
    /// failing: a standard entry of a kind whose authentication is optional, while no field of the
    /// same authentication is written in the file. A written `username` or `password` needs the
    /// standard entry of the other half: without it the tile names the missing entry instead of
    /// dropping the written field and asking without authentication.
    #[must_use]
    pub const fn may_skip(&self, c: &Credential) -> bool {
        c.standard && !self.required && !self.half_written()
    }

    /// Basic authentication with one half written in the file and the other from its standard.
    const fn half_written(&self) -> bool {
        match &self.authorization {
            Authorization::Basic { user, password } => matches!(user, BasicUser::Name(_)) || !password.standard,
            Authorization::None | Authorization::Bearer(_) => false,
        }
    }
}

/// The credentials a status tile reads, with the standards of its kind applied:
///
/// 1. a `token` written in the file: `Bearer`;
/// 2. else `username` and `password` written in the file: basic authentication;
/// 3. else the kind's standard: the standard token (`argocd`, `kubernetes` with a usable name,
///    `gatus`), or basic authentication with the written or standard user and password
///    (`backup-ui`, `crontab-ui`; with one half written, the standard of the other is required,
///    see [`TileAuth::may_skip`]);
/// 4. `komodo` also sends its API key and secret, written or standard.
///
/// A field written in the file always wins over a standard; a `credman:` name that is exactly the
/// field's standard entry counts as the empty field.
#[must_use]
pub fn tile_auth(w: &WallpaperWidget) -> TileAuth {
    let w = as_read(w);
    let w = w.as_ref();
    let required = kind_defaults(w.kind).is_some_and(|d| d.required);
    let username = w.username.trim();
    let standard = |key: &'static str| standard_source(w, key).map(|s| Credential::standard(key, s));
    let authorization = if let Some(token) = &w.token {
        Authorization::Bearer(Credential::written("token", token))
    } else if let (false, Some(password)) = (username.is_empty(), &w.password) {
        Authorization::Basic {
            user: BasicUser::Name(username.to_owned()),
            password: Credential::written("password", password),
        }
    } else if let Some(token) = standard("token") {
        Authorization::Bearer(token)
    } else {
        let user = if username.is_empty() {
            standard("username").map(BasicUser::Entry)
        } else {
            Some(BasicUser::Name(username.to_owned()))
        };
        let password = w.password.as_ref().map(|p| Credential::written("password", p)).or_else(|| standard("password"));
        // Here at least one of them is a standard (`backup-ui`, `crontab-ui`): a user and a
        // password both written are basic authentication above.
        match (user, password) {
            (Some(user), Some(password)) => Authorization::Basic { user, password },
            _ => Authorization::None,
        }
    };
    let api_keys = (w.kind == WidgetKind::Komodo).then(|| {
        let field = |key: &'static str, written: &Option<SecretRef>| match written {
            Some(r) => Some(Credential::written(key, r)),
            None => standard(key),
        };
        field("api_key", &w.api_key).zip(field("api_secret", &w.api_secret))
    });
    TileAuth { authorization, api_keys: api_keys.flatten(), required }
}

/// Whether `reference` of the field `key` of `w` is a `credman:` name under the naming rule whose
/// Vault field is the field's standard source: it counts as the empty field.
fn names_standard(w: &WallpaperWidget, key: &str, reference: Option<&SecretRef>) -> bool {
    match reference {
        Some(SecretRef::CredMan(name)) => VaultSource::from_rule_target(name)
            .is_some_and(|source| standard_source(w, key).is_some_and(|standard| standard == source)),
        _ => false,
    }
}

/// `w` as its credential fields are read: a `credman:` name that is exactly the field's standard
/// entry is taken for the empty field, so the field reads its standard as if it were empty.
fn as_read(w: &WallpaperWidget) -> Cow<'_, WallpaperWidget> {
    let standard = |key: &str, r: &Option<SecretRef>| names_standard(w, key, r.as_ref());
    let (token, password, api_key, api_secret) = (
        standard("token", &w.token),
        standard("password", &w.password),
        standard("api_key", &w.api_key),
        standard("api_secret", &w.api_secret),
    );
    if !(token || password || api_key || api_secret) {
        return Cow::Borrowed(w);
    }
    let mut read = w.clone();
    for (empty, field) in [
        (token, &mut read.token),
        (password, &mut read.password),
        (api_key, &mut read.api_key),
        (api_secret, &mut read.api_secret),
    ] {
        if empty {
            *field = None;
        }
    }
    Cow::Owned(read)
}

/// The Vault field of the standard entry an empty field of `w` reads (`None`: the field has no
/// standard, or it would not be read because another kind of authentication is written in the
/// file). The settings show it as the placeholder of the empty field
/// (`Default: apps/server/argocd/api-tessera#TOKEN`, [`VaultSource::display`]).
#[must_use]
pub fn empty_field_source(w: &WallpaperWidget, key: &str) -> Option<VaultSource> {
    let mut probe = w.clone();
    // The empty field as the tile reads it.
    match key {
        "token" => probe.token = None,
        "password" => probe.password = None,
        "api_key" => probe.api_key = None,
        "api_secret" => probe.api_secret = None,
        "username" => probe.username = String::new(),
        _ => return None,
    }
    tile_auth(&probe)
        .credentials()
        .into_iter()
        .find(|c| c.standard && c.key == key)
        .and_then(Credential::source)
        .cloned()
}

/// The uniform text of the Latinum applications when the entry of `source` is missing: the
/// entry, where Castellan takes it from, and how to store it without Castellan. Tessera has it in
/// English only: it is the detail of `tesserac fx status` and the log, which are English
/// throughout, while a tile names the entry in its own language in a short form (there is no
/// room for more), and the settings are English.
#[must_use]
pub fn missing_entry_text(source: &VaultSource) -> String {
    format!(
        "The entry \"{}\" is missing from the Windows Credential Manager. Castellan creates it from Vault ({}); \
         without Castellan, store it by hand under Settings › Credentials.",
        source.target(),
        source.display()
    )
}

/// A field of an enabled tile that reads an entry under the shared rule (a standard, a `vault:`
/// reference or a `credman:` name under the naming rule).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldUse {
    /// The position of the tile in `[[wallpaper.widgets]]`.
    pub index: usize,
    /// The kind of the tile.
    pub kind: WidgetKind,
    /// The name the tile shows.
    pub name: String,
    /// The key of the field.
    pub key: &'static str,
    /// Where Castellan takes the value from; the entry is its [`VaultSource::target`].
    pub source: VaultSource,
    /// The field is empty (or names its standard entry) and reads its standard.
    pub standard: bool,
}

impl FieldUse {
    /// The path of the field in the configuration (`wallpaper.widgets[2].token`).
    #[must_use]
    pub fn path(&self) -> String {
        format!("wallpaper.widgets[{}].{}", self.index, self.key)
    }
}

/// Fields that name one entry (names ignore case) with different Vault fields, such as
/// `vault:apps/server/team/api-tessera#TOKEN` and `vault:apps/server/Team/api-tessera#TOKEN`, or
/// that name the entry of the update token. The entry could hold the value of either, so none of
/// these fields is read and the entry is not in the app list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The entry as the first field names it.
    pub target: String,
    /// The fields, in the order of the configuration.
    pub uses: Vec<FieldUse>,
}

impl Conflict {
    /// Whether the fields take the name of the update token's entry.
    #[must_use]
    pub fn is_update_token(&self) -> bool {
        self.target.eq_ignore_ascii_case(UPDATE_TOKEN_TARGET)
    }

    /// The different Vault fields, as `<mount>/<path>#<field>`.
    #[must_use]
    pub fn sources(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for u in &self.uses {
            let s = u.source.display();
            if !out.contains(&s) {
                out.push(s);
            }
        }
        out
    }
}

/// Whether the tile `w` is read: the wallpaper and the tile are enabled.
fn read_tile(config: &Config, w: &WallpaperWidget) -> bool {
    config.wallpaper.enabled && w.enabled && w.is_tile()
}

/// Every field of the enabled tiles that reads an entry under the shared rule, by entry name in
/// lower case, in configuration order.
fn uses_by_target(config: &Config) -> BTreeMap<String, Vec<FieldUse>> {
    uses_of(config.wallpaper.widgets.iter().enumerate().filter(|(_, w)| read_tile(config, w)))
}

/// Every field of `tiles` (with their positions) that reads an entry under the shared rule, by
/// entry name in lower case, in the order given.
fn uses_of<'a>(tiles: impl IntoIterator<Item = (usize, &'a WallpaperWidget)>) -> BTreeMap<String, Vec<FieldUse>> {
    let mut groups: BTreeMap<String, Vec<FieldUse>> = BTreeMap::new();
    for (index, w) in tiles {
        if !w.is_tile() {
            continue;
        }
        let auth = tile_auth(w);
        for c in auth.credentials() {
            let Some(source) = c.source() else { continue };
            groups.entry(source.target().to_ascii_lowercase()).or_default().push(FieldUse {
                index,
                kind: w.kind,
                name: w.tile_name(),
                key: c.key,
                source: source.clone(),
                standard: c.standard,
            });
        }
    }
    groups
}

fn is_conflict(key: &str, uses: &[FieldUse]) -> bool {
    key.eq_ignore_ascii_case(UPDATE_TOKEN_TARGET)
        || uses.first().is_some_and(|first| uses.iter().any(|u| u.source != first.source))
}

/// The conflicts of the enabled tiles, by entry name.
#[must_use]
pub fn conflicts(config: &Config) -> Vec<Conflict> {
    uses_by_target(config)
        .into_iter()
        .filter(|(key, uses)| is_conflict(key, uses))
        .filter_map(|(_, uses)| Some(Conflict { target: uses.first()?.source.target(), uses }))
        .collect()
}

/// An entry of the Credential Manager that Tessera reads under the shared rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Needed {
    /// The entry (`apps/server/argocd/api-tessera/TOKEN`).
    pub target: String,
    /// Where Castellan takes the value from.
    pub source: VaultSource,
    /// What it is for, never a value (`Argo CD: Token`).
    pub purpose: String,
}

impl Needed {
    /// Whether this is the update token.
    #[must_use]
    pub fn is_update_token(&self) -> bool {
        self.target == UPDATE_TOKEN_TARGET
    }
}

/// The name of a kind of system, for `purpose`.
const fn kind_label(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Kubernetes => "Kubernetes",
        WidgetKind::Glances => "Glances",
        WidgetKind::CrontabUi => "crontab-ui",
        WidgetKind::BackupUi => "backup-ui",
        WidgetKind::Gatus => "Gatus",
        WidgetKind::ArgoCd => "Argo CD",
        WidgetKind::Komodo => "Komodo",
        WidgetKind::AudioTrace => "audio-trace",
        WidgetKind::Lyrics => "lyrics",
    }
}

fn field_label(key: &str, german: bool) -> &str {
    let (de, en) = match key {
        "token" => ("Token", "token"),
        "username" => ("Benutzername", "user name"),
        "password" => ("Passwort", "password"),
        "api_key" => ("API-Schlüssel", "API key"),
        "api_secret" => ("API-Secret", "API secret"),
        other => (other, other),
    };
    if german { de } else { en }
}

fn purpose(u: &FieldUse, german: bool) -> String {
    let kind = kind_label(u.kind);
    let field = field_label(u.key, german);
    if u.name == kind {
        format!("{kind}: {field}")
    } else if german {
        format!("{kind} „{}“: {field}", u.name)
    } else {
        format!("{kind} \"{}\": {field}", u.name)
    }
}

/// Cuts `text` to at most `max` characters.
fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((i, _)) => text[..i].to_owned(),
        None => text.to_owned(),
    }
}

/// The update token's entry.
#[must_use]
pub fn update_token(german: bool) -> Option<Needed> {
    let (mount, path, field) = UPDATE_TOKEN_SOURCE;
    let purpose = if german { "Update-Token (GitHub-Releases)" } else { "Update token (GitHub releases)" };
    VaultSource::new(mount, path, field).map(|source| Needed {
        target: UPDATE_TOKEN_TARGET.to_owned(),
        source,
        purpose: purpose.to_owned(),
    })
}

/// The entries Tessera reads from the Credential Manager under the shared rule: every empty field
/// with a standard, every `vault:` reference and every `credman:` name under the naming rule of the
/// enabled tiles, and always the update token
/// (`purpose` in German or English). Sorted by entry name in ordinal (byte) order, one entry per
/// name ignoring case (several fields of one entry are named together in `purpose`); the fields of
/// a [`Conflict`] are left out. Not limited: [`app_list`] applies the limits of the file.
#[must_use]
pub fn needed(config: &Config, german: bool) -> Vec<Needed> {
    let mut out: Vec<Needed> = update_token(german).into_iter().collect();
    out.extend(needed_of(uses_by_target(config), german));
    out.sort_by(|a, b| a.target.cmp(&b.target));
    out
}

/// The entries the status tiles among `tiles` read under the shared rule, whether they are
/// enabled or not, as [`needed`] lists them but without the update token: for another program
/// that shows Tessera's tiles (the Stream Deck plugin) and keeps an app list of its own
/// ([`app_list_of`]). Fields whose entries conflict among `tiles` are left out.
#[must_use]
pub fn tile_needed(tiles: &[WallpaperWidget], german: bool) -> Vec<Needed> {
    let mut out = needed_of(uses_of(tiles.iter().enumerate()), german);
    out.sort_by(|a, b| a.target.cmp(&b.target));
    out
}

/// One entry per group of fields (see [`needed`]), the conflicts left out; not sorted.
fn needed_of(groups: BTreeMap<String, Vec<FieldUse>>, german: bool) -> Vec<Needed> {
    let mut out = Vec::new();
    for (key, uses) in groups {
        if is_conflict(&key, &uses) {
            continue;
        }
        let Some(first) = uses.first() else { continue };
        let mut purposes: Vec<String> = Vec::new();
        for u in &uses {
            let p = purpose(u, german);
            if !purposes.contains(&p) {
                purposes.push(p);
            }
        }
        out.push(Needed {
            target: first.source.target(),
            source: first.source.clone(),
            purpose: clip(&purposes.join("; "), MAX_PURPOSE),
        });
    }
    out
}

/// An app list (`%LOCALAPPDATA%\Latinum\credentials\<app>.json`), format 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppList {
    /// The format, [`FORMAT`].
    pub format: u32,
    /// The application, [`APP`].
    pub app: String,
    /// Its display name, [`DISPLAY_NAME`].
    pub display_name: String,
    /// The entries, sorted by `target` (ordinal).
    pub credentials: Vec<AppListEntry>,
}

/// An entry of an app list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppListEntry {
    /// The entry in the Credential Manager.
    pub target: String,
    /// The Vault mount.
    pub mount: String,
    /// The path below the mount.
    pub path: String,
    /// The field.
    pub field: String,
    /// What it is for.
    pub purpose: String,
}

impl AppListEntry {
    fn of(n: &Needed) -> Self {
        Self {
            target: n.target.clone(),
            mount: n.source.mount().to_owned(),
            path: n.source.path().to_owned(),
            field: n.source.field().to_owned(),
            purpose: clip(&n.purpose, MAX_PURPOSE),
        }
    }
}

/// An app list ready to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltList {
    /// The list.
    pub list: AppList,
    /// Its bytes: UTF-8 without a byte order mark, at most [`MAX_BYTES`].
    pub bytes: Vec<u8>,
    /// Entries left out over the limits (the update token never is).
    pub left_out: Vec<String>,
}

/// The bytes of an app list: indented JSON in UTF-8 without a byte order mark, with a final line
/// break.
#[must_use]
pub fn serialize(list: &AppList) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(list).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// The app list of `needed` ([`needed`]): sorted by `target` (ordinal), at most [`MAX_ENTRIES`]
/// entries and [`MAX_BYTES`] bytes. Over a limit, entries are left out from the end of the order,
/// never the update token.
#[must_use]
pub fn app_list(needed: Vec<Needed>) -> BuiltList {
    app_list_of(APP, DISPLAY_NAME, needed)
}

/// [`app_list`] for another application: `app` is its name ([`is_app_name`], also the name of
/// the file, `<app>.json`), `display_name` what Castellan shows (at most [`MAX_DISPLAY_NAME`]
/// characters, cut otherwise).
#[must_use]
pub fn app_list_of(app: &str, display_name: &str, mut needed: Vec<Needed>) -> BuiltList {
    needed.sort_by(|a, b| a.target.cmp(&b.target));
    let mut entries: Vec<AppListEntry> = needed.iter().map(AppListEntry::of).collect();
    let mut left_out = Vec::new();
    let display_name = clip(display_name, MAX_DISPLAY_NAME);
    loop {
        let list = AppList {
            format: FORMAT,
            app: app.to_owned(),
            display_name: display_name.clone(),
            credentials: entries.clone(),
        };
        let bytes = serialize(&list);
        if entries.len() <= MAX_ENTRIES && bytes.len() <= MAX_BYTES {
            left_out.reverse();
            return BuiltList { list, bytes, left_out };
        }
        let Some(at) = entries.iter().rposition(|e| e.target != UPDATE_TOKEN_TARGET) else {
            // Only the update token is left (it always fits).
            left_out.reverse();
            return BuiltList { list, bytes, left_out };
        };
        left_out.push(entries.remove(at).target);
    }
}

/// Whether `app` is a valid application name of an app list (`[a-z][a-z0-9-]{0,31}`).
#[must_use]
pub fn is_app_name(app: &str) -> bool {
    let mut chars = app.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && app.len() <= 32
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Reads an app list and checks every rule of the format: UTF-8 without a byte order mark, at
/// most [`MAX_BYTES`] and [`MAX_ENTRIES`], `format` 1, a valid `app` and `displayName`, every
/// entry a valid Vault field whose `target` follows the rule (or is the update token with its
/// source), `purpose` at most [`MAX_PURPOSE`] characters, sorted by `target` (ordinal) and
/// unique ignoring case. Unknown fields are ignored.
///
/// # Errors
///
/// The first rule that is broken.
pub fn parse_app_list(bytes: &[u8]) -> Result<AppList, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!("larger than {MAX_BYTES} bytes"));
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err("starts with a byte order mark".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "not UTF-8".to_owned())?;
    let list: AppList = serde_json::from_str(text).map_err(|e| format!("not an app list: {e}"))?;
    if list.format != FORMAT {
        return Err(format!("format {} is not supported", list.format));
    }
    if !is_app_name(&list.app) {
        return Err(format!("app '{}' is not a valid name", list.app));
    }
    if list.display_name.is_empty() || list.display_name.chars().count() > MAX_DISPLAY_NAME {
        return Err("displayName must have 1-40 characters".into());
    }
    if list.credentials.len() > MAX_ENTRIES {
        return Err(format!("more than {MAX_ENTRIES} entries"));
    }
    let (mount, path, field) = UPDATE_TOKEN_SOURCE;
    for (i, e) in list.credentials.iter().enumerate() {
        let source = VaultSource::new(&e.mount, &e.path, &e.field)
            .ok_or_else(|| format!("entry {i}: '{}/{}#{}' is not a valid Vault field", e.mount, e.path, e.field))?;
        let update = e.target == UPDATE_TOKEN_TARGET
            && (e.mount.as_str(), e.path.as_str(), e.field.as_str()) == (mount, path, field);
        if e.target != source.target() && !update {
            return Err(format!("entry {i}: target '{}' is not {}", e.target, source.target()));
        }
        if e.target.chars().count() > MAX_RULE_TARGET {
            return Err(format!("entry {i}: target longer than {MAX_RULE_TARGET} characters"));
        }
        if e.purpose.chars().count() > MAX_PURPOSE {
            return Err(format!("entry {i}: purpose longer than {MAX_PURPOSE} characters"));
        }
        if let Some(previous) = i.checked_sub(1).and_then(|p| list.credentials.get(p))
            && previous.target.as_bytes() >= e.target.as_bytes()
        {
            return Err(format!("entry {i}: not sorted by target"));
        }
        if list.credentials[..i].iter().any(|o| o.target.eq_ignore_ascii_case(&e.target)) {
            return Err(format!("entry {i}: target '{}' is listed twice (ignoring case)", e.target));
        }
    }
    Ok(list)
}

/// What [`write_app_list`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// The file already had these bytes; it was not touched.
    Unchanged,
    /// The file was written.
    Written,
}

/// The temporary file of an app list: in the same folder, not ending in `.json` (Castellan reads
/// every `*.json` there).
fn temp_path(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!("{name}.{}.tmp", std::process::id()))
}

/// Writes `bytes` to `path` if the file does not already hold them: atomically (a temporary file
/// of this process in the same folder, then renamed over the file), creating the folder when
/// needed, with one more attempt after [`RETRY_PAUSE`] if the first one fails (Castellan may be
/// reading the file).
///
/// # Errors
///
/// Both attempts failed; nothing of a failed attempt is left behind.
pub fn write_app_list(path: &Path, bytes: &[u8]) -> io::Result<Written> {
    write_app_list_with(path, bytes, &|from, to| fs::rename(from, to), RETRY_PAUSE)
}

/// [`write_app_list`] with the step that replaces the file (`replace(temporary, path)`) given, so
/// that the repeated attempt can be tested.
fn write_app_list_with(
    path: &Path,
    bytes: &[u8],
    replace: &dyn Fn(&Path, &Path) -> io::Result<()>,
    pause: Duration,
) -> io::Result<Written> {
    if fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(Written::Unchanged);
    }
    let attempt = || -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = temp_path(path);
        let written = fs::File::create(&tmp).and_then(|mut f| f.write_all(bytes)).and_then(|()| replace(&tmp, path));
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written
    };
    match attempt() {
        Ok(()) => Ok(Written::Written),
        Err(first) => {
            tracing::debug!(path = %path.display(), error = %first, "writing the app list failed; trying once more");
            std::thread::sleep(pause);
            attempt().map(|()| Written::Written)
        }
    }
}

#[cfg(test)]
mod tests;
