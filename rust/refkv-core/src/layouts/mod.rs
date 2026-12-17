//! Layouts: what refkv writes of what a format read (d-v-b/refkv#459, its re-audit's finding
//! that refkv's convention was welded to the format <https://github.com/d-v-b/refkv/issues/459>).
//! A layout admits a parse or refuses it (`admit`), names the source's ranges it copies or
//! samples, which a run reads after the parser (`reads`), and writes a hierarchy of it (`write`).
//! A format is only what refkv reads ([`crate::formats::File`], [`crate::formats::Store`]).
//!
//! The layouts are registered: refkv's convention ([`Refkv`], a [`Layout`], the hierarchy's root,
//! built in), and each layout of the registry (kind `layout`, formats/<name>/profile.json;
//! build.rs), a [`Beside`], which is written into that hierarchy, beside the image (conventions §9
//! <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>), and may
//! repeat its chunks. refkv's convention is one layout of every format: each format's projection
//! gives its own part of it, a [`Convention`], which [`Refkv`] dispatches to. The Python host's
//! plugin layouts are peers of refkv's convention, written over the same parse (`refkv.layouts`).

use crate::error::{Error, Res};
use crate::ir::Ir;
use crate::out::{Chunking, Out, CONVENTION_KEY};
use crate::parsed::{AnyDescription, Count};
use crate::formats::{Format, StoreFormat};
use crate::project::Copied;
use serde_json::{json, Map, Value as J};

/// refkv's convention of one format: its part of the layout [`Refkv`], which the format's projection
/// (`crate::project::<m>`) declares as `pub struct Convention` (of a file format, `Profile`) or `pub struct
/// StoreConvention` (of a store format, `Store`), and `Format::convention` and
/// `StoreFormat::convention` name as an [`AnyConvention`]. It reads the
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
    /// decodes, which a run reads after the parser: a layout reads nothing itself. A store's are by
    /// virtual offset (design/IR.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>).
    fn reads(&self, ir: &Ir, description: &Self::Description, chunking: &Chunking) -> Res<Vec<(u64, u64)>> {
        let _ = (ir, description, chunking);
        Ok(Vec::new())
    }
    /// The convention's hierarchy, without `refkv_source`: `copied` holds the bytes of the ranges
    /// `reads` gave for the same `chunking`.
    fn write(&self, ir: &Ir, description: &Self::Description, url: &str, copied: &Copied, chunking: &Chunking) -> Res<Out>;
    /// The parser's counts the output's summary holds, after the convention's members.
    fn summary_counts(&self) -> &'static [Count] {
        &[]
    }
    /// Whether the hierarchy is an OME-Zarr image at the root that hosts give apart, for a layout
    /// of theirs to copy (`project::ome_image`).
    fn gives_ome_image(&self) -> bool {
        false
    }
}

/// A [`Convention`] of any format: its description is held as any format's, and taken as the
/// convention's own type again where it reads it.
pub trait AnyConvention: Sync {
    fn admit(&self, ir: &Ir, description: &dyn AnyDescription, chunking: &Chunking) -> Res<()>;
    fn reads(&self, ir: &Ir, description: &dyn AnyDescription, chunking: &Chunking) -> Res<Vec<(u64, u64)>>;
    fn write(&self, ir: &Ir, description: &dyn AnyDescription, url: &str, copied: &Copied, chunking: &Chunking) -> Res<Out>;
    fn summary_counts(&self) -> &'static [Count];
    fn gives_ome_image(&self) -> bool;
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
    fn gives_ome_image(&self) -> bool {
        Convention::gives_ome_image(self)
    }
}

/// Compiles only when the format `P` and the convention `C` of it take one description type: a
/// layout reads what the format declares its parser gives. build.rs asserts it of each format.
/// (That the parser gives it is the type of `File::parser`.)
#[allow(dead_code)]
pub(crate) const fn same_description<P, C>()
where
    P: crate::formats::File,
    C: Convention<Description = P::Description>,
{
}

/// [`same_description`], of a store format. (That a store's parser gives what its format declares
/// is not checked: `Store::parser` erases it.)
#[allow(dead_code)]
pub(crate) const fn same_store_description<P, C>()
where
    P: crate::formats::Store,
    C: Convention<Description = P::Description>,
{
}

