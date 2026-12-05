//! The limits of a run's budget that its caller sets (spec/zarrify.md §1.10
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>): each by its name, in
//! place of its default, which follows from the source's size. A source that passes a limit is
//! refused (`Error::Budget`, naming the limit), and its caller reads it by raising that limit: no
//! limit changes what refkv reads of a source, or how it describes it.

use std::collections::BTreeMap;

/// The limits a caller may set: the IR's records (its runs counted as their roots), its elements
/// (each run's repeats counted), the entries of its stored arrays' descriptions, and those of their
/// chunk map.
pub const NAMES: &[&str] = &["records", "elements", "descriptions", "rows"];

/// The limits a caller sets, each by its name of [`NAMES`]; the rest keep their defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Limits(BTreeMap<&'static str, u64>);

impl Limits {
    /// The limits `given`, each a name and its value, or what is wrong with them: a name of no
    /// limit of [`NAMES`]. A name given twice keeps its last value.
    pub fn new<'a>(given: impl IntoIterator<Item = (&'a str, u64)>) -> Result<Limits, String> {
        let mut set = BTreeMap::new();
        for (name, value) in given {
            let Some(&known) = NAMES.iter().find(|&&n| n == name) else {
                return Err(format!("no limit {name:?}: refkv's limits are {}", NAMES.join(", ")));
            };
            set.insert(known, value);
        }
        Ok(Limits(set))
    }

    /// The value the caller set the limit `name` to, if any.
    pub fn get(&self, name: &str) -> Option<u64> {
        self.0.get(name).copied()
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

    #[test]
    fn keeps_each_limit_named() {
        let l = Limits::new([("rows", 5), ("records", 7), ("rows", 9)]).unwrap();
        assert_eq!(l.iter().collect::<Vec<_>>(), vec![("records", 7), ("rows", 9)]);
        assert_eq!((l.get("rows"), l.get("elements")), (Some(9), None));
        assert!(Limits::new([]).unwrap().is_empty());
    }

    #[test]
    fn refuses_a_name_of_no_limit() {
        assert_eq!(Limits::new([("chunk_map", 1)]).unwrap_err(), "no limit \"chunk_map\": refkv's limits are records, elements, descriptions, rows");
    }
}
