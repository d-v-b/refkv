//! ZIP archives, as the zip form of a SAFE product (formats/safe/spec.md §8.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#84-the-zip-form>) and a NumPy
//! `.npz` file (formats/npy/spec.md §8.3
//! <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#83-the-archive>) read them: the
//! end records, the central directory, the local headers, and deflated entries; and the SAFE
//! product's own checks of its entries (`product_entries`, `methods`). The functions are pure:
//! the parser reads the bytes they name, and checks the roles `zip_end` and `zip_entry` of its
//! profile's rules, bound to the caller's limits (`rules::Bound`).

use crate::error::Error;

use crate::infra::fed::{Word, uint};
use crate::ir::transform::Transform;
use crate::ir::{Form, Ir, NO_INDEX};
use crate::rules::{self, Bound, flag, num, text};

pub const EOCD: &[u8; 4] = b"PK\x05\x06";
pub const ZIP64_LOCATOR: &[u8; 4] = b"PK\x06\x07";
pub const ZIP64_EOCD: &[u8; 4] = b"PK\x06\x06";
pub const CENTRAL: &[u8; 4] = b"PK\x01\x02";
pub const LOCAL: &[u8; 4] = b"PK\x03\x04";
/// an EOCD record (22 bytes) and the longest comment
pub const MAX_TAIL: u64 = 65557;

/// A central directory file header, as §8.4 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#84-the-zip-form> reads it, with where it is.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub name: String,
    pub flags: u64,
    pub method: u64,
    pub crc: u32,
    /// compressed size
    pub cs: u64,
    /// uncompressed size
    pub us: u64,
    /// local header offset
    pub lho: u64,
    /// data start, from the local header
    pub ds: u64,
    /// the local header's 30 bytes, and its name and extra lengths
    pub local: Vec<u8>,
    pub local_nn: u64,
    pub local_ne: u64,
    /// the header's offset in the file, and its name, extra and comment lengths
    pub at: u64,
    pub nn: u64,
    pub ne: u64,
    pub nc: u64,
}

/// The end records: where the EOCD record is, its comment's length, and the ZIP64 records'
/// offsets when present.
#[derive(Clone, Debug, Default)]
pub struct End {
    pub eocd: u64,
    pub comment: u64,
    pub count: u64,
    pub cd_size: u64,
    pub cd_offset: u64,
    /// (locator offset, record offset), when the zip file is ZIP64
    pub zip64: Option<(u64, u64)>,
}

/// The EOCD record in the file's last `tail.len()` bytes (file of `n` bytes): the last
/// occurrence of its signature whose record and comment end exactly at the end of the file.
pub fn eocd(rules: &Bound, tail: &[u8], n: u64) -> crate::error::Res<End> {
    let mut at = tail.len();
    let found = loop {
        let Some(k) = tail[..at].windows(4).rposition(|w| w == EOCD) else { break None };
        if k + 22 <= tail.len() && k + 22 + uint(tail, k + 20, 2, true) as usize == tail.len() {
            break Some(k);
        }
        at = k;
    };
    let k = found.ok_or_else(|| Error::rejected("not a zip file: no end of central directory record"))?;
    let eocd = n - tail.len() as u64 + k as u64;
    let (disk, cd_disk, here, count, cd_size, cd_offset) =
        (uint(tail, k + 4, 2, true), uint(tail, k + 6, 2, true), uint(tail, k + 8, 2, true), uint(tail, k + 10, 2, true), uint(tail, k + 12, 4, true), uint(tail, k + 16, 4, true));
    rules.check("zip_end", &mut rules::env([("disks", flag(disk == 0 && cd_disk == 0)), ("counts", flag(here == count))]))?;
    let zip64 = count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF;
    if zip64 && eocd < 20 {
        return Err(Error::rejected("a ZIP64 zip file has no ZIP64 end of central directory locator"));
    }
    Ok(End { eocd, comment: uint(tail, k + 20, 2, true), count, cd_size, cd_offset, zip64: zip64.then_some((eocd - 20, 0)) })
}

