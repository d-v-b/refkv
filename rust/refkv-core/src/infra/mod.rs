//! The helpers the formats share, which name no format: the bytes a parser was fed and the numbers
//! in them, text, JSON documents, XML, fixed-layout records, and gzip and ZIP containers.

pub mod fed;
pub mod gz;
pub mod json;
pub mod record;
pub mod text;
pub mod xml;
pub mod xmltree;
pub mod zip;
