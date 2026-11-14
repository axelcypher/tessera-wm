//! What a device's status means: the kind of problem, where its cause lies, and the status in
//! words for the settings app and `tesserac fx rgb-status` ([`DeviceStatus::summary`]).
//!
//! Workers classify every failure when they make it ([`Problem`]): the network helpers by the
//! socket error (a name that does not resolve, no answer, a refusal), the USB backends by what
//! the system reports when they open or write the device (not connected, in use), the protocols
//! by what the device answers. [`Problem::cause`] turns that into the question the user has:
//! is it the network, the device, another program, the configuration or Tessera?

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{ConnectionState, DeviceStatus};

/// What kind of problem a device has, and so where to look for its cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Problem {
    /// The name of the host does not resolve (DNS).
    NameNotResolved,
    /// The host does not answer: a timeout, the host or its network is unreachable.
    Unreachable,
    /// The host answers but refuses the connection: the service is not running on that port.
    Refused,
    /// No matching USB device is connected (unplugged, switched off, or the `match` does not fit).
    NotFound,
    /// The device is there but cannot be used: another program holds it, or access is denied.
    InUse,
    /// The device is connected but stopped replying.
    NoReply,
    /// The device answered something Tessera does not understand.
    Protocol,
    /// The device is reachable but does not take Tessera's data (a setting of the device, such
    /// as WLED's "Receive UDP realtime").
    Ignored,
    /// The configuration does not fit the device (no such controller or zone, a missing host).
    Config,
    /// Tessera itself failed (no worker thread, an internal error).
    Internal,
}

/// Where the cause of a problem lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cause {
    /// The network or the device's place in it (Wi-Fi, address, DNS, firewall) – or the device
    /// is off: from the network, the two look the same.
    Network,
    /// The device itself or its own settings (unplugged, firmware, a service not running).
    Device,
    /// Another program that holds the device (the vendor's software, SignalRGB, OpenRGB).
    OtherProgram,
    /// Tessera's configuration does not fit the device.
    Configuration,
    /// Tessera itself.
    Tessera,
}

impl Problem {
    /// Where the cause lies.
    #[must_use]
    pub const fn cause(self) -> Cause {
        match self {
            Self::NameNotResolved | Self::Unreachable => Cause::Network,
            Self::Refused | Self::NotFound | Self::NoReply | Self::Protocol | Self::Ignored => Cause::Device,
            Self::InUse => Cause::OtherProgram,
            Self::Config => Cause::Configuration,
            Self::Internal => Cause::Tessera,
        }
    }

    /// A few words for the problem ("Unreachable").
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::NameNotResolved => "Name not resolved",
            Self::Unreachable => "Unreachable",
            Self::Refused => "Connection refused",
            Self::NotFound => "Not found",
            Self::InUse => "In use",
            Self::NoReply => "Not responding",
            Self::Protocol => "Protocol error",
            Self::Ignored => "Not receiving",
            Self::Config => "Configuration problem",
            Self::Internal => "Tessera error",
        }
    }

    /// What the problem means and what to check, in one or two sentences.
    #[must_use]
    pub const fn advice(self) -> &'static str {
        match self {
            Self::NameNotResolved => "The host name does not resolve: check the name, or use the device's IP address.",
            Self::Unreachable => {
                "The device does not answer on the network: it may be off, out of Wi-Fi range or have a new \
                 address. Tessera keeps trying."
            }
            Self::Refused => {
                "The host answers but refuses the connection: the service (for example the OpenRGB SDK server) is \
                 not running, or listens on another port."
            }
            Self::NotFound => {
                "No matching USB device is connected: check that it is plugged in, and the `match` if one is set. \
                 Tessera keeps looking."
            }
            Self::InUse => {
                "The device is there, but another program holds it (the vendor's software, SignalRGB or OpenRGB): \
                 close that program, or let it stop controlling the lighting."
            }
            Self::NoReply => {
                "The device is connected but stopped replying: another program may be talking to it, or it needs to \
                 be plugged in again."
            }
            Self::Protocol => "The device answered something Tessera does not understand (firmware or version).",
            Self::Ignored => "The device answers, but does not take Tessera's data: check the device's settings.",
            Self::Config => {
                "The configuration does not fit the device: see the message and correct the device's entry."
            }
            Self::Internal => "Tessera itself failed: please report it with the log (`tesserac log`).",
        }
    }
}

