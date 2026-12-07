//! How the tracks of a described MP4 file are coded (formats/mp4/spec.md §8.2
//! <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#82-tracks>), or why the profile
//! decodes none of a track, from the parser's description alone. refkv's plan of the file
//! (`project.rs`) and the H5J parser, whose channels are MP4 files, read it.

use super::description::{Description, Entry, Track};
use super::{pcm_of_entry, PcmEntry};
use crate::error::Error;
use crate::rules::{self, Bound, num, text};
use std::collections::HashSet;

/// A described track's presentation times, none when the description gives none.
pub fn pts_of(t: &Track) -> &[i64] {
    t.pts.as_deref().unwrap_or(&[])
}

/// A described track's sync samples, none when the description gives none.
pub fn sync_of(t: &Track) -> &[u64] {
    t.sync.as_deref().unwrap_or(&[])
}

/// Whether a described sample entry stores each sample as a JPEG stream (formats/mp4/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#82-tracks>): `jpeg`, `mjpa`,
/// `dmb1`, or `mp4v` of object type indication 0x6C.
fn is_mjpeg(e: &Entry) -> bool {
    match e.typ.as_str() {
        "jpeg" | "mjpa" | "dmb1" => true,
        "mp4v" => e.esds.as_ref().is_some_and(|x| x.object_type_indication == Some(0x6C)),
        _ => false,
    }
}

