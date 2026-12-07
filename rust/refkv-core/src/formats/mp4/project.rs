//! The MP4 projection (formats/mp4/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#4-the-layout>, and the source
//! metadata of §5 <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#5-source-metadata>)
//! from a valid IR: a group per track the profile zarrifies, with the planes of an H.264 or
//! HEVC track's pictures and their presentation times, or an audio track's samples, each chunk a
//! `refkv.stream` chunk of the track's samples, or a PCM track's own bytes (formats/mp4/spec.md
//! §8.3 <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#83-chunks>); from the parser's
//! description of the file (§8.5 <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#85-the-description>)
//! and refkv's plan of it (`plan`), which decides which tracks it zarrifies and how.

use crate::error::Error;

use super::audio;
use crate::formats::mp4::coding::{check_tracks, codings, pts_of, sync_of, Coding};
use crate::formats::mp4::description::{Description, Track};
use crate::ir::Ir;
use crate::limits::Limits;
use crate::out::{array_json, bytes_codec, declared_group, group_doc, gzip_array, rectilinear_array_json, stream_parts, Chunking, Out, Part};
use crate::project::refs::Refs;
use serde_json::{json, Map, Value as J};

/// The most bytes of luma a video chunk decodes to (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#41-video-tracks>), and the most
/// values of a chunk of the time array.
const CHUNK_LUMA: u64 = 1 << 25;
const TIME_CHUNK: u64 = 1 << 17;
/// The bytes of main data an MP3 frame holds at least, by its length (its header, CRC and
/// side information are at most 38 bytes), and the reservoir its lead-in holds (MPEG-1's).
const MP3_OVERHEAD: u64 = 38;
const MP3_RESERVOIR: u64 = 511;
/// The frames before an HE-AAC chunk it decodes first, at about 46 ms each: SBR and parametric stereo
/// decode only after their headers, which AudioToolbox's streams need up to 32 frames to reach.
const SBR_LEAD: usize = 64;
/// A PCM chunk's frames for each frame of an AAC chunk's: 1024, an AAC frame's samples, so that a
/// chunk of `samples` holds as many samples whichever the track's coding.
const PCM_FRAMES: u64 = 1024;

/// The most pictures of a video chunk: the profile's limit, and at most `CHUNK_LUMA` bytes of
/// luma, `bytes` a sample.
pub fn video_chunk(limit: u64, width: u64, height: u64, bytes: u64) -> u64 {
    limit.min((CHUNK_LUMA / (width * height * bytes).max(1)).max(1))
}

/// The lengths of the video chunks of `count` presented pictures, at most `per` each, the
/// sync samples presented at `sync` (ascending, from 0) (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#41-video-tracks>): from picture
/// `a`, a chunk runs to the end when at most `per` pictures are left; else to the last sync
/// sample after `a` and at most `per` pictures on, so that it holds whole groups of pictures
/// and the next starts with a sync sample; else `per` pictures, splitting a group longer than
/// `per`.
pub fn video_lengths(count: usize, per: usize, sync: &[usize]) -> Vec<u64> {
    let mut lengths = Vec::new();
    let mut a = 0;
    while a < count {
        let b = if count - a <= per {
            count
        } else {
            match sync[..sync.partition_point(|&s| s <= a + per)].last() {
                Some(&s) if s > a => s,
                _ => a + per,
            }
        };
        lengths.push((b - a) as u64);
        a = b;
    }
    lengths
}

/// The chunk lengths of a video plane's time axis as its grid gives them: the integer `L` when
/// every chunk but the last is `L` pictures and the last at most `L` (a regular grid), else the
/// zarr-extensions `rectilinear` grid's list, each run of `r > 1` equal lengths `L` as `[L, r]`.
pub fn grid_lengths(lengths: &[u64]) -> J {
    let first = lengths.first().copied().unwrap_or(1);
    let (last, rest) = lengths.split_last().unwrap_or((&first, &[]));
    if rest.iter().all(|&l| l == first) && *last <= first {
        return json!(first);
    }
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for &l in lengths {
        match runs.last_mut() {
            Some((v, r)) if *v == l => *r += 1,
            _ => runs.push((l, 1)),
        }
    }
    J::Array(runs.into_iter().map(|(v, r)| if r > 1 { json!([v, r]) } else { json!(v) }).collect())
}

