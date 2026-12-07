//! The H5J profile (formats/h5j/spec.md <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md>):
//! Janelia's H5J file is an HDF5 file whose `/Channels` group holds a dataset a channel, each
//! dataset's bytes a whole MP4 file of one HEVC track, a picture a slice. The profile is a
//! refinement of HDF5 that extends its parse ([`Refinement`], `crate::formats::hdf5::refine`): the
//! HDF5 parser (`hdf5/file.rs`) reads a file H5J's test claims ([`is_h5j`]) as it reads any other;
//! then H5J's phase ([`ReadChannels`]) reads each channel's MP4 file with the MP4 parser
//! (`src/formats/mp4/`), its reads moved by the dataset's address ([`Channels`]), the HDF5 IR takes
//! each MP4 IR in place of its channel's data ([`crate::ir::Ir::graft_file`]), and the description
//! its member `h5j`. A run of the profile requires the file to be an H5J file ([`H5jParser`]). The
//! projection is `src/formats/h5j/project.rs`.

use crate::error::Error;

use crate::infra::fed::Fed;
use crate::formats::hdf5::description::{Dataset, Description, File, Layout, Object, StorageKind};
use crate::formats::hdf5::refine::{Extension, Reading, Refining};
use crate::formats::hdf5::walk::lenient;
use crate::formats::hdf5::objects::{dimension_only, fill_json};
use crate::formats::hdf5::types::{self, Present};
use crate::formats::hdf5::{unhex, Fail, Hdf5, R, H5};
use crate::parsed::Refined;
use crate::ir::Ir;
use crate::formats::mp4::coding::{check_tracks, codings, Coding};
use crate::formats::mp4::description::{Description as Mp4Description, Track};
use crate::formats::mp4::Mp4;
use crate::parse::step::Step;
use crate::rules::{self, num, text, Bound};
use serde_json::json;
use std::collections::HashMap;

pub mod description;
use description::H5j;

/// The group of the channels, and the prefix of a channel's name.
pub const GROUP: &str = "Channels";
pub const PREFIX: &str = "Channel_";

