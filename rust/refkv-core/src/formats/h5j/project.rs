//! The H5J projection (formats/h5j/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#4-the-layout>) from a valid IR: an
//! OME-NGFF image a channel, its one array the luma planes of its MP4 file's pictures, a picture a
//! slice, the padding past the array's end, each chunk a `refkv.stream` chunk of the pictures as
//! the MP4 projection cuts them (formats/mp4/spec.md §8.3
//! <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#83-chunks>).

use crate::error::Error;

use super::mp4::{codec_of, grid_lengths, plan as plan_mp4, pts_of, stream_codec, sync_of, video_chunk, video_chunks, Coding, TrackPlan};
use crate::formats::h5j::description::Channel;
use crate::formats::hdf5::description::File;
use crate::formats::mp4::description::{Brand, Description, Track};
use crate::ir::Ir;
use crate::out::{declare, declared_group, full_window, group_doc, image_ome, omero_channel, omero_json, rectilinear_array_json, Chunking, Out};
use crate::ir::refs::Refs;
use serde_json::{json, Map, Value as J};

/// The axes of a channel's image.
const AXES: [&str; 3] = ["z", "y", "x"];

/// The OME-NGFF unit of an H5J file's `unit` (formats/h5j/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#41-a-channel>), if it is one the
/// convention knows.
pub fn length_unit(s: &str) -> Option<&'static str> {
    Some(match s {
        "micron" | "microns" | "micrometer" | "um" | "\u{b5}m" | "\u{3bc}m" => "micrometer",
        "nanometer" | "nm" => "nanometer",
        "millimeter" | "mm" => "millimeter",
        _ => return None,
    })
}

/// The scale of a channel's axes (z, y, x): the root's `voxel_size` (x, y, z) when it is three
/// finite numbers greater than 0, else 1 each.
pub fn scale(voxel_size: &J) -> Vec<f64> {
    let v: Option<Vec<f64>> = voxel_size.as_array().filter(|a| a.len() == 3).and_then(|a| a.iter().map(J::as_f64).collect());
    match v {
        Some(v) if v.iter().all(|x| x.is_finite() && *x > 0.0) => vec![v[2], v[1], v[0]],
        _ => vec![1.0; 3],
    }
}

/// A node's attributes, as the HDF5 hierarchy presents them, by its path.
fn attributes<'a>(nodes: &'a [J], path: &str) -> &'a J {
    nodes.iter().find(|n| n["path"] == path).map(|n| &n["attributes"]).unwrap_or(&J::Null)
}

/// A channel refkv's convention zarrifies: its MP4 file's brand, timescale and duration, the most
/// frames of a chunk, and its one track's description and plan (`crate::project::mp4::plan`).
#[derive(Clone, Debug)]
pub struct Presented {
    pub brand: Option<Brand>,
    pub timescale: u64,
    pub duration: u64,
    pub chunk_frames: u64,
    pub track: Track,
    pub coding: Coding,
}

/// refkv's plan of a channel (formats/h5j/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>): its name, dataset
/// path, offset, length and attributes; why the convention does not zarrify it, or how it does.
#[derive(Clone, Debug)]
pub struct ChannelPlan {
    pub name: String,
    pub path: String,
    pub offset: u64,
    pub length: u64,
    pub attributes: J,
    pub reason: Option<String>,
    pub presented: Option<Presented>,
}

