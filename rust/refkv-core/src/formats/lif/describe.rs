//! The description of a LIF, LOF or LIFEXT file (spec/zarrify/lif.md §9
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#9-the-description>;
//! `description::Description`): what the parser found of the file's known structures, in Leica's
//! own terms, beside the IR. It holds the header block, the XML's root, a LOF's version fields and
//! XML block, every memory block the walk found, the tail, and each image element of the XML with
//! its attributes, its `Memory`, its dimensions' and channels' attributes as the XML writes them,
//! its `TileScanInfo` attachment and the memory block it names. It holds none of an output's
//! decisions: the data type, the axes and their order, the channels' order and colors, the bands,
//! the fields, the scales and units, and which images are presented are the projection's.

use super::*;

/// A UTF-16LE ID's text, or none when it is not well-formed UTF-16.
fn id_text(id: &[u8]) -> Option<String> {
    let units: Vec<u16> = id.chunks_exact(2).map(|c| u16::le_at(c, 0)).collect();
    String::from_utf16(&units).ok()
}

impl Lif {
    /// The description of the file, once the walk and the IR's emission are done; `images` are
    /// the images', in document order, each with the memory block it names.
    pub(super) fn describe(&self, images: Vec<description::Image>) -> description::Description {
        let object = (self.file == File::Lof).then(|| {
            let v = &self.object.versions;
            description::Object {
                versions: [u32::le_at(v, 1), u32::le_at(v, 6)],
                xml_at: self.object.at,
                xml_characters: self.object.chars,
                older: self.older,
            }
        });
        let blocks = self
            .blocks
            .iter()
            .map(|b| description::Block {
                offset: b.start,
                // a LOF's one block has no ID field
                id: if self.file == File::Lof { None } else { id_text(&b.id) },
                size: b.size,
                data: b.data(),
            })
            .collect();
        // an older writer's LOF XML, whose root is `Data` with no Version: the parser reads it as if
        // it were in an `LMSDataContainerHeader` of Version 2 (`object_xml`), which the file is not
        let (root, version) = if self.older { (Some("Data".to_string()), None) } else { (self.root.clone(), Some(self.version)) };
        description::Description {
            file: self.file,
            size: self.size,
            xml_characters: self.chars,
            root,
            version,
            unique_id: self.unique.clone(),
            object,
            blocks,
            tail: self.tail.map(|(offset, length)| description::Tail { offset, length }),
            images,
        }
    }
}