/// The samples of a video chunk of the presented frames `[a, b)` (§8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#83-chunks>): in decode order,
/// from the last sync sample at or before the first of them in decode order (or, while the
/// chunk holds a leading picture of that sync sample, the one before it) to the last of
/// them, each with its position (its presentation index less `a`, or -1 when it is not in
/// the chunk). `order` is the decode index of each presented frame, `rank` the presentation
/// index of each decode index, `sync` the sync samples.
pub fn video_units(a: usize, b: usize, order: &[usize], rank: &[usize], sync: &[u64]) -> Vec<(usize, i64)> {
    let lo = order[a..b].iter().copied().min().unwrap_or(0);
    let hi = order[a..b].iter().copied().max().unwrap_or(0);
    // the last sync sample at or before the first of them in decode order; while the chunk
    // holds a leading picture of it (decoded after it, presented before it), which may
    // reference the group before (an open group), the sync sample before that; that one's
    // own leading pictures are decoded before this one (`mp4::gops`), so it walks back once
    let mut k = sync.partition_point(|&x| x as usize <= lo).saturating_sub(1);
    let leads = |s: usize| order[a..b].iter().any(|&d| d > s && rank[d] < rank[s]);
    while k > 0 && leads(sync[k] as usize) {
        k -= 1;
    }
    let s = sync.get(k).map_or(0, |&x| x as usize);
    (s..=hi).map(|d| (d, if (a..b).contains(&rank[d]) { (rank[d] - a) as i64 } else { -1 })).collect()
}

/// The first frame of an audio chunk's lead-in, the chunk starting at frame `a`: none for the
/// first chunk; for AAC the frame before it (its overlap); for MP3 the two frames before it
/// and before them the fewest whose main data (at least each frame's length less 38 bytes)
/// holds 511 bytes, or every frame from the first.
pub fn audio_lead(a: usize, format: &str, spf: u64, sizes: &[u64]) -> usize {
    if a == 0 {
        return 0;
    }
    if format == "aac" {
        return a.saturating_sub(if spf == 2048 { SBR_LEAD } else { 1 });
    }
    audio::reservoir_lead(a, MP3_RESERVOIR, |l| sizes[l].saturating_sub(MP3_OVERHEAD))
}

/// The source ranges of the PCM frames `[a, b)` of `frame` bytes each, the track's samples being
/// `runs` (offset, bytes) in order: each sample's frames, split at the chunk's ends, the ranges
/// that meet merged. `at` is the index of the sample to start from and its first frame, kept from
/// one chunk to the next.
pub fn pcm_parts(a: u64, b: u64, frame: u64, runs: &[(u64, u64)], at: &mut (usize, u64)) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut from = a;
    while from < b && at.0 < runs.len() {
        let (o, n) = runs[at.0];
        let frames = n / frame;
        let upto = (at.1 + frames).min(b);
        if upto > from {
            let (start, len) = (o + (from - at.1) * frame, (upto - from) * frame);
            match parts.last_mut() {
                Some(Part::Src(po, pn)) if *po + *pn == start => *pn += len,
                _ => parts.push(Part::Src(start, len)),
            }
            from = upto;
        }
        if at.1 + frames <= b {
            *at = (at.0 + 1, at.1 + frames);
        }
    }
    parts
}

/// A video track's chunks of at most `chunk` pictures (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#41-video-tracks>, §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#83-chunks>), its `count` samples
/// the IR's elements from `first` on, presented at `pts` with the sync samples `sync`: each chunk's
/// length along the pictures' axis, with its `refkv.stream` parts; and the pictures in presentation
/// order, by decode index.
pub fn video_chunks(ir: &Ir, pts: &[i64], sync: &[u64], first: usize, count: usize, chunk: u64) -> crate::error::Res<(Vec<(u64, Vec<Part>)>, Vec<usize>)> {
    if pts.len() != count || first + count > ir.len() || sync.iter().any(|&s| s as usize >= count) {
        return Err(Error::internal("a video track's samples are not its tables'"));
    }
    let sample = |j: usize| (ir.start[first + j], ir.len[first + j]);
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|&d| pts[d]);
    let mut rank = vec![0usize; count];
    for (p, &d) in order.iter().enumerate() {
        rank[d] = p;
    }
    // runs of whole groups of pictures, a group longer than a chunk split
    let mut presented: Vec<usize> = sync.iter().map(|&d| rank[d as usize]).collect();
    presented.sort_unstable();
    let mut chunks = Vec::new();
    let mut b = 0;
    for len in video_lengths(count, chunk as usize, &presented) {
        let a = b;
        b = a + len as usize;
        let units: Vec<(u64, u64, i64)> = video_units(a, b, &order, &rank, sync)
            .into_iter()
            .map(|(d, pos)| {
                let (o, len) = sample(d);
                (o, len, pos)
            })
            .collect();
        chunks.push((len, stream_parts(&units)));
    }
    Ok((chunks, order))
}