/// The ZIP64 locator's record offset.
pub fn zip64_locator(loc: &[u8], end: &End) -> crate::error::Res<u64> {
    let (rec, disks) = (u64::le_at(loc, 8), uint(loc, 16, 4, true));
    if &loc[0..4] != ZIP64_LOCATOR || uint(loc, 4, 4, true) != 0 || disks != 1 {
        return Err(Error::rejected("a ZIP64 zip file has no valid ZIP64 end of central directory locator"));
    }
    if rec.checked_add(56).is_none_or(|e| e > end.eocd - 20) {
        return Err(Error::rejected("a zip file's ZIP64 end of central directory record is outside it"));
    }
    Ok(rec)
}

/// The ZIP64 record's counts (`end` updated).
pub fn zip64_record(rules: &Bound, body: &[u8], end: &mut End, rec: u64) -> crate::error::Res<()> {
    if &body[0..4] != ZIP64_EOCD {
        return Err(Error::rejected("a zip file has no ZIP64 end of central directory record where its locator says"));
    }
    let (d1, d2, here, count) = (uint(body, 16, 4, true), uint(body, 20, 4, true), u64::le_at(body, 24), u64::le_at(body, 32));
    rules.check("zip_end", &mut rules::env([("disks", flag(d1 == 0 && d2 == 0)), ("counts", flag(here == count))]))?;
    end.count = count;
    end.cd_size = u64::le_at(body, 40);
    end.cd_offset = u64::le_at(body, 48);
    end.zip64 = end.zip64.map(|(l, _)| (l, rec));
    Ok(())
}

/// Where the central directory must end: the ZIP64 record's start, or the EOCD's.
pub fn cd_end(end: &End) -> u64 {
    end.zip64.map(|z| z.1).unwrap_or(end.eocd)
}

/// The first `wanted` values of the ZIP64 extended information extra field.
fn zip64_extra(extra: &[u8], wanted: usize) -> crate::error::Res<Vec<u64>> {
    let mut p = 0;
    while p + 4 <= extra.len() {
        let (hid, size) = (uint(extra, p, 2, true), uint(extra, p + 2, 2, true) as usize);
        if p + 4 + size > extra.len() {
            break;
        }
        if hid == 1 {
            if size < 8 * wanted {
                return Err(Error::rejected("a zip entry's ZIP64 extra field is too short"));
            }
            return Ok((0..wanted).map(|k| u64::le_at(extra, p + 4 + 8 * k)).collect());
        }
        p += 4 + size;
    }
    Err(Error::rejected("a zip entry needs a ZIP64 extra field and has none"))
}

/// The entries of the central directory `cd` (at `cd_offset`).
pub fn central_directory(rules: &Bound, cd: &[u8], end: &End) -> crate::error::Res<Vec<Entry>> {
    let mut out = Vec::new();
    let mut p = 0usize;
    for _ in 0..end.count {
        if p + 46 > cd.len() || &cd[p..p + 4] != CENTRAL {
            return Err(Error::rejected("a zip file's central directory has fewer entries than it says"));
        }
        let (flags, method, crc, mut cs, mut us) = (uint(cd, p + 8, 2, true), uint(cd, p + 10, 2, true), uint(cd, p + 16, 4, true) as u32, uint(cd, p + 20, 4, true), uint(cd, p + 24, 4, true));
        let (nn, ne, nc, disk, mut lho) = (uint(cd, p + 28, 2, true), uint(cd, p + 30, 2, true), uint(cd, p + 32, 2, true), uint(cd, p + 34, 2, true), uint(cd, p + 42, 4, true));
        let len = 46 + (nn + ne + nc) as usize;
        if p + len > cd.len() {
            return Err(Error::rejected("a zip file's central directory entry is truncated"));
        }
        let raw = &cd[p + 46..p + 46 + nn as usize];
        let extra = &cd[p + 46 + nn as usize..p + 46 + (nn + ne) as usize];
        let wanted = [us == 0xFFFF_FFFF, cs == 0xFFFF_FFFF, lho == 0xFFFF_FFFF];
        let k = wanted.iter().filter(|&&w| w).count();
        if k > 0 {
            let mut values = zip64_extra(extra, k)?.into_iter();
            if wanted[0] {
                us = values.next().unwrap();
            }
            if wanted[1] {
                cs = values.next().unwrap();
            }
            if wanted[2] {
                lho = values.next().unwrap();
            }
        }
        let name = std::str::from_utf8(raw).ok();
        rules.check("zip_entry", &mut rules::env([("disk", num(disk as f64)), ("encrypted", flag(flags & 0x41 != 0)),
            ("utf8", flag(name.is_some()))]))?;
        out.push(Entry { name: name.unwrap().to_string(), flags, method, crc, cs, us, lho, at: end.cd_offset + p as u64, nn, ne, nc, ..Default::default() });
        p += len;
    }
    if p != cd.len() {
        return Err(Error::rejected("a zip file's central directory has more bytes than its entries"));
    }
    Ok(out)
}

