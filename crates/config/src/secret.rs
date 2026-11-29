//! References to secrets (`"vault:<mount>/<path>#<FIELD>"`, `"credman:<name>"`,
//! `"env:<NAME>"`) instead of the secrets themselves.
//!
//! The configuration never holds a token or a password: a key that needs one names where it is
//! kept, or is left empty to read its standard entry ([`crate::credentials`]). Tessera reads
//! secrets only from the Windows Credential Manager (generic credentials of the user) and from
//! environment variables, never from Vault itself:
//!
//! * `vault:` names a field of a KV secret in Vault ([`VaultSource`]); Tessera reads the
//!   Credential Manager entry named after it by the rule shared by the Latinum applications
//!   (`<mount>/<path>/<FIELD>`), which Castellan fills from exactly that field. The entry is in
//!   Tessera's app list for Castellan.
//! * `credman:` is any generic credential, kept by hand; it is not in the app list. The one
//!   exception is a name that follows the rule, `apps/<path>/<FIELD>`
//!   ([`VaultSource::from_rule_target`]): it counts as the `vault:` reference
//!   `vault:apps/<path>#<FIELD>` it stands for, is in the app list with that source, and names
//!   the field's standard entry when it is exactly that one ([`crate::credentials`]). Another
//!   name under `apps/` is refused ([`SecretRefError::CredManApps`]).
//! * `env:` is an environment variable of the user.
//!
//! Text without one of these prefixes is taken for a secret written into the file by mistake: it
//! is not kept (nothing of it reaches a log or the status), the reference is
//! [`SecretRef::Invalid`] and the configuration check reports it as an error.
//!
//! Reading the secret is the program's business (`tessera-homelab` on Windows); this module only
//! parses and writes the reference.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The longest name of a credential (`CRED_MAX_GENERIC_TARGET_NAME_LENGTH`).
pub const MAX_CREDMAN_TARGET: usize = 32_767;

/// The longest entry name the shared rule allows (`<mount>/<path>/<FIELD>`, also the limit of
/// `target` in an app list).
pub const MAX_RULE_TARGET: usize = 256;

/// The most segments of the path of a [`VaultSource`].
pub const MAX_PATH_SEGMENTS: usize = 8;

/// The longest field name of a [`VaultSource`].
pub const MAX_FIELD: usize = 64;

/// A field of a KV secret in Vault, as the shared rule of the Latinum applications names it in
/// the Windows Credential Manager: the entry [`Self::target`] is `<mount>/<path>/<field>`
/// (Vault `apps/server/argocd/api-tessera#TOKEN` → entry `apps/server/argocd/api-tessera/TOKEN`).
///
/// Only values that follow the rules of the app list exist: `mount` one segment, `path` 1–8
/// segments separated by `/` (not starting with `data/`), `field` 1–64 characters, every segment
/// and the field of `[A-Za-z0-9_.-]` and neither `.` nor `..`, and the entry name at most
/// [`MAX_RULE_TARGET`] characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VaultSource {
    mount: String,
    path: String,
    field: String,
}

/// Whether `s` is a segment of the shared rule: `[A-Za-z0-9_.-]+`, not `.` or `..`.
#[must_use]
pub fn is_rule_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

impl VaultSource {
    /// The source, if it follows the rules (see the type).
    #[must_use]
    pub fn new(mount: &str, path: &str, field: &str) -> Option<Self> {
        let segments: Vec<&str> = path.split('/').collect();
        let ok = is_rule_segment(mount)
            && (1..=MAX_PATH_SEGMENTS).contains(&segments.len())
            && segments.iter().all(|s| is_rule_segment(s))
            && !path.starts_with("data/")
            && field.len() <= MAX_FIELD
            && is_rule_segment(field);
        let source = Self { mount: mount.to_owned(), path: path.to_owned(), field: field.to_owned() };
        (ok && source.target().len() <= MAX_RULE_TARGET).then_some(source)
    }