/// The number `n` of a channel's name `Channel_<n>` (digits, without a sign), if it is one.
pub fn channel_number(name: &[u8]) -> Option<u64> {
    let digits = name.strip_prefix(PREFIX.as_bytes())?;
    if digits.is_empty() || digits.len() > 9 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// Whether the HDF5 file whose root group's header is at `root` is an H5J file (formats/h5j/spec.md
/// §8.1 <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>): the
/// root has a link `Channels` to a group with at least one link, each named `Channel_<n>`. A
/// structure that can't be read is no H5J file's (the HDF5 profile then reads or rejects it).
pub fn is_h5j(h: &mut H5, root: u64) -> R<bool> {
    let Some(links) = lenient(h.links(root))? else { return Ok(false) };
    if !links.has(GROUP) {
        return Ok(false);
    }
    let Some(at) = lenient(h.follow(&links, GROUP.as_bytes()))? else { return Ok(false) };
    let Some(channels) = lenient(h.links(at))? else { return Ok(false) };
    Ok(!channels.list.is_empty() && channels.list.iter().all(|(name, _)| channel_number(name).is_some()))
}

/// A channel's dataset, and its MP4 file's parse.
struct Channel {
    /// its name and number, its dataset header's address, and where its bytes are in the file
    name: String,
    number: u64,
    header: u64,
    offset: u64,
    length: u64,
    parser: Option<Mp4>,
    /// the reads the parser asked for, in its file's offsets, not yet fed
    pending: Vec<(u64, u64)>,
    /// the parse of its MP4 file, once done: its IR and description; or why its bytes don't read
    /// as an MP4 file
    parsed: Option<(Ir, Mp4Description)>,
    unread: Option<String>,
}

/// The channels of an H5J file, read from the HDF5 description's objects, and their MP4 files' parses.
pub struct Channels {
    list: Vec<Channel>,
    /// the profile's rules, bound to the caller's limits
    rules: Bound,
    /// the padding `/Channels` gives (right, bottom), when its attributes give it
    pad: crate::error::Res<(u64, u64)>,
}

/// The most characters of an attribute's value that a message quotes.
const QUOTED: usize = 200;

/// The padding (right, bottom) the attributes of `/Channels` give: 0 for one it lacks; Err when one
/// is not one integer of at least 0 (formats/h5j/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>).
pub fn pad(file: &File) -> crate::error::Res<(u64, u64)> {
    let group = file.objects.iter().find(|o| matches!(o.segments.as_slice(), [g] if g.text() == (GROUP, true)));
    let side = |name| group.and_then(|g| one_integer(g, name)).transpose().map(|x| x.unwrap_or(0));
    Ok((side("pad_right")?, side("pad_bottom")?))
}

/// An integer attribute of one element of an object, whose value is a JSON array of one integer.
fn one_integer(o: &Object, name: &str) -> Option<crate::error::Res<u64>> {
    let v = o.attributes.iter().rev().filter(|a| a.name == name && a.shared != Some(true)).find_map(|a| a.value.as_ref())?;
    let x = v.as_array().filter(|a| a.len() == 1).and_then(|a| a[0].as_i64()).or_else(|| v.as_i64());
    Some(match x {
        Some(x) if x >= 0 => Ok(x as u64),
        _ => {
            let v = v.to_string();
            let quoted: String = v.chars().take(QUOTED).collect();
            let more = if quoted.len() < v.len() { "..." } else { "" };
            Err(Error::rejected(format!("/{GROUP}'s {name} is {quoted}{more}, not one integer of at least 0")))
        }
    })
}

/// Where a channel's bytes are in the file, its offset and length: a contiguous dataset of one
/// dimension of bytes; or why it is none (formats/h5j/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>). One whose data
/// lies outside the file, or that refkv's hierarchy has no node of, is none.
fn bytes_of(o: &Object, depth: u64) -> crate::error::Res<Result<(u64, u64), String>> {
    let no_bytes = || "not a dataset of bytes".to_string();
    let d: &Dataset = match &o.dataset {
        Some(Ok(d)) => d,
        Some(Err(m)) => return Ok(Err(m.clone())),
        None => return Ok(Err(no_bytes())),
    };
    // its datatype read within the HDF5 reader's budget, past which it refuses the input
    let dt = match types::parse(&unhex(&d.type_hex), depth) {
        Ok(dt) => dt,
        Err(Fail::Bad(m)) if m.limit().is_some() => return Err(m),
        Err(_) => return Ok(Err(no_bytes())),
    };
    Ok(bytes_within(o, d, &dt))
}

/// Where the dataset `d` of the object `o`, of the datatype `dt`, has its bytes ([`bytes_of`]).
fn bytes_within(o: &Object, d: &Dataset, dt: &types::Dt) -> Result<(u64, u64), String> {
    let no_bytes = || "not a dataset of bytes".to_string();
    let present = types::present(&dt).map_err(|_| no_bytes())?;
    let mut shape = d.dims.clone();
    let name = match &present {
        // a fixed-length string's bytes are its last axis
        Present::Typed(t) if types::is_text(t) => {
            shape.push(dt.size);
            "uint8".to_string()
        }
        Present::Typed(t) => types::type_name(t).ok_or_else(no_bytes)?,
        Present::Strings | Present::References => "string".to_string(),
        Present::Records(_) => "records".to_string(),
    };
    if name != "uint8" || shape.len() != 1 {
        return Err(format!("a dataset of {name} of shape {}, not bytes of one dimension", json!(shape)));
    }
    let kind = match (d.layout, &d.storage.kind) {
        (Layout::Contiguous, _) if d.external.is_some() => "external",
        (Layout::Contiguous, &StorageKind::Contiguous { offset: Some(offset), length, outside, .. }) if length > 0 => {
            if outside == Some(true) {
                return Err("its data lies outside the file".into());
            }
            if length != shape[0] {
                return Err(format!("a dataset of {} bytes stored in {length}", shape[0]));
            }
            if dimension_only(o) {
                return Err("a netCDF dimension without a variable".into());
            }
            if d.fill.as_ref().is_some_and(|f| fill_json(&dt, &present, &unhex(f)).is_none()) {
                return Err("a fill value that is not one byte's".into());
            }
            return Ok((offset, length));
        }
        (Layout::Contiguous, _) => "none",
        (Layout::Compact, _) => "compact",
        (Layout::Chunked, StorageKind::Chunked { count: 0, .. }) => "none",
        (Layout::Chunked, _) => "chunked",
        (Layout::Null, _) => "null",
        (Layout::Virtual, _) => "virtual",
    };
    Err(format!("a dataset of {kind} storage, not contiguous"))
}

/// What a channel holds: its MP4 file's description, that file's one track and its coding, 4:0:0
/// video larger than the padding `pad`; or why it holds none (formats/h5j/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>). `mp4` are the MP4
/// profile's rules, bound to the caller's limits; past one of their budgets, the file's error.
#[allow(clippy::type_complexity)]
pub fn coded<'a>(c: &'a description::Channel, pad: &crate::error::Res<(u64, u64)>, mp4: &Bound) -> crate::error::Res<Result<(&'a Mp4Description, &'a Track, Coding), String>> {
    let Some(d) = c.mp4.as_ref().filter(|_| c.unread.is_none()) else { return Ok(coded_of(c, pad, mp4, None)) };
    let codings = match codings(d, mp4) {
        Ok(codings) => codings,
        // a file of other than one track holds no channel's pictures, whatever its tracks' budgets
        Err(_) if d.tracks.len() != 1 => return Ok(Err(format!("its MP4 file has {} tracks, not one", d.tracks.len()))),
        Err(e) => return Err(e),
    };
    Ok(coded_of(c, pad, mp4, Some((d, codings))))
}

