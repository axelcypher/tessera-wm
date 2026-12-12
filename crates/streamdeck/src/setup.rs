//! The tile of a key, set up on the key itself: its [`Settings`] become a status tile of the kind
//! Tessera knows ([`WallpaperWidget`]), with the same defaults, so that it is fetched and drawn
//! exactly as on Tessera's wallpaper. Nothing is read from Tessera's configuration. Fields the kind
//! does not read (the settings page hides them) are left out. [`hints`] names what Tessera's
//! configuration check warns about for such a tile.

use tessera_config::credentials::{field_default, tile_auth};
use tessera_config::secret::SecretRef;
use tessera_config::widget::{
    DEFAULT_CRITICAL_AT, DEFAULT_REFRESH, DEFAULT_WARN_AT, LEVEL_RANGE, REFRESH_RANGE, TileLanguage, WallpaperWidget,
    WebTarget, WidgetKind,
};
use tessera_homelab::TileQuery;

use crate::protocol::Settings;

/// The kinds a key can show, in the order of the settings page.
pub const KINDS: [WidgetKind; 7] = [
    WidgetKind::Kubernetes,
    WidgetKind::Glances,
    WidgetKind::CrontabUi,
    WidgetKind::BackupUi,
    WidgetKind::Gatus,
    WidgetKind::ArgoCd,
    WidgetKind::Komodo,
];

/// The longest name a key keeps.
pub const MAX_NAME: usize = 40;
/// The most mount points a Glances key shows.
const MAX_MOUNTS: usize = 16;

/// Why the settings of a key make no tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// No kind chosen yet.
    NotSetUp,
    /// A kind the plugin does not know.
    Kind,
    /// No address.
    NoAddress,
    /// An address that cannot be asked (not `http://` or `https://`, or with a user name in it).
    Address,
    /// A credential field that is not a reference (`credman:`, `env:` or `vault:`).
    Credential(Field),
}

/// A credential field of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// `token`.
    Token,
    /// `password`.
    Password,
    /// `api_key`.
    ApiKey,
    /// `api_secret`.
    ApiSecret,
}

/// Something about the settings of a working tile that Tessera's configuration check warns
/// about; the tile works anyway.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    /// The own link cannot be opened (a short press opens the tile's page instead).
    Link,
    /// The credentials go over `http://`, unencrypted.
    Unencrypted,
    /// A user name without a password (and no standard entry for the password).
    NoPassword,
    /// A password without a user name (and no standard entry for the user name).
    NoUser,
    /// Kubernetes without a token reference and without a name its standard entry can carry.
    KubernetesName,
    /// `warn_at` above `critical_at`: values turn red without turning yellow first.
    WarnAboveCritical,
}

impl Hint {
    /// The settings field the hint is about.
    #[must_use]
    pub const fn field(self) -> &'static str {
        match self {
            Self::Link => "link",
            Self::Unencrypted => "url",
            Self::NoPassword => "password",
            Self::NoUser => "username",
            Self::KubernetesName => "name",
            Self::WarnAboveCritical => "warn_at",
        }
    }
}

/// Whether the kind reads `username` and `password` (all but Komodo, which has API keys).
#[must_use]
pub fn reads_basic(kind: WidgetKind) -> bool {
    kind != WidgetKind::Komodo
}

/// Whether the kind reads `api_key` and `api_secret` (Komodo).
#[must_use]
pub fn reads_api_keys(kind: WidgetKind) -> bool {
    kind == WidgetKind::Komodo
}

/// The kind named `name` in the settings (the names of `tessera.toml`), if a key can show it.
#[must_use]
pub fn kind_of(name: &str) -> Option<WidgetKind> {
    let kind: WidgetKind = serde_json::from_value(serde_json::Value::String(name.trim().to_owned())).ok()?;
    KINDS.contains(&kind).then_some(kind)
}