impl Cause {
    /// Where the cause lies, in words ("network or device – not Tessera").
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Network => "network or device – not Tessera",
            Self::Device => "the device or its settings – not Tessera",
            Self::OtherProgram => "another program – not Tessera",
            Self::Configuration => "Tessera's configuration",
            Self::Tessera => "Tessera itself",
        }
    }
}

/// Timing of a device's connection, filled in by [`DeviceManager::devices`](crate::DeviceManager::devices).
///
/// Times are milliseconds since the Unix epoch, so that a client (another process on the same
/// PC) can show "3 s ago" without asking again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    /// When the device entered its current state and problem (a new error message of the same
    /// kind keeps the time; while a row of failed attempts lasts, the time the row began).
    /// `None` for a device without a connection (disabled, or left out for its configuration).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// When a frame (or black) was last handed to the device without an error. Over UDP (WLED)
    /// this only means it was sent; [`answered`](Self::answered) says whether the device is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_frame: Option<u64>,
    /// Failed connection attempts in a row. A connection that fails again before it was stable
    /// for 10 s does not end the row (a flapping connection), nor its `since`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub attempts: u32,
    /// When the next connection attempt is due (while the device is failed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<u64>,
    /// Devices that never answer a frame (WLED): when the device last answered the reachability
    /// check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered: Option<u64>,
}

/// For `skip_serializing_if` (which passes a reference).
const fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// How a status looks at a glance (the colour of its dot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    /// Working.
    Ok,
    /// Connecting for the first time.
    Pending,
    /// Working with a problem, or a short interruption (reconnecting).
    Warning,
    /// Not working.
    Error,
    /// Disabled.
    Off,
}

/// A device's status in words ([`DeviceStatus::summary`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// The colour of its dot.
    pub level: Level,
    /// A few words ("Connected", "Unreachable", "Reconnecting").
    pub title: &'static str,
    /// Where the cause lies, while there is a problem.
    pub cause: Option<Cause>,
    /// One or two sentences: what it means and what to check (the error message itself is
    /// [`DeviceStatus::error`]).
    pub advice: &'static str,
}

/// For how long a failure after a working connection counts as "reconnecting" (a short
/// interruption) rather than as the problem itself.
pub const RECONNECTING_FOR_MS: u64 = 60_000;

impl DeviceStatus {
    /// The status in words, at the time `now` (milliseconds since the Unix epoch, see
    /// [`now_ms`]).
    ///
    /// * disabled devices are `Off`; a device that is connecting for the first time is `Pending`;
    /// * a connected device is `Ok`, or `Warning` while it has a problem nevertheless (a WLED
    ///   controller that does not answer the reachability check: Tessera keeps sending);
    /// * a failed device that worked before and failed less than [`RECONNECTING_FOR_MS`] ago is
    ///   `Warning` "Reconnecting"; otherwise it is `Error`, titled by its problem.
    #[must_use]
    pub fn summary(&self, now: u64) -> Summary {
        let problem = self.problem.or_else(|| self.error.as_ref().map(|_| Problem::Protocol));
        let cause = problem.map(Problem::cause);
        let advice = problem.map_or("", Problem::advice);
        match self.state {
            ConnectionState::Disabled if self.error.is_some() => {
                Summary { level: Level::Off, title: "Left out", cause, advice }
            }
            ConnectionState::Disabled => Summary {
                level: Level::Off,
                title: "Disabled",
                cause: None,
                advice: "Switched off in the configuration (enabled = false).",
            },
            ConnectionState::Connecting => Summary {
                level: Level::Pending,
                title: "Connecting",
                cause: None,
                advice: "Tessera is connecting to the device.",
            },
            ConnectionState::Connected => match problem {
                None => {
                    Summary { level: Level::Ok, title: "Connected", cause: None, advice: "Tessera drives the device." }
                }
                Some(Problem::Unreachable) => Summary {
                    level: Level::Warning,
                    title: "Not answering",
                    cause,
                    advice: "Tessera keeps sending, but the device does not answer: the frames are probably lost on \
                             the network (weak Wi-Fi, a busy access point), or the device is off.",
                },
                Some(p) => Summary { level: Level::Warning, title: p.title(), cause, advice },
            },
            ConnectionState::Failed => {
                let since = self.activity.since.unwrap_or(now);
                let worked = self.activity.last_frame.is_some();
                let recent = now.saturating_sub(since) < RECONNECTING_FOR_MS;
                let transient = !matches!(problem, Some(Problem::Config | Problem::Internal));
                if worked && recent && transient {
                    Summary { level: Level::Warning, title: "Reconnecting", cause, advice }
                } else {
                    Summary { level: Level::Error, title: problem.map_or("Failed", Problem::title), cause, advice }
                }
            }
        }
    }
}