/// `coded`, of the channel's MP4 description and its tracks' codings, when it has one.
#[allow(clippy::type_complexity)]
fn coded_of<'a>(c: &'a description::Channel, pad: &crate::error::Res<(u64, u64)>, mp4: &Bound, read: Option<(&'a Mp4Description, Vec<Result<Coding, String>>)>) -> Result<(&'a Mp4Description, &'a Track, Coding), String> {
    let (d, mut codings) = match (&c.unread, read) {
        (Some(r), _) => return Err(r.clone()),
        (None, Some(read)) => read,
        (None, None) => return Err("its MP4 file was not read".into()),
    };
    check_tracks(d, &codings, mp4).map_err(|e| format!("its MP4 file: {e}"))?;
    let [track] = d.tracks.as_slice() else {
        return Err(format!("its MP4 file has {} tracks, not one", d.tracks.len()));
    };
    let coding = codings.remove(0)?;
    let Coding::Video { width, height, chroma, .. } = &coding else {
        return Err(format!("its MP4 file's track is {}, not video", coding.format()));
    };
    if *chroma != "4:0:0" {
        return Err(format!("its pictures are {chroma}, not 4:0:0 (monochrome)"));
    }
    let (right, bottom) = pad.as_ref().map_err(|m| m.to_string())?;
    if right >= width || bottom >= height {
        return Err(format!("a padding of {right} by {bottom} of pictures of {width} by {height}"));
    }
    Ok((d, track, coding))
}

