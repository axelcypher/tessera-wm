//! The Stream Deck WebSocket API as far as the plugin uses it: the events it receives
//! ([`Incoming`]), the settings of a key ([`Settings`]) and the messages it sends ([`Outgoing`]).
//! Every message is one JSON object in a text frame; fields the plugin does not need are ignored.

use serde::Deserialize;
use serde_json::{Value, json};

/// An event from the Stream Deck application.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum Incoming {
    /// A key of the plugin's action became visible (a profile or page was opened, the action
    /// was placed).
    WillAppear(KeyEvent),
    /// The key is no longer visible.
    WillDisappear(KeyEvent),
    /// The key was pressed.
    KeyDown(KeyEvent),
    /// The key was released.
    KeyUp(KeyEvent),
    /// The key's settings changed (by its property inspector).
    DidReceiveSettings(KeyEvent),
    /// A message from the key's property inspector.
    SendToPlugin(InspectorEvent),
    /// The computer woke up from sleep.
    SystemDidWakeUp,
    /// The plugin's global settings (the answer to [`Outgoing::GetGlobalSettings`]).
    DidReceiveGlobalSettings(GlobalSettingsEvent),
    /// An event the plugin does not handle.
    #[serde(other)]
    Other,
}

impl Incoming {
    /// The event in a text frame (`None`: not JSON or not an event).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    /// The event's name in the SDK, for the log.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::WillAppear(_) => "willAppear",
            Self::WillDisappear(_) => "willDisappear",
            Self::KeyDown(_) => "keyDown",
            Self::KeyUp(_) => "keyUp",
            Self::DidReceiveSettings(_) => "didReceiveSettings",
            Self::SendToPlugin(_) => "sendToPlugin",
            Self::SystemDidWakeUp => "systemDidWakeUp",
            Self::DidReceiveGlobalSettings(_) => "didReceiveGlobalSettings",
            Self::Other => "another event",
        }
    }
}

/// An event of one key.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct KeyEvent {
    /// The action's identifier.
    pub action: String,
    /// The key (an opaque value, the same while the key exists).
    pub context: String,
    /// The key's settings.
    #[serde(default)]
    pub payload: KeyPayload,
}

/// The part of a key event's payload the plugin reads.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct KeyPayload {
    /// The key's settings as stored by the Stream Deck application.
    #[serde(default)]
    pub settings: Value,
}

/// A message from a key's property inspector.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct InspectorEvent {
    /// The action's identifier.
    pub action: String,
    /// The key the inspector belongs to.
    pub context: String,
    /// What the inspector sent: `{"request": "check", "settings": {…}}` asks what the settings
    /// mean, with `"confirm": true` also confirms their tile on this computer.
    #[serde(default)]
    pub payload: Value,
}

/// The plugin's global settings, kept by the Stream Deck application.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct GlobalSettingsEvent {
    /// The settings.
    #[serde(default)]
    pub payload: KeyPayload,
}

/// The longest text the plugin takes from a setting (longer ones are cut).
const MAX_SETTING: usize = 2048;

/// The settings of a key, as its property inspector writes them: the tile the key shows, set up
/// on the key itself (see [`crate::setup`]). Every field is read on its own: a missing or
/// malformed one is empty, the others stay.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    /// The kind of the tile, as in Tessera (`kubernetes`, `glances`, `crontab-ui`, `backup-ui`,
    /// `gatus`, `argocd`, `komodo`; `""`: not set up).
    pub kind: String,
    /// The address of the system.
    pub url: String,
    /// The name the key shows (`""`: the kind's, else the first part of the host).
    pub name: String,
    /// The column of the tile the key shows: 2 for the second, anything else for the first.
    pub column: u8,
    /// The page a short press opens instead of the tile's own (`""`: the tile's).
    pub link: String,
    /// The language of the tile's texts: `de`, `en` or anything else for that of Windows.
    pub language: String,
    /// Seconds between two fetches.
    pub refresh: Option<f64>,
    /// From this load in percent on, values turn yellow.
    pub warn_at: Option<f64>,
    /// From this load in percent on, values turn red.
    pub critical_at: Option<f64>,
    /// `kubernetes`: show the free space of Longhorn (`None`: yes).
    pub longhorn: Option<bool>,
    /// `glances`: the mount points to show, separated by commas or lines (`""`: every disk).
    pub mounts: String,
    /// A reference to the token (`credman:`, `env:` or `vault:`; `""`: the standard entry).
    pub token: String,
    /// The user name of basic authentication (`""`: the standard entry where the kind has one).
    pub username: String,
    /// A reference to the password of basic authentication.
    pub password: String,
    /// `komodo`: a reference to the API key.
    pub api_key: String,
    /// `komodo`: a reference to the API secret.
    pub api_secret: String,
}

