//! The limits of a run's budget that its caller sets (spec/zarrify.md §1.10
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>): each by its name, in
//! place of its default, which follows from the source's size. A source that passes a limit is
//! refused (`Error::Budget`, naming the limit), and its caller reads it by raising that limit: no
//! limit changes what refkv reads of a source, or how it describes it.
//!
//! refkv's own limits have plain names ([`NAMES`]); a profile's have its name before theirs,
//! `<profile>.<name>`, each a limit of its source model that the model's `budgets` names
//! (src/formats/<m>/schema.json, `crate::rules`).

use std::collections::BTreeMap;

/// refkv's own limits a caller may set: the IR's records (its runs counted as their roots), its
/// elements (each run's repeats counted), the entries of its stored arrays' descriptions and those
/// of their chunk map (the IR's four, [`IR`]); a store IR's objects; the references and the
/// repeated references an output's projection makes; the bytes of an IR's manifest and arrays
/// table beyond its chunk map's; the files a run reads beside the named one; a run's requests and
/// the bytes they read; and the bytes and the depth of a JSON document, and the depth of an XML
/// document.
pub const NAMES: &[&str] = &[
    "records", "elements", "descriptions", "rows", "objects", "references", "repeats", "manifest", "arrays", "files",
    "requests", "bytes_read", "json_bytes", "json_depth",
];

/// The IR's own limits, the first of [`NAMES`].
pub const IR: &[&str] = &["records", "elements", "descriptions", "rows"];

/// Every limit a caller may set: refkv's own ([`NAMES`]), then each profile's, by its name.
pub fn names() -> Vec<&'static str> {
    let mut all = NAMES.to_vec();
    all.extend(crate::rules::profiles().flat_map(|r| r.budgets().map(|(name, _)| name)));
    all
}

/// The limits a caller sets, each by its name ([`names`]); the rest keep their defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Limits(pub(crate) BTreeMap<&'static str, u64>);

/// The name of the limit `name`, as refkv holds it, or why there is none.
fn known(name: &str) -> Result<&'static str, String> {
    if let Some(&n) = NAMES.iter().find(|&&n| n == name) {
        return Ok(n);
    }
    let Some((profile, _)) = name.split_once('.') else {
        return Err(format!("no limit {name:?}: refkv's limits are {}, and a profile's, <profile>.<name>", NAMES.join(", ")));
    };
    let Some(rules) = crate::rules::profiles().find(|r| r.profile() == profile) else {
        let with: Vec<&str> = crate::rules::profiles().filter(|r| r.budgets().next().is_some()).map(|r| r.profile()).collect();
        return Err(format!("no limit {name:?}: no profile {profile:?} has limits; those that do are {}", with.join(", ")));
    };
    let mut budgets = rules.budgets().map(|(n, _)| n).peekable();
    if budgets.peek().is_none() {
        return Err(format!("no limit {name:?}: the profile {profile} has none"));
    }
    let budgets: Vec<&'static str> = budgets.collect();
    budgets.iter().copied().find(|&n| n == name).ok_or_else(|| format!("no limit {name:?}: the profile {profile}'s limits are {}", budgets.join(", ")))
}

impl Limits {
    /// The limits `given`, each a name and its value, or what is wrong with them: a name of no
    /// limit (refkv's [`NAMES`], or a profile's that its source model's `budgets` names). A name
    /// given twice keeps its last value.
    pub fn new<'a>(given: impl IntoIterator<Item = (&'a str, u64)>) -> Result<Limits, String> {
        let mut set = BTreeMap::new();
        for (name, value) in given {
            set.insert(known(name)?, value);
        }
        Ok(Limits(set))
    }

    /// The value the caller set the limit `name` to, if any.
    pub fn get(&self, name: &str) -> Option<u64> {
        self.0.get(name).copied()
    }

    /// The limit `name` of refkv's own ([`NAMES`]): the caller's value, else `default`.
    pub fn or(&self, name: &'static str, default: u64) -> u64 {
        debug_assert!(NAMES.contains(&name), "{name} is no limit of refkv's own");
        self.get(name).unwrap_or(default)
    }

    /// Each limit the caller set, and its value, in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, u64)> + '_ {
        self.0.iter().map(|(&n, &v)| (n, v))
    }

    /// Whether the caller set no limit.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// refkv's own limits and a profile's its source model names, each kept by its name; a name
    /// given twice keeps its last value.
    #[test]
    fn keeps_each_limit_named() {
        let (name, _) = crate::rules::profiles().flat_map(|r| r.budgets()).next().expect("a profile names a budget");
        let l = Limits::new([("rows", 5), ("records", 7), ("rows", 9), (name, 3), ("json_depth", 4)]).unwrap();
        let mut want = vec![("records", 7), ("rows", 9), (name, 3), ("json_depth", 4)];
        want.sort();
        assert_eq!(l.iter().collect::<Vec<_>>(), want);
        assert_eq!((l.get("rows"), l.get("elements"), l.get(name)), (Some(9), None, Some(3)));
        assert_eq!((l.or("rows", 1), l.or("elements", 1)), (9, 1));
        assert!(Limits::new([]).unwrap().is_empty());
        let all = names();
        assert_eq!(&all[..NAMES.len()], NAMES);
        assert!(all.contains(&name));
        assert!(all[NAMES.len()..].iter().all(|n| n.split_once('.').is_some_and(|(p, k)| !p.is_empty() && !k.is_empty())));
        let mut unique = all.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), all.len());
    }

    #[test]
    fn refuses_a_name_of_no_limit() {
        let e = Limits::new([("chunk_map", 1)]).unwrap_err();
        assert!(e.starts_with("no limit \"chunk_map\": refkv's limits are records, elements, descriptions, rows, "), "{e}");
    }

    #[test]
    fn refuses_a_profile_that_is_not_one() {
        let e = Limits::new([("gif.max_frames", 1)]).unwrap_err();
        assert!(e.starts_with("no limit \"gif.max_frames\": no profile \"gif\" has limits; those that do are "), "{e}");
    }

    #[test]
    fn refuses_a_limit_its_profile_does_not_name() {
        // a limit of the source model that its `budgets` does not name is no caller's
        let r = crate::rules::profiles().find(|r| r.budgets().next().is_some()).unwrap();
        let name = format!("{}.max_safe_not_a_budget", r.profile());
        let e = Limits::new([(name.as_str(), 1)]).unwrap_err();
        assert!(e.starts_with(&format!("no limit {name:?}: the profile {}'s limits are ", r.profile())), "{e}");
    }

    #[test]
    fn refuses_a_profile_with_no_limits() {
        let Some(r) = crate::rules::profiles().find(|r| r.budgets().next().is_none()) else { return };
        let name = format!("{}.x", r.profile());
        assert_eq!(Limits::new([(name.as_str(), 1)]).unwrap_err(), format!("no limit {name:?}: the profile {} has none", r.profile()));
    }
}