/// The format that read a parse: a file run's, or a store run's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    File(Format),
    Store(StoreFormat),
}

impl Origin {
    /// The format's name: its profile's in the registry.
    pub fn name(self) -> &'static str {
        match self {
            Origin::File(f) => f.name(),
            Origin::Store(f) => f.name(),
        }
    }
    /// refkv's convention of the format.
    pub fn convention(self) -> &'static dyn AnyConvention {
        match self {
            Origin::File(f) => f.convention(),
            Origin::Store(f) => f.convention(),
        }
    }
}

/// What a run parsed, which a layout writes: the format that read it, the IR and the format's
/// description. A run gives one; a layout of several (d-v-b/refkv#459, step 11) is not yet asked.
#[derive(Clone, Copy)]
pub struct Input<'a> {
    pub origin: Origin,
    pub ir: &'a Ir,
    pub description: &'a dyn AnyDescription,
}

/// What a layout writes with besides the parse: the source's URL, the bytes of the ranges the
/// layouts' `reads` gave, and how the source is cut, as the run that read them cut it.
#[derive(Clone, Copy)]
pub struct Options<'a> {
    pub url: &'a str,
    pub copied: &'a Copied,
    pub chunking: Chunking,
}

/// A layout that writes a hierarchy's root: refkv's convention ([`Refkv`]) in the core; the
/// Python host's plugin layouts are its peers.
pub trait Layout: Sync {
    /// Refuses a parse the layout cannot write.
    fn admit(&self, input: &Input, chunking: &Chunking) -> Res<()>;
    /// The source's ranges the layout, cut as `chunking` says, copies into the archive or decodes,
    /// which a run reads after the parser, of a parse it admits.
    fn reads(&self, input: &Input, chunking: &Chunking) -> Res<Vec<(u64, u64)>>;
    /// The layout's hierarchy of a parse it admits, without `refkv_source`.
    fn write(&self, input: &Input, options: &Options) -> Res<Out>;
}

/// A layout of the registry (kind `layout`): written beside refkv's convention, into its
/// hierarchy (conventions §9
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>), for the
/// formats it is of. Its module declares it as `pub struct Layout`, which `BESIDE` names.
pub trait Beside: Sync {
    /// The group it writes under the hierarchy's root, by which an output's `layouts` names it
    /// and the root declares it (conventions §2
    /// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>).
    fn node(&self) -> &'static str;
    /// Whether it is a layout of what `origin` reads: of the others' parses it is never written.
    fn of(&self, origin: Origin) -> bool;
    /// Refuses a parse of its formats that it cannot write.
    fn admit(&self, input: &Input, chunking: &Chunking) -> Res<()>;
    /// The source's ranges it, cut as `chunking` says, copies into the archive or decodes, which
    /// a run reads after the parser, of a parse it admits.
    fn reads(&self, input: &Input, chunking: &Chunking) -> Res<Vec<(u64, u64)>>;
    /// Writes it into `out`, refkv's convention's hierarchy of a parse it admits, whose chunks
    /// its own may repeat.
    fn write_into(&self, input: &Input, options: &Options, out: &mut Out) -> Res<()>;
}

/// refkv's convention: the hierarchy's root, each format's own [`Convention`] of its parse.
pub struct Refkv;

impl Layout for Refkv {
    fn admit(&self, input: &Input, chunking: &Chunking) -> Res<()> {
        input.origin.convention().admit(input.ir, input.description, chunking)
    }
    fn reads(&self, input: &Input, chunking: &Chunking) -> Res<Vec<(u64, u64)>> {
        input.origin.convention().reads(input.ir, input.description, chunking)
    }
    fn write(&self, input: &Input, options: &Options) -> Res<Out> {
        input.origin.convention().write(input.ir, input.description, options.url, options.copied, &options.chunking)
    }
}

// `Format::convention` and `StoreFormat::convention`: each format's projection's convention, with the
// checks that it reads its parser's description (build.rs)
include!(concat!(env!("OUT_DIR"), "/conventions.rs"));