/// refkv's plan of each channel, from the description's channels and the padding `/Channels`
/// gives. `chunking` gives `chunk_frames`, and no reason.
pub fn channels(described: &[Channel], pad: &crate::error::Res<(u64, u64)>, chunking: &Chunking) -> Vec<ChannelPlan> {
    described.iter().map(|c| {
        let none = Description { brand: None, timescale: 0, duration: 0, tracks: Vec::new() };
        let file = match (&c.unread, &c.mp4) {
            (Some(r), _) => Err(r.to_string()),
            (None, d) => {
                let d = d.as_ref().unwrap_or(&none);
                plan_mp4(d, chunking).map(|p| (d, p)).map_err(|e| format!("its MP4 file: {e}"))
            }
        };
        let reason = match &file {
            Err(r) => Some(r.to_string()),
            Ok((d, p)) => match (d.tracks.as_slice(), p.tracks.as_slice()) {
                ([t], [TrackPlan::Not(r)]) => Some(format!("its MP4 file's track {}: {}", t.id, r)),
                ([_], [TrackPlan::Zarrified(c)]) if !matches!(c, Coding::Video { .. }) => Some(format!("its MP4 file's track is {}, not video", c.format())),
                ([_], [TrackPlan::Zarrified(Coding::Video { chroma, .. })]) if *chroma != "4:0:0" => {
                    Some(format!("its pictures are {chroma}, not 4:0:0 (monochrome)"))
                }
                ([_], [TrackPlan::Zarrified(Coding::Video { width: w, height: h, .. })]) => match pad {
                    Err(m) => Some(m.to_string()),
                    Ok((right, bottom)) => (*right >= *w || *bottom >= *h).then(|| format!("a padding of {right} by {bottom} of pictures of {w} by {h}")),
                },
                (tracks, _) => Some(format!("its MP4 file has {} tracks, not one", tracks.len())),
            },
        };
        let presented = match (&reason, file) {
            (None, Ok((d, p))) => match (d.tracks.first(), p.tracks.into_iter().next()) {
                (Some(t), Some(TrackPlan::Zarrified(coding))) => Some(Presented {
                    brand: d.brand.clone(), timescale: d.timescale, duration: d.duration, chunk_frames: p.chunk_frames, track: t.clone(), coding,
                }),
                _ => None,
            },
            _ => None,
        };
        ChannelPlan {
            name: c.name.clone(), path: c.path.clone(), offset: c.offset, length: c.length, attributes: c.attributes.clone(), reason, presented,
        }
    }).collect()
}

/// refkv's plan of the file (formats/h5j/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>): the root's and
/// `/Channels`'s attributes as the HDF5 hierarchy presents them, each channel's plan (`channels`),
/// and the padding (right, bottom), None when `/Channels`'s attributes give none that reads.
#[derive(Clone, Debug)]
pub struct Plan {
    pub root: J,
    pub channels_attributes: J,
    pub channels: Vec<ChannelPlan>,
    pub pad: Option<(u64, u64)>,
}

/// refkv's plan of the H5J file `description` describes, from the HDF5 hierarchy's nodes.
pub fn plan(description: &File, chunking: &Chunking) -> crate::error::Res<Plan> {
    let nodes = super::hdf5_nodes::nodes(description)?.nodes;
    plan_of(description, &nodes, chunking)
}

/// `plan`, of the HDF5 hierarchy's `nodes` of the file.
pub fn plan_of(description: &File, nodes: &[J], chunking: &Chunking) -> crate::error::Res<Plan> {
    let group = attributes(nodes, crate::formats::h5j::GROUP);
    let pad = crate::formats::h5j::pad(group);
    let described = crate::formats::h5j::own(description)?.map_or(&[][..], |h| h.channels.as_slice());
    Ok(Plan {
        root: attributes(nodes, "").clone(),
        channels_attributes: group.clone(),
        channels: channels(described, &pad, chunking),
        pad: pad.ok(),
    })
}