impl DeviceStatus {
    /// The timing of the connection in a few short parts ("since 3 min", "last frame now",
    /// "last answer 5 min ago", "4 failed attempts", "next attempt in 12 s"); nothing for a
    /// disabled device.
    #[must_use]
    pub fn timing(&self, now: u64) -> Vec<String> {
        if self.state == ConnectionState::Disabled {
            return Vec::new();
        }
        let a = &self.activity;
        let mut parts = Vec::new();
        if let Some(t) = a.since {
            parts.push(format!("since {}", ago(now, t)));
        }
        parts.push(match a.last_frame {
            Some(t) if now.saturating_sub(t) < 1000 => "last frame now".to_owned(),
            Some(t) => format!("last frame {} ago", ago(now, t)),
            None => "no frame yet".to_owned(),
        });
        if let Some(t) = a.answered {
            parts.push(match now.saturating_sub(t) {
                0..1000 => "last answer now".to_owned(),
                _ => format!("last answer {} ago", ago(now, t)),
            });
        }
        match a.attempts {
            0 => {}
            1 => parts.push("1 failed attempt".to_owned()),
            n => parts.push(format!("{n} failed attempts")),
        }
        if let Some(t) = a.retry_at.filter(|_| self.state == ConnectionState::Failed) {
            parts.push(format!("next attempt in {}", until(now, t)));
        }
        parts
    }
}

/// The current time in milliseconds since the Unix epoch (0 if the clock is before it).
#[must_use]
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// How long ago `then` was at `now` (both from [`now_ms`]), in a few characters: "now", "12 s",
/// "5 min", "3 h", "2 d".
#[must_use]
pub fn ago(now: u64, then: u64) -> String {
    let s = now.saturating_sub(then) / 1000;
    match s {
        0 => "now".into(),
        1..60 => format!("{s} s"),
        60..3600 => format!("{} min", s / 60),
        3600..86_400 => format!("{} h", s / 3600),
        _ => format!("{} d", s / 86_400),
    }
}

/// How long until `then` at `now`, like [`ago`] ("now" when it is due).
#[must_use]
pub fn until(now: u64, then: u64) -> String {
    ago(then, now)
}

#[cfg(test)]
mod tests {
    use tessera_config::fx::RgbBackend;

    use super::*;

    fn status(state: ConnectionState, problem: Option<Problem>) -> DeviceStatus {
        DeviceStatus {
            name: "Strip".into(),
            backend: RgbBackend::Wled,
            state,
            led_count: Some(30),
            error: problem.map(|p| format!("{p:?}")),
            controller: None,
            problem,
            activity: Activity::default(),
        }
    }

    #[test]
    fn every_problem_names_its_cause() {
        use Problem::*;
        let all =
            [NameNotResolved, Unreachable, Refused, NotFound, InUse, NoReply, Protocol, Ignored, Config, Internal];
        for p in all {
            assert!(!p.title().is_empty() && !p.advice().is_empty(), "{p:?}");
        }
        assert_eq!(Unreachable.cause(), Cause::Network);
        assert_eq!(NameNotResolved.cause(), Cause::Network);
        assert_eq!(NotFound.cause(), Cause::Device);
        assert_eq!(Ignored.cause(), Cause::Device);
        assert_eq!(InUse.cause(), Cause::OtherProgram);
        assert_eq!(Config.cause(), Cause::Configuration);
        assert_eq!(Internal.cause(), Cause::Tessera);
        // Only Tessera's own failures blame Tessera.
        assert!(all.iter().filter(|p| p.cause() == Cause::Tessera).eq([&Internal]));
        for cause in [Cause::Network, Cause::Device, Cause::OtherProgram] {
            assert!(cause.label().ends_with("not Tessera"), "{cause:?}");
        }
    }