// `BESIDE`: each layout of the registry (formats/<name>/profile.json, kind `layout`; build.rs)
include!(concat!(env!("OUT_DIR"), "/layouts.rs"));

/// The layouts of the registry of the parse's format that `selected` names by their node (None:
/// every one), in the registry's order.
fn beside<'a>(origin: Origin, selected: Option<&'a [String]>) -> impl Iterator<Item = &'static dyn Beside> + 'a {
    BESIDE.iter().copied().filter(move |l| l.of(origin) && selected.is_none_or(|s| s.iter().any(|v| v == l.node())))
}

/// The source's ranges a run reads after its parser, of a parse every layout of it admits (else
/// the first refusal): refkv's convention's, and those of each layout of the registry of its
/// format, which any output of the run may hold. The run does not know which layouts an output
/// will name, so a layout of the registry that refuses the parse refuses the run's output, named
/// or not: a file run fails, and a store run keeps its parse and the refusal, which its output
/// gives (`run::store::Read::refused`).
pub fn reads(input: &Input, chunking: &Chunking) -> Res<Vec<(u64, u64)>> {
    Refkv.admit(input, chunking)?;
    let mut ranges = Refkv.reads(input, chunking)?;
    for layout in beside(input.origin, None) {
        layout.admit(input, chunking)?;
        ranges.extend(layout.reads(input, chunking)?);
    }
    Ok(ranges)
}

/// The built-in output's hierarchy, without `refkv_source`: refkv's convention at the root, then
/// each layout of the registry of the parse's format that `selected` names (None: every one),
/// written into it, which the root then declares (`declare`). A parse a layout written refuses is
/// refused.
pub fn write(input: &Input, options: &Options, selected: Option<&[String]>) -> Res<Out> {
    Refkv.admit(input, &options.chunking)?;
    let mut out = Refkv.write(input, options)?;
    let mut nodes = Vec::new();
    for layout in beside(input.origin, selected) {
        layout.admit(input, &options.chunking)?;
        layout.write_into(input, options, &mut out)?;
        nodes.push(layout.node());
    }
    if !nodes.is_empty() {
        declare(&mut out, &nodes)?;
    }
    Ok(out)
}

/// Declares the layouts written beside the image at `nodes`: the root's refkv property names
/// them, after its `source` (conventions §2
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>), and the summary's
/// `layouts` lists them (where a convention with layouts beside it keeps the member's place).
fn declare(out: &mut Out, nodes: &[&str]) -> Res<()> {
    let at = out.entries.iter().position(|(k, _)| k == "zarr.json").ok_or_else(|| Error::internal("a layout beside a hierarchy without a root"))?;
    // as deep as the root nests (`deep::from_slice`), taken apart a level at a time
    let mut root: J = crate::infra::deep::from_slice(&out.entries[at].1, &crate::infra::json::Within::OWN).map_err(|e| Error::internal(e.to_string()))?;
    let property = root.get_mut("attributes").and_then(|a| a.get_mut(CONVENTION_KEY)).filter(|p| p.is_object())
        .ok_or_else(|| Error::internal("a layout beside a root that declares no convention"))?;
    let named: Map<String, J> = nodes.iter().map(|n| (n.to_string(), json!(n))).collect();
    let old = std::mem::take(property);
    *property = insert_after(old, "source", "layouts", J::Object(named));
    out.json_owned("zarr.json", root);
    out.summary["layouts"] = json!(nodes);
    Ok(())
}

/// `object` with the member `key: value` inserted after the member `after` (at the end when
/// there is none), in order: the hosts write documents' members in insertion order. Its members are
/// moved, not copied: they may be as deep as the input (`crate::infra::deep`).
fn insert_after(object: J, after: &str, key: &str, value: J) -> J {
    let J::Object(members) = object else {
        crate::infra::deep::drop_json(object);
        return J::Object(Map::from_iter([(key.to_string(), value)]));
    };
    let mut out = Map::new();
    let mut value = Some(value);
    for (k, v) in members {
        let here = k == after;
        out.insert(k, v);
        if here {
            if let Some(v) = value.take() {
                out.insert(key.into(), v);
            }
        }
    }
    if let Some(v) = value {
        out.insert(key.into(), v);
    }
    J::Object(out)
}
