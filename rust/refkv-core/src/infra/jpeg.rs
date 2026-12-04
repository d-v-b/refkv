//! The headers of JPEG and JPEG XR streams, read from the first bytes of a stream: its frame
//! header, or its container's pixel format and size. The readers are given the bytes read so far; one
//! that needs more says how many (`Err(n)`), and is run again with them.

use crate::infra::fed::Word;

/// The first bytes of a coded stream's data: `bound` of them are readable; `have` of them are here.
pub struct Head<'a> {
    pub have: &'a [u8],
    pub bound: u64,
}

/// A read past what is here: the bytes needed from the data's start.
pub type Need = u64;

impl Head<'_> {
    /// Bytes [o, o + n) of the data: None past the bound, Err when not here yet.
    pub fn get(&self, o: u64, n: u64) -> Result<Option<&[u8]>, Need> {
        if o + n > self.bound {
            return Ok(None);
        }
        if o + n > self.have.len() as u64 {
            return Err(o + n);
        }
        Ok(Some(&self.have[o as usize..(o + n) as usize]))
    }
}

/// A JPEG stream's frame header (ITU T.81 B.2.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JpegFrame {
    pub marker: u8,
    pub precision: u8,
    pub height: u64,
    pub width: u64,
    pub components: u8,
}

/// The frame header of a JPEG stream: None when the data does not start with one, or it ends or
/// has its scan first.
pub fn jpeg_frame_header(h: &Head) -> Result<Option<JpegFrame>, Need> {
    let Some(b) = h.get(0, 2)? else { return Ok(None) };
    if b != [0xFF, 0xD8] {
        return Ok(None);
    }
    let mut pos = 2;
    loop {
        let Some(b) = h.get(pos, 1)? else { return Ok(None) };
        if b[0] != 0xFF {
            return Ok(None);
        }
        let mut b = Some(b[0]);
        while b == Some(0xFF) {
            pos += 1;
            b = h.get(pos, 1)?.map(|x| x[0]);
        }
        let Some(m) = b else { return Ok(None) };
        pos += 1;
        if (0xD0..=0xD7).contains(&m) || m == 0x01 {
            continue;
        }
        if m == 0xDA || m == 0xD9 {
            return Ok(None);
        }
        let Some(lb) = h.get(pos, 2)? else { return Ok(None) };
        let length = u16::be_at(lb, 0) as u64;
        if length < 2 {
            return Ok(None);
        }
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            let Some(f) = h.get(pos + 2, 6)? else { return Ok(None) };
            return Ok(Some(JpegFrame { marker: m, precision: f[0], height: u16::be_at(f, 1) as u64, width: u16::be_at(f, 3) as u64, components: f[5] }));
        }
        pos += length;
    }
}

/// The first 15 bytes of the GUIDs of the pixel formats of JPEG XR containers that are Windows
/// Imaging Component's, which the last byte tells apart.
pub const WIC: [u8; 15] = [0x24, 0xC3, 0xDD, 0x6F, 0x03, 0x4E, 0xFE, 0x4B, 0xB1, 0x85, 0x3D, 0x77, 0x76, 0x8D, 0xC9];

/// A JPEG XR container's pixel format (the GUID of its PixelFormat entry), ImageWidth and
/// ImageHeight (formats/czi/spec.md §7.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#74-codec-headers>): None when the
/// data does not start with one, or an entry is missing or malformed.
pub fn jpegxr_header(h: &Head) -> Result<Option<([u8; 16], u64, u64)>, Need> {
    let Some(b) = h.get(0, 8)? else { return Ok(None) };
    if b[..4] != [0x49, 0x49, 0xbc, 0x01] {
        return Ok(None);
    }
    let ifd = u32::le_at(b, 4) as u64;
    let Some(c) = h.get(ifd, 2)? else { return Ok(None) };
    let count = u16::le_at(c, 0) as u64;
    let mut found: Vec<(u16, [u8; 12])> = Vec::new();
    for k in 0..count {
        let Some(e) = h.get(ifd + 2 + 12 * k, 12)? else { return Ok(None) };
        let tag = u16::le_at(e, 0);
        if matches!(tag, 0xBC01 | 0xBC80 | 0xBC81) && !found.iter().any(|f| f.0 == tag) {
            found.push((tag, e.try_into().unwrap()));
            if found.len() == 3 {
                break;
            }
        }
    }
    if found.len() < 3 {
        return Ok(None);
    }
    let entry = |t: u16| found.iter().find(|f| f.0 == t).unwrap().1;
    let fmt = entry(0xBC01);
    let typ = u16::le_at(&fmt, 2);
    let n = u32::le_at(&fmt, 4);
    if typ != 1 || n != 16 {
        return Ok(None);
    }
    let at = u32::le_at(&fmt, 8) as u64;
    let Some(guid) = h.get(at, 16)? else { return Ok(None) };
    let guid: [u8; 16] = guid.try_into().unwrap();
    let mut size = [0u64; 2];
    for (i, t) in [0xBC80u16, 0xBC81].into_iter().enumerate() {
        let e = entry(t);
        let typ = u16::le_at(&e, 2);
        let n = u32::le_at(&e, 4);
        if n != 1 || !(typ == 3 || typ == 4) {
            return Ok(None);
        }
        let v = if typ == 3 {
            u16::le_at(&e, 8) as u64
        } else {
            u32::le_at(&e, 8) as u64
        };
        if v < 1 {
            return Ok(None);
        }
        size[i] = v;
    }
    Ok(Some((guid, size[0], size[1])))
}