    /// The mount (`apps`).
    #[must_use]
    pub fn mount(&self) -> &str {
        &self.mount
    }

    /// The path below the mount (`server/argocd/api-tessera`).
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The field (`TOKEN`).
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// The entry in the Credential Manager: `<mount>/<path>/<field>`.
    #[must_use]
    pub fn target(&self) -> String {
        format!("{}/{}/{}", self.mount, self.path, self.field)
    }

    /// The source as Vault writes it: `<mount>/<path>#<field>`.
    #[must_use]
    pub fn display(&self) -> String {
        format!("{}/{}#{}", self.mount, self.path, self.field)
    }

    /// The source whose entry is `name`, if `name` follows the naming rule with the mount of the
    /// standard paths: `apps/<path>/<FIELD>` (first segment exactly
    /// [`crate::credentials::MOUNT`], at least three segments, the last one the field), with mount,
    /// path and field valid for [`Self::new`] and [`Self::target`] exactly `name`. A `credman:`
    /// name of this form counts as the `vault:` reference of this source; every other name is kept
    /// by hand.
    #[must_use]
    pub fn from_rule_target(name: &str) -> Option<Self> {
        let (place, field) = name.rsplit_once('/')?;
        let (mount, path) = place.split_once('/')?;
        if mount != crate::credentials::MOUNT {
            return None;
        }
        Self::new(mount, path, field).filter(|source| source.target() == name)
    }

    /// Parses `<mount>/<path>#<field>` (the part after `vault:`).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (place, field) = text.split_once('#')?;
        let (mount, path) = place.split_once('/')?;
        Self::new(mount, path, field)
    }
}

/// Where a secret is kept.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum SecretRef {
    /// A field in Vault: read from the Credential Manager entry named after it
    /// ([`VaultSource::target`]), which Castellan fills.
    Vault(VaultSource),
    /// A generic credential of the Windows Credential Manager, by its name (target). A name under
    /// the naming rule (`apps/<path>/<FIELD>`) is read like the `vault:` reference it stands for
    /// ([`VaultSource::from_rule_target`]); another name under `apps/` is no reference
    /// ([`SecretRefError::CredManApps`]).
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
        "this looks like a secret written into the configuration; Tessera reads secrets only from the Windows \
         Credential Manager: leave the field empty to read its standard entry where it has one (Settings › System › \
         Credentials lists it, with \"Store value…\"), or name one: \"vault:<mount>/<path>#<FIELD>\" (filled from \
         Vault by Castellan), \"credman:<name>\" or \"env:<NAME>\""
    )]
    Plaintext,
    /// `vault:` without a usable `<mount>/<path>#<FIELD>`.
    #[error(
        "vault: needs <mount>/<path>#<FIELD> of letters, digits, '_', '.' and '-' (a path of 1-8 segments not \
         starting with data/, a field of at most 64 characters, at most 256 characters in all)"
    )]
    VaultPath,
    /// `credman:` without a name, or a name that is too long.
    #[error("credman: needs the name of a credential (1-32767 characters)")]
    CredManName,
    /// `credman:` with a name under `apps/` (any case) that does not follow the naming rule: such
    /// an entry is Castellan's, and only `apps/<path>/<FIELD>` names one it fills (the Vault
    /// source as the empty field shows it, `apps/<path>#<FIELD>`, names none).
    #[error(
        "credman: a name under apps/ is an entry Castellan fills from Vault and follows the naming rule \
         apps/<path>/<FIELD>; for the field in Vault write \"vault:apps/<path>#<FIELD>\", or leave the field empty \
         for its standard entry"
    )]
    CredManApps,
    /// `env:` without a valid variable name.
    #[error("env: needs the name of an environment variable (no spaces or '=')")]
    EnvName,
}