/// The output of the file refkv's plan `h` is of.
pub fn project(ir: &Ir, h: &Plan, url: &str) -> crate::error::Res<Out> {
    let root = &h.root;
    let channels = &h.channels;
    let (pad_right, pad_bottom) = h.pad.unwrap_or((0, 0));
    // the root (§5.1 <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#51-the-root>)
    let listed: Vec<J> = channels
        .iter()
        .map(|c| json!({"name": c.name, "path": if c.reason.is_none() { json!(c.name) } else { J::Null }, "reason": c.reason}))
        .collect();
    let own = json!({"attributes": root.clone(), "channels_attributes": h.channels_attributes.clone(), "channels": listed});
    let mut out = Out::new(url);
    out.json("zarr.json", &declared_group(Map::new(), "h5j", Some(url), Some(own)));
    let units: Map<String, J> = match root["unit"].as_str().and_then(length_unit) {
        Some(u) => AXES.iter().map(|a| (a.to_string(), json!(u))).collect(),
        None => Map::new(),
    };
    let scales = [json!(scale(&root["voxel_size"]))];
    let mut refs = Refs::new(ir, out);
    let mut summary = Vec::new();
    for c in channels.iter().filter(|c| c.reason.is_none()) {
        let name = c.name.as_str();
        let p = c.presented.as_ref().ok_or_else(|| Error::internal("a channel presented has no track"))?;
        let Coding::Video { format, width: w, height: hgt, data_type, chroma, setup, profile, level, bit_depth: bits, .. } = &p.coding else {
            return Err(Error::internal("a channel presented is not video"));
        };
        let t = &p.track;
        let first = t.elements.first.unwrap_or(0) as usize;
        let count = t.samples;
        let (w, hgt) = (*w, *hgt);
        let limit = p.chunk_frames.max(1);
        let chunk = video_chunk(limit, w, hgt, if *data_type == "uint16" { 2 } else { 1 });
        // the pictures in presentation order, a picture a slice, in the MP4 profile's chunks (§4.1
        // <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#41-a-channel>, §8.4
        // <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#84-chunks>)
        let (cut, _) = video_chunks(ir, pts_of(t), sync_of(t), first, count, chunk)?;
        let lengths: Vec<u64> = cut.iter().map(|c| c.0).collect();
        let sync = sync_of(t).len();
        // the image group, its source metadata (§5.2
        // <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#52-a-channel>)
        let mut ome = image_ome(&AXES, &units, &scales, Some(&json!(name)), None)?;
        let label = c.attributes["content_type"].as_str().unwrap_or(name);
        let top = (1u64 << (*bits).min(16)) - 1;
        ome["omero"] = omero_json(vec![omero_channel(label, "FFFFFF", Some(&full_window(json!(0), json!(top))))]);
        let mut track = Map::new();
        track.insert("id".into(), json!(t.id));
        track.insert("codec".into(), json!(codec_of(t)));
        track.insert("format".into(), json!(format));
        track.insert("timescale".into(), json!(t.timescale));
        track.insert("duration".into(), json!(t.duration));
        track.insert("edits".into(), J::Array(t.edits.clone()));
        track.insert("bit_depth".into(), json!(bits));
        track.insert("profile".into(), json!(profile));
        track.insert("level".into(), json!(level));
        track.insert("width".into(), json!(w));
        track.insert("height".into(), json!(hgt));
        track.insert("chroma".into(), json!(chroma));
        track.insert("frames".into(), json!(count));
        track.insert("sync_samples".into(), json!(sync));
        let own = json!({
            "dataset": c.path, "offset": c.offset, "length": c.length, "attributes": c.attributes,
            "brand": p.brand, "movie_timescale": p.timescale, "movie_duration": p.duration,
            "track": J::Object(track), "chunk_frames": chunk,
        });
        let mut a = Map::new();
        a.insert("ome".into(), ome);
        refs.out.json(&format!("{name}/zarr.json"), &group_doc(declare(a, "h5j", None, Some(own))));
        // the array: the padding is past its end, in each chunk
        let shape = [count as u64, hgt - pad_bottom, w - pad_right];
        let codecs = stream_codec(format, Some(setup), Some("y"));
        let doc = rectilinear_array_json(&shape, data_type, &json!([grid_lengths(&lengths), hgt, w]), codecs, &AXES);
        refs.out.json(&format!("{name}/0/zarr.json"), &doc);
        let form = ir.form_id(first as u32).ok_or_else(|| Error::internal("a sample has no form"))?;
        for (q, (_, (o, len), parts)) in cut.into_iter().enumerate() {
            refs.chunk(format!("{name}/0/c/{q}/0/0"), o, len, form, Some(parts))?;
        }
        summary.push(json!({"name": name, "path": format!("{name}/0"), "frames": count, "chunkFrames": chunk, "chunks": lengths.len()}));
    }
    let mut out = refs.out;
    let skipped: Vec<J> = channels.iter().filter_map(|c| Some(json!({"name": c.name, "reason": c.reason.as_ref()?}))).collect();
    out.summary = json!({"channels": summary, "skipped": skipped});
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voxel_sizes_give_the_scale_and_units_the_unit() {
        assert_eq!(scale(&json!([0.5, 0.25, 2.0])), vec![2.0, 0.25, 0.5]);
        for bad in [json!(null), json!([1.0, 2.0]), json!([1.0, 0.0, 1.0]), json!([1.0, "a", 1.0]), json!([-1.0, 1.0, 1.0])] {
            assert_eq!(scale(&bad), vec![1.0; 3], "{bad}");
        }
        assert_eq!(length_unit("micron"), Some("micrometer"));
        assert_eq!(length_unit("nm"), Some("nanometer"));
        assert_eq!(length_unit("pixels"), None);
    }
}
