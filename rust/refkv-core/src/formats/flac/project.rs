//! The FLAC projection (formats/flac/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#4-the-layout>, and the root's
//! source metadata of §5
//! <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#5-source-metadata>) from a valid
//! IR: one array of samples, sharded, each frame an inner chunk and each run of frames a shard
//! (§8.2 <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#82-shards>; the run
//! shards the array as spec/zarrify.md §2.1
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#21-virtual-shards> says), and the
//! pictures' data as arrays of bytes; from the parser's description of the file (§8.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#84-the-description>) and refkv's
//! plan of it (`plan`).

use crate::error::Error;

use crate::infra::text::base64;
use crate::formats::flac::data_type;
use crate::formats::flac::description::Description;
use crate::ir::Ir;
use crate::out::{array_json, blob_chunks, bytes_codec, declared_group, group_doc, stream_parts, Chunk, Chunking, Out};
use crate::project::refs::Refs;
use serde_json::{json, Map, Value as J};

/// The array's path.
pub const ARRAY: &str = "samples";
/// The group of the pictures' arrays.
pub const PICTURES: &str = "pictures";

/// The `refkv.stream` setup of a stream: `fLaC`, then its STREAMINFO block (the last-block flag
/// set), as a decoder's configuration (RFC 9639 §10.1; WebCodecs' `description`).
pub fn setup(streaminfo: &[u8]) -> Vec<u8> {
    let mut b = b"fLaC\x80\x00\x00\x22".to_vec();
    b.extend_from_slice(streaminfo);
    b
}

/// refkv's plan of the file a description describes (formats/flac/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#41-the-array>, §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#82-shards>): `shard_frames`,
/// the frames of a shard (`chunking`'s, 512, or every frame when there are fewer), and `data_type`, the
/// samples' Zarr data type, the smallest signed integer that holds STREAMINFO's bits. The plan is
/// public data that belongs to refkv's convention, not to the IR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub shard_frames: usize,
    pub data_type: &'static str,
}

/// refkv's plan of the file the description describes.
pub fn plan(description: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
    let count = description.frames;
    if count == 0 {
        return Err(Error::internal("the description has no frames"));
    }
    let bits = description.streaminfo.bits_per_sample;
    Ok(Plan { shard_frames: chunking.shard_frames.max(1).min(count), data_type: data_type(bits) })
}

/// A member of the description as JSON, as the root's source metadata writes it.
fn json<T: serde::Serialize>(v: &T) -> crate::error::Res<J> {
    serde_json::to_value(v).map_err(Error::internal)
}