impl SecretRef {
    /// Parses `vault:<mount>/<path>#<FIELD>`, `credman:<name>` or `env:<NAME>` (surrounding
    /// spaces are ignored).
    ///
    /// # Errors
    ///
    /// Anything else, see [`SecretRefError`].
    pub fn parse(text: &str) -> Result<Self, SecretRefError> {
        let text = text.trim();
        if let Some(rest) = strip_prefix_ci(text, "vault:") {
            return VaultSource::parse(rest.trim()).map(Self::Vault).ok_or(SecretRefError::VaultPath);
        }
        if let Some(name) = strip_prefix_ci(text, "credman:") {
            let name = name.trim();
            if name.is_empty() || name.encode_utf16().count() > MAX_CREDMAN_TARGET || name.contains('\0') {
                return Err(SecretRefError::CredManName);
            }
            if under_rule_mount(name) && VaultSource::from_rule_target(name).is_none() {
                return Err(SecretRefError::CredManApps);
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

    /// The Vault field of a `vault:` reference.
    #[must_use]
    pub const fn vault(&self) -> Option<&VaultSource> {
        match self {
            Self::Vault(source) => Some(source),
            _ => None,
        }
    }
}

/// Whether a Credential Manager name starts with the mount of the naming rule (`apps/` or
/// `apps#`, in any case, as the Credential Manager compares names).
fn under_rule_mount(name: &str) -> bool {
    let mount = crate::credentials::MOUNT;
    name.get(..mount.len()).is_some_and(|head| head.eq_ignore_ascii_case(mount))
        && matches!(name.as_bytes().get(mount.len()), Some(b'/' | b'#'))
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

impl fmt::Display for SecretRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vault(source) => write!(f, "vault:{}", source.display()),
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
            "description": "Where a secret is kept: \"vault:<mount>/<path>#<FIELD>\" (read from the Windows \
                            Credential Manager entry <mount>/<path>/<FIELD>, which Castellan fills from that field in \
                            Vault), \"credman:<name>\" (a generic credential of the Windows Credential Manager; a name \
                            apps/<path>/<FIELD> counts as \"vault:apps/<path>#<FIELD>\", another name under apps/ is \
                            refused) or \"env:<NAME>\" (an environment variable). Never the secret itself; leave the key out to \
                            read the standard entry.",
            "pattern": "^\\s*(?i:vault|credman|env):\\s*\\S.*$"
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

    /// A name under `apps/` follows the naming rule or is refused: the Vault source as the empty
    /// field shows it (`apps/<path>#<FIELD>`), another case or too few segments name an entry
    /// Castellan never fills. Names that only begin like it stay `credman:` names.
    #[test]
    fn credman_names_under_apps_follow_the_naming_rule() {
        for name in [
            "apps/server/argocd/api-tessera#TOKEN",
            "Apps/server/argocd/api-tessera/TOKEN",
            "APPS#TOKEN",
            "apps/TOKEN",
            "apps//x/TOKEN",
        ] {
            assert_eq!(SecretRef::parse(&format!("credman:{name}")), Err(SecretRefError::CredManApps), "{name}");
        }
        for name in ["apps/server/argocd/api-tessera/TOKEN", "applications/x", "apps-old/x#y", "tessera/apps/x#y"] {
            assert_eq!(SecretRef::parse(&format!("credman:{name}")), Ok(SecretRef::CredMan(name.into())), "{name}");
        }
        let message = SecretRefError::CredManApps.to_string();
        assert!(message.contains("vault:apps/<path>#<FIELD>") && message.contains("apps/<path>/<FIELD>"), "{message}");
    }

    #[test]
    fn vault_references_parse() {
        let r = SecretRef::parse(" Vault: apps/server/argocd/api-tessera#TOKEN ").unwrap();
        let source = r.vault().unwrap();
        assert_eq!(source.target(), "apps/server/argocd/api-tessera/TOKEN");
        assert_eq!(source.display(), "apps/server/argocd/api-tessera#TOKEN");
        assert_eq!((source.mount(), source.path(), source.field()), ("apps", "server/argocd/api-tessera", "TOKEN"));
        assert_eq!(r.to_string(), "vault:apps/server/argocd/api-tessera#TOKEN");
        assert_eq!(serde_json::to_string(&r).unwrap(), "\"vault:apps/server/argocd/api-tessera#TOKEN\"");
        assert_eq!(SecretRef::parse("vault:kv/x#f.1-a_b").unwrap().vault().unwrap().target(), "kv/x/f.1-a_b");
        for bad in [
            "vault:",
            "vault:apps",
            "vault:apps#TOKEN",
            "vault:apps/#TOKEN",
            "vault:apps/server/x",
            "vault:apps/server/x#",
            "vault:apps/server/x#A#B",
            "vault:/server/x#T",
            "vault:apps//x#T",
            "vault:apps/server/x/#T",
            "vault:apps/server/../x#T",
            "vault:apps/./x#T",
            "vault:../x#T",
            "vault:apps/data/x#T",
            "vault:apps/a b#T",
            "vault:apps/x#fi eld",
            "vault:apps/x#Ä",
            "vault:apps/1/2/3/4/5/6/7/8/9#T",
        ] {
            assert_eq!(SecretRef::parse(bad), Err(SecretRefError::VaultPath), "{bad}");
        }
        // Eight segments are allowed; `data` alone is a segment like any other.
        assert!(SecretRef::parse("vault:apps/1/2/3/4/5/6/7/8#T").is_ok());
        assert!(SecretRef::parse("vault:apps/data#T").is_ok());
        // A field of 64 characters, an entry name of 256.
        assert!(VaultSource::new("kv", "x", &"f".repeat(64)).is_some());
        assert!(VaultSource::new("kv", "x", &"f".repeat(65)).is_none());
        let at_limit = format!("kv/{}#f", "a".repeat(251));
        assert_eq!(VaultSource::parse(&at_limit).unwrap().target().len(), 256);
        assert!(VaultSource::parse(&format!("kv/{}#f", "a".repeat(252))).is_none());
        assert!(SecretRefError::VaultPath.to_string().contains("<mount>/<path>#<FIELD>"));
        // The message for a secret in the file names every kind of reference and the standard.
        let plain = SecretRefError::Plaintext.to_string();
        for part in ["vault:", "credman:", "env:", "standard entry", "Store value"] {
            assert!(plain.contains(part), "{part}: {plain}");
        }
        assert!(!plain.contains("cmdkey"), "{plain}");
    }

    /// A `credman:` name under the naming rule stands for its Vault field; any other name does not.
    #[test]
    fn rule_names_stand_for_their_vault_field() {
        let s = VaultSource::from_rule_target("apps/server/argocd/api-tessera/TOKEN").unwrap();
        assert_eq!((s.mount(), s.path(), s.field()), ("apps", "server/argocd/api-tessera", "TOKEN"));
        assert_eq!(s.display(), "apps/server/argocd/api-tessera#TOKEN");
        // Three segments are the least: mount, one path segment, field.
        assert_eq!(VaultSource::from_rule_target("apps/x/TOKEN").unwrap().display(), "apps/x#TOKEN");
        assert!(VaultSource::from_rule_target("apps/1/2/3/4/5/6/7/8/T").is_some());
        for other in [
            "apps/TOKEN",
            "apps",
            "",
            "Apps/server/x/TOKEN",
            "kv/server/x/TOKEN",
            "tessera/argocd",
            "latinum/github/releases",
            "/apps/server/x/TOKEN",
            "apps/server/x/TOKEN/",
            "apps//x/TOKEN",
            "apps/server/../x/TOKEN",
            "apps/data/x/TOKEN",
            "apps/server x/TOKEN",
            "apps/server/x/TÖKEN",
            "apps/1/2/3/4/5/6/7/8/9/T",
        ] {
            assert_eq!(VaultSource::from_rule_target(other), None, "{other:?}");
        }
        assert!(VaultSource::from_rule_target(&format!("apps/x/{}", "f".repeat(65))).is_none());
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
