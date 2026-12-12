//! The command line the Stream Deck application starts a plugin with:
//! `-port <port> -pluginUUID <uuid> -registerEvent <event> -info <json>`.

/// The connection details from the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// The port of the Stream Deck application's WebSocket server on 127.0.0.1.
    pub port: u16,
    /// The identifier the plugin registers with.
    pub uuid: String,
    /// The event to register with (`registerPlugin`).
    pub register_event: String,
}

impl Launch {
    /// Reads the arguments (without the program name). Unknown arguments and `-info` (the
    /// application's and the devices' details, which the plugin does not need) are skipped.
    ///
    /// # Errors
    ///
    /// A value is missing, or the port is not a port.
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Self, String> {
        let (mut port, mut uuid, mut register_event) = (None, None, None);
        let mut args = args.into_iter();
        while let Some(flag) = args.next() {
            let slot = match flag.as_str() {
                "-port" => &mut port,
                "-pluginUUID" => &mut uuid,
                "-registerEvent" => &mut register_event,
                "-info" => {
                    args.next();
                    continue;
                }
                _ => continue,
            };
            *slot = Some(args.next().ok_or_else(|| format!("{flag} has no value"))?);
        }
        let port = port.ok_or("-port is missing")?;
        let port = match port.parse::<u16>() {
            Ok(p) if p != 0 => p,
            _ => return Err(format!("-port is not a port: {port}")),
        };
        let uuid = uuid.filter(|u| !u.is_empty()).ok_or("-pluginUUID is missing")?;
        let register_event = register_event.filter(|e| !e.is_empty()).ok_or("-registerEvent is missing")?;
        Ok(Self { port, uuid, register_event })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_stream_deck_command_line_is_read() {
        let launch = Launch::parse(args(&[
            "-port",
            "28196",
            "-pluginUUID",
            "6E4C0F2B",
            "-registerEvent",
            "registerPlugin",
            "-info",
            r#"{"application":{"language":"de"}}"#,
        ]))
        .unwrap();
        assert_eq!(launch, Launch { port: 28196, uuid: "6E4C0F2B".into(), register_event: "registerPlugin".into() });
    }

    #[test]
    fn missing_or_broken_values_are_refused() {
        assert!(Launch::parse(args(&["-pluginUUID", "u", "-registerEvent", "r"])).is_err());
        assert!(Launch::parse(args(&["-port", "0", "-pluginUUID", "u", "-registerEvent", "r"])).is_err());
        assert!(Launch::parse(args(&["-port", "70000", "-pluginUUID", "u", "-registerEvent", "r"])).is_err());
        assert!(Launch::parse(args(&["-port", "1", "-pluginUUID", "u", "-registerEvent"])).is_err());
        assert!(Launch::parse(args(&["-port", "1", "-pluginUUID", "", "-registerEvent", "r"])).is_err());
    }
}