pub fn project(ir: &Ir, d: &Description, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    let per = plan.shard_frames;
    let first = d.elements.frames as usize;
    let count = d.frames;
    let (block, samples) = (d.block_size, d.samples);
    let si = &d.streaminfo;
    let (rate, channels, bits) = (si.sample_rate, si.channels, si.bits_per_sample);
    if first + count > ir.start.len() {
        return Err(Error::internal("the description does not describe the frames"));
    }
    let elements = &d.elements.pictures;

    // the root (§5.1 <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#51-the-root>)
    let mut own = Map::new();
    own.insert("sample_rate".into(), json!(rate));
    own.insert("channels".into(), json!(channels));
    own.insert("bits_per_sample".into(), json!(bits));
    own.insert("block_size".into(), json!(block));
    own.insert("frames".into(), json!(count));
    own.insert("samples".into(), json!(samples));
    own.insert("duration".into(), if rate > 0 { json!(samples as f64 / rate as f64) } else { J::Null });
    own.insert("streaminfo".into(), json(si)?);
    own.insert("blocks".into(), json(&d.blocks)?);
    if let Some(s) = &d.seek_table {
        own.insert("seek_table".into(), json(s)?);
    }
    if let Some(v) = &d.vorbis_comment {
        own.insert("vorbis_comment".into(), v.clone());
    }
    for (k, v) in [("cuesheets", &d.cuesheets), ("pictures", &d.pictures), ("applications", &d.applications)] {
        if !v.is_empty() {
            own.insert(k.into(), J::Array(v.clone()));
        }
    }
    if !d.id3v2.is_empty() {
        own.insert("id3v2".into(), json(&d.id3v2)?);
    }
    if let Some(v) = &d.id3v1 {
        own.insert("id3v1".into(), v.clone());
    }
    let mut out = Out::new(url);
    out.json("zarr.json", &declared_group(Map::new(), "flac", Some(url), Some(J::Object(own))));

    // the array (§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#41-the-array>)
    let streaminfo = ir.value_bytes(d.elements.streaminfo).ok_or_else(|| Error::internal("STREAMINFO is not held"))?;
    let dtype = plan.data_type;
    let codecs = json!([{"name": "refkv.stream", "configuration": {"format": "flac", "setup": base64(&setup(streaminfo))}}]);
    let array = array_json(&[samples, channels], dtype, json!([block, channels]), codecs, &["time", "channel"]);
    out.json(&format!("{ARRAY}/zarr.json"), &array);
    let mut refs = Refs::new(ir, out);
    // each frame an inner chunk, a refkv.stream chunk of one frame; `per` frames a shard
    // (spec/zarrify.md §2.1 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#21-virtual-shards>)
    for j in 0..count {
        let (o, len) = (ir.start[first + j], ir.len[first + j]);
        refs.chunk(format!("{ARRAY}/c/{j}/0"), stream_parts(&[(o, len, 0)]))?;
    }
    refs.out.shard(ARRAY, &[per as u64, 1]);
    let shards = count.div_ceil(per);

    // the pictures (§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#42-the-pictures>)
    if elements.iter().any(Option::is_some) {
        refs.out.json(&format!("{PICTURES}/zarr.json"), &group_doc(Map::new()));
    }
    for (i, e) in elements.iter().enumerate() {
        // a picture of no data has no array (conventions §7
        // <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays>:
        // bytes are at least 1)
        let Some(e) = *e else { continue };
        let (start, size) = (ir.start[e as usize], ir.len[e as usize]);
        let (chunk, chunks) = blob_chunks(start, size);
        let path = format!("{PICTURES}/{i}");
        refs.out.json(&format!("{path}/zarr.json"), &array_json(&[size], "uint8", json!([chunk]), json!([bytes_codec(1, "little")]), &["byte"]));
        for (c, k) in chunks {
            if let Chunk::Ranges(parts) = k {
                refs.chunk(format!("{path}/c/{}", c[0]), parts)?;
            }
        }
    }
    let mut out = refs.out;
    let mut tags = Vec::new();
    if !d.id3v2.is_empty() {
        tags.push("id3v2");
    }
    if d.id3v1.is_some() {
        tags.push("id3v1");
    }
    out.summary = json!({
        "sampleRate": rate, "channels": channels, "bitsPerSample": bits, "blockSize": block, "frames": count,
        "samples": samples, "duration": if rate > 0 { json!(samples as f64 / rate as f64) } else { J::Null },
        "shardFrames": per, "shards": shards, "pictures": d.pictures.len(), "tags": tags,
    });
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = Plan;
    fn plan(&self, _: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Self::Plan> {
        plan(description, chunking)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _: &crate::project::Copied, chunking: &Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, &plan, url)
    }
}

#[cfg(test)]
mod tests {
    use super::{plan, Plan};
    use crate::formats::flac::description::{Description, Elements, Streaminfo};
    use crate::formats::flac::DEFAULT_SHARD_FRAMES;
    use crate::out::Chunking;

    /// A description of `frames` frames of `bits`-bit samples.
    fn described(frames: usize, bits: u64) -> Description {
        let streaminfo = Streaminfo {
            min_block_size: 4096, max_block_size: 4096, min_frame_size: 0, max_frame_size: 0, sample_rate: 44100, channels: 2,
            bits_per_sample: bits, total_samples: 0, md5: String::new(),
        };
        Description {
            streaminfo, frames, block_size: 4096, samples: 0, blocks: Vec::new(), seek_table: None, vorbis_comment: None,
            cuesheets: Vec::new(), pictures: Vec::new(), applications: Vec::new(), id3v2: Vec::new(), id3v1: None,
            elements: Elements { frames: 0, streaminfo: 0, id3v1: None, pictures: Vec::new() },
        }
    }

    /// A shard holds 512 frames, or every frame when there are fewer; the data type is the smallest
    /// signed integer that holds the samples' bits.
    #[test]
    fn the_plan_sizes_shards_and_picks_the_data_type() {
        let cases = [(1000, 16, DEFAULT_SHARD_FRAMES, "int16"), (7, 8, 7, "int8"), (600, 12, DEFAULT_SHARD_FRAMES, "int16"),
                     (3, 24, 3, "int32"), (512, 32, 512, "int32")];
        for (frames, bits, shard, dtype) in cases {
            let want = Plan { shard_frames: shard, data_type: dtype };
            assert_eq!(plan(&described(frames, bits), &Chunking::default()).unwrap(), want, "{frames} {bits}");
        }
    }

    #[test]
    fn a_description_of_no_frames_has_no_plan() {
        assert!(plan(&described(0, 16), &Chunking::default()).unwrap_err().to_string().contains("no frames"));
    }
}
