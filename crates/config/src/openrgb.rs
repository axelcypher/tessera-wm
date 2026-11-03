//! How OpenRGB controllers are named and how a device's `match` picks one: shared by
//! `tessera-rgb`, which binds the devices to the controllers, and the settings app, which follows
//! that binding for its list "Found by OpenRGB". Both use these functions, so their rules are the
//! same; what they apply them to differs: `tessera-rgb` knows every controller of the server, the
//! settings app only the ones the FX service added automatically (it reports no names of the
//! controllers that configured devices use), so in rare cases its view can still differ.
//!
//! Controller names are compared trimmed and without regard to case ([`name_key`]). Several
//! controllers with the same name are told apart by their place among them in the server's order:
//! the k-th is listed as "Name #k" when it is added automatically ([`listed_name`]), and a `match`
//! of that form picks exactly that one, unless a controller's name contains the whole text
//! ([`picked_copy`]).

use crate::fx::RgbDevice;

/// The form in which controller names are compared: trimmed, lower case.
#[must_use]
pub fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// What a device's controller name is matched against (lower case, trimmed): its `match`, or its
/// name when `match` is missing or blank.
#[must_use]
pub fn device_matcher(device: &RgbDevice) -> String {
    let m = device.matcher.as_deref().map(str::trim).filter(|m| !m.is_empty());
    name_key(m.unwrap_or(&device.name))
}

/// `"Name #k"` split into `"Name"` (without trailing spaces) and `k` (at least 1). `None` without
/// a name before " #", without a decimal number after it, and for `#0`.
#[must_use]
pub fn copy_number(text: &str) -> Option<(&str, usize)> {
    let (base, n) = text.rsplit_once(" #")?;
    let base = base.trim_end();
    if base.trim().is_empty() || n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok().filter(|&k| k >= 1).map(|k| (base, k))
}

/// How the `copy`-th controller called `name` (counted from 1 in the server's order) is listed
/// when it is added automatically: `name` for the first, "Name #k" for the others.
#[must_use]
pub fn listed_name(name: &str, copy: usize) -> String {
    if copy <= 1 { name.to_owned() } else { format!("{name} #{copy}") }
}

/// The copy number of an entry listed as `listed` ([`listed_name`]) for a controller called
/// `controller`: `k` for "Name #k", 1 for the plain name.
#[must_use]
pub fn listed_copy(listed: &str, controller: &str) -> usize {
    copy_number(listed).filter(|(base, _)| name_key(base) == name_key(controller)).map_or(1, |(_, k)| k)
}

/// Whether `matcher` ([`device_matcher`]) picks one of several identical controllers: if it is
/// "Name #k" and none of the controller `names` contains it (compared in lower case), the k-th
/// controller whose [`name_key`] is `"name"` – the one listed as "Name #k". Otherwise the device
/// takes the first free controller whose name contains `matcher`.
#[must_use]
pub fn picked_copy<'m, 'n>(matcher: &'m str, names: impl IntoIterator<Item = &'n str>) -> Option<(&'m str, usize)> {
    let pick = copy_number(matcher)?;
    let contained = names.into_iter().any(|n| n.to_lowercase().contains(matcher));
    (!contained).then_some(pick)
}