impl Channels {
    /// The channels the HDF5 description's objects `Channels/Channel_<n>` are, in order of `n`
    /// (formats/h5j/spec.md §8.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>): a contiguous
    /// dataset of one dimension of bytes is read as an MP4 file; any other is recorded with the
    /// reason ([`bytes_of`]).
    pub fn new(file: &File, limits: &crate::limits::Limits) -> crate::error::Res<Channels> {
        let rules = rules::bound("h5j", limits);
        let depth = crate::formats::hdf5::Budgets::of(limits).datatype_depth;
        let pad = pad(file);
        // the channels, counted within the budget before a parser is made for any
        let mut found = Vec::new();
        for o in &file.objects {
            let [group, name] = o.segments.as_slice() else { continue };
            let (name, true) = name.text() else { continue };
            if group.text() != (GROUP, true) {
                continue;
            }
            let Some(number) = channel_number(name.as_bytes()) else { continue };
            found.push((o, name, number));
        }
        rules.check("channels", rules::env([("channels", num(found.len() as f64))]))?;
        let mut list = Vec::with_capacity(found.len());
        for (o, name, number) in found {
            let (bytes, unread) = match bytes_of(o, depth)? {
                Ok(b) => (Some(b), None),
                Err(m) => (None, Some(m)),
            };
            let (offset, length) = bytes.unwrap_or((0, 0));
            list.push(Channel {
                name: name.to_string(), number, header: o.address, offset, length, parser: bytes.map(|(_, n)| {
                    let mut p = Mp4::new(n);
                    p.limits(limits).map(|()| p)
                }).transpose()?,
                pending: Vec::new(), parsed: None, unread,
            });
        }
        list.sort_by_key(|c| c.number);
        Ok(Channels { list, rules, pad })
    }

    /// Feeds each channel's parser the bytes it asked for that `store` holds, and steps it, until
    /// every parse is done (true) or waits for bytes, which `want` gets as ranges of the file.
    /// A parse that rejects its file records the message as why the channel doesn't read; one
    /// that passes a limit of the budget is the H5J file's error, which the caller fixes by
    /// raising the limit, not a channel left unread.
    pub fn advance(&mut self, store: &Fed, want: &mut Vec<(u64, u64)>) -> crate::error::Res<bool> {
        let mut done = true;
        for c in self.list.iter_mut() {
            let Some(parser) = c.parser.as_mut() else { continue };
            loop {
                let mut missing = Vec::new();
                for (o, n) in std::mem::take(&mut c.pending) {
                    match store.get(c.offset + o, n) {
                        Some(b) => parser.feed(o, b.to_vec()),
                        None => missing.push((o, n)),
                    }
                }
                if !missing.is_empty() {
                    want.extend(missing.iter().map(|&(o, n)| (c.offset + o, n)));
                    c.pending = missing;
                    done = false;
                    break;
                }
                match parser.step() {
                    Ok(Step::Read(r)) if !r.is_empty() => c.pending = r,
                    Ok(Step::Read(_) | Step::Done) => {
                        let parser = c.parser.take().expect("a parse in progress");
                        match parser.finish() {
                            Ok(p) => c.parsed = Some((p.ir, p.description)),
                            Err(m @ Error::Budget(..)) => return Err(m),
                            Err(m) => c.unread = Some(format!("its MP4 file: {m}")),
                        }
                        break;
                    }
                    Ok(Step::Beside) => {
                        c.parser = None;
                        c.unread = Some("its MP4 file names other files".into());
                        break;
                    }
                    Err(m @ Error::Budget(..)) => return Err(m),
                    Err(m) => {
                        c.parser = None;
                        c.unread = Some(format!("its MP4 file: {m}"));
                        break;
                    }
                }
            }
        }
        Ok(done)
    }

    /// The MP4 IR to graft in place of each channel's data whose MP4 file reads, by its dataset
    /// header's address, whatever the output presents; a channel whose bytes don't read keeps its
    /// data.
    pub fn inner(&self) -> HashMap<u64, &Ir> {
        self.list.iter().filter_map(|c| Some((c.header, &c.parsed.as_ref()?.0))).collect()
    }

