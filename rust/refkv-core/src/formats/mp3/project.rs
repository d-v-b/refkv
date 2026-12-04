//! The MP3 projection (formats/mp3/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#4-the-layout>, and the root's
//! source metadata of §5
//! <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#5-source-metadata>) from a valid
//! IR and the parser's description of the file (§8.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#84-the-description>): one array
//! of samples whose chunks are runs of frames, each referenced with the frames before it that a
//! decoder needs (the lead-in, §8.2 <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#82-chunks>),
//! as refkv's plan of the file (`plan`) cuts them.

use crate::error::Error;

use super::audio;
use crate::ir::Ir;
use crate::formats::mp3::description::Description;
use crate::formats::mp3::{RESERVOIR, VERSIONS};
use crate::out::{array_json, declared_group, Chunking, Out};
use crate::project::refs::Refs;
use serde_json::{json, Map, Value as J};

/// The array's path.
pub const ARRAY: &str = "samples";

/// refkv's plan of the file a description describes (formats/mp3/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#82-chunks>): `chunk_frames`, the
/// audio frames of a chunk (`chunking`'s), and `leads`, the first frame of each chunk's lead-in, which holds the
/// version's bit reservoir of main data before the two frames before the chunk. The plan is public
/// data that belongs to refkv's convention, not to the IR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub chunk_frames: usize,
    pub leads: Vec<usize>,
}

/// refkv's plan of the file the description describes.
pub fn plan(description: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
    let count = description.frames;
    let main = &description.main_data;
    let version = VERSIONS.iter().position(|v| description.version == *v).ok_or_else(|| Error::internal("the description has no version"))?;
    if count == 0 || main.len() != count {
        return Err(Error::internal("the description does not describe the frames"));
    }
    let per = chunking.chunk_frames.max(1);
    let leads: Vec<usize> = (0..count).step_by(per).map(|a| audio::reservoir_lead(a, RESERVOIR[version], |l| main[l])).collect();
    Ok(Plan { chunk_frames: per, leads })
}

/// A member of the description as JSON, as the root's source metadata writes it.
fn json<T: serde::Serialize>(v: &T) -> crate::error::Res<J> {
    serde_json::to_value(v).map_err(Error::internal)
}

pub fn project(ir: &Ir, d: &Description, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    let per_chunk = plan.chunk_frames;
    let leads = &plan.leads;
    let first = d.elements.frames as usize;
    let count = d.frames;
    let (spf, channels, rate) = (d.samples_per_frame, d.channels, d.sample_rate);
    let samples = count as u64 * spf;
    // a constant bitrate: every audio frame's the first's
    let kbps = &d.kbps;
    let constant = kbps.windows(2).all(|w| w[0] == w[1]);
    let bitrate = if constant { json!(kbps[0]) } else { J::Null };

    // the root (§5.1 <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#51-the-root>)
    let mut own = Map::new();
    own.insert("version".into(), json!(d.version));
    own.insert("layer".into(), json!(d.layer));
    own.insert("sample_rate".into(), json!(d.sample_rate));
    own.insert("channels".into(), json!(d.channels));
    own.insert("channel_mode".into(), json!(d.channel_mode));
    own.insert("samples_per_frame".into(), json!(d.samples_per_frame));
    own.insert("frames".into(), json!(d.frames));
    own.insert("samples".into(), json!(samples));
    own.insert("duration".into(), json!(samples as f64 / rate as f64));
    own.insert("bitrate_mode".into(), json!(if constant { "constant" } else { "variable" }));
    own.insert("bitrate_kbps".into(), bitrate.clone());
    own.insert("crc_frames".into(), json!(d.crc_frames));
    let has_id3v2 = !d.id3v2.is_empty();
    if let Some(info) = &d.info {
        own.insert("info".into(), json(info)?);
    }
    if has_id3v2 {
        own.insert("id3v2".into(), json(&d.id3v2)?);
    }
    if let Some(id3v1) = &d.id3v1 {
        own.insert("id3v1".into(), id3v1.clone());
    }
    if let Some(ape) = &d.ape {
        own.insert("ape".into(), json(ape)?);
    }
    own.insert("stray_bytes".into(), json!(d.stray_bytes));
    let mut out = Out::new(url);
    out.json("zarr.json", &declared_group(Map::new(), "mp3", Some(url), Some(J::Object(own))));

    // the array (§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#41-the-array>)
    let shape = [samples, channels];
    let array = array_json(&shape, "float32", json!([per_chunk as u64 * spf, channels]), json!([{"name": "refkv.stream", "configuration": {"format": "mp3"}}]), &["time", "channel"]);
    out.json(&format!("{ARRAY}/zarr.json"), &array);
    let mut refs = Refs::new(ir, out);
    let chunks = audio::chunks(&mut refs, ir, ARRAY, first, count, per_chunk, spf, |a| leads[a / per_chunk])?;
    let mut out = refs.out;
    let tags: Vec<&str> = [("id3v2", has_id3v2), ("id3v1", d.id3v1.is_some()), ("ape", d.ape.is_some())]
        .into_iter()
        .filter_map(|(k, present)| present.then_some(k))
        .collect();
    out.summary = json!({
        "version": d.version, "sampleRate": rate, "channels": channels, "frames": count, "samples": samples,
        "duration": samples as f64 / rate as f64, "bitrate": if constant { bitrate } else { json!("variable") },
        "chunkFrames": per_chunk, "chunks": chunks, "info": d.info.as_ref().map(|i| i.tag.as_str()), "tags": tags,
        "strayBytes": d.stray_bytes,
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
    use crate::formats::mp3::description::{Description, Elements};
    use crate::formats::mp3::DEFAULT_CHUNK_FRAMES;
    use crate::out::Chunking;

    /// A description of `frames` audio frames of `version`, each with `main` bytes of main data.
    fn described(version: &'static str, frames: usize, main: Vec<u64>) -> Description {
        Description {
            version, layer: 3, sample_rate: 44100, channels: 2, channel_mode: "stereo", samples_per_frame: 1152, frames,
            kbps: vec![128; frames], crc_frames: 0, main_data: main, info: None, id3v2: Vec::new(), id3v1: None, ape: None,
            stray_bytes: 0, elements: Elements { frames: 0, info: None, id3v1: None },
        }
    }

    /// 600 MPEG-1 frames of 100 bytes of main data in chunks of 256: three chunks, the first with
    /// no lead-in, the others with the two frames before them and the six that hold 511 bytes;
    /// MPEG-2's reservoir of 255 takes three.
    #[test]
    fn the_plan_cuts_chunks_and_their_lead_ins() {
        let d = |version| described(version, 600, vec![100; 600]);
        assert_eq!(plan(&d("MPEG-1"), &Chunking::default()).unwrap(), Plan { chunk_frames: DEFAULT_CHUNK_FRAMES, leads: vec![0, 248, 504] });
        assert_eq!(plan(&d("MPEG-2"), &Chunking::default()).unwrap().leads, vec![0, 251, 507]);
    }

    #[test]
    fn a_description_without_its_frames_main_data_has_no_plan() {
        let d = described("MPEG-1", 3, vec![100, 100]);
        assert!(plan(&d, &Chunking::default()).unwrap_err().to_string().contains("does not describe the frames"));
    }
}
