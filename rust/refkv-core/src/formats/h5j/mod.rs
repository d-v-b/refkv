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
use crate::formats::hdf5::description::{Description, File};
use crate::formats::hdf5::refine::{Extension, Reading, Refining};
use crate::formats::hdf5::walk::lenient;
use crate::formats::hdf5::{Fail, Hdf5, R, H5};
use crate::parsed::Refined;
use crate::ir::Ir;
use crate::formats::mp4::Mp4;
use crate::run::step::Step;
use crate::rules::{self, num, text, Rules};
use serde_json::Value as J;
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
    attributes: J,
    parser: Option<Mp4>,
    /// the reads the parser asked for, in its file's offsets, not yet fed
    pending: Vec<(u64, u64)>,
    /// the parse of its MP4 file, once done: its IR and description; or why its bytes don't read
    /// as an MP4 file
    parsed: Option<(Ir, crate::formats::mp4::description::Description)>,
    unread: Option<String>,
}

/// The channels of an H5J file, read from the HDF5 hierarchy's nodes, and their MP4 files' parses.
pub struct Channels {
    list: Vec<Channel>,
    rules: &'static Rules,
    /// the padding `/Channels` gives (right, bottom), when its attributes give it
    pad: crate::error::Res<(u64, u64)>,
}

/// The padding (right, bottom) the attributes of `/Channels`, as the HDF5 hierarchy presents them,
/// give: 0 for one it lacks; Err when one is not one integer of at least 0 (formats/h5j/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>).
pub fn pad(group: &J) -> crate::error::Res<(u64, u64)> {
    let right = one_integer(group, "pad_right").transpose()?.unwrap_or(0);
    let bottom = one_integer(group, "pad_bottom").transpose()?.unwrap_or(0);
    Ok((right, bottom))
}

/// An integer attribute of one element, as the HDF5 hierarchy presents it (a JSON array of one integer).
fn one_integer(attributes: &J, name: &str) -> Option<crate::error::Res<u64>> {
    let v = attributes.get(name)?;
    let x = v.as_array().filter(|a| a.len() == 1).and_then(|a| a[0].as_i64()).or_else(|| v.as_i64());
    Some(match x {
        Some(x) if x >= 0 => Ok(x as u64),
        _ => Err(Error::rejected(format!("/{GROUP}'s {name} is {v}, not one integer of at least 0"))),
    })
}

impl Channels {
    /// The channels the HDF5 hierarchy's `nodes` hold (`crate::project::hdf5_nodes`), each a
    /// dataset `Channels/Channel_<n>`, in order of `n` (formats/h5j/spec.md §8.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>): a contiguous
    /// dataset of one dimension of `uint8` is read as an MP4 file; any other is recorded with the
    /// reason.
    pub fn new(nodes: &[J]) -> crate::error::Res<Channels> {
        let rules = rules::of("h5j");
        let group = nodes.iter().find(|n| n["path"] == GROUP).map(|n| &n["attributes"]).unwrap_or(&J::Null);
        let pad = pad(group);
        let mut list = Vec::new();
        for n in nodes {
            let Some(name) = n["path"].as_str().and_then(|p| p.strip_prefix(GROUP)).and_then(|p| p.strip_prefix('/')) else { continue };
            let Some(number) = channel_number(name.as_bytes()) else { continue };
            let a = &n["array"];
            let store = &a["store"];
            let unread = if a.is_null() {
                Some("not a dataset of bytes".to_string())
            } else if a["data_type"] != "uint8" || a["shape"].as_array().is_none_or(|s| s.len() != 1) {
                Some(format!("a dataset of {} of shape {}, not bytes of one dimension", a["data_type"].as_str().unwrap_or("records"), a["shape"]))
            } else if store["kind"] != "contiguous" {
                Some(format!("a dataset of {} storage, not contiguous", store["kind"].as_str().unwrap_or("no")))
            } else {
                None
            };
            let (offset, length) = (store["offset"].as_u64().unwrap_or(0), store["length"].as_u64().unwrap_or(0));
            let parser = unread.is_none().then(|| Mp4::new(length));
            list.push(Channel {
                name: name.to_string(), number, header: store["at"].as_u64().unwrap_or(0), offset, length,
                attributes: n["attributes"].clone(), parser, pending: Vec::new(), parsed: None, unread,
            });
        }
        list.sort_by_key(|c| c.number);
        rules.check("channels", rules::env([("channels", num(list.len() as f64))]))?;
        Ok(Channels { list, rules, pad })
    }