    #[test]
    fn levels_follow_state_and_problem() {
        let now = 1_000_000;
        let s = status(ConnectionState::Connected, None).summary(now);
        assert_eq!((s.level, s.title, s.cause), (Level::Ok, "Connected", None));
        let s = status(ConnectionState::Connected, Some(Problem::Unreachable)).summary(now);
        assert_eq!((s.level, s.title, s.cause), (Level::Warning, "Not answering", Some(Cause::Network)));
        let s = status(ConnectionState::Connected, Some(Problem::Ignored)).summary(now);
        assert_eq!((s.level, s.title), (Level::Warning, "Not receiving"));
        assert_eq!(status(ConnectionState::Connecting, None).summary(now).level, Level::Pending);
        assert_eq!(status(ConnectionState::Disabled, None).summary(now).title, "Disabled");
        let mut left_out = status(ConnectionState::Disabled, Some(Problem::Config));
        left_out.error = Some("OpenRGB still drives this device".into());
        assert_eq!(left_out.summary(now).title, "Left out");
    }

    #[test]
    fn a_short_failure_after_working_is_reconnecting() {
        let now = 10_000_000;
        let mut s = status(ConnectionState::Failed, Some(Problem::Unreachable));
        // Never worked: the problem itself.
        s.activity.since = Some(now - 1000);
        assert_eq!((s.summary(now).level, s.summary(now).title), (Level::Error, "Unreachable"));
        // Worked until a moment ago: reconnecting.
        s.activity.last_frame = Some(now - 1500);
        assert_eq!((s.summary(now).level, s.summary(now).title), (Level::Warning, "Reconnecting"));
        // Failing for longer than a minute: the problem again.
        s.activity.since = Some(now - RECONNECTING_FOR_MS - 1);
        assert_eq!((s.summary(now).level, s.summary(now).title), (Level::Error, "Unreachable"));
        // A configuration problem is never "reconnecting".
        let mut c = status(ConnectionState::Failed, Some(Problem::Config));
        c.activity = Activity { since: Some(now), last_frame: Some(now), ..Activity::default() };
        assert_eq!(c.summary(now).level, Level::Error);
        // An error without a classification (an older service) counts as a protocol error.
        let mut old = status(ConnectionState::Failed, None);
        old.error = Some("something".into());
        assert_eq!(old.summary(now).title, "Protocol error");
    }

    #[test]
    fn timing_in_words() {
        let now = 10_000_000;
        let mut s = status(ConnectionState::Failed, Some(Problem::NotFound));
        s.activity =
            Activity { since: Some(now - 5000), attempts: 4, retry_at: Some(now + 12_000), ..Activity::default() };
        assert_eq!(s.timing(now), ["since 5 s", "no frame yet", "4 failed attempts", "next attempt in 12 s"]);
        let mut c = status(ConnectionState::Connected, None);
        c.activity = Activity {
            since: Some(now - 180_000),
            last_frame: Some(now - 20),
            answered: Some(now - 300_000),
            attempts: 0,
            retry_at: Some(now + 1),
        };
        assert_eq!(
            c.timing(now),
            ["since 3 min", "last frame now", "last answer 5 min ago"],
            "no retry while connected"
        );
        assert!(status(ConnectionState::Disabled, None).timing(now).is_empty());
    }

    #[test]
    fn ages_are_short() {
        assert_eq!(ago(5000, 5000), "now");
        assert_eq!(ago(65_000, 5000), "1 min");
        assert_eq!(ago(17_000, 5000), "12 s");
        assert_eq!(ago(5000 + 3 * 3_600_000, 5000), "3 h");
        assert_eq!(ago(5000 + 2 * 86_400_000, 5000), "2 d");
        assert_eq!(ago(1000, 5000), "now", "a time in the future");
        assert_eq!(until(1000, 9000), "8 s");
    }

    #[test]
    fn activity_serializes_only_what_is_known() {
        let a = Activity { since: Some(5), ..Activity::default() };
        assert_eq!(serde_json::to_value(a).unwrap(), serde_json::json!({ "since": 5 }));
        let full = Activity { since: Some(1), last_frame: Some(2), attempts: 3, retry_at: Some(4), answered: Some(5) };
        let back: Activity = serde_json::from_value(serde_json::to_value(full).unwrap()).unwrap();
        assert_eq!(back, full);
    }
}