/// How a track's samples are coded (formats/mp4/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#82-tracks>): its format, its
/// samples' geometry and data type, and what decodes them.
#[derive(Clone, Debug, PartialEq)]
pub enum Coding {
    /// Motion JPEG: a picture's width, height and components, of 8 bits each
    Mjpeg { width: u64, height: u64, channels: u64 },
    /// H.264 (`h264`), HEVC (`hevc`), AV1 (`av1`) or VP9 (`vp9`): the pictures' width, height,
    /// planes, data type and chroma format, the configuration box's payload (base64) the stream
    /// codec is set up with, and the profile, level and luma bit depth
    Video { format: &'static str, width: u64, height: u64, planes: u64, data_type: &'static str, chroma: &'static str, setup: String, profile: u8, level: u8, bit_depth: u64 },
    /// PCM: its samples' data type, byte order and bytes, the sample rate and channels, and the
    /// frames its bytes hold
    Pcm { data_type: &'static str, endian: &'static str, bytes: u64, sample_rate: u64, channels: u64, frames: u64 },
    /// AAC (`aac`) or MP3 (`mp3`): the decoder specific information AAC is set up with, the
    /// sample rate, channels, and samples a frame
    Audio { format: &'static str, setup: Option<String>, sample_rate: u64, channels: u64, spf: u64 },
}

impl Coding {
    /// The track's format, as its source metadata names it.
    pub fn format(&self) -> &'static str {
        match self {
            Coding::Mjpeg { .. } => "mjpeg",
            Coding::Video { format, .. } | Coding::Audio { format, .. } => format,
            Coding::Pcm { .. } => "pcm",
        }
    }

    /// An audio track's samples a frame: a PCM frame's 1; none of a picture's.
    pub fn spf(&self) -> u64 {
        match self {
            Coding::Audio { spf, .. } => *spf,
            Coding::Pcm { .. } => 1,
            _ => 0,
        }
    }
}

/// A described track's coding, from its sample entry and its samples' times, or why the profile
/// decodes none (formats/mp4/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#82-tracks>). A PCM track's frames are
/// 0 until [`codings`] counts them.
fn entry_coding(t: &Track, rules: &Bound) -> crate::error::Res<Coding> {
    let kind = match t.handler.as_str() {
        "vide" => "video",
        "soun" => "audio",
        h => return Err(Error::rejected(format!("a {} track", h.trim()))),
    };
    if t.stz2 {
        return Err(Error::rejected("compact sample sizes (stz2) are not supported"));
    }
    let count = t.samples as u64;
    if count == 0 {
        return Err(Error::rejected("no samples"));
    }
    if t.sample_descriptions != 1 || t.entries != 1 || t.other_description {
        return Err(Error::rejected("more than one sample description"));
    }
    if t.timescale == 0 {
        return Err(Error::rejected("a media timescale of 0"));
    }
    let e = t.entry.as_ref().ok_or_else(|| Error::internal("a track of one sample entry describes none"))?;
    let codec = e.typ.as_str();
    let (width, height) = (e.width, e.height);
    let pts = pts_of(t);
    // a picture's presentation time for each sample: the description gives none when the stts box
    // and the fragments do not count the samples laid out (§8.5
    // <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#85-the-description>)
    let untimed = || {
        if t.pts.is_none() || pts.len() as u64 != count || t.sync.is_none() {
            Err(Error::rejected(format!("its stts box and track fragments do not give each of its {count} samples a time")))
        } else {
            Ok(())
        }
    };
    if is_mjpeg(e) {
        let Some(frame) = &e.jpeg else {
            return Err(Error::rejected("a first sample without a JPEG frame header"));
        };
        if width == 0 || height == 0 {
            return Err(Error::rejected("a sample entry of width or height 0"));
        }
        let (marker, precision, components) = (frame.marker, frame.precision, frame.components);
        if !matches!(marker, 0xC0..=0xC2) || precision != 8 {
            return Err(Error::rejected(format!("JPEG of marker 0x{marker:02X} and {precision} bits is not supported: only 8-bit baseline, extended and progressive JPEG is")));
        }
        if !matches!(components, 1 | 3) {
            return Err(Error::rejected(format!("JPEG of {components} components is not supported: only 1 or 3 is")));
        }
        let (fw, fh) = (frame.width, frame.height);
        if (fw, fh) != (width, height) {
            return Err(Error::rejected(format!("JPEG pictures of {fw}x{fh} in a sample entry of {width}x{height}, as an interlaced picture's fields are")));
        }
        untimed()?;
        let mut sorted = pts.to_vec();
        sorted.sort_unstable();
        if sorted.windows(2).any(|w| w[0] == w[1]) {
            return Err(Error::rejected("two samples share a presentation time"));
        }
        return Ok(Coding::Mjpeg { width, height, channels: components as u64 });
    }
    if kind == "video" {
        let config = e.video_config.as_ref();
        let fields = config.and_then(|c| c.fields.as_ref());
        let (chroma, luma, chroma_bits) = fields.map_or((0, 0, 0), |f| (f.chroma, f.luma_bits, f.chroma_bits));
        let format = match codec {
            "avc1" => {
                if config.is_none() {
                    return Err(Error::rejected("an avc1 sample entry without an avcC box"));
                }
                if fields.is_none() {
                    return Err(Error::rejected("an avcC box without a parameter set the profile reads"));
                }
                if chroma != 1 || luma != chroma_bits || !matches!(luma, 8 | 10) {
                    return Err(Error::rejected(format!("H.264 with chroma format {chroma} and bit depth {luma} is not supported: only 4:2:0 of 8 or 10 bits is")));
                }
                "h264"
            }
            "hvc1" | "hev1" => {
                if config.is_none() {
                    return Err(Error::rejected(format!("an {} sample entry without an hvcC box", codec.trim())));
                }
                if fields.is_none() {
                    return Err(Error::rejected("an hvcC box without a VPS, SPS and PPS the profile reads"));
                }
                // a 4:0:0 picture has no chroma, whatever bit depth the SPS gives it
                let depths = chroma == 0 || luma == chroma_bits;
                if !matches!(chroma, 0..=2) || !depths || !matches!(luma, 8 | 10 | 12) {
                    let depth = if luma == chroma_bits { format!("bit depth {luma}") } else { format!("bit depths {luma} and {chroma_bits}") };
                    return Err(Error::rejected(format!("HEVC with chroma format {chroma} and {depth} is not supported: only 4:0:0, 4:2:0 or 4:2:2 of 8, 10 or 12 bits is")));
                }
                "hevc"
            }
            "av01" => {
                if config.is_none() {
                    return Err(Error::rejected("an av01 sample entry without an av1C box"));
                }
                if fields.is_none() {
                    return Err(Error::rejected("an av1C box the profile cannot read"));
                }
                if chroma != 1 || !matches!(luma, 8 | 10) {
                    return Err(Error::rejected(format!("AV1 with chroma format {chroma} and bit depth {luma} is not supported: only 4:2:0 of 8 or 10 bits is")));
                }
                "av1"
            }
            "vp09" => {
                if config.is_none() {
                    return Err(Error::rejected("a vp09 sample entry without a vpcC box"));
                }
                if fields.is_none() {
                    return Err(Error::rejected("a vpcC box the profile cannot read"));
                }
                if !matches!(chroma, 1 | 2) || !matches!(luma, 8 | 10 | 12) {
                    return Err(Error::rejected(format!("VP9 with chroma format {chroma} and bit depth {luma} is not supported: only 4:2:0 or 4:2:2 of 8, 10 or 12 bits is")));
                }
                "vp9"
            }
            _ => return Err(Error::rejected(format!("{} video is not supported: only H.264 (avc1), HEVC (hvc1, hev1), AV1 (av01), VP9 (vp09) and Motion JPEG (jpeg, mjpa, dmb1) are", codec.trim()))),
        };
        let (Some(config), Some(fields)) = (config, fields) else { return Err(Error::internal("a video configuration that is not read")) };
        if width == 0 || height == 0 {
            return Err(Error::rejected("a sample entry of width or height 0"));
        }
        untimed()?;
        super::gops(pts, sync_of(t), rules)?;
        let data_type = if luma > 8 { "uint16" } else { "uint8" };
        let (chroma, planes) = match chroma {
            0 => ("4:0:0", 1),
            2 => ("4:2:2", 3),
            _ => ("4:2:0", 3),
        };
        return Ok(Coding::Video {
            format, width, height, planes, data_type, chroma, setup: config.data.clone(), profile: fields.profile, level: fields.level,
            bit_depth: luma,
        });
    }
    let (rate, channels, sound_version) = (e.sample_rate, e.channels, e.sound_version);
    if sound_version > 1 && codec != "lpcm" {
        return Err(Error::rejected(format!("a version {sound_version} QuickTime sound description")));
    }
    let entry = PcmEntry {
        typ: codec.as_bytes(), bits: e.sample_size, channels, sound_version, lpcm_flags: e.lpcm_flags,
        lpcm_packet: e.lpcm_packet, pcmc: e.pcmc.as_ref().map(|p| (p.format_flags, p.sample_size)),
        enda: e.enda == Some(true),
    };
    if let Some(pcm) = pcm_of_entry(&entry) {
        let pcm = pcm?;
        // a sample rate past 16 bits may be 0 in the sample entry; the media timescale is it
        let rate = if rate > 0 { rate } else { t.timescale };
        if rate == 0 || channels == 0 {
            return Err(Error::rejected("a sample rate or channel count of 0"));
        }
        return Ok(Coding::Pcm { data_type: pcm.data_type, endian: pcm.endian, bytes: pcm.bytes, sample_rate: rate, channels, frames: 0 });
    }
    let mp3_spf = if rate >= 32000 { 1152 } else { 576 };
    let (format, setup, rate, channels, spf) = match codec {
        "mp4a" => {
            let Some(esds) = &e.esds else {
                return Err(Error::rejected("an mp4a sample entry without an esds box"));
            };
            let Some(oti) = esds.object_type_indication else {
                return Err(Error::rejected("an esds box the profile cannot read"));
            };
            match oti {
                0x40 | 0x66 | 0x67 | 0x68 => {
                    let Some(a) = &esds.aac else {
                        return Err(Error::rejected("an AudioSpecificConfig the profile cannot read"));
                    };
                    let aot = a.object_type;
                    if aot != 2 {
                        return Err(Error::rejected(format!("AAC object type {aot} is not supported: only AAC-LC (2), and HE-AAC of it (5 and 29), are")));
                    }
                    if a.short_frames {
                        return Err(Error::rejected("960-sample AAC frames are not supported"));
                    }
                    let core = a.sample_rate;
                    let channels = if a.channels > 0 { a.channels } else { channels };
                    match a.sbr_sample_rate {
                        None => ("aac", esds.config.clone(), core, channels, 1024),
                        Some(r) if r == 2 * core => ("aac", esds.config.clone(), r, if a.parametric_stereo { 2 } else { channels }, 2048),
                        Some(r) => return Err(Error::rejected(format!("HE-AAC of SBR at {r} Hz over a core at {core} Hz is not supported: only at twice its rate is"))),
                    }
                }
                0x69 | 0x6B => ("mp3", None, rate, channels, mp3_spf),
                x => return Err(Error::rejected(format!("audio of object type indication 0x{x:02x} is not supported"))),
            }
        }
        ".mp3" => ("mp3", None, rate, channels, mp3_spf),
        _ => return Err(Error::rejected(format!("{} audio is not supported: only AAC, MP3 and PCM are", codec.trim()))),
    };
    if rate == 0 || channels == 0 {
        return Err(Error::rejected("a sample rate or channel count of 0"));
    }
    Ok(Coding::Audio { format, setup, sample_rate: rate, channels, spf })
}

/// Why a PCM track's samples do not decode when one is not a whole number of its frames of `frame`
/// bytes: its `stsz` box's one sample size, but 1, QuickTime's for one frame of any size,
/// or else a sample's.
fn ragged(t: &Track, frame: u64) -> Option<String> {
    let fixed = t.stsz_sample_size.filter(|&s| s != 1 && s % frame != 0);
    let n = fixed.or(t.sizes.iter().copied().find(|s| s % frame != 0))?;
    Some(format!("PCM samples of {n} bytes, not a whole number of {frame}-byte frames"))
}

/// The coding of each track a description describes, or why it is not zarrified, in the order of the
/// `trak` boxes (formats/mp4/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#82-tracks>): after the reasons of
/// its own ([`entry_coding`]), a track whose ID an earlier track of a coding has is not zarrified, nor
/// a PCM track a sample of which is not a whole number of its frames. Without the check that one
/// track is ([`check_tracks`]). `rules` are the profile's, bound to the caller's limits; a track past
/// one of their budgets is the file's error, which the caller fixes by raising it.
pub fn codings(description: &Description, rules: &Bound) -> crate::error::Res<Vec<Result<Coding, String>>> {
    let mut ids = HashSet::new();
    description
        .tracks
        .iter()
        .map(|t| {
            let c = match entry_coding(t, rules) {
                // a track another reason leaves unzarrified is no budget's to refuse
                Err(e) if e.limit().is_some() && !ids.contains(&t.id) => return Err(e),
                Err(e) if e.limit().is_some() => return Ok(Err(format!("its track ID {} is an earlier zarrified track's", t.id))),
                c => c,
            };
            Ok((|| {
            let mut c = c.map_err(|e| e.to_string())?;
            if !ids.insert(t.id) {
                return Err(format!("its track ID {} is an earlier zarrified track's", t.id));
            }
            if let Coding::Pcm { channels, bytes, frames, .. } = &mut c {
                let frame = *channels * *bytes;
                if let Some(r) = ragged(t, frame) {
                    return Err(r);
                }
                *frames = t.bytes / frame;
            }
            Ok(c)
            })())
        })
        .collect()
}

/// refkv's convention's check (an output's, formats/mp4/spec.md §8.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#81-boxes>) that the profile zarrifies
/// a track, of its tracks' `codings` ([`codings`]), against the `rules` bound to the caller's limits.
pub fn check_tracks(description: &Description, codings: &[Result<Coding, String>], rules: &Bound) -> crate::error::Res<()> {
    let listed: Vec<String> = description
        .tracks
        .iter()
        .zip(codings)
        .filter_map(|(t, c)| {
            let reason = c.as_ref().err()?;
            let codec = t.entry.as_ref().map_or("none", |e| e.typ.as_str());
            Some(format!("track {} ({}): {reason}", t.id, codec.trim()))
        })
        .collect();
    let projected = codings.len() - listed.len();
    rules.check("tracks", rules::env([("projected", num(projected as f64)), ("reasons", text(&listed.join("; ")))]))
}
