//! Layouts: what refkv writes of what a format read (d-v-b/refkv#459 §6.2). A layout admits a
//! parse or refuses it (`admit`), names the source's ranges it copies or samples, which a run
//! reads after the parser (`reads`), and writes a hierarchy of it (`write`). A format is only
//! what refkv reads ([`crate::formats::File`], [`crate::formats::Store`]).
//!
//! The layouts are registered: refkv's convention ([`Refkv`], the hierarchy's root, built in),
//! and each layout of the registry (kind `layout`, formats/<name>/profile.json; build.rs), which
//! writes beside it in the same hierarchy (conventions §9
//! <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>). refkv's
//! convention is one layout of every format: each format's module gives its own part of it, a
//! [`Convention`], which [`Refkv`] dispatches to. The Python host's plugin layouts are peers of
//! these, written over the same parse (`refkv.layouts`).

use crate::error::{Error, Res};
use crate::ir::Ir;
use crate::out::{Chunking, Out, CONVENTION_KEY};
use crate::parsed::{AnyDescription, Count};
use crate::project::Copied;
use crate::run::store::StoreFormat;
use crate::run::Format;
use serde_json::{json, Map, Value as J};

/// refkv's convention of one format: its part of the layout [`Refkv`], which the format's module
/// declares on its `Profile` (a file format's) or its `Store` (a store format's), and
/// `Format::convention` and `StoreFormat::convention` name as an [`AnyConvention`]. It reads the
/// format's description (`Description`, the format's own type) and makes its decisions of a
/// source from the IR and the description alone (`Plan`).
pub trait Convention: Sync + 'static {
    /// The description the convention reads: its format's.
    type Description: crate::parsed::Description;
    /// The convention's decisions of a source, made from its IR and description alone.
    type Plan;
    /// The plan of the source, cut as `chunking` says.
    fn plan(&self, ir: &Ir, description: &Self::Description, chunking: &Chunking) -> Res<Self::Plan>;
    /// Refuses a source the convention cannot write, before the run is done; by default, the
    /// convention admits every parse and refuses a source only when it writes it.
    fn admit(&self, ir: &Ir, description: &Self::Description, chunking: &Chunking) -> Res<()> {
        let _ = (ir, description, chunking);
        Ok(())
    }
    /// The source's ranges the convention, cut as `chunking` says, copies into the archive or
    /// decodes, which a file run reads after the parser: a layout reads nothing itself. A store
    /// run's parser reads them (`StoreParser::copied`), and this is not asked.
    fn reads(&self, ir: &Ir, description: &Self::Description, chunking: &Chunking) -> Res<Vec<(u64, u64)>> {
        let _ = (ir, description, chunking);
        Ok(Vec::new())
    }
    /// The convention's hierarchy, without `refkv_source`: `copied` holds the bytes of the ranges
    /// `reads` gave for the same `chunking` (a store run's, what its parser read).
    fn write(&self, ir: &Ir, description: &Self::Description, url: &str, copied: &Copied, chunking: &Chunking) -> Res<Out>;
    /// The parser's counts the output's summary holds, after the convention's members.
    fn summary_counts(&self) -> &'static [Count] {
        &[]
    }
}

/// A [`Convention`] of any format: its description is held as any format's, and taken as the
/// convention's own type again where it reads it.
pub trait AnyConvention: Sync {
    fn admit(&self, ir: &Ir, description: &dyn AnyDescription, chunking: &Chunking) -> Res<()>;
    fn reads(&self, ir: &Ir, description: &dyn AnyDescription, chunking: &Chunking) -> Res<Vec<(u64, u64)>>;
    fn write(&self, ir: &Ir, description: &dyn AnyDescription, url: &str, copied: &Copied, chunking: &Chunking) -> Res<Out>;
    fn summary_counts(&self) -> &'static [Count];
}

impl<C: Convention> AnyConvention for C {
    fn admit(&self, ir: &Ir, description: &dyn AnyDescription, chunking: &Chunking) -> Res<()> {
        Convention::admit(self, ir, description.get()?, chunking)
    }
    fn reads(&self, ir: &Ir, description: &dyn AnyDescription, chunking: &Chunking) -> Res<Vec<(u64, u64)>> {
        Convention::reads(self, ir, description.get()?, chunking)
    }
    fn write(&self, ir: &Ir, description: &dyn AnyDescription, url: &str, copied: &Copied, chunking: &Chunking) -> Res<Out> {
        Convention::write(self, ir, description.get()?, url, copied, chunking)
    }
    fn summary_counts(&self) -> &'static [Count] {
        Convention::summary_counts(self)
    }
}

/// The format that read a parse: a file run's, or a store run's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    File(Format),
    Store(StoreFormat),
}

impl Source {
    /// refkv's convention of the format.
    pub fn convention(self) -> &'static dyn AnyConvention {
        match self {
            Source::File(f) => f.convention(),
            Source::Store(f) => f.convention(),
        }
    }
}

/// What a run parsed, which a layout writes: the format that read it, the IR and the format's
/// description.
#[derive(Clone, Copy)]
pub struct Parse<'a> {
    pub source: Source,
    pub ir: &'a Ir,
    pub description: &'a dyn AnyDescription,
}

/// What a layout writes with besides the parse: the source's URL, the bytes of the ranges the
/// layouts' `reads` gave (a store run's, what its parser read), and how the source is cut, as the
/// run that read them cut it.
#[derive(Clone, Copy)]
pub struct Options<'a> {
    pub url: &'a str,
    pub copied: &'a Copied,
    pub chunking: Chunking,
}