/// The product's objects (indexes into `entries`, by key), the recorded keys of the
/// directory entries, and the keys of every directory entry but the root's.
pub struct Product {
    pub root: String,
    pub objects: Vec<(String, usize)>,
    pub ignored: Vec<String>,
    pub dirs: Vec<String>,
}

pub fn product_entries(entries: &[Entry]) -> crate::error::Res<Product> {
    let mut names = std::collections::HashSet::new();
    let mut root: Option<String> = None;
    let (mut objects, mut ignored, mut dirs) = (Vec::new(), Vec::new(), Vec::new());
    for (i, e) in entries.iter().enumerate() {
        let short: String = e.name.chars().take(200).collect();
        if !names.insert(e.name.as_str()) {
            return Err(Error::rejected(format!("a zip file has two entries named {short:?}")));
        }
        let (head, key) = match e.name.split_once('/') {
            Some((h, k)) if h.ends_with(".SAFE") => (h, k),
            _ => return Err(Error::rejected(format!("a zip entry {short:?} is not under a .SAFE directory"))),
        };
        match &root {
            None => root = Some(head.to_string()),
            Some(r) if r != head => return Err(Error::rejected("a zip file has entries under two root directories")),
            _ => {}
        }
        if key.is_empty() || key.ends_with('/') {
            if e.us != 0 {
                ignored.push(key.to_string());
            }
            if !key.is_empty() {
                dirs.push(key.to_string());
            }
            continue;
        }
        if key.contains('\\') || key.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
            return Err(Error::rejected(format!("a zip entry's name {short:?} has an empty, . or .. segment, or a backslash")));
        }
        objects.push((key.to_string(), i));
    }
    let root = root.ok_or_else(|| Error::rejected("an empty zip file"))?;
    Ok(Product { root, objects, ignored, dirs })
}

/// The method checks of the objects (§8.4 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#84-the-zip-form>, Methods), before anything is read: which are
/// deflated (an XML document each).
pub fn methods(rules: &Bound, entries: &[Entry], objects: &[(String, usize)], is_xml: &dyn Fn(&str) -> bool) -> crate::error::Res<Vec<bool>> {
    let mut deflated = vec![false; entries.len()];
    let mut total = 0u64;
    for (k, i) in objects {
        let e = &entries[*i];
        if e.us == 0 {
            continue;
        }
        let short: String = k.chars().take(200).collect();
        rules.check("zip_method", &mut rules::env([("key", text(&short)), ("method", num(e.method as f64)),
            ("same_size", flag(e.cs == e.us)), ("xml", flag(is_xml(k))), ("size", num(e.us as f64))]))?;
        if e.method == 8 {
            deflated[*i] = true;
            total = total.saturating_add(e.us);
        }
    }
    rules.check("zip_inflated", &mut rules::env([("total", num(total as f64))]))?;
    Ok(deflated)
}

