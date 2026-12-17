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
/// the bytes they read; the bytes and the depth of a JSON document; and the rounds of reads choosing
/// a file's profile may take (`crate::run::choose`).
pub const NAMES: &[&str] = &[
    "records", "elements", "descriptions", "rows", "objects", "references", "repeats", "manifest", "arrays", "files",
    "requests", "bytes_read", "json_bytes", "json_depth", "choose_rounds",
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

/// The name of the limit `name`, as refkv holds it, or why there is none ([`check`]).
fn known(name: &str) -> Result<&'static str, String> {
    if let Some(&n) = NAMES.iter().find(|&&n| n == name) {
        return Ok(n);
    }
    let (why, profile) = match name.split_once('.') {
        None => (format!("refkv's own limits are {}, and a profile's are named after it, <profile>.<name>", NAMES.join(", ")), None),
        Some((profile, _)) => match crate::rules::profiles().find(|r| r.profile() == profile) {
            None => (format!("no profile {profile:?} has limits (a profile's are named after it, <profile>.<name>)"), None),
            Some(rules) => {
                let budgets: Vec<&'static str> = rules.budgets().map(|(n, _)| n).collect();
                if let Some(&n) = budgets.iter().find(|&&n| n == name) {
                    return Ok(n);
                }
                let why = match budgets.is_empty() {
                    true => format!("the profile {profile} has none"),
                    false => format!("the profile {profile}'s limits are {}", budgets.join(", ")),
                };
                (why, Some(rules.profile()))
            }
        },
    };
    let near = closest(name, profile);
    let quoted: Vec<String> = near.iter().map(|n| format!("{n:?}")).collect();
    let mean = match quoted.as_slice() {
        [] => String::new(),
        [one] => format!("; did you mean {one}?"),
        [rest @ .., last] => format!("; did you mean {} or {last}?", rest.join(", ")),
    };
    Err(format!("no limit {name:?}: {why}{mean}"))
}

/// Whether `name` is a limit a caller may set ([`names`]), or what is wrong with it: a name of no
/// limit is refused with refkv's own names and the rule a profile's follow, or for a name with a
/// profile's before it, that no profile of that name has limits, that the profile has none, or the
/// profile's own; and with up to three of the limits closest to it, the profile's own first.
pub fn check(name: &str) -> Result<(), String> {
    known(name).map(|_| ())
}