    /// The stored arrays of each grafted IR, the ids the graft gave it and its offset.
    pub fn grafts<'a>(&'a self, grafted: &'a HashMap<u64, Vec<u32>>) -> Vec<(&'a crate::array::Stored, &'a [u32], u64)> {
        self.list
            .iter()
            .filter_map(|c| Some((&*c.parsed.as_ref()?.0.stored, grafted.get(&c.header)?.as_slice(), c.offset)))
            .collect()
    }

    /// The channels as the description gives them, with each MP4 description's element ids
    /// those `remap` gives.
    fn described(&self, remap: impl Fn(&Channel, u32) -> crate::error::Res<u32>) -> crate::error::Res<Vec<description::Channel>> {
        let mut out = Vec::new();
        for c in &self.list {
            let mp4 = match &c.parsed {
                Some((_, d)) => {
                    let mut d = d.clone();
                    for t in d.tracks.iter_mut() {
                        t.elements.trak = remap(c, t.elements.trak)?;
                        if let Some(e) = t.elements.first {
                            t.elements.first = Some(remap(c, e)?);
                        }
                    }
                    Some(d)
                }
                None => None,
            };
            out.push(description::Channel {
                name: c.name.clone(), path: format!("{GROUP}/{}", c.name), offset: c.offset, length: c.length,
                unread: c.unread.clone(), mp4,
            });
        }
        Ok(out)
    }

    /// With no channel that holds 4:0:0 video ([`coded`]), once every parse is done, the rejection
    /// that names each channel's reason (formats/h5j/spec.md §8.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#83-checks>), which chooses
    /// the profile (formats/h5j/spec.md §8.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>); else
    /// None. Past a budget of a channel's MP4 file ([`coded`]), the file's error, whichever profile
    /// takes the file: never a choice of the HDF5 profile's.
    pub fn none_presented(&self) -> crate::error::Res<Option<Error>> {
        let described = self.described(|_, e| Ok(e))?;
        let mp4 = rules::bound("mp4", self.rules.limits());
        let mut reasons = Vec::new();
        for c in &described {
            if let Err(r) = coded(c, &self.pad, &mp4)? {
                reasons.push(format!("{}: {r}", c.name));
            }
        }
        let presented = described.len() - reasons.len();
        Ok(self.rules.check("presented", rules::env([("presented", num(presented as f64)), ("reasons", text(&reasons.join("; ")))])).err())
    }

    /// The description's `h5j` member (formats/h5j/spec.md §8.6
    /// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#86-the-description>): each
    /// channel's name, path, offset and length, and its MP4 file's description,
    /// its element ids the H5J IR's (`grafted` maps each MP4 IR's), or `unread`, why its bytes don't
    /// read as an MP4 file.
    pub fn description(&self, grafted: &HashMap<u64, Vec<u32>>) -> crate::error::Res<H5j> {
        let channels = self.described(|c, e| {
            let map = grafted.get(&c.header).ok_or_else(|| Error::internal("a channel's MP4 IR was not grafted"))?;
            map.get(e as usize).copied().ok_or_else(|| Error::internal("a channel's element was not grafted"))
        })?;
        Ok(H5j { channels })
    }
}

/// The H5J refinement of HDF5 (its registry `chosen_by` is `hdf5`), which extends the HDF5 parse:
/// a file [`is_h5j`] claims is read as HDF5, then its channels ([`ReadChannels`]).
pub struct Refinement;

impl crate::formats::hdf5::Refine for Refinement {
    fn reading(&self) -> Reading {
        Reading::Extends {
            start: || -> Box<dyn Extension> { Box::new(ReadChannels::default()) },
            // a file named as the profile's input that is not an H5J file (formats/h5j/spec.md §8.1
            // <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>)
            unclaimed: "not an H5J file: the root has no group Channels of links Channel_<n>",
        }
    }
    fn claims(&self, h: &mut H5, root: u64) -> R<bool> {
        is_h5j(h, root)
    }
}

/// H5J's phase of the HDF5 parse, once the description is made: the channels it describes
/// ([`Channels::new`]), each one's MP4 file read. The channels confirm the choice of the
/// profile: none to present makes the file the HDF5 profile's; more than the budget of channels
/// refuses it, naming the limit, which the caller raises (formats/h5j/spec.md §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#83-checks>).
#[derive(Default)]
pub struct ReadChannels {
    channels: Option<Channels>,
    limits: crate::limits::Limits,
}

