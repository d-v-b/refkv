//! The H5J profile's part of the HDF5 parser's description of an H5J file (formats/h5j/spec.md
//! §8.6 <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#86-the-description>): its
//! `h5j` member, which the HDF5 description holds as a refinement's
//! (`crate::formats::hdf5::description::File::refined`): each channel's dataset and its MP4 file's
//! description, which refkv's plan and projection read (`project.rs`).

use serde::Serialize;

/// The channels, in order of their numbers.
#[derive(Clone, Debug, Serialize)]
pub struct H5j {
    pub channels: Vec<Channel>,
}

/// A description of its own, which the HDF5 description holds without its type.
impl crate::parsed::Description for H5j {}

/// A channel: its name and path, which the HDF5 description's object of that path describes; its
/// contiguous data's offset in the file and length, 0 of another channel; why its bytes do not read
/// as an MP4 file, or that file's description, its element ids the H5J IR's.
#[derive(Clone, Debug, Serialize)]
pub struct Channel {
    pub name: String,
    pub path: String,
    pub offset: u64,
    pub length: u64,
    pub unread: Option<String>,
    pub mp4: Option<crate::formats::mp4::description::Description>,
}