/// A registered layout: refkv's convention ([`Refkv`]), or a layout of the registry, which
/// writes beside it (its module's `Layout`, which `BESIDE` names).
pub trait Layout: Sync {
    /// The layout's name: `refkv` for refkv's convention, else its profile's in the registry.
    fn name(&self) -> &'static str;
    /// The group a layout beside the image writes under the hierarchy's root, by which an
    /// output's `layouts` names it and the root declares it (conventions §2
    /// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>); None for the
    /// layout that writes the root.
    fn node(&self) -> Option<&'static str>;
    /// Refuses a parse the layout cannot write. A layout beside the image is written of the
    /// parses it admits, and left out of the others' outputs.
    fn admit(&self, parse: &Parse, chunking: &Chunking) -> Res<()>;
    /// The source's ranges the layout, cut as `chunking` says, copies into the archive or decodes,
    /// which a file run reads after the parser, of a parse it admits.
    fn reads(&self, parse: &Parse, chunking: &Chunking) -> Res<Vec<(u64, u64)>>;
    /// The layout's hierarchy of a parse it admits, without `refkv_source`. A layout beside the
    /// image writes into the hierarchy it is given (`hierarchy`), whose chunks its own may be;
    /// the one at the root is given none.
    fn write(&self, parse: &Parse, options: &Options, hierarchy: Option<Out>) -> Res<Out>;
}

/// refkv's convention: the hierarchy's root, each format's own [`Convention`] of its parse.
pub struct Refkv;

impl Layout for Refkv {
    fn name(&self) -> &'static str {
        "refkv"
    }
    fn node(&self) -> Option<&'static str> {
        None
    }
    fn admit(&self, parse: &Parse, chunking: &Chunking) -> Res<()> {
        parse.source.convention().admit(parse.ir, parse.description, chunking)
    }
    fn reads(&self, parse: &Parse, chunking: &Chunking) -> Res<Vec<(u64, u64)>> {
        parse.source.convention().reads(parse.ir, parse.description, chunking)
    }
    fn write(&self, parse: &Parse, options: &Options, hierarchy: Option<Out>) -> Res<Out> {
        if hierarchy.is_some() {
            return Err(Error::internal("refkv's convention writes the hierarchy's root"));
        }
        parse.source.convention().write(parse.ir, parse.description, options.url, options.copied, &options.chunking)
    }
}

// `BESIDE`: each layout of the registry (formats/<name>/profile.json, kind `layout`; build.rs)
include!(concat!(env!("OUT_DIR"), "/layouts.rs"));

/// The layouts of the registry `selected` names by their node (None: every one) that admit
/// `parse`, in the registry's order.
fn beside<'a>(parse: &'a Parse, chunking: &'a Chunking, selected: Option<&'a [String]>) -> impl Iterator<Item = &'static dyn Layout> + 'a {
    BESIDE.iter().copied().filter(move |l| {
        let named = l.node().is_some_and(|n| selected.is_none_or(|s| s.iter().any(|v| v == n)));
        named && l.admit(parse, chunking).is_ok()
    })
}

/// The source's ranges a run reads after its parser: refkv's convention's, of a parse it admits
/// (else its refusal), and those of each layout beside it that admits the parse, which any output
/// of the run may hold.
pub fn reads(parse: &Parse, chunking: &Chunking) -> Res<Vec<(u64, u64)>> {
    Refkv.admit(parse, chunking)?;
    let mut ranges = Refkv.reads(parse, chunking)?;
    for layout in beside(parse, chunking, None) {
        ranges.extend(layout.reads(parse, chunking)?);
    }
    Ok(ranges)
}

/// The built-in output's hierarchy, without `refkv_source`: refkv's convention at the root, then
/// each layout of the registry `selected` names (None: every one) that admits the parse, written
/// beside it, which the root then declares (`declare`).
pub fn write(parse: &Parse, options: &Options, selected: Option<&[String]>) -> Res<Out> {
    let mut out = Refkv.write(parse, options, None)?;
    let mut nodes = Vec::new();
    for layout in beside(parse, &options.chunking, selected) {
        out = layout.write(parse, options, Some(out))?;
        nodes.extend(layout.node());
    }
    if !nodes.is_empty() {
        declare(&mut out, &nodes)?;
    }
    Ok(out)
}

/// Declares the layouts written beside the image at `nodes`: the root's refkv property names
/// them, after its `source` (conventions §2
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>), and the summary's
/// `layouts` lists them.
fn declare(out: &mut Out, nodes: &[&str]) -> Res<()> {
    let at = out.entries.iter().position(|(k, _)| k == "zarr.json").ok_or_else(|| Error::internal("a layout beside a hierarchy without a root"))?;
    let mut root: J = serde_json::from_slice(&out.entries[at].1).map_err(Error::internal)?;
    let property = &mut root["attributes"][CONVENTION_KEY];
    let named: Map<String, J> = nodes.iter().map(|n| (n.to_string(), json!(n))).collect();
    *property = insert_after(property, "source", "layouts", J::Object(named));
    out.json("zarr.json", &root);
    out.summary["layouts"] = json!(nodes);
    Ok(())
}

/// `object` with the member `key: value` inserted after the member `after` (at the end when
/// there is none), in order: the hosts write documents' members in insertion order.
fn insert_after(object: &J, after: &str, key: &str, value: J) -> J {
    let mut out = Map::new();
    let mut done = false;
    for (k, v) in object.as_object().into_iter().flatten() {
        out.insert(k.clone(), v.clone());
        if k == after {
            out.insert(key.into(), value.clone());
            done = true;
        }
    }
    if !done {
        out.insert(key.into(), value);
    }
    J::Object(out)
}