impl Extension for ReadChannels {
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.limits = limits.clone();
        Ok(())
    }
    fn read(&mut self, file: &File, store: &Fed, want: &mut Vec<(u64, u64)>) -> R<Option<Error>> {
        if self.channels.is_none() {
            match Channels::new(file, &self.limits) {
                Ok(c) => self.channels = Some(c),
                // past a budget, the file's error, whichever profile took it, not a choice of the
                // HDF5 profile's
                Err(m @ Error::Budget(..)) => return Err(Fail::Bad(m)),
                Err(m) => return Ok(Some(m)),
            }
        }
        let channels = self.channels.as_mut().expect("the channels");
        if !channels.advance(store, want).map_err(Fail::Bad)? {
            return Err(Fail::Miss);
        }
        channels.none_presented().map_err(Fail::Bad)
    }
    fn inner(&self) -> HashMap<u64, &Ir> {
        self.channels.as_ref().map(Channels::inner).unwrap_or_default()
    }
    fn grafts<'a>(&'a self, grafted: &'a HashMap<u64, Vec<u32>>) -> Vec<(&'a crate::array::Stored, &'a [u32], u64)> {
        self.channels.as_ref().map(|c| c.grafts(grafted)).unwrap_or_default()
    }
    fn description(&self, grafted: &HashMap<u64, Vec<u32>>) -> crate::error::Res<Refined> {
        let channels = self.channels.as_ref().ok_or_else(|| Error::internal("the channels are not read"))?;
        Ok(Refined::new(channels.description(grafted)?))
    }
}

/// The description's `h5j` member (`File::refined`, `Channels::description`), which an H5J file's
/// has: an internal error for another refinement's member; None for a file without one.
pub fn own(file: &File) -> crate::error::Res<Option<&H5j>> {
    file.refined.as_ref().map(|(_, r)| r.get()).transpose()
}

/// The HDF5 parser of a run of the H5J profile, which requires the file to be an H5J file
/// (formats/h5j/spec.md §8.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>).
pub struct H5jParser(Hdf5);

impl crate::Parser for H5jParser {
    type Description = Description;
    fn new(size: u64) -> Self {
        let mut h = Hdf5::new(size);
        // the profile's name
        h.refining(Refining::Requires("h5j"));
        H5jParser(h)
    }
    fn step(&mut self) -> crate::error::Res<Step> {
        self.0.step()
    }
    fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.0.feed(offset, data)
    }
    fn finish(self) -> crate::error::Res<crate::parsed::Parsed<Description>> {
        self.0.finish()
    }
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        crate::Parser::limits(&mut self.0, limits)
    }
    fn chosen(&self) -> Option<&'static str> {
        crate::Parser::chosen(&self.0)
    }
}

