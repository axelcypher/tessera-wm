//! References to secrets (`"credman:<name>"`, `"env:<NAME>"`) instead of the secrets themselves.
//!
//! The configuration never holds a token or a password: a key that needs one names where it is
//! kept. `credman:` is a generic credential of the Windows Credential Manager (the password of
//! `cmdkey /generic:<name> /user:<anything> /pass:<secret>` or of the settings' credential
//! field), `env:` an environment variable of the user. Text without one of these prefixes is
//! taken for a secret written into the file by mistake: it is not kept (nothing of it reaches a
//! log or the status), the reference is [`SecretRef::Invalid`] and the configuration check
//! reports it as an error.
//!
//! Reading the secret is the program's business (`tessera-homelab` on Windows); this module only
//! parses and writes the reference.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The longest name of a credential (`CRED_MAX_GENERIC_TARGET_NAME_LENGTH`).
pub const MAX_CREDMAN_TARGET: usize = 32_767;

/// Where a secret is kept.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum SecretRef {
    /// A generic credential of the Windows Credential Manager, by its name (target).
    CredMan(String),
    /// An environment variable of the user.
    Env(String),
    /// Not a reference; the text itself is not kept.
    Invalid(SecretRefError),
}

/// Why a text is not a secret reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum SecretRefError {
    /// No known prefix: probably the secret itself.
    #[error(
        "this looks like a secret written into the configuration; keep it in the Windows Credential Manager \
         (for example `cmdkey /generic:tessera/name /user:tessera /pass:<secret>`) and write \"credman:tessera/name\" \
         (or \"env:NAME\" for an environment variable)"
    )]
    Plaintext,
    /// `credman:` without a name, or a name that is too long.
    #[error("credman: needs the name of a credential (1-32767 characters)")]
    CredManName,
    /// `env:` without a valid variable name.
    #[error("env: needs the name of an environment variable (no spaces or '=')")]
    EnvName,
}

impl SecretRef {
    /// Parses `credman:<name>` or `env:<NAME>` (surrounding spaces are ignored).
    ///
    /// # Errors
    ///
    /// Anything else, see [`SecretRefError`].
    pub fn parse(text: &str) -> Result<Self, SecretRefError> {
        let text = text.trim();
        if let Some(name) = strip_prefix_ci(text, "credman:") {
            let name = name.trim();
            if name.is_empty() || name.encode_utf16().count() > MAX_CREDMAN_TARGET || name.contains('\0') {
                return Err(SecretRefError::CredManName);
            }
            return Ok(Self::CredMan(name.to_owned()));
        }
        if let Some(name) = strip_prefix_ci(text, "env:") {
            let name = name.trim();
            if name.is_empty() || name.contains(['=', '\0']) || name.chars().any(char::is_whitespace) {
                return Err(SecretRefError::EnvName);
            }
            return Ok(Self::Env(name.to_owned()));
        }
        Err(SecretRefError::Plaintext)
    }

    /// Parses like [`Self::parse`], but keeps an error as [`SecretRef::Invalid`] (never the text).
    #[must_use]
    pub fn lenient(text: &str) -> Self {
        Self::parse(text).unwrap_or_else(Self::Invalid)
    }

    /// Why this is not a reference (`None`: it is one).
    #[must_use]
    pub const fn error(&self) -> Option<SecretRefError> {
        match self {
            Self::Invalid(e) => Some(*e),
            _ => None,
        }
    }
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

impl fmt::Display for SecretRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CredMan(name) => write!(f, "credman:{name}"),
            Self::Env(name) => write!(f, "env:{name}"),
            // The text was not kept; an empty value fails the check again when read back.
            Self::Invalid(_) => Ok(()),
        }
    }
}

// The reference itself is not secret; `Debug` shows it like `Display`, an invalid one by its
// error only.
impl fmt::Debug for SecretRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => write!(f, "SecretRef(invalid: {e:?})"),
            _ => write!(f, "SecretRef({self})"),
        }
    }
}

impl Serialize for SecretRef {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for SecretRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // Never fails: a plaintext secret must not keep the whole configuration from loading,
        // and the error must not quote it.
        let text = String::deserialize(d)?;
        Ok(Self::lenient(&text))
    }
}

impl JsonSchema for SecretRef {
    fn schema_name() -> Cow<'static, str> {
        "SecretRef".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "Where a secret is kept: \"credman:<name>\" (a generic credential of the Windows \
                            Credential Manager) or \"env:<NAME>\" (an environment variable). Never the secret itself.",
            "pattern": "^\\s*(?i:credman|env):\\s*\\S.*$"
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_parse() {
        assert_eq!(SecretRef::parse("credman:tessera/argocd"), Ok(SecretRef::CredMan("tessera/argocd".into())));
        assert_eq!(SecretRef::parse(" CredMan: x y "), Ok(SecretRef::CredMan("x y".into())));
        assert_eq!(SecretRef::parse("env:ARGO_TOKEN"), Ok(SecretRef::Env("ARGO_TOKEN".into())));
        assert_eq!(SecretRef::parse("credman:"), Err(SecretRefError::CredManName));
        assert_eq!(SecretRef::parse("env:A B"), Err(SecretRefError::EnvName));
        assert_eq!(SecretRef::parse("env:A=B"), Err(SecretRefError::EnvName));
        assert_eq!(SecretRef::parse("eyJhbGciOiJIUzI1NiJ9.secret"), Err(SecretRefError::Plaintext));
        assert_eq!(SecretRef::parse(""), Err(SecretRefError::Plaintext));
    }

    #[test]
    fn a_plaintext_secret_is_not_kept() {
        let r: SecretRef = serde_json::from_str("\"hunter2\"").unwrap();
        assert_eq!(r, SecretRef::Invalid(SecretRefError::Plaintext));
        assert!(!format!("{r:?}{r}").contains("hunter2"));
        assert_eq!(r.to_string(), "");
        let r: SecretRef = serde_json::from_str("\"credman:a\"").unwrap();
        assert_eq!(serde_json::to_string(&r).unwrap(), "\"credman:a\"");
        assert_eq!(format!("{r:?}"), "SecretRef(credman:a)");
    }
}
