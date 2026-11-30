//! What a parse gives its projection: the IR, the format's own typed description of the source,
//! and the parser's counts (d-v-b/refkv#459, whose re-audit found that contract untyped
//! <https://github.com/d-v-b/refkv/issues/459>).
//!
//! A format's description is a Rust type of its own (`FileProfile::Description`,
//! `StoreProfile::Description`), which its parser builds and its projection reads; nothing
//! between them reads JSON. The run holds a description it does not know the type of, as
//! [`AnyDescription`], and gives it back to the format's own projection, which takes its type
//! again ([`AnyDescription::get`]). A description becomes JSON only where it leaves the core: a
//! host's `description()`, a plugin's view, the tools and tests ([`AnyDescription::to_json`]).
//!
//! The parser's counts are a [`ParseStats`] beside the description, not members of it.

use crate::error::{Error, Res};
use crate::ir::Ir;
use serde::Serialize;
use serde_json::Value as J;
use std::any::Any;

/// A format's description of a source: what its parser found, which its projection reads (each
/// profile's in its document's section "The description"). Its JSON, the form a host and a
/// plugin see, is its `Serialize`'s.
///
/// `serde_json::Value` is a description too, of the formats whose description is not typed yet;
/// its members are read where the typed one's methods are.
pub trait Description: Serialize + Send + Sync + 'static {
    /// The keys of a store's listing that are not objects of the IR, which the description
    /// carries to the output for `refkv_source` to record (`run::source::write`): the keys the
    /// format itself ignored (`ignored`), and a SAFE product's empty directories
    /// (`empty_dirs`). A file's description has none.
    fn unlisted(&self) -> Unlisted {
        Unlisted::default()
    }
    /// The key of the named file of a file read as a store, whose siblings it names
    /// (spec/zarrify.md §1.9
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>);
    /// None for any other input.
    fn named_key(&self) -> Option<&str> {
        None
    }
}

/// A store's keys that no object of the IR holds, which `refkv_source`'s source metadata records
/// (`run::source::write`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unlisted {
    /// keys the format's parser ignored
    pub ignored: Vec<String>,
    /// empty directories the format presents (SAFE's)
    pub empty_dirs: Vec<String>,
}

impl Description for J {
    fn unlisted(&self) -> Unlisted {
        let strings = |m: &str| -> Vec<String> {
            self[m].as_array().into_iter().flatten().filter_map(J::as_str).map(str::to_string).collect()
        };
        Unlisted { ignored: strings("ignored"), empty_dirs: strings("empty_dirs") }
    }
    fn named_key(&self) -> Option<&str> {
        self["named_key"].as_str()
    }
}

/// A description of any format, which the run and the hosts hold without knowing its type.
pub trait AnyDescription: Send + Sync + 'static {
    /// The description as JSON, as a host or a plugin sees it.
    fn to_json(&self) -> Res<J>;
    /// `to_json`'s text, written straight from a format's description (a store run's with its
    /// listing's ignored keys builds the JSON first).
    fn to_text(&self) -> Res<String>;
    /// [`Description::unlisted`].
    fn unlisted(&self) -> Unlisted;
    /// [`Description::named_key`].
    fn named_key(&self) -> Option<&str>;
    /// The description as `Any`, which [`AnyDescription::get`] takes its type from.
    fn as_any(&self) -> &dyn Any;
    /// `as_any`, to change it.
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<D: Description> AnyDescription for D {
    fn to_json(&self) -> Res<J> {
        serde_json::to_value(self).map_err(Error::internal)
    }
    fn to_text(&self) -> Res<String> {
        serde_json::to_string(self).map_err(Error::internal)
    }
    fn unlisted(&self) -> Unlisted {
        Description::unlisted(self)
    }
    fn named_key(&self) -> Option<&str> {
        Description::named_key(self)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl dyn AnyDescription {
    /// The description as the format's own type `D`: an internal error when it is another
    /// format's (the run handed a projection a description its parser did not make).
    pub fn get<D: Description>(&self) -> Res<&D> {
        self.as_any()
            .downcast_ref::<D>()
            .ok_or_else(|| Error::internal(format!("a description that is not a {}", std::any::type_name::<D>())))
    }
}

impl std::fmt::Debug for dyn AnyDescription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.to_json() {
            Ok(j) => write!(f, "{j}"),
            Err(e) => write!(f, "<{e}>"),
        }
    }
}

/// One of a parser's counts (`ParseStats`), which a profile names for its output's summary
/// (`FileProfile::summary_counts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Requests,
    Requested,
    Rounds,
}

impl Count {
    /// The count's name, as the summary and a host's `parser` counts write it.
    pub fn name(self) -> &'static str {
        match self {
            Count::Requests => "requests",
            Count::Requested => "requested",
            Count::Rounds => "rounds",
        }
    }
}

/// What a file parser asked for: its requests, the bytes they asked for, and its rounds of
/// reads. A parser that counts none of them has none; their JSON, a host's `parser` counts,
/// holds the ones it has, in this order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ParseStats {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requests: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounds: Option<u64>,
}

impl ParseStats {
    /// Every count.
    pub fn all(requests: u64, requested: u64, rounds: u64) -> ParseStats {
        ParseStats { requests: Some(requests), requested: Some(requested), rounds: Some(rounds) }
    }

    /// The count `c`, if the parser counts it.
    pub fn get(&self, c: Count) -> Option<u64> {
        match c {
            Count::Requests => self.requests,
            Count::Requested => self.requested,
            Count::Rounds => self.rounds,
        }
    }

    /// The counts as JSON: a host's `parser` counts.
    pub fn to_json(&self) -> J {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// Adds `other`'s counts to these: a set's parse is its files' parses together.
    pub fn add(&mut self, other: &ParseStats) {
        let sum = |a: Option<u64>, b: Option<u64>| match (a, b) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
        };
        self.requests = sum(self.requests, other.requests);
        self.requested = sum(self.requested, other.requested);
        self.rounds = sum(self.rounds, other.rounds);
    }
}

/// A finished parse: the IR, the format's description `D`, and the parser's counts.
pub struct Parsed<D> {
    pub ir: Ir,
    pub description: D,
    pub stats: ParseStats,
}

impl<D: Description> Parsed<D> {
    /// A parse whose description is held as any format's.
    pub fn erase(self) -> Parsed<Box<dyn AnyDescription>> {
        Parsed { ir: self.ir, description: Box::new(self.description), stats: self.stats }
    }
}

impl<D: AnyDescription + ?Sized> Parsed<Box<D>> {
    /// The IR and the description as JSON with the parser's counts among its members, as a parse
    /// gave them before the counts had a type of their own: the form the tests, the tools and
    /// the wasm32 module's test harness read.
    pub fn into_json(self) -> Res<(Ir, J)> {
        let mut d = self.description.to_json()?;
        if let J::Object(m) = &mut d {
            if let J::Object(counts) = self.stats.to_json() {
                m.extend(counts);
            }
        }
        Ok((self.ir, d))
    }
}

impl<D: Description> Parsed<D> {
    /// `into_json`, of a parse of a known format.
    pub fn into_json_typed(self) -> Res<(Ir, J)> {
        self.erase().into_json()
    }
}