pub fn stream_codec(format: &str, setup: Option<&str>, plane: Option<&str>) -> J {
    let mut c = Map::new();
    c.insert("format".into(), json!(format));
    if let Some(s) = setup {
        c.insert("setup".into(), json!(s));
    }
    if let Some(p) = plane {
        c.insert("plane".into(), json!(p));
    }
    json!([{"name": "refkv.stream", "configuration": c}])
}

/// A described track's sample entry's type, `""` without one.
pub fn codec_of(t: &Track) -> &str {
    t.entry.as_ref().map_or("", |e| e.typ.as_str())
}

/// A track's source metadata (§5.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#52-the-tracks>).
fn track_json(t: &Track, c: &Coding, chunk: u64) -> J {
    let mut m = Map::new();
    // a PCM track's frames are its bytes', not its elements'
    let frames = match c {
        Coding::Pcm { frames, .. } => *frames,
        _ => t.samples as u64,
    };
    m.insert("id".into(), json!(t.id));
    m.insert("handler".into(), json!(t.handler));
    m.insert("codec".into(), json!(codec_of(t)));
    m.insert("format".into(), json!(c.format()));
    m.insert("timescale".into(), json!(t.timescale));
    m.insert("duration".into(), json!(t.duration));
    m.insert("edits".into(), J::Array(t.edits.clone()));
    m.insert("frames".into(), json!(frames));
    match c {
        Coding::Mjpeg { width, height, channels } => {
            m.insert("width".into(), json!(width));
            m.insert("height".into(), json!(height));
            m.insert("channels".into(), json!(channels));
        }
        Coding::Video { width, height, chroma, bit_depth, profile, level, .. } => {
            m.insert("width".into(), json!(width));
            m.insert("height".into(), json!(height));
            m.insert("chroma".into(), json!(chroma));
            m.insert("bit_depth".into(), json!(bit_depth));
            m.insert("profile".into(), json!(profile));
            m.insert("level".into(), json!(level));
            m.insert("sync_samples".into(), json!(sync_of(t).len()));
        }
        Coding::Pcm { sample_rate, channels, .. } | Coding::Audio { sample_rate, channels, .. } => {
            let spf = c.spf();
            m.insert("sample_rate".into(), json!(sample_rate));
            m.insert("channels".into(), json!(channels));
            m.insert("samples_per_frame".into(), json!(spf));
            m.insert("samples".into(), json!(frames * spf));
        }
    }
    m.insert("chunk_frames".into(), json!(chunk));
    J::Object(m)
}

/// The presentation times of a video track's pictures, in the track's timescale, little-endian
/// int64 deflated (§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#41-video-tracks>).
fn time_array(out: &mut Out, dir: &str, order: &[usize], pts: &[i64]) {
    let count = order.len();
    gzip_array(out, &format!("{dir}/time"), "int64", count as u64, TIME_CHUNK, "time", vec![], json!({}), |q, c| {
        let (from, to) = ((q * c) as usize, (((q + 1) * c) as usize).min(count));
        let mut raw: Vec<u8> = order[from..to].iter().flat_map(|&d| pts[d].to_le_bytes()).collect();
        raw.resize(c as usize * 8, 0);
        raw
    });
}

/// refkv's plan of a described track: how it is zarrified, or why it is not.
#[derive(Clone, Debug, PartialEq)]
pub enum TrackPlan {
    Zarrified(Coding),
    Not(String),
}

impl TrackPlan {
    /// Why the track is not zarrified, if it is not.
    pub fn reason(&self) -> Option<&str> {
        match self {
            TrackPlan::Not(r) => Some(r),
            TrackPlan::Zarrified(_) => None,
        }
    }

    /// How the track is zarrified, if it is.
    pub fn coding(&self) -> Option<&Coding> {
        match self {
            TrackPlan::Zarrified(c) => Some(c),
            TrackPlan::Not(_) => None,
        }
    }
}