/// The edit distance between `a` and `b`: the fewest characters inserted, removed or replaced.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &y) in b.iter().enumerate() {
            let next = (diagonal + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            diagonal = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// Up to three limits ([`names`]) close to the name `name` of none: each within a third of its
/// length of edits (at least one), by the whole name or by the name after its profile's, compared
/// with a limit's after its profile's (`max_ifd` is close to `tiff.max_ifds`). The limits of the
/// profile `own` come first, then the closest.
fn closest(name: &str, own: Option<&str>) -> Vec<&'static str> {
    let key = |n: &str| n.split_once('.').map_or(n, |(_, k)| k).to_string();
    let (name_key, most) = (key(name), (key(name).chars().count() / 3).max(1));
    let mut near: Vec<(bool, usize, usize, &'static str)> = names()
        .into_iter()
        .filter_map(|n| {
            let whole = distance(name, n);
            let d = whole.min(distance(&name_key, &key(n)));
            let theirs = own.is_none_or(|p| n.split_once('.').is_none_or(|(q, _)| q != p));
            (d <= most).then_some((theirs, d, whole, n))
        })
        .collect();
    near.sort();
    near.into_iter().take(3).map(|n| n.3).collect()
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
        assert_eq!((check("rows"), check(name)), (Ok(()), Ok(())));
        let all = names();
        assert_eq!(&all[..NAMES.len()], NAMES);
        assert!(all.contains(&name));
        assert!(all[NAMES.len()..].iter().all(|n| n.split_once('.').is_some_and(|(p, k)| !p.is_empty() && !k.is_empty())));
        let mut unique = all.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), all.len());
    }

    /// A name of no limit: refkv's own names, the rule a profile's follow, and the names closest
    /// to it, by the whole name or by the name after a profile's.
    #[test]
    fn refuses_a_name_of_no_limit() {
        let own = format!("refkv's own limits are {}, and a profile's are named after it, <profile>.<name>", NAMES.join(", "));
        assert_eq!(Limits::new([("row", 1)]).unwrap_err(), format!("no limit \"row\": {own}; did you mean \"rows\"?"));
        assert_eq!(Limits::new([("zzzzzzzzzzzz", 1)]).unwrap_err(), format!("no limit \"zzzzzzzzzzzz\": {own}"));
        let e = Limits::new([("max_ifd", 1)]).unwrap_err();
        assert!(e.starts_with(&format!("no limit \"max_ifd\": {own}; did you mean ")) && e.contains("\"tiff.max_ifds\""), "{e}");
        assert!(e.ends_with("?") && e.matches('"').count() <= 2 + 6, "at most three: {e}");
        assert!(!e.contains("hdf5."), "no name far from it: {e}");
    }

    /// A name with a profile's before it that is no profile with limits: the rule, and the names
    /// closest to it.
    #[test]
    fn refuses_a_profile_that_is_not_one() {
        let e = Limits::new([("tif.max_ifds", 1)]).unwrap_err();
        let rule = "no limit \"tif.max_ifds\": no profile \"tif\" has limits (a profile's are named after it, <profile>.<name>)";
        assert!(e.starts_with(&format!("{rule}; did you mean \"tiff.max_ifds\", ")), "{e}");
        assert_eq!(Limits::new([("gif.zzzzzzzzzzzz", 1)]).unwrap_err(), "no limit \"gif.zzzzzzzzzzzz\": no profile \"gif\" has limits (a profile's are named after it, <profile>.<name>)");
    }

    /// A limit its profile does not name: the profile's limits alone, and the closest, its own
    /// first.
    #[test]
    fn refuses_a_limit_its_profile_does_not_name() {
        // a limit of the source model that its `budgets` does not name is no caller's
        let r = crate::rules::profiles().find(|r| r.budgets().next().is_some()).unwrap();
        let budgets: Vec<&str> = r.budgets().map(|b| b.0).collect();
        let listed = format!("the profile {}'s limits are {}", r.profile(), budgets.join(", "));
        let name = format!("{}.zzzzzzzzzzzzzzzz", r.profile());
        assert_eq!(Limits::new([(name.as_str(), 1)]).unwrap_err(), format!("no limit {name:?}: {listed}"));
        let near = &budgets[0][..budgets[0].len() - 1];
        assert!(Limits::new([(near, 1)]).unwrap_err().starts_with(&format!("no limit {near:?}: {listed}; did you mean {:?}", budgets[0])));
        // its own first, then another profile's
        let e = Limits::new([("tiff.max_ifd", 1)]).unwrap_err();
        assert!(e.contains("; did you mean \"tiff.max_ifds\", \"") && e.ends_with(".max_ifds\"?"), "{e}");
    }

    /// Every limit the crate's code refuses with is one a caller may set ([`names`]): each name a
    /// budget error (`crate::error::Error::over`) is given as a literal, and each `<profile>.<name>`
    /// literal of its sources (a constant's, as `safe.max_xml_depth`'s, or one passed on to a
    /// function that refuses with it), read from src/ as it is now.
    #[test]
    fn every_limit_the_code_names_is_declared() {
        // the tests' own: a model's of rules' tests, xmltree's, and a name of no limit
        const FIXTURES: &[&str] = &["p.max_n", "x.depth", "tiff.max_ifd"];
        fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let path = e.unwrap().path();
                if path.is_dir() {
                    sources(&path, out);
                } else if path.extension().is_some_and(|x| x == "rs") {
                    out.push((path.display().to_string(), std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
        let mut files = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let all = names();
        let profiles: Vec<&str> = crate::rules::profiles().map(|r| r.profile()).collect();
        let (mut named, mut undeclared) = (0, Vec::new());
        for (path, text) in &files {
            let mut found = Vec::new();
            // a budget error's literal name (the needle made here, so that this test is not one)
            let over = ["Error", "::over("].concat();
            for (at, _) in text.match_indices(&over) {
                let rest = text[at + over.len()..].trim_start();
                if let Some(literal) = rest.strip_prefix('"') {
                    found.push(&literal[..literal.find('"').unwrap()]);
                }
            }
            // `"<profile>.<name>"`, the name an identifier's characters
            for p in &profiles {
                for (at, _) in text.match_indices(&format!("\"{p}.")) {
                    let rest = &text[at + 1..];
                    let end = p.len() + 1 + rest[p.len() + 1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(0);
                    if end > p.len() + 1 && rest[end..].starts_with('"') {
                        found.push(&rest[..end]);
                    }
                }
            }
            for name in found {
                named += 1;
                if !all.contains(&name) && !FIXTURES.contains(&name) {
                    undeclared.push(format!("{path}: {name}"));
                }
            }
        }
        assert!(undeclared.is_empty(), "limits the code names that no caller may set: {undeclared:?}");
        assert!(files.len() > 100 && named > 50, "{} files, {named} names", files.len());
    }

    #[test]
    fn refuses_a_profile_with_no_limits() {
        let Some(r) = crate::rules::profiles().find(|r| r.budgets().next().is_none()) else { return };
        let name = format!("{}.x", r.profile());
        assert_eq!(Limits::new([(name.as_str(), 1)]).unwrap_err(), format!("no limit {name:?}: the profile {} has none", r.profile()));
        assert_eq!(check(&name).unwrap_err(), format!("no limit {name:?}: the profile {} has none", r.profile()));
    }
}