/// A local header's data start (`e` updated), checked against the central directory's offset.
pub fn local_header(head: &[u8], e: &mut Entry, cd_offset: u64) -> crate::error::Res<()> {
    if &head[0..4] != LOCAL {
        return Err(Error::rejected("a zip entry has no local header where the central directory says"));
    }
    e.local = head[..30].to_vec();
    e.local_nn = uint(head, 26, 2, true);
    e.local_ne = uint(head, 28, 2, true);
    e.ds = e.lho + 30 + e.local_nn + e.local_ne;
    if e.ds.checked_add(e.cs).is_none_or(|x| x > cd_offset) {
        return Err(Error::rejected("a zip entry's data reaches beyond the entries"));
    }
    Ok(())
}

/// No two objects' local headers and data overlap.
pub fn disjoint(entries: &[Entry], read: &[usize]) -> crate::error::Res<()> {
    let mut v: Vec<&Entry> = read.iter().map(|&i| &entries[i]).collect();
    v.sort_by_key(|e| e.lho);
    let mut end = 0;
    for e in v {
        if e.lho < end {
            return Err(Error::rejected("two zip entries' local headers and data overlap"));
        }
        end = e.ds + e.cs;
    }
    Ok(())
}

/// A deflated entry's bytes: the raw deflate stream must end exactly at its compressed size
/// and give exactly its size, with its CRC-32.
pub fn inflate(data: &[u8], e: &Entry) -> crate::error::Res<Vec<u8>> {
    use miniz_oxide::inflate::stream::{InflateState, inflate as step};
    use miniz_oxide::{DataFormat, MZFlush, MZStatus};
    let mut st = InflateState::new_boxed(DataFormat::Raw);
    // a deflate stream gives at most 1032 bytes per byte of it (RFC 1951: a match of 258 bytes in
    // two bits), so the buffer is the entry's size and one byte, or that bound if it is smaller
    let most = e.us.min((data.len() as u64).saturating_mul(1032).saturating_add(258));
    let mut out = vec![0u8; usize::try_from(most).unwrap_or(usize::MAX - 1) + 1];
    let r = step(&mut st, data, &mut out, MZFlush::Finish);
    let bad = || Error::rejected("a zip entry's deflate stream does not end at its compressed size with its size");
    match r.status {
        Ok(MZStatus::StreamEnd) => {}
        Ok(_) => return Err(bad()),
        Err(e) => return Err(Error::rejected(format!("a zip entry's deflate stream is invalid: {e:?}"))),
    }
    if r.bytes_consumed != data.len() || r.bytes_written as u64 != e.us {
        return Err(bad());
    }
    out.truncate(r.bytes_written);
    if crc32(&out) != e.crc {
        return Err(Error::rejected("a zip entry's CRC-32 does not match its bytes"));
    }
    Ok(out)
}

/// The types of the zip structures' IR values, and the form of a deflated entry's data
/// (formats/safe/spec.md §6.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#63-the-source-metadata-node>).
pub const CD_TYPE: &str = "{signature:<u4,version_made:<u2,version_needed:<u2,flags:<u2,method:<u2,time:<u2,date:<u2,crc32:<u4,compressed_size:<u4,size:<u4,name_length:<u2,extra_length:<u2,comment_length:<u2,disk:<u2,internal:<u2,external:<u4,local_header_offset:<u4}";
pub const LOCAL_TYPE: &str = "{signature:<u4,version:<u2,flags:<u2,method:<u2,time:<u2,date:<u2,crc32:<u4,compressed_size:<u4,size:<u4,name_length:<u2,extra_length:<u2}";
pub const ZIP64_END_TYPE: &str = "{signature:<u4,size:<u8,version_made:<u2,version_needed:<u2,disk:<u4,cd_disk:<u4,entries_here:<u8,entries:<u8,cd_size:<u8,cd_offset:<u8}";
pub const ZIP64_LOCATOR_TYPE: &str = "{signature:<u4,cd_disk:<u4,record_offset:<u8,disks:<u4}";
pub const END_TYPE: &str = "{signature:<u4,disk:<u2,cd_disk:<u2,entries_here:<u2,entries:<u2,cd_size:<u4,cd_offset:<u4,comment_length:<u2}";
pub const DEFLATE_FORM: Form = Form::derived(Transform::Deflate);