impl Settings {
    /// The settings in an event.
    #[must_use]
    pub fn of(value: &Value) -> Self {
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(|s| s.char_indices().nth(MAX_SETTING).map_or(s, |(at, _)| &s[..at]).to_owned())
                .unwrap_or_default()
        };
        let number = |key: &str| {
            let v = value.get(key)?;
            v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).filter(|n: &f64| n.is_finite())
        };
        let column = value.get("column").and_then(|v| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()));
        Self {
            kind: text("kind"),
            url: text("url"),
            name: text("name"),
            column: if column == Some(2) { 2 } else { 1 },
            link: text("link"),
            language: text("language"),
            refresh: number("refresh"),
            warn_at: number("warn_at"),
            critical_at: number("critical_at"),
            longhorn: value.get("longhorn").and_then(Value::as_bool),
            mounts: text("mounts"),
            token: text("token"),
            username: text("username"),
            password: text("password"),
            api_key: text("api_key"),
            api_secret: text("api_secret"),
        }
    }

    /// The index of the column to show (0 or 1).
    #[must_use]
    pub fn column_index(&self) -> usize {
        usize::from(self.column == 2)
    }
}

/// A message to the Stream Deck application.
#[derive(Debug, Clone, PartialEq)]
pub enum Outgoing {
    /// The registration, the first message after connecting.
    Register {
        /// `registerEvent` from the command line.
        event: String,
        /// `pluginUUID` from the command line.
        uuid: String,
    },
    /// The image of a key (a data URL).
    SetImage {
        /// The key.
        context: String,
        /// `data:image/svg+xml;charset=utf8,…`.
        image: String,
    },
    /// Opens a page in the default browser.
    OpenUrl(String),
    /// Shows the check mark on a key for a moment.
    ShowOk(String),
    /// Shows the warning triangle on a key for a moment.
    ShowAlert(String),
    /// A message to the property inspector of a key.
    SendToPropertyInspector {
        /// The action's identifier.
        action: String,
        /// The key.
        context: String,
        /// The content.
        payload: Value,
    },
    /// A line for the Stream Deck application's log.
    Log(String),
    /// Asks for the plugin's global settings ([`Incoming::DidReceiveGlobalSettings`]).
    GetGlobalSettings {
        /// `pluginUUID` from the command line.
        uuid: String,
    },
    /// Stores the plugin's global settings.
    SetGlobalSettings {
        /// `pluginUUID` from the command line.
        uuid: String,
        /// The settings.
        settings: Value,
    },
}

impl Outgoing {
    /// The message as JSON text.
    #[must_use]
    pub fn to_json(&self) -> String {
        let value = match self {
            Self::Register { event, uuid } => json!({ "event": event, "uuid": uuid }),
            Self::SetImage { context, image } => {
                json!({ "event": "setImage", "context": context, "payload": { "image": image, "target": 0 } })
            }
            Self::OpenUrl(url) => json!({ "event": "openUrl", "payload": { "url": url } }),
            Self::ShowOk(context) => json!({ "event": "showOk", "context": context }),
            Self::ShowAlert(context) => json!({ "event": "showAlert", "context": context }),
            Self::SendToPropertyInspector { action, context, payload } => {
                json!({ "event": "sendToPropertyInspector", "action": action, "context": context, "payload": payload })
            }
            Self::Log(message) => json!({ "event": "logMessage", "payload": { "message": message } }),
            Self::GetGlobalSettings { uuid } => json!({ "event": "getGlobalSettings", "context": uuid }),
            Self::SetGlobalSettings { uuid, settings } => {
                json!({ "event": "setGlobalSettings", "context": uuid, "payload": settings })
            }
        };
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_events_and_their_settings_are_read() {
        let text = r#"{"action":"io.github.axelcypher.tessera.tile","event":"willAppear","context":"ctx1",
            "device":"dev","payload":{"settings":{"kind":"gatus","url":"https://gatus.example.internal","column":2},
            "coordinates":{"column":0,"row":1},"controller":"Keypad","isInMultiAction":false}}"#;
        let Some(Incoming::WillAppear(e)) = Incoming::parse(text) else { panic!("not willAppear") };
        assert_eq!(e.context, "ctx1");
        let s = Settings::of(&e.payload.settings);
        assert_eq!(
            s,
            Settings {
                kind: "gatus".into(),
                url: "https://gatus.example.internal".into(),
                column: 2,
                ..Settings::of(&Value::Null)
            }
        );
        assert_eq!(s.column_index(), 1);
    }