/// The tile the settings describe.
///
/// # Errors
///
/// What is missing or wrong, see [`Problem`].
pub fn tile(settings: &Settings) -> Result<WallpaperWidget, Problem> {
    if settings.kind.trim().is_empty() {
        return Err(Problem::NotSetUp);
    }
    let kind = kind_of(&settings.kind).ok_or(Problem::Kind)?;
    let reference = |text: &str, field| {
        let text = text.trim();
        if text.is_empty() {
            Ok(None)
        } else {
            SecretRef::parse(text).map(Some).map_err(|_| Problem::Credential(field))
        }
    };
    let (lo, hi) = REFRESH_RANGE;
    let (low, high) = (f64::from(LEVEL_RANGE.0), f64::from(LEVEL_RANGE.1));
    let percent = |value: Option<f64>, default: f32| value.map_or(default, |v| v.clamp(low, high) as f32);
    let (basic, keys) = (reads_basic(kind), reads_api_keys(kind));
    let tile = WallpaperWidget {
        kind,
        name: clip(settings.name.trim(), MAX_NAME).to_owned(),
        url: settings.url.trim().to_owned(),
        link: None,
        token: reference(&settings.token, Field::Token)?,
        username: if basic { settings.username.trim().to_owned() } else { String::new() },
        password: if basic { reference(&settings.password, Field::Password)? } else { None },
        api_key: if keys { reference(&settings.api_key, Field::ApiKey)? } else { None },
        api_secret: if keys { reference(&settings.api_secret, Field::ApiSecret)? } else { None },
        refresh: settings.refresh.map_or(DEFAULT_REFRESH, |r| (r as f32).clamp(lo, hi)),
        warn_at: percent(settings.warn_at, DEFAULT_WARN_AT),
        critical_at: percent(settings.critical_at, DEFAULT_CRITICAL_AT),
        language: match settings.language.trim() {
            "de" => TileLanguage::De,
            "en" => TileLanguage::En,
            _ => TileLanguage::Auto,
        },
        longhorn: settings.longhorn.unwrap_or(true),
        mounts: if kind == WidgetKind::Glances {
            settings
                .mounts
                .split([',', '\n'])
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .take(MAX_MOUNTS)
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        },
        ..WallpaperWidget::default()
    };
    if tile.url.is_empty() {
        return Err(Problem::NoAddress);
    }
    if TileQuery::of(&tile).is_none() {
        return Err(Problem::Address);
    }
    Ok(tile)
}

/// What Tessera's configuration check would warn about for `tile` (made from `settings`).
#[must_use]
pub fn hints(settings: &Settings, tile: &WallpaperWidget) -> Vec<Hint> {
    let mut out = Vec::new();
    let link = settings.link.trim();
    if !link.is_empty() && WebTarget::of(link).is_none() {
        out.push(Hint::Link);
    }
    let auth = tile_auth(tile);
    let sends_secret = auth.credentials().iter().any(|c| !auth.may_skip(c));
    if sends_secret && tile.url.to_ascii_lowercase().starts_with("http://") {
        out.push(Hint::Unencrypted);
    }
    match (tile.username.trim().is_empty(), tile.password.is_none()) {
        (false, true) if field_default(tile.kind, "password").is_none() => out.push(Hint::NoPassword),
        (true, false) if field_default(tile.kind, "username").is_none() => out.push(Hint::NoUser),
        _ => {}
    }
    if tile.kind == WidgetKind::Kubernetes && tile.token.is_none() && auth.credentials().is_empty() {
        out.push(Hint::KubernetesName);
    }
    if tile.warn_at > tile.critical_at {
        out.push(Hint::WarnAboveCritical);
    }
    out
}