/// The H5J profile's file run: the HDF5 parser, finding an H5J file (or, chosen by name, required
/// to).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<H5jParser>(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::hdf5::description::{Attribute, DimensionScale, Kind, Storage, Text};

    fn object(segments: &[&str], attributes: Vec<Attribute>, dataset: Option<Result<Dataset, String>>) -> Object {
        Object {
            address: 8, segments: segments.iter().map(|s| Text::Utf8(s.to_string())).collect(), attributes,
            kind: if dataset.is_some() { Kind::Dataset } else { Kind::Group }, group: None, dims: None,
            dataset: dataset.map(|d| d.map(Box::new)), unread: None,
        }
    }

    /// A dataset of the datatype message `type_hex` and `dims`, of `layout` and `kind`.
    fn dataset(type_hex: &str, dims: &[u64], layout: Layout, kind: StorageKind) -> Dataset {
        Dataset {
            datatype: crate::infra::deep::Json(json!(null)), type_hex: type_hex.into(), dims: dims.to_vec(), maxdims: None, layout, filters: Vec::new(), fill: None,
            external: None, chunked: None, storage: Storage { kind, element: None, object: None }, dimension_scale: None,
            dimension_list: None, values: None,
        }
    }

    /// A contiguous dataset of one dimension of bytes, or a fixed-length string's, is read as an
    /// MP4 file; any other channel has its reason.
    #[test]
    fn a_channel_is_a_contiguous_dataset_of_bytes() {
        let (u1, u2, text) = ("100000000100000000000800", "100000000200000000001000", "1300000040000000");
        let at = |length, outside| StorageKind::Contiguous { address: Some(100), length, offset: Some(612), outside };
        let none = || StorageKind::Contiguous { address: None, length: 0, offset: None, outside: None };
        let external = Dataset { external: Some(None), ..dataset(u1, &[64], Layout::Contiguous, none()) };
        let scale = DimensionScale { class: None, name: Some("This is a netCDF dimension but not a netCDF variable.  64".into()) };
        let dimension = Dataset { dimension_scale: Some(scale), ..dataset(u1, &[64], Layout::Contiguous, at(64, None)) };
        let filled = |fill: &str| Dataset { fill: Some(fill.repeat(32)), ..dataset(text, &[], Layout::Contiguous, at(64, None)) };
        let chunked = |count| dataset(u1, &[64], Layout::Chunked, StorageKind::Chunked { count, shortest: None, masked: Vec::new() });
        let cases: Vec<(Option<Result<Dataset, String>>, Result<(u64, u64), &str>)> = vec![
            (Some(Ok(dataset(u1, &[64], Layout::Contiguous, at(64, None)))), Ok((612, 64))),
            (Some(Ok(dataset(text, &[], Layout::Contiguous, at(64, None)))), Ok((612, 64))),
            (None, Err("not a dataset of bytes")),
            (Some(Err("no layout".into())), Err("no layout")),
            (Some(Ok(dataset(u2, &[32], Layout::Contiguous, at(64, None)))), Err("a dataset of uint16 of shape [32], not bytes of one dimension")),
            (Some(Ok(dataset(u1, &[8, 8], Layout::Contiguous, at(64, None)))), Err("a dataset of uint8 of shape [8,8], not bytes of one dimension")),
            (Some(Ok(dataset(u1, &[64], Layout::Contiguous, at(64, Some(true))))), Err("its data lies outside the file")),
            (Some(Ok(dataset(u1, &[64], Layout::Contiguous, at(32, None)))), Err("a dataset of 64 bytes stored in 32")),
            (Some(Ok(dataset(u1, &[64], Layout::Contiguous, none()))), Err("a dataset of none storage, not contiguous")),
            (Some(Ok(dimension)), Err("a netCDF dimension without a variable")),
            (Some(Ok(filled("6161"))), Ok((612, 64))),
            (Some(Ok(filled("6162"))), Err("a fill value that is not one byte's")),
            (Some(Ok(chunked(4))), Err("a dataset of chunked storage, not contiguous")),
            (Some(Ok(chunked(0))), Err("a dataset of none storage, not contiguous")),
            (Some(Ok(external)), Err("a dataset of external storage, not contiguous")),
            (Some(Ok(dataset(u1, &[64], Layout::Compact, StorageKind::Compact { offset: 1, length: 64 }))), Err("a dataset of compact storage, not contiguous")),
            (Some(Ok(dataset(u1, &[64], Layout::Virtual, StorageKind::None {}))), Err("a dataset of virtual storage, not contiguous")),
        ];
        for (d, want) in cases {
            let o = object(&[GROUP, "Channel_0"], Vec::new(), d);
            assert_eq!(bytes_of(&o, 16).unwrap(), want.map_err(str::to_string), "{:?}", o.dataset);
        }
    }

    /// The padding is `/Channels`'s attributes': 0 for one it lacks, Err for one that is not one
    /// integer of at least 0.
    #[test]
    fn the_padding_is_the_groups_attributes() {
        let attribute = |name: &str, value| Attribute {
            name: name.into(), shared: None, datatype: None, type_hex: None, dims: None, data: None, value: Some(crate::infra::deep::Json(value)), error: None,
        };
        let of = |attributes| pad(&File { superblock: 0, user_block: 0, refined: None, objects: vec![object(&[], Vec::new(), None), object(&[GROUP], attributes, None)] });
        assert_eq!(of(Vec::new()), Ok((0, 0)));
        assert_eq!(of(vec![attribute("pad_right", json!([3])), attribute("pad_bottom", json!(2))]), Ok((3, 2)));
        for bad in [json!([-1]), json!([1, 2]), json!("3")] {
            let want = Error::rejected(format!("/Channels's pad_bottom is {bad}, not one integer of at least 0"));
            assert_eq!(of(vec![attribute("pad_bottom", bad)]), Err(want));
        }
        // a long value is quoted in part
        let want = format!("/Channels's pad_right is \"{}..., not one integer of at least 0", "a".repeat(QUOTED - 1));
        assert_eq!(of(vec![attribute("pad_right", json!("a".repeat(1 << 16)))]), Err(Error::rejected(want)));
        // and the padding is read beside any other attributes
        assert_eq!(of(vec![attribute("other", json!("a".repeat(1 << 17))), attribute("pad_bottom", json!([2]))]), Ok((0, 2)));
    }

    #[test]
    fn channel_names_are_channel_and_digits() {
        for (name, want) in [("Channel_0", Some(0)), ("Channel_12", Some(12)), ("Channel_007", Some(7)), ("Channel_", None),
                             ("Channel_-1", None), ("Channel_1a", None), ("channel_1", None), ("Channel_1234567890", None)] {
            assert_eq!(channel_number(name.as_bytes()), want, "{name}");
        }
    }

    /// A channel's MP4 file of `tracks` 4:2:0 H.264 tracks of IDs 1, 2, ..., each of two
    /// samples in one group of pictures.
    fn channel_of(tracks: u64) -> description::Channel {
        use crate::formats::mp4::description::{Description as Mp4, Elements, Entry, SpsFields, Track as Mp4Track, VideoConfig};
        let fields = SpsFields { profile: 100, level: 30, chroma: 1, luma_bits: 8, chroma_bits: 8 };
        let entry = Entry {
            typ: "avc1".into(), width: 64, height: 48, channels: 0, sample_rate: 0, sound_version: 0, sample_size: 0, lpcm_flags: 0,
            lpcm_packet: 0, video_config: Some(VideoConfig { box_type: "avcC".into(), data: "AA==".into(), fields: Some(fields) }),
            esds: None, pcmc: None, enda: None, jpeg: None,
        };
        let track = |id| Mp4Track {
            index: 0, id, handler: "vide".into(), timescale: 1000, duration: 0, edits: Vec::new(), samples: 2, sizes: vec![8], bytes: 16,
            stz2: false, stsz_sample_size: None, sample_descriptions: 1, entries: 1, other_description: false, entry: Some(entry.clone()),
            pts: Some(vec![0, 1]), sync: Some(vec![0]), elements: Elements { trak: 0, first: None },
        };
        let mp4 = Mp4 { brand: None, timescale: 1000, duration: 0, tracks: (1..=tracks).map(track).collect() };
        description::Channel { name: "Channel_0".into(), path: "Channels/Channel_0".into(), offset: 0, length: 16, unread: None, mp4: Some(mp4) }
    }

    /// A channel's MP4 file of two tracks holds no channel's pictures, for that reason, within the
    /// track budget `mp4.max_group` and past it alike.
    #[test]
    fn a_channel_of_two_tracks_has_its_reason_whatever_the_group_budget() {
        let reason = "its MP4 file has 2 tracks, not one";
        for limit in [1, 2] {
            let mp4 = crate::rules::bound("mp4", &crate::limits::Limits::new([("mp4.max_group", limit)]).unwrap());
            let coded = coded(&channel_of(2), &Ok((0, 0)), &mp4).unwrap().map(|_| ());
            assert_eq!(coded, Err(reason.to_string()), "{limit}");
        }
    }

    /// A channel's MP4 file of one track past `mp4.max_group` refuses the file, naming the budget.
    #[test]
    fn a_channel_of_one_track_past_the_group_budget_refuses() {
        let mp4 = crate::rules::bound("mp4", &crate::limits::Limits::new([("mp4.max_group", 1)]).unwrap());
        let refused = coded(&channel_of(1), &Ok((0, 0)), &mp4).err().unwrap();
        assert_eq!(refused.limit(), Some("mp4.max_group"));
    }
}