    /// Feeds each channel's parser the bytes it asked for that `store` holds, and steps it, until
    /// every parse is done (true) or waits for bytes, which `want` gets as ranges of the file.
    /// A parse that rejects its file records the message as why the channel doesn't read.
    pub fn advance(&mut self, store: &Fed, want: &mut Vec<(u64, u64)>) -> bool {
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
                            Err(m) => c.unread = Some(format!("its MP4 file: {m}")),
                        }
                        break;
                    }
                    Ok(Step::Beside) => {
                        c.parser = None;
                        c.unread = Some("its MP4 file names other files".into());
                        break;
                    }
                    Err(m) => {
                        c.parser = None;
                        c.unread = Some(format!("its MP4 file: {m}"));
                        break;
                    }
                }
            }
        }
        done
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
                attributes: c.attributes.clone(), unread: c.unread.clone(), mp4,
            });
        }
        Ok(out)
    }

    /// With no channel that refkv's plan presents (`crate::project::h5j::channels`), once every
    /// parse is done, the rejection that names each channel's reason (formats/h5j/spec.md §8.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#83-checks>), which chooses
    /// the profile (formats/h5j/spec.md §8.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>); else
    /// None.
    pub fn none_presented(&self) -> Option<Error> {
        let described = self.described(|_, e| Ok(e)).ok()?;
        // which channels are presented does not depend on the chunking
        let planned = crate::project::h5j::channels(&described, &self.pad, &crate::out::Chunking::default());
        let presented = planned.iter().filter(|c| c.reason.is_none()).count();
        let reasons: Vec<String> = planned.iter().filter_map(|c| Some(format!("{}: {}", c.name, c.reason.as_ref()?))).collect();
        self.rules.check("presented", rules::env([("presented", num(presented as f64)), ("reasons", text(&reasons.join("; ")))])).err()
    }

    /// The description's `h5j` member (formats/h5j/spec.md §8.6
    /// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#86-the-description>): each
    /// channel's name, dataset path, offset, length and attributes, and its MP4 file's description,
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

/// H5J's phase of the HDF5 parse, once the description is made: the channels the HDF5 hierarchy's
/// nodes hold ([`Channels::new`]), each one's MP4 file read. The channels confirm the choice of the
/// profile: too many channels, or none to present, make the file the HDF5 profile's
/// (formats/h5j/spec.md §8.3 <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#83-checks>).
#[derive(Default)]
pub struct ReadChannels {
    channels: Option<Channels>,
}

impl Extension for ReadChannels {
    fn read(&mut self, file: &File, store: &Fed, want: &mut Vec<(u64, u64)>) -> R<Option<Error>> {
        if self.channels.is_none() {
            let nodes = crate::project::hdf5_nodes::nodes(file).map_err(Fail::Bad)?;
            match Channels::new(&nodes.nodes) {
                Ok(c) => self.channels = Some(c),
                Err(m) => return Ok(Some(m)),
            }
        }
        let channels = self.channels.as_mut().expect("the channels");
        if !channels.advance(store, want) {
            return Err(Fail::Miss);
        }
        Ok(channels.none_presented())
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
        h.refining(Refining::Requires(crate::run::Format::H5j.name()));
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
    fn chosen(&self) -> Option<&'static str> {
        crate::Parser::chosen(&self.0)
    }
}

/// The H5J profile's file run: the HDF5 parser, finding an H5J file (or, chosen by name, required
/// to).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    fn parser(&self, size: u64) -> crate::run::FileParser<Self::Description> {
        crate::run::FileParser::of::<H5jParser>(size)
    }
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::h5j::Plan;
    fn plan(&self, _: &Ir, description: &Self::Description, chunking: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::h5j::plan(description.file()?, chunking)
    }
    fn write(&self, ir: &Ir, description: &Self::Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        crate::project::h5j::project(ir, &plan, url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_names_are_channel_and_digits() {
        for (name, want) in [("Channel_0", Some(0)), ("Channel_12", Some(12)), ("Channel_007", Some(7)), ("Channel_", None),
                             ("Channel_-1", None), ("Channel_1a", None), ("channel_1", None), ("Channel_1234567890", None)] {
            assert_eq!(channel_number(name.as_bytes()), want, "{name}");
        }
    }
}