/// refkv's plan of the file a description describes (formats/mp4/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#82-tracks>, §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#83-chunks>): `tracks`, each
/// track's plan (its coding, or why it has none, `crate::formats::mp4::coding::codings`), in the
/// description's order, and `chunk_frames`, the most frames of a chunk (`chunking`'s). The plan is
/// public data that belongs to refkv's convention, not to the IR.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub tracks: Vec<TrackPlan>,
    pub chunk_frames: u64,
}

/// refkv's plan of the file `description` describes, under the caller's `limits` (those the parse
/// kept, `crate::ir::Ir::limits`); an error, refkv's convention's (`check_tracks`), when it
/// zarrifies no track.
pub fn plan(description: &Description, chunking: &Chunking, limits: &Limits) -> crate::error::Res<Plan> {
    let rules = crate::rules::bound("mp4", limits);
    let codings = codings(description, &rules)?;
    check_tracks(description, &codings, &rules)?;
    let tracks = codings.into_iter().map(|c| c.map_or_else(TrackPlan::Not, TrackPlan::Zarrified)).collect();
    Ok(Plan { tracks, chunk_frames: chunking.chunk_frames.max(1) as u64 })
}

pub fn project(ir: &Ir, description: &Description, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    let limit = plan.chunk_frames.max(1);
    let tracks: Vec<(&Track, &TrackPlan)> = description.tracks.iter().zip(&plan.tracks).collect();
    // the root (§5.1 <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#51-the-root>)
    let mut own = Map::new();
    if let Some(brand) = &description.brand {
        own.insert("brand".into(), serde_json::to_value(brand).map_err(Error::internal)?);
    }
    own.insert("timescale".into(), json!(description.timescale));
    own.insert("duration".into(), json!(description.duration));
    let listed: Vec<J> = tracks.iter().map(|(t, f)| {
        let path = if f.reason().is_none() { json!(format!("tracks/{}", t.id)) } else { J::Null };
        json!({"id": t.id, "handler": t.handler, "codec": codec_of(t), "path": path, "reason": f.reason()})
    }).collect();
    own.insert("tracks".into(), J::Array(listed));
    let mut out = Out::new(url);
    out.json("zarr.json", &declared_group(Map::new(), "mp4", Some(url), Some(J::Object(own))));
    out.json("tracks/zarr.json", &group_doc(Map::new()));
    let mut refs = Refs::new(ir, out);
    let mut summary = Vec::new();
    for (t, c) in tracks.iter().filter_map(|(t, f)| Some((*t, f.coding()?))) {
        let first = t.elements.first.unwrap_or(0) as usize;
        let count = t.samples;
        let id = t.id;
        let dir = format!("tracks/{id}");
        let format = c.format();
        let sample = |j: usize| (ir.start[first + j], ir.len[first + j]);
        let chunks;
        let chunk;
        match c {
            &Coding::Mjpeg { width: w, height: h, channels } => {
                // a picture a chunk, each its sample's own JPEG stream, in presentation order (§4.3
                // <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#43-motion-jpeg-tracks>)
                let pts = pts_of(t);
                let mut order: Vec<usize> = (0..count).collect();
                order.sort_by_key(|&d| pts[d]);
                chunk = 1;
                chunks = count;
                refs.out.json(&format!("{dir}/zarr.json"), &declared_group(Map::new(), "mp4", None, Some(track_json(t, c, chunk))));
                let codecs = json!([{"name": "imagecodecs_jpeg"}]);
                let frames = count as u64;
                let doc = if channels == 1 {
                    array_json(&[frames, h, w], "uint8", json!([1, h, w]), codecs, &["time", "y", "x"])
                } else {
                    array_json(&[frames, h, w, channels], "uint8", json!([1, h, w, channels]), codecs, &["time", "y", "x", "c"])
                };
                refs.out.json(&format!("{dir}/pictures/zarr.json"), &doc);
                let tail = if channels == 1 { "0/0" } else { "0/0/0" };
                let form = ir.form_id(first as u32).ok_or_else(|| Error::internal("a sample has no form"))?;
                for (q, &d) in order.iter().enumerate() {
                    let (o, len) = sample(d);
                    refs.element(format!("{dir}/pictures/c/{q}/{tail}"), o, len, form)?;
                }
                time_array(&mut refs.out, &dir, &order, pts);
            }
            &Coding::Pcm { data_type, endian, bytes, channels, frames, .. } => {
                // the samples, in chunks of the file's own bytes (§4.2
                // <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#42-audio-tracks>)
                let frame = channels * bytes;
                chunk = limit * PCM_FRAMES;
                chunks = frames.div_ceil(chunk) as usize;
                // a short last chunk is the rectilinear grid's: the bytes codec's chunk is its shape
                let last = frames - chunk * (chunks.max(1) as u64 - 1);
                let along = if chunks > 1 && last < chunk {
                    json!([[chunk, chunks - 1], last])
                } else {
                    json!(if chunks > 1 { chunk } else { frames })
                };
                refs.out.json(&format!("{dir}/zarr.json"), &declared_group(Map::new(), "mp4", None, Some(track_json(t, c, chunk))));
                let codecs = J::Array(vec![bytes_codec(bytes, endian)]);
                let doc = rectilinear_array_json(&[frames, channels], data_type, &json!([along, channels]), codecs, &["time", "channel"]);
                refs.out.json(&format!("{dir}/samples/zarr.json"), &doc);
                let runs: Vec<(u64, u64)> = (0..count).map(sample).collect();
                let mut at = (0, 0);
                for q in 0..chunks as u64 {
                    let (a, b) = (q * chunk, ((q + 1) * chunk).min(frames));
                    let parts = pcm_parts(a, b, frame, &runs, &mut at);
                    if parts.is_empty() {
                        return Err(Error::internal("a PCM chunk has no bytes"));
                    }
                    refs.chunk(format!("{dir}/samples/c/{q}/0"), parts)?;
                }
            }
            Coding::Video { width, height, data_type, chroma, setup, .. } => {
                // the planes of the pictures, in presentation order (§4.1
                // <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#41-video-tracks>):
                // uint8 for 8 bits a sample, uint16 for more
                let (w, h, data_type) = (*width, *height, *data_type);
                chunk = video_chunk(limit, w, h, if data_type == "uint16" { 2 } else { 1 });
                let (cut, order) = video_chunks(ir, pts_of(t), sync_of(t), first, count, chunk)?;
                let lengths: Vec<u64> = cut.iter().map(|c| c.0).collect();
                let along = grid_lengths(&lengths);
                refs.out.json(&format!("{dir}/zarr.json"), &declared_group(Map::new(), "mp4", None, Some(track_json(t, c, chunk))));
                // a 4:2:2 picture's chroma is half the width alone
                let ch = if *chroma == "4:2:2" { h } else { h.div_ceil(2) };
                // a 4:0:0 picture has its luma alone
                let all = [("y", w, h), ("u", w.div_ceil(2), ch), ("v", w.div_ceil(2), ch)];
                let planes = if *chroma == "4:0:0" { &all[..1] } else { &all[..] };
                for &(p, pw, ph) in planes {
                    let doc = rectilinear_array_json(&[count as u64, ph, pw], data_type, &json!([along, ph, pw]), stream_codec(format, Some(setup), Some(p)), &["time", "y", "x"]);
                    refs.out.json(&format!("{dir}/{p}/zarr.json"), &doc);
                }
                chunks = lengths.len();
                for (q, (_, parts)) in cut.into_iter().enumerate() {
                    refs.chunk(format!("{dir}/y/c/{q}/0/0"), parts.clone())?;
                    for &(p, _, _) in &planes[1..] {
                        refs.out.refs(&format!("{dir}/{p}/c/{q}/0/0"), parts.clone());
                    }
                }
                time_array(&mut refs.out, &dir, &order, pts_of(t));
            }
            Coding::Audio { setup, channels, spf, .. } => {
                // the samples (§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#42-audio-tracks>)
                let (spf, channels) = (*spf, *channels);
                chunk = limit;
                refs.out.json(&format!("{dir}/zarr.json"), &declared_group(Map::new(), "mp4", None, Some(track_json(t, c, chunk))));
                let doc = array_json(&[count as u64 * spf, channels], "float32", json!([chunk * spf, channels]), stream_codec(format, setup.as_deref(), None), &["time", "channel"]);
                refs.out.json(&format!("{dir}/samples/zarr.json"), &doc);
                let sizes: Vec<u64> = (0..count).map(|j| sample(j).1).collect();
                chunks = audio::chunks(&mut refs, ir, &format!("{dir}/samples"), first, count, chunk as usize, spf, |a| audio_lead(a, format, spf, &sizes))?;
            }
        }
        let frames = match c {
            Coding::Pcm { frames, .. } => *frames,
            _ => count as u64,
        };
        summary.push(json!({"id": id, "format": format, "path": dir, "frames": frames, "chunkFrames": chunk, "chunks": chunks}));
    }
    let mut out = refs.out;
    let skipped: Vec<J> = tracks.iter().filter_map(|(t, f)| Some(json!({"id": t.id, "codec": codec_of(t), "reason": f.reason()?}))).collect();
    out.summary = json!({
        "brand": description.brand.as_ref().map(|b| &b.major), "tracks": summary, "skipped": skipped,
    });
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = Plan;
    fn plan(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Self::Plan> {
        plan(description, chunking, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _: &crate::project::Copied, chunking: &Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, &plan, url)
    }
    /// A file with no track to zarrify, which refkv's plan rejects (`project::mp4::plan`), before
    /// the run is done, as the profile's other checks do.
    fn admit(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<()> {
        crate::layouts::Convention::plan(self, ir, description, chunking).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decode order I0 P3 B1 B2 | I4 P7 B5 B6 (presented 0 to 7), one group a sync sample: a
    /// chunk of the presented frames 2 and 3 decodes I0 P3 B1 B2 and keeps B2 and P3; one of
    /// 3 and 4 decodes the first group whole and I4, keeping P3 and I4; one of 5 decodes the
    /// second group up to B5, dropping I4 and P7.
    #[test]
    fn a_video_chunk_decodes_from_the_sync_sample_before_it() {
        let pts = [0usize, 3, 1, 2, 4, 7, 5, 6];
        let mut order: Vec<usize> = (0..8).collect();
        order.sort_by_key(|&d| pts[d]);
        let rank = pts.to_vec();
        let sync = [0u64, 4];
        assert_eq!(video_units(2, 4, &order, &rank, &sync), vec![(0, -1), (1, 1), (2, -1), (3, 0)]);
        assert_eq!(video_units(3, 5, &order, &rank, &sync), vec![(0, -1), (1, 0), (2, -1), (3, -1), (4, 1)]);
        assert_eq!(video_units(5, 6, &order, &rank, &sync), vec![(4, -1), (5, -1), (6, 0)]);
        // an open group: I0 P3 B1 B2 | I6 B4 B5 P9 B7 B8 in decode order, B4 and B5 leading
        // pictures of I6 that may reference P3: a chunk of 4 and 5 decodes from I0; one of 6
        // to 8 from I6, dropping B4, B5 and P9
        let pts = [0usize, 3, 1, 2, 6, 4, 5, 9, 7, 8];
        let mut order: Vec<usize> = (0..10).collect();
        order.sort_by_key(|&d| pts[d]);
        let (rank, sync) = (pts.to_vec(), [0u64, 4]);
        let all: Vec<usize> = video_units(4, 6, &order, &rank, &sync).iter().map(|u| u.0).collect();
        assert_eq!(all, (0..=6).collect::<Vec<_>>());
        assert_eq!(video_units(6, 9, &order, &rank, &sync), vec![(4, 0), (5, -1), (6, -1), (7, -1), (8, 1), (9, 2)]);
        assert_eq!(video_chunk(256, 1920, 1080, 1), 16);
        assert_eq!(video_chunk(256, 1920, 1080, 2), 8);
        assert_eq!(video_chunk(256, 64, 48, 1), 256);
    }

    /// Video chunks hold whole groups of pictures up to `per`, splitting a longer group, and the
    /// grid is regular when every chunk but a shorter last one has one length.
    #[test]
    fn video_chunks_start_at_sync_samples() {
        // (pictures, per, sync samples presented at) -> lengths
        let cases: [(usize, usize, &[usize], &[u64]); 7] = [
            // the whole track fits one chunk, whatever its groups
            (30, 256, &[0, 10, 20], &[30]),
            // groups of 10 packed to 25: two groups a chunk, then the rest
            (60, 25, &[0, 10, 20, 30, 40, 50], &[20, 20, 20]),
            // groups of 10 in chunks of 7: each group split, its second piece short
            (30, 7, &[0, 10, 20], &[7, 3, 7, 3, 7, 3]),
            // irregular groups
            (60, 7, &[0, 7, 9, 23, 40], &[7, 2, 7, 7, 7, 7, 3, 7, 7, 6]),
            // one group of 300 in chunks of 256: split, the rest one chunk
            (300, 256, &[0], &[256, 44]),
            // every picture a sync sample
            (15, 7, &(0..15).collect::<Vec<_>>(), &[7, 7, 1]),
            // groups of 50 in chunks of 256: five groups, then the rest
            (400, 256, &[0, 50, 100, 150, 200, 250, 300, 350], &[250, 150]),
        ];
        for (count, per, sync, want) in cases {
            assert_eq!(video_lengths(count, per, sync), want, "{count} {per} {sync:?}");
        }
        assert_eq!(grid_lengths(&[20, 20, 20]), json!(20));
        assert_eq!(grid_lengths(&[250, 150]), json!(250));
        assert_eq!(grid_lengths(&[30]), json!(30));
        assert_eq!(grid_lengths(&[7, 3, 7, 3]), json!([7, 3, 7, 3]));
        assert_eq!(grid_lengths(&[7, 2, 7, 7, 7, 7, 3, 7, 7, 6]), json!([7, 2, [7, 4], 3, [7, 2], 6]));
        assert_eq!(grid_lengths(&[5, 9]), json!([5, 9]));
    }

    /// PCM chunks of 10 frames of 4 bytes, samples of 4, 16 and 40 bytes, one sample following the
    /// next in the file and one apart: a chunk's ranges split the samples at its ends and merge
    /// where they meet.
    #[test]
    fn a_pcm_chunk_is_its_samples_ranges() {
        let runs = [(100, 16), (116, 16), (200, 40)];
        let mut at = (0, 0);
        assert_eq!(pcm_parts(0, 10, 4, &runs, &mut at), vec![Part::Src(100, 32), Part::Src(200, 8)]);
        assert_eq!(at, (2, 8));
        assert_eq!(pcm_parts(10, 18, 4, &runs, &mut at), vec![Part::Src(208, 32)]);
        assert_eq!(at, (3, 18));
    }

    /// AAC's lead-in is the frame before the chunk; MP3's holds the reservoir before the two
    /// frames before it.
    #[test]
    fn an_audio_chunk_leads_in_by_its_format() {
        let sizes = vec![144u64; 20];
        assert_eq!(audio_lead(0, "aac", 1024, &sizes), 0);
        assert_eq!(audio_lead(8, "aac", 1024, &sizes), 7);
        assert_eq!(audio_lead(8, "aac", 2048, &sizes), 0);
        assert_eq!(audio_lead(80, "aac", 2048, &vec![0; 100]), 16);
        // 106 bytes of main data a frame at least: 5 frames hold 530
        assert_eq!(audio_lead(12, "mp3", 1152, &sizes), 5);
    }
}

#[cfg(test)]
mod plan_tests {
    use super::plan;
    use crate::formats::mp4::coding::{codings, Coding};
    use crate::formats::mp4::description::{Description, Elements, Entry, Jpeg, SpsFields, Track, VideoConfig};

    /// A sample entry of `typ` with no field the profile reads.
    fn entry(typ: &str) -> Entry {
        Entry {
            typ: typ.into(), width: 0, height: 0, channels: 0, sample_rate: 0, sound_version: 0, sample_size: 0, lpcm_flags: 0,
            lpcm_packet: 0, video_config: None, esds: None, pcmc: None, enda: None, jpeg: None,
        }
    }

    /// A described track of `handler`, ID `id` and sample entry `entry`, of two samples, both sync
    /// samples.
    fn track(handler: &str, id: u64, entry: Option<Entry>) -> Track {
        Track {
            index: 0, id, handler: handler.into(), timescale: 1000, duration: 0, edits: Vec::new(), samples: 2, sizes: vec![8], bytes: 16,
            stz2: false, stsz_sample_size: None, sample_descriptions: 1, entries: 1, other_description: false, entry,
            pts: Some(vec![0, 1]), sync: Some(vec![0, 1]), elements: Elements { trak: 0, first: None },
        }
    }

    fn described(tracks: Vec<Track>) -> Description {
        Description { brand: None, timescale: 1000, duration: 0, tracks }
    }

    fn avc1(chroma: u64, bits: u64) -> Option<Entry> {
        let fields = SpsFields { profile: 100, level: 30, chroma, luma_bits: bits, chroma_bits: bits };
        Some(Entry { width: 64, height: 48, video_config: Some(VideoConfig { box_type: "avcC".into(), data: "AA==".into(), fields: Some(fields) }), ..entry("avc1") })
    }

    /// A 4:2:0 H.264 track of 10 bits is zarrified as 16-bit planes; a text track, a second track of
    /// the first's ID, a 4:4:4 one, and 16-bit PCM in 6-byte samples are not, each for its reason.
    #[test]
    fn each_track_is_zarrified_or_has_its_reason() {
        let sowt = Some(Entry { channels: 2, sample_rate: 8000, sample_size: 16, ..entry("sowt") });
        let mut ragged = track("soun", 5, sowt.clone());
        ragged.sizes = vec![8, 6];
        let d = described(vec![track("vide", 1, avc1(1, 10)), track("text", 2, None), track("vide", 1, avc1(1, 8)),
                               track("vide", 3, avc1(3, 8)), track("soun", 4, sowt), ragged]);
        let plans = codings(&d, &crate::rules::defaults("mp4")).unwrap();
        let Ok(Coding::Video { format, width, height, planes, data_type, chroma, .. }) = &plans[0] else { panic!("{:?}", plans[0]) };
        assert_eq!((*format, *width, *height, *planes, *data_type, *chroma), ("h264", 64, 48, 3, "uint16", "4:2:0"));
        assert_eq!(plans[1].as_ref().err().map(String::as_str), Some("a text track"));
        assert_eq!(plans[2].as_ref().err().map(String::as_str), Some("its track ID 1 is an earlier zarrified track's"));
        assert!(plans[3].as_ref().unwrap_err().starts_with("H.264 with chroma format 3"));
        assert!(matches!(plans[4], Ok(Coding::Pcm { frames: 4, .. })), "{:?}", plans[4]);
        assert_eq!(plans[5].as_ref().err().map(String::as_str), Some("PCM samples of 6 bytes, not a whole number of 4-byte frames"));
    }

    /// A video or Motion JPEG track whose samples' times the description does not give (the stts
    /// box and fragments count other samples than those laid out) is not zarrified.
    #[test]
    fn a_track_whose_samples_have_no_time_is_not_zarrified() {
        let jpeg = Some(Entry { width: 64, height: 48, jpeg: Some(Jpeg { marker: 0xC0, precision: 8, width: 64, height: 48, components: 3 }), ..entry("jpeg") });
        let reason = "its stts box and track fragments do not give each of its 2 samples a time";
        for entry in [avc1(1, 8), jpeg] {
            for (pts, sync) in [(None, None), (Some(vec![0]), Some(vec![0])), (Some(vec![0, 1]), None)] {
                let mut t = track("vide", 1, entry.clone());
                t.pts = pts;
                t.sync = sync;
                assert_eq!(codings(&described(vec![t]), &crate::rules::defaults("mp4")).unwrap()[0], Err(reason.to_string()), "{entry:?}");
            }
        }
    }

    /// The track budget `mp4.max_group` refuses only a track that would be zarrified: within it, a
    /// track of an earlier zarrified track's ID has that reason; past it, so does such a track whose
    /// own groups pass it, while the first track is zarrified within it.
    #[test]
    fn a_track_of_an_earlier_tracks_id_has_its_reason_past_the_group_budget() {
        let mut long = track("vide", 1, avc1(1, 8));
        long.sync = Some(vec![0]); // one group of its 2 samples
        let d = described(vec![track("vide", 1, avc1(1, 8)), long]);
        let reason = Err("its track ID 1 is an earlier zarrified track's".to_string());
        for limit in [1, 2] {
            let plans = codings(&d, &crate::rules::bound("mp4", &crate::limits::Limits::new([("mp4.max_group", limit)]).unwrap())).unwrap();
            assert!(matches!(plans[0], Ok(Coding::Video { .. })), "{:?}", plans[0]);
            assert_eq!(plans[1], reason, "{limit}");
        }
    }

    /// A track of its own ID past `mp4.max_group` refuses the file, naming the budget.
    #[test]
    fn a_track_past_the_group_budget_refuses() {
        let mut long = track("vide", 1, avc1(1, 8));
        long.sync = Some(vec![0]);
        let refused = codings(&described(vec![long]), &crate::rules::bound("mp4", &crate::limits::Limits::new([("mp4.max_group", 1)]).unwrap())).unwrap_err();
        assert_eq!(refused.limit(), Some("mp4.max_group"));
    }

    #[test]
    fn a_file_with_no_track_to_zarrify_has_no_plan() {
        let d = described(vec![track("text", 2, Some(entry("tx3g")))]);
        assert_eq!(plan(&d, &crate::out::Chunking::default(), &crate::limits::Limits::default()).unwrap_err(), crate::error::Error::rejected("no track can be zarrified: track 2 (tx3g): a text track"));
    }
}