/// At most `max` characters of `text`.
fn clip(text: &str, max: usize) -> &str {
    text.char_indices().nth(max).map_or(text, |(at, _)| &text[..at])
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use tessera_config::credentials::tile_needed;

    use super::*;

    fn settings(value: Value) -> Settings {
        Settings::of(&value)
    }

    #[test]
    fn a_key_set_up_with_kind_and_address_is_a_tile_with_tesseras_defaults() {
        let tile = tile(&settings(json!({"kind": "gatus", "url": " https://gatus.example.internal "}))).unwrap();
        assert_eq!(tile.kind, WidgetKind::Gatus);
        assert_eq!(tile.url, "https://gatus.example.internal");
        assert_eq!(tile.tile_name(), "Gatus");
        assert_eq!((tile.refresh, tile.warn_at, tile.critical_at), (15.0, 85.0, 95.0));
        assert_eq!(tile.language, TileLanguage::Auto);
        assert!(tile.is_tile() && TileQuery::of(&tile).is_some());
        let entries: Vec<String> = tile_needed(&[tile], true).into_iter().map(|n| n.target).collect();
        assert_eq!(entries, ["apps/server/gatus/api-tessera/TOKEN"], "the standard entry, as in Tessera");
    }

    #[test]
    fn every_kind_of_tessera_can_be_set_up_and_nothing_else() {
        for name in ["kubernetes", "glances", "crontab-ui", "backup-ui", "gatus", "argocd", "komodo"] {
            assert!(kind_of(name).is_some(), "{name}");
        }
        for name in ["lyrics", "audio-trace", "Gatus", ""] {
            assert_eq!(kind_of(name), None, "{name}");
        }
        assert_eq!(tile(&settings(json!({"kind": "lyrics", "url": "https://x.example.internal"}))), Err(Problem::Kind));
    }

    #[test]
    fn missing_or_wrong_parts_are_named() {
        assert_eq!(tile(&settings(json!({}))), Err(Problem::NotSetUp));
        assert_eq!(tile(&settings(json!({"kind": "komodo", "url": "  "}))), Err(Problem::NoAddress));
        for url in ["komodo.example.internal", "ftp://komodo.example.internal", "https://user:pw@k.example.internal"] {
            assert_eq!(tile(&settings(json!({"kind": "komodo", "url": url}))), Err(Problem::Address), "{url}");
        }
        let plain = json!({"kind": "argocd", "url": "https://argocd.example.internal", "token": "abc123"});
        assert_eq!(tile(&settings(plain)), Err(Problem::Credential(Field::Token)), "a token itself is refused");
        let secret = json!({"kind": "komodo", "url": "https://k.example.internal", "api_secret": "s3cret"});
        assert_eq!(tile(&settings(secret)), Err(Problem::Credential(Field::ApiSecret)));
    }

    #[test]
    fn the_details_of_a_key_reach_the_tile() {
        let tile = tile(&settings(json!({
            "kind": "glances", "url": "http://vm-docker-01.example.internal:61208", "name": " Docker ",
            "refresh": 1, "warn_at": 70, "critical_at": 500, "language": "en",
            "mounts": "/, /data\n /srv ,", "token": "credman:proxy-token"
        })))
        .unwrap();
        assert_eq!(tile.tile_name(), "Docker");
        assert_eq!((tile.refresh, tile.warn_at, tile.critical_at), (5.0, 70.0, 100.0), "clamped to Tessera's ranges");
        assert_eq!(tile.language, TileLanguage::En);
        assert_eq!(tile.mounts, ["/", "/data", "/srv"]);
        assert_eq!(tile.token, Some(SecretRef::CredMan("proxy-token".into())));
        let k8s = super::tile(&settings(json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443",
            "name": "evangelion", "longhorn": false})))
        .unwrap();
        assert!(!k8s.longhorn);
        let entries: Vec<String> = tile_needed(&[k8s], false).into_iter().map(|n| n.target).collect();
        assert_eq!(entries, ["apps/server/evangelion/api-tessera/TOKEN"], "named after the key's name");
    }

    #[test]
    fn fields_the_kind_does_not_read_are_left_out() {
        let wrong = json!({"kind": "komodo", "url": "https://k.example.internal", "password": "typed",
            "username": "u", "mounts": "/", "api_key": "credman:k"});
        let komodo = tile(&settings(wrong)).unwrap();
        assert_eq!((komodo.password, komodo.username.as_str()), (None, ""), "Komodo has API keys");
        assert!(komodo.mounts.is_empty());
        let gatus = tile(&settings(json!({"kind": "gatus", "url": "https://g.example.internal", "api_secret": "x"})));
        assert!(gatus.unwrap().api_secret.is_none(), "only Komodo has API keys");
    }

    #[test]
    fn hints_name_what_tessera_warns_about() {
        let hints_of = |value: Value| {
            let s = settings(value);
            hints(&s, &tile(&s).unwrap())
        };
        assert!(hints_of(json!({"kind": "gatus", "url": "https://g.example.internal"})).is_empty());
        assert_eq!(hints_of(json!({"kind": "argocd", "url": "http://a.example.internal"})), [Hint::Unencrypted]);
        assert!(
            hints_of(json!({"kind": "gatus", "url": "http://g.example.internal"})).is_empty(),
            "Gatus answers without its token as well"
        );
        assert_eq!(
            hints_of(json!({"kind": "gatus", "url": "https://g.example.internal", "link": "javascript:x"})),
            [Hint::Link]
        );
        assert_eq!(
            hints_of(json!({"kind": "glances", "url": "https://h.example.internal", "username": "u"})),
            [Hint::NoPassword]
        );
        assert_eq!(
            hints_of(json!({"kind": "glances", "url": "https://h.example.internal", "password": "credman:p"})),
            [Hint::NoUser]
        );
        assert!(
            hints_of(json!({"kind": "backup-ui", "url": "https://b.example.internal", "username": "u"})).is_empty(),
            "backup-ui has a standard entry for the password"
        );
        let k8s = json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443", "name": "My Cluster"});
        assert_eq!(hints_of(k8s), [Hint::KubernetesName]);
        let named = json!({"kind": "kubernetes", "url": "https://k3s.example.internal:6443", "name": "cluster-a"});
        assert!(hints_of(named).is_empty());
        let levels = json!({"kind": "glances", "url": "https://h.example.internal", "warn_at": 90, "critical_at": 80});
        assert_eq!(hints_of(levels), [Hint::WarnAboveCritical]);
        assert_eq!(Hint::KubernetesName.field(), "name");
    }

    #[test]
    fn a_long_name_is_cut() {
        let tile =
            tile(&settings(json!({"kind": "gatus", "url": "https://g.example.internal", "name": "n".repeat(99)})))
                .unwrap();
        assert_eq!(tile.name.chars().count(), MAX_NAME);
    }
}
