//! The ID3 tags of audio files: an ID3v2 tag's header, and an ID3v1 tag's fields.

use crate::infra::text::text_json;
use serde::Serialize;
use serde_json::{json, Value as J};

/// An ID3v2 tag's header: its version, flags and size, and whether a footer follows it.
#[derive(Clone, Debug, Serialize)]
pub struct Id3v2 {
    pub version: [u8; 2],
    pub flags: u8,
    pub size: u64,
    pub footer: bool,
}

/// The ID3v1 tag's fields (formats/mp3/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mp3/spec.md#51-the-root>), its 128 bytes `b`:
/// each text field up to its first NUL, as a text value, an ID3v1.1 tag's track number, and the
/// genre byte.
pub fn id3v1_json(b: &[u8]) -> J {
    let text = |r: std::ops::Range<usize>| text_json(b[r].split(|&c| c == 0).next().unwrap_or(&[]));
    json!({
        "title": text(3..33), "artist": text(33..63), "album": text(63..93), "year": text(93..97),
        "comment": text(97..127),
        // ID3v1.1: a NUL at byte 125 makes byte 126 the track number
        "track": if b[125] == 0 && b[126] != 0 { json!(b[126]) } else { J::Null },
        "genre": b[127],
    })
}

/// The ID3v1 tag as one record type (design/IR.md §3
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#3-types>).
pub const ID3V1_TYPE: &str = "{tag:ascii[3],title:cstr[30],artist:cstr[30],album:cstr[30],year:ascii[4],comment:cstr[30],genre:u1}";
/// An ID3v2 tag's 10-byte header as one record type.
pub const ID3V2_HEADER_TYPE: &str = "{id:ascii[3],version:u1[2],flags:u1,size:u1[4]}";
