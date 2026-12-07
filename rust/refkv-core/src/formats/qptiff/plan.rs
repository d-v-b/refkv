//! refkv's plan of a QPTIFF image (formats/qptiff/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#4-the-image>): the decisions
//! of refkv's convention, made from the TIFF parser's description of the file and nothing else:
//! the channels and the levels by each IFD's QPI description, the data type and codecs, each IFD's
//! tiles or strips and their padding, the pixel size, the position and the channels' names and
//! colors. The plan is public data (`QptiffPlan`), which the projection
//! (`src/formats/qptiff/project.rs`) reads by field. It is made over TIFF's plan's `Src`
//! (`crate::project::tiff::plan`), with QPTIFF's tables and source model, by TIFF's plan's checks.

use crate::formats::qptiff::Qpi;
use crate::error::Error;
use crate::expr::V;
use crate::formats::tiff::description::Description;
use crate::project::tiff::plan::{done, jpeg_prefix, Coord, Fmt, Format, Geometry, Level, Src};
use crate::formats::tiff::{first_int, Got, Loaded, Stop, Vals};
use crate::rules::{self, flag, num};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

/// refkv's plan of a QPTIFF image (formats/qptiff/spec.md §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#4-the-image>).
#[derive(Clone, Debug, Serialize)]
pub struct QptiffPlan {
    #[serde(flatten)]
    pub format: Format,
    /// each channel image's QPI `Name` and `Color`
    pub channels: Vec<QptiffChannel>,
    pub axes: Vec<&'static str>,
    #[serde(flatten)]
    pub geometry: Geometry,
    /// the slide's ID, when not empty
    pub name: Option<String>,
    pub levels: Vec<Level>,
}

/// A QPTIFF channel image's QPI `Name` and `Color`.
#[derive(Clone, Debug, Serialize)]
pub struct QptiffChannel {
    pub name: Option<String>,
    pub color: Option<String>,
}

/// refkv's plan of the QPTIFF image a description describes: its levels, each with its channels'
/// tiles or strips and the IFDs that declare them, its axes, its data type's and codecs' fields,
/// its strips' pads, its scales, units and translation, and its channels' names and colors. An
/// error for an input the convention rejects, with the profile's message, or past a budget of the
/// caller's `limits` (those the parse kept, `crate::ir::Ir::limits`).
pub fn plan(description: &Description, limits: &crate::limits::Limits) -> crate::error::Res<QptiffPlan> {
    done(derive(&Src::of(description, Some(&crate::formats::qptiff::Refinement), rules::bound("qptiff", limits))?))
}

/// A QPTIFF level of the IFDs `ks` (one per channel), each checked (the `size`, `samples`,
/// `strips` and `level` roles): all the same size, tiling and format, IFD 0's format, and
/// smaller than the level before. A level in strips has the chunk width `w` and height
/// `min(RowsPerStrip, h)`.
fn level(s: &Src, index: usize, ks: &[usize], vals: &HashMap<usize, Vals>, f0: &Fmt, prev: Option<&Level>) -> Got<Level> {
    let mut first: Option<(u64, u64, bool, u64, u64)> = None;
    for &k in ks {
        let m = &vals[&k];
        s.check_size(k, m)?;
        let f = s.fmt(k, m)?;
        s.check_samples(k, m)?;
        let w = s.req(k, m, 256, None)?;
        let h = s.req(k, m, 257, None)?;
        let tiled = s.tiled(k);
        let (tw, th) = if tiled {
            (s.req(k, m, 322, None)?, s.req(k, m, 323, None)?)
        } else {
            s.check_strips(k, m)?;
            (w, s.req(k, m, 278, Some(u32::MAX as u64))?.min(h))
        };
        let this = (w, h, tiled, tw, th);
        let same = first.is_none_or(|x| x == this);
        let smaller = prev.is_none_or(|p| w < p.w && h < p.h);
        s.rules.check(
            "level",
            rules::env([
                ("offset", num(s.ifds[k].offset as f64)),
                ("level", num(index as f64)),
                ("previous", num(index.saturating_sub(1) as f64)),
                ("same", flag(same)),
                ("format", flag(f == *f0)),
                ("smaller", flag(smaller)),
            ]),
        )?;
        first.get_or_insert(this);
    }
    let (w, h, tiled, tw, th) = first.ok_or_else(|| Stop::Reject(Error::internal("an empty QPTIFF level")))?;
    Ok(Level::new(w, h, tw, th, ks.to_vec(), !tiled))
}

