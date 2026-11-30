//! The description of a CZI file (spec/zarrify/czi.md §7.10
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/czi.md#710-the-description>): what the
//! parser found of the file's known structures, in CZI's own terms, beside the IR. It holds the
//! file header, the segments the profile read, the subblock directory's entries with their
//! dimension entries and, of each, its subblock's header, whether its copy of its entry agrees and
//! what its stream's codec header gives; the metadata segment with the values the profile reads of
//! its XML; and the attachment directory's entries. It holds none of an output's decisions: which
//! subblocks are placed, the series, layers, levels and tiles, the axes, data types, codecs and
//! chunks, the scales and position, the `omero` and the root's source metadata are the
//! projection's. Its types are `description.rs`'s.

use super::*;
use description::{Attachment, Attachments, Description, Dimension, FileHeader, Float, Metadata, Segment, Stream, Subblock, Text, A1};

/// Bytes without their trailing NULs, as text (any bytes after an earlier NUL are kept, as the IR
/// keeps them).
fn cstr(b: &[u8]) -> Text {
    let n = b.iter().rposition(|&c| c != 0).map_or(0, |k| k + 1);
    Text(b[..n].to_vec())
}

/// An attachment entry's 128 bytes (spec/zarrify/czi.md §2.6
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/czi.md#26-attachments>): its schema, and
/// of an `A1` entry its fields.
pub(super) fn attachment_entry(e: &[u8]) -> Attachment {
    let schema = Text(e[..2].to_vec());
    if &e[..2] != b"A1" {
        return Attachment { schema, a1: None };
    }
    Attachment {
        schema,
        a1: Some(A1 {
            file_position: i64::le_at(e, 12),
            file_part: i32::le_at(e, 20),
            content_guid: guid(&e[24..40]),
            content_file_type: cstr(&e[40..48]),
            name: cstr(&e[48..128]),
        }),
    }
}

impl Czi {
    /// The description of the file, once its parse is done.
    pub(super) fn description(&self) -> Description {
        let (major, minor, primary, file, file_part, dir, meta, update, att) = self.fields.clone().unwrap_or_default();
        let file_header = FileHeader {
            major, minor, primary_file_guid: guid(&primary), file_guid: guid(&file),
            file_part, directory_position: dir, metadata_position: meta,
            update_pending: update, attachment_directory_position: att,
        };
        // the segments read: those referenced, and those the walk found, in file order
        let mut segments: Vec<Segment> = self
            .segs
            .iter()
            .map(|(&o, s)| Segment { offset: o, id: s.id.clone(), allocated_size: s.allocated, used_size: s.used, referenced: true })
            .collect();
        segments.extend(self.walk_found.iter().map(|(o, id, a, u)| Segment {
            offset: *o, id: id.clone(), allocated_size: *a, used_size: *u, referenced: false,
        }));
        segments.sort_by_key(|s| s.offset);
        let directory = self.dir.map(|(p, _, _, count)| description::Directory { position: p, entry_count: count });
        let entries = (0..self.entries.len()).map(|i| self.entry(i)).collect();
        let metadata = self.meta.map(|(p, _, x, b)| Metadata {
            position: p, xml_size: x, attachment_size: b, xml: self.meta_xml, values: description::Values(self.values.clone()),
        });
        let attachments = self.att.map(|(p, _, k)| Attachments { position: p, entry_count: k, entries: self.att_entries.clone() });
        Description {
            size: self.size,
            given: self.given,
            file_header,
            segments,
            directory,
            entries,
            metadata,
            attachments,
        }
    }

    /// Entry `i` (spec/zarrify/czi.md §2.3
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/czi.md#23-the-subblock-directory>), with
    /// its subblock's header where this file holds it (spec/zarrify/czi.md §2.4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/czi.md#24-subblocks>).
    fn entry(&self, i: usize) -> description::Entry {
        let e = &self.entries[i];
        let b = self.entry_bytes(i);
        let dimensions: Vec<Dimension> = e
            .dims
            .iter()
            .enumerate()
            .map(|(k, &(l, start, size, stored))| {
                let coordinate = f32::from_le_bytes(b[32 + 20 * k + 12..32 + 20 * k + 16].try_into().unwrap());
                Dimension { dimension: (l as char).to_string(), start, size, start_coordinate: Float(coordinate as f64), stored_size: stored }
            })
            .collect();
        let subblock = self.subs.get(i).filter(|s| !self.elsewhere(e) && s.key.is_some()).map(|s| {
            let stream = s.coded.filter(|_| s.agrees).map(|(w, h, flag, skip)| {
                let mut st = Stream { width: w, height: h, lossless: None, hilo: None, header_size: None };
                match e.comp {
                    coding::JPEG => st.lossless = Some(flag),
                    coding::ZSTD1 => {
                        st.hilo = Some(flag);
                        st.header_size = Some(skip);
                    }
                    _ => {}
                }
                st
            });
            Subblock {
                element: s.key,
                metadata_size: s.m, attachment_size: s.a, data_size: s.n, header_length: s.length,
                agrees: s.el.map(|_| s.agrees),
                stream,
                data: s.data_el,
            }
        });
        description::Entry {
            element: e.raw.is_none().then_some(e.el),
            schema: Text(b[..2].to_vec()),
            pixel_type: e.pt,
            file_position: e.pos,
            file_part: i32::le_at(&b, 14),
            compression: e.comp,
            pyramid_type: b[22],
            dimensions,
            subblock,
        }
    }
}
