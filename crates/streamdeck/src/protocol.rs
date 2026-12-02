//! The Stream Deck WebSocket API as far as the plugin uses it: the events it receives
//! ([`Incoming`]), the settings of a key ([`Settings`]) and the messages it sends ([`Outgoing`]).
//! Every message is one JSON object in a text frame; fields the plugin does not need are ignored.

use serde::{Deserialize, Serialize};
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
    /// What the inspector sent: `{"request": "tiles"}` asks for the tiles to choose from.
    #[serde(default)]
    pub payload: Value,
}

/// The settings of a key, as the property inspector writes them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The name of the tile (its `name` in the configuration, else the name the tile shows).
    pub tile: String,
    /// The column of the tile the key shows: 2 for the second, anything else for the first.
    pub column: u8,
    /// The page a short press opens instead of the tile's own (`""`: the tile's).
    pub link: String,
}

impl Settings {
    /// The settings in an event (empty ones where they are missing or malformed).
    #[must_use]
    pub fn of(value: &Value) -> Self {
        Self::deserialize(value).unwrap_or_default()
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
            "device":"dev","payload":{"settings":{"tile":"Gatus","column":2},"coordinates":{"column":0,"row":1},
            "controller":"Keypad","isInMultiAction":false}}"#;
        let Some(Incoming::WillAppear(e)) = Incoming::parse(text) else { panic!("not willAppear") };
        assert_eq!(e.context, "ctx1");
        let s = Settings::of(&e.payload.settings);
        assert_eq!(s, Settings { tile: "Gatus".into(), column: 2, link: String::new() });
        assert_eq!(s.column_index(), 1);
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
    fn malformed_settings_are_empty_settings() {
        assert_eq!(Settings::of(&json!({"tile": 5})), Settings::default());
        assert_eq!(Settings::of(&Value::Null), Settings::default());
        assert_eq!(Settings::of(&json!({"tile": "Komodo", "extra": true})).tile, "Komodo");
        assert_eq!(Settings::of(&json!({"column": 7})).column_index(), 0);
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
