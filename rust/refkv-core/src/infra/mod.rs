//! The helpers the formats share: the bytes a parser was fed and the numbers in them, a parser that
//! replays its reading, walks as deep as an input, text, JSON documents, XML, fixed-layout records,
//! gzip and ZIP containers, the headers of JPEG and JPEG XR streams, LZW streams, ID3 tags, a
//! CRC-32C, and the URL of a store's object. None is a format's: each parser reads its own file with them.

pub mod crc;
pub mod deep;
pub mod fed;
pub mod gz;
pub mod id3;
pub mod jpeg;
pub mod json;
pub mod lzw;
pub mod number;
pub mod record;
pub mod replay;
pub mod text;
pub mod url;
pub mod xml;
pub mod xmltree;
pub mod zip;