/// The bytes of a zip file's end records and central directory, as read: the file's last bytes
/// (the EOCD record and its comment end them), the central directory, and for a ZIP64 file the
/// ZIP64 record's 56 bytes and its locator's 20.
pub struct Records<'a> {
    pub tail: &'a [u8],
    pub cd: &'a [u8],
    pub record: Option<&'a [u8]>,
    pub locator: Option<&'a [u8]>,
}

/// The IR elements of a zip file's central directory and end records, children of the root:
/// `central_directory` (a file header per entry, when it is not empty), `zip64_end` and
/// `zip64_locator` (ZIP64), `end` and `end_comment` (when not empty).
pub fn emit_records(ir: &mut Ir, size: u64, end: &End, entries: &[Entry], raw: &Records) -> crate::error::Res<()> {
    let tail_at = size - raw.tail.len() as u64;
    let at = |o: u64, n: u64| -> &[u8] { &raw.tail[(o - tail_at) as usize..(o - tail_at + n) as usize] };
    if end.cd_size > 0 {
        let cd = raw.cd;
        let c = ir.struct_(0, "central_directory", NO_INDEX, 0, Some((end.cd_offset, end.cd_size)))?;
        for (i, e) in entries.iter().enumerate() {
            let p = (e.at - end.cd_offset) as usize;
            let s = ir.struct_(c, "entries/", i as u64, 0, Some((e.at, 46 + e.nn + e.ne + e.nc)))?;
            ir.value(s, "header", NO_INDEX, CD_TYPE, 0, (e.at, 46), Some(&cd[p..p + 46]))?;
            let mut o = e.at + 46;
            for (name, n, ty) in [("name", e.nn, "ascii"), ("extra", e.ne, "bytes"), ("comment", e.nc, "ascii")] {
                if n > 0 {
                    let q = (o - end.cd_offset) as usize;
                    ir.value(s, name, NO_INDEX, &format!("{ty}[{n}]"), 0, (o, n), Some(&cd[q..q + n as usize]))?;
                }
                o += n;
            }
        }
    }
    if let (Some((loc, rec)), Some(record), Some(locator)) = (end.zip64, raw.record, raw.locator) {
        ir.value(0, "zip64_end", NO_INDEX, ZIP64_END_TYPE, 0, (rec, 56), Some(record))?;
        ir.value(0, "zip64_locator", NO_INDEX, ZIP64_LOCATOR_TYPE, 0, (loc, 20), Some(locator))?;
    }
    ir.value(0, "end", NO_INDEX, END_TYPE, 0, (end.eocd, 22), Some(at(end.eocd, 22)))?;
    if end.comment > 0 {
        ir.value(0, "end_comment", NO_INDEX, &format!("ascii[{}]", end.comment), 0, (end.eocd + 22, end.comment), Some(at(end.eocd + 22, end.comment)))?;
    }
    Ok(())
}

/// The IR struct `entries/<index>` of entry `e` (its local header read), a child of the root,
/// `[lho, ds + cs)`: its local header, name (its bytes `name`, when the parser holds them) and
/// extra field; its data is the caller's to add.
pub fn emit_local(ir: &mut Ir, index: u64, e: &Entry, name: Option<&[u8]>) -> crate::error::Res<u32> {
    let s = ir.struct_(0, "entries/", index, 0, Some((e.lho, e.ds + e.cs - e.lho)))?;
    ir.value(s, "local_header", NO_INDEX, LOCAL_TYPE, 0, (e.lho, 30), Some(&e.local))?;
    if e.local_nn > 0 {
        ir.value(s, "name", NO_INDEX, &format!("ascii[{}]", e.local_nn), 0, (e.lho + 30, e.local_nn), name)?;
    }
    if e.local_ne > 0 {
        ir.value(s, "extra", NO_INDEX, &format!("bytes[{}]", e.local_ne), 0, (e.lho + 30 + e.local_nn, e.local_ne), None)?;
    }
    Ok(s)
}

/// CRC-32 (ISO 3309, as zip uses it).
pub fn crc32(b: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, x) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *x = c;
        }
        t
    });
    let mut c = !0u32;
    for &x in b {
        c = t[((c ^ x as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}