/// The QPTIFF layout: the channels (the FullResolution images at the start of the main
/// chain), the levels (the runs of ReducedResolution images), the data type and codecs,
/// each IFD's tiles or strips, the pixel size, the position and the channels' names and
/// colors, as facts for `src/formats/qptiff/project.rs`. Asks for the values not read yet.
fn derive(s: &Src) -> Got<QptiffPlan> {
    s.rules.check("images", rules::env([("ifds", num(s.chain.len() as f64))]))?;
    // every main-chain IFD's values but its tile and strip tables, and its description, in one batch
    let loaded = s.load(&s.chain, false, true)?;
    let mut vals: HashMap<usize, Vals> = s.chain.iter().copied().zip(loaded).collect();
    // each IFD's QPI description, as the parser read it
    let desc = |k: usize| -> Option<Qpi> { s.ifds[k].refined().and_then(|r| r.get::<Qpi>().ok()).cloned() };
    let kinds: Vec<Option<Qpi>> = s.chain.iter().map(|&k| desc(k)).collect();
    let is = |q: &Option<Qpi>, t: &str| q.as_ref().is_some_and(|q| q.is(t));
    let n = kinds.iter().take_while(|q| is(q, "FullResolution")).count();
    let later = kinds[n..].iter().any(|q| is(q, "FullResolution"));
    let i0 = s.chain[0];
    let m0 = vals[&i0].clone(); // kept while the tables are loaded below
    let m0 = &m0;
    let f0 = s.fmt(i0, m0)?;
    let (bits, spp, sample_format, planar, compression, predictor, photometric) = f0;
    s.rules.check(
        "baseline",
        rules::env([
            ("described", flag(kinds[0].is_some())),
            ("baseline", flag(n >= 1)),
            ("channels", num(n as f64)),
            ("later", flag(later)),
            ("spp", num(spp as f64)),
        ]),
    )?;
    s.rules.check(
        "predictor",
        rules::env([
            ("compression", num(compression as f64)),
            ("predictor", num(predictor as f64)),
            ("sample_format", num(sample_format as f64)),
        ]),
    )?;
    let reduced: Vec<usize> =
        s.chain.iter().copied().zip(&kinds).filter(|(_, q)| is(q, "ReducedResolution")).map(|(k, _)| k).collect();
    s.rules.check(
        "reduced",
        rules::env([
            ("channels", num(n as f64)),
            ("reduced", num(reduced.len() as f64)),
            ("remainder", num((reduced.len() % n) as f64)),
        ]),
    )?;
    let mut levels = vec![level(s, 0, &s.chain[..n], &vals, &f0, None)?];
    for (i, g) in reduced.chunks(n).enumerate() {
        let lv = level(s, i + 1, g, &vals, &f0, levels.last())?;
        levels.push(lv);
    }
    // data type and codecs (formats/qptiff/spec.md §4.1
    // <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#41-data-types-and-codecs>)
    let mut env = rules::env([
        ("bits", num(bits as f64)),
        ("sample_format", num(sample_format as f64)),
        ("spp", num(spp as f64)),
        ("planar", num(planar as f64)),
        ("compression", num(compression as f64)),
        ("photometric", photometric.map(|p| num(p as f64)).unwrap_or(V::Absent)),
    ]);
    s.rules.check("image", &mut env)?;
    // the tiles or strips of every IFD of every level: their tables, in one batch
    let used: Vec<usize> = levels.iter().flat_map(|l| l.ifds.iter().copied()).collect();
    for (k, m) in used.iter().copied().zip(s.load(&used, true, false)?) {
        let d = vals.get(&k).and_then(|old| old.get(&270).cloned());
        let mut m = m;
        if let Some(d) = d {
            m.insert(270, d);
        }
        vals.insert(k, m);
    }
    let contig = spp > 1 && planar == 1;
    let samples = if spp > 1 && !contig { spp } else { 1 };
    let jpeg = compression == 7;
    let mut prefixes = HashMap::new();
    for lv in &levels {
        let per: u128 = if lv.strips {
            lv.h.div_ceil(lv.th) as u128
        } else {
            lv.w.div_ceil(lv.tw) as u128 * lv.h.div_ceil(lv.th) as u128
        };
        for &k in &lv.ifds {
            let m = &vals[&k];
            let (ot, ct) = if lv.strips { (273, 279) } else { s.tile_tables(k) };
            let offsets = s.reqs(k, m, ot)?;
            let counts = s.reqs(k, m, ct)?;
            let (prefix, has_tables, tables_ok) = jpeg_prefix(m, jpeg, spp, photometric);
            s.rules.check(
                "plane",
                rules::env([
                    ("offset", num(s.ifds[k].offset as f64)),
                    ("jpeg", flag(jpeg)),
                    ("has_tables", flag(has_tables)),
                    ("tables_ok", flag(tables_ok)),
                    ("tiles", num(offsets.len() as f64)),
                    ("counts", num(counts.len() as f64)),
                    ("expected", num((samples as u128 * per) as f64)),
                ]),
            )?;
            if prefixes.contains_key(&k) {
                continue;
            }
            for (j, (&o, &c)) in offsets.iter().zip(&counts).enumerate() {
                if c == 0 {
                    continue;
                }
                let within = (o as u128 + c as u128) <= s.size as u128;
                s.rules.check(
                    "tile",
                    rules::env([
                        ("k", num(j as f64)),
                        ("offset", num(s.ifds[k].offset as f64)),
                        ("within", flag(within)),
                        ("count", num(c as f64)),
                        ("jpeg", flag(jpeg)),
                    ]),
                )?;
            }
            prefixes.insert(k, prefix);
        }
    }
    let keep = s.pad_strips(&mut levels, &vals, bits, spp, planar, compression)?;
    let levels: Vec<Level> = levels.into_iter().zip(keep).filter(|(_, k)| *k).map(|(l, _)| l).collect();
    // pixel size (the TIFF convention's resolution tags) and position (formats/qptiff/spec.md §4.3
    // <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#43-arrays>)
    let per_unit = s
        .rules
        .table("resolution_units")
        .get(first_int(m0, 296).unwrap_or(0).to_string())
        .and_then(|x| x.as_f64());
    let rational = |tag: u16| -> Option<(u64, u64)> {
        let Some(Loaded::Pairs(p)) = m0.get(&tag) else { return None };
        p.first().copied()
    };
    let physical = |tag: u16| -> Option<f64> {
        let pu = per_unit?;
        let (a, b) = rational(tag)?;
        if a == 0 || b == 0 {
            return None;
        }
        let pixel = pu / (a as f64 / b as f64);
        (pixel < 25.4).then_some(pixel)
    };
    let (px, py) = (physical(282), physical(283));
    let has_c = n > 1 || spp > 1;
    let axes: Vec<&'static str> = if has_c { vec!["c", "y", "x"] } else { vec!["y", "x"] };
    let mut units = BTreeMap::new();
    for (a, p) in [("x", px), ("y", py)] {
        if p.is_some() {
            units.insert(a.to_string(), "micrometer".to_string());
        }
    }
    let (w0, h0) = (levels[0].w, levels[0].h);
    let scales: Vec<Vec<Coord>> = levels
        .iter()
        .map(|lv| {
            let sy = Coord::Float(py.unwrap_or(1.0) * (h0 as f64 / lv.h as f64));
            let sx = Coord::Float(px.unwrap_or(1.0) * (w0 as f64 / lv.w as f64));
            if has_c { vec![Coord::Int(1), sy, sx] } else { vec![sy, sx] }
        })
        .collect();
    let mut translation = None;
    if let (Some(_), Some(_), Some(pu)) = (px, py, per_unit) {
        let position = |tag: u16| -> Option<f64> {
            let (a, b) = rational(tag)?;
            (b != 0).then(|| a as f64 / b as f64 * pu)
        };
        if let (Some(x), Some(y)) = (position(286), position(287)) {
            s.rules.check("translation", rules::env([("x", num(x)), ("y", num(y))]))?;
            let (y, x) = (Coord::Float(y), Coord::Float(x));
            translation = Some(if has_c { vec![Coord::Int(0), y, x] } else { vec![y, x] });
        }
    }
    let channels: Vec<QptiffChannel> = kinds[..n]
        .iter()
        .map(|q| {
            let q = q.as_ref().expect("a channel is a described FullResolution image");
            QptiffChannel { name: q.name.clone(), color: q.color.clone() }
        })
        .collect();
    let name = kinds[0].as_ref().and_then(|q| q.slide_id.clone()).filter(|s| !s.is_empty());
    let _ = prefixes;
    let mut levels = levels;
    for lv in &mut levels {
        lv.planes = lv.ifds.iter().map(|&k| s.units_of(k, lv.strips)).collect();
        lv.declared_by = lv.ifds.iter().map(|&k| Some(s.ifds[k].el)).collect();
    }
    Ok(QptiffPlan {
        format: Format { little: s.le, bigtiff: s.big, ifds: s.chain.len(), bits, spp, sample_format, planar, compression, predictor, photometric },
        channels,
        axes,
        geometry: Geometry { units, scales, translation },
        name,
        levels,
    })
}