/// A device as an earlier version of the settings app's device layout wrote it for the entry
/// "Name #k": `name = "Name #k"` with `match = "Name"`. That `match` binds the first free
/// controller called "Name", not the k-th, and the free k-th controller is listed as "Name #k"
/// too. Returns the `match` that binds the k-th controller ("Name #k") for such a device.
///
/// A device with a `zone` is left alone: the earlier layout never wrote one for "Name #k", and
/// "Desk Strip #1" and "Desk Strip #2" with `match = "Desk Strip"` and a zone each are one
/// controller split by hand, which `match = "Desk Strip #2"` would break (there is no second
/// controller of that name).
#[must_use]
pub fn plain_match_of_a_copy(device: &RgbDevice) -> Option<String> {
    if device.zone.as_deref().is_some_and(|z| !z.trim().is_empty()) {
        return None;
    }
    let name = device.name.trim();
    let (base, k) = copy_number(name)?;
    let matcher = device.matcher.as_deref().map(str::trim).filter(|m| !m.is_empty())?;
    (k >= 2 && name_key(matcher) == name_key(base)).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, matcher: Option<&str>) -> RgbDevice {
        zoned(name, matcher, None)
    }

    fn zoned(name: &str, matcher: Option<&str>, zone: Option<&str>) -> RgbDevice {
        let mut text = format!("name = {name:?}\nbackend = \"openrgb\"\n");
        if let Some(m) = matcher {
            text.push_str(&format!("match = {m:?}\n"));
        }
        if let Some(z) = zone {
            text.push_str(&format!("zone = {z:?}\n"));
        }
        toml::from_str(&text).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn copy_numbers() {
        assert_eq!(copy_number("a #12"), Some(("a", 12)));
        assert_eq!(copy_number("Strip  #2"), Some(("Strip", 2)));
        assert_eq!(copy_number("Strip #2 #3"), Some(("Strip #2", 3)));
        for none in ["#2", " #3", "   #3", "a #", "a #x", "a #0", "a #-1", "a # 2", "a#2", "a #2 "] {
            assert_eq!(copy_number(none), None, "{none:?}");
        }
    }

    #[test]
    fn listed_names_and_their_copy_numbers() {
        assert_eq!(listed_name("Ram", 1), "Ram");
        assert_eq!(listed_name("Ram", 3), "Ram #3");
        assert_eq!(listed_copy("Ram #3", "Ram"), 3);
        assert_eq!(listed_copy("RAM #3", " ram "), 3, "trimmed, any case");
        assert_eq!(listed_copy("Ram", "Ram"), 1);
        // A controller that is called "Strip #2" itself: listed so as the first, "… #2 #2" as
        // the second.
        assert_eq!(listed_copy("Strip #2", "Strip #2"), 1);
        assert_eq!(listed_copy("Strip #2 #2", "Strip #2"), 2);
        for k in 1..4 {
            assert_eq!(listed_copy(&listed_name("Ram", k), "Ram"), k);
        }
    }

    #[test]
    fn picked_copies() {
        let names = ["Trident Z Neo", "Strip #2", "Trident Z Neo"];
        assert_eq!(picked_copy("trident z neo #2", names), Some(("trident z neo", 2)));
        assert_eq!(picked_copy("strip #2", names), None, "a name contains the whole text");
        assert_eq!(picked_copy("trident", names), None);
        assert_eq!(picked_copy("trident z neo #0", names), None);
        assert_eq!(picked_copy("ram #2", []), Some(("ram", 2)));
    }

    #[test]
    fn matchers() {
        assert_eq!(device_matcher(&device(" Ram ", None)), "ram");
        assert_eq!(device_matcher(&device("Left", Some(" RAM #2 "))), "ram #2");
        assert_eq!(device_matcher(&device("Left", Some("  "))), "left", "a blank match is the name");
    }

    #[test]
    fn plain_matches_of_copies() {
        let old = device("G.Skill Trident Z Neo #2", Some("G.Skill Trident Z Neo"));
        assert_eq!(plain_match_of_a_copy(&old).as_deref(), Some("G.Skill Trident Z Neo #2"));
        let lower = device("G.Skill Trident Z Neo #3", Some(" g.skill trident z neo "));
        assert_eq!(plain_match_of_a_copy(&lower).as_deref(), Some("G.Skill Trident Z Neo #3"));
        for fine in [
            device("G.Skill Trident Z Neo #2", Some("G.Skill Trident Z Neo #2")),
            device("G.Skill Trident Z Neo #2", None),
            device("G.Skill Trident Z Neo 2", Some("G.Skill Trident Z Neo")),
            device("Left stick", Some("G.Skill Trident Z Neo")),
            device("Strip #1", Some("Strip")),
            // P12v4-N1: one controller split into zones by hand.
            zoned("Desk Strip #2", Some("Desk Strip"), Some("Right")),
        ] {
            assert_eq!(plain_match_of_a_copy(&fine), None, "{fine:?}");
        }
        let blank_zone = zoned("G.Skill Trident Z Neo #2", Some("G.Skill Trident Z Neo"), Some(" "));
        assert!(plain_match_of_a_copy(&blank_zone).is_some(), "a blank zone is no zone");
    }
}