    #[test]
    fn global_settings_are_read_and_written() {
        let text = r#"{"event":"didReceiveGlobalSettings","payload":{"settings":{"tiles":[]}}}"#;
        let Some(Incoming::DidReceiveGlobalSettings(e)) = Incoming::parse(text) else { panic!("not the settings") };
        assert_eq!(e.payload.settings, json!({"tiles": []}));
        let v: Value = serde_json::from_str(&Outgoing::GetGlobalSettings { uuid: "u".into() }.to_json()).unwrap();
        assert_eq!(v, json!({"event": "getGlobalSettings", "context": "u"}));
        let set = Outgoing::SetGlobalSettings { uuid: "u".into(), settings: json!({"tiles": []}) };
        let v: Value = serde_json::from_str(&set.to_json()).unwrap();
        assert_eq!(v, json!({"event": "setGlobalSettings", "context": "u", "payload": {"tiles": []}}));
    }

    #[test]
    fn other_events_and_broken_text_are_told_apart() {
        assert_eq!(Incoming::parse(r#"{"event":"deviceDidConnect","device":"d"}"#), Some(Incoming::Other));
        assert_eq!(Incoming::parse(r#"{"event":"systemDidWakeUp"}"#), Some(Incoming::SystemDidWakeUp));
        assert_eq!(Incoming::parse("not json"), None);
        // A key event without its context is not a key event.
        assert_eq!(Incoming::parse(r#"{"event":"keyDown","action":"a"}"#), None);
    }

    #[test]
    fn each_setting_is_read_on_its_own() {
        let s = Settings::of(&json!({"kind": 5, "url": "https://k.example.internal", "refresh": "30",
            "warn_at": "x", "longhorn": false, "column": "2", "extra": true}));
        assert_eq!(s.kind, "", "a malformed field is empty");
        assert_eq!(s.url, "https://k.example.internal", "the others stay");
        assert_eq!((s.refresh, s.warn_at, s.longhorn, s.column), (Some(30.0), None, Some(false), 2));
        assert_eq!(Settings::of(&Value::Null).column, 1);
        assert_eq!(Settings::of(&json!({"column": 7})).column_index(), 0);
        assert_eq!(Settings::of(&json!({"name": "x".repeat(5000)})).name.len(), MAX_SETTING, "long texts are cut");
    }

    #[test]
    fn messages_have_the_shape_of_the_api() {
        let v: Value =
            serde_json::from_str(&Outgoing::SetImage { context: "c".into(), image: "data:x".into() }.to_json())
                .unwrap();
        assert_eq!(v, json!({"event": "setImage", "context": "c", "payload": {"image": "data:x", "target": 0}}));
        let v: Value = serde_json::from_str(&Outgoing::OpenUrl("https://g.example.internal".into()).to_json()).unwrap();
        assert_eq!(v, json!({"event": "openUrl", "payload": {"url": "https://g.example.internal"}}));
        let v: Value =
            serde_json::from_str(&Outgoing::Register { event: "registerPlugin".into(), uuid: "u".into() }.to_json())
                .unwrap();
        assert_eq!(v, json!({"event": "registerPlugin", "uuid": "u"}));
    }
}
