//! A SAFE product's metadata (formats/safe/spec.md §2.2
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#22-the-product-metadata>–§2.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#25-band-files>): the product
//! metadata's image files, the tile geocoding, band names and resolutions. What the convention
//! makes of them is its projection's (`attributes.rs`).

use crate::error::Error;
use crate::infra::xmltree::{self, Element};
use crate::rules::{self, Bound, flag, num, text};
use crate::infra::text::is_strict_decimal;

/// The budget of how deep the metadata's elements nest (`safe.max_xml_depth`), a limit a caller may raise.
pub(crate) const XML_DEPTH: &str = "safe.max_xml_depth";
const WS: &[char] = &[' ', '\t', '\r', '\n'];
const GRANULE: &str = "General_Info/Product_Info/Product_Organisation/Granule_List/Granule";

/// (level, product root element, tile root element) of a product metadata key.
pub const LEVELS: [(&str, &str, &str, &str); 2] = [
    ("MTD_MSIL1C.xml", "L1C", "Level-1C_User_Product", "Level-1C_Tile_ID"),
    ("MTD_MSIL2A.xml", "L2A", "Level-2A_User_Product", "Level-2A_Tile_ID"),
];

/// The names of PSD 14.2 that stand for later ones (§2.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#21-objects>).
fn alias(name: &str) -> &str {
    match name {
        "Product_Info" => "L2A_Product_Info",
        "Product_Organisation" => "L2A_Product_Organisation",
        "IMAGE_FILE" => "IMAGE_FILE_2A",
        "PRODUCT_URI" => "PRODUCT_URI_2A",
        "Product_Image_Characteristics" => "L2A_Product_Image_Characteristics",
        "QUANTIFICATION_VALUES_LIST" => "L1C_L2A_Quantification_Values_List",
        "BOA_QUANTIFICATION_VALUE" => "L2A_BOA_QUANTIFICATION_VALUE",
        "AOT_QUANTIFICATION_VALUE" => "L2A_AOT_QUANTIFICATION_VALUE",
        "WVP_QUANTIFICATION_VALUE" => "L2A_WVP_QUANTIFICATION_VALUE",
        "Scene_Classification_List" => "L2A_Scene_Classification_List",
        "Scene_Classification_ID" => "L2A_Scene_Classification_ID",
        "SCENE_CLASSIFICATION_TEXT" => "L2A_SCENE_CLASSIFICATION_TEXT",
        "SCENE_CLASSIFICATION_INDEX" => "L2A_SCENE_CLASSIFICATION_INDEX",
        "TILE_ID" => "TILE_ID_2A",
        n => n,
    }
}

/// An element's local name: its name after the last `:`.
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// The children of `el` whose local name is `name`, or its PSD 14.2 alias.
pub fn kids<'a>(el: &'a Element, name: &str) -> Vec<&'a Element> {
    let a = alias(name);
    el.children.iter().filter(|c| {
        let l = local(&c.name);
        l == name || l == a
    }).collect()
}

/// The elements at the path `p` (local names separated by `/`) under `el`.
pub fn path<'a>(el: &'a Element, p: &str) -> Vec<&'a Element> {
    let mut found = vec![el];
    for name in p.split('/') {
        found = found.into_iter().flat_map(|e| kids(e, name)).collect();
    }
    found
}

/// An element's text, without leading and trailing whitespace; None when it has a child.
pub fn el_text(el: &Element) -> Option<String> {
    if !el.children.is_empty() {
        return None;
    }
    Some(el.text.concat().trim_matches(WS).to_string())
}

fn one<'a>(els: Vec<&'a Element>, what: &str) -> crate::error::Res<&'a Element> {
    if els.len() != 1 {
        return Err(Error::rejected(format!("{what}: {} elements where there must be one", els.len())));
    }
    Ok(els[0])
}

fn layout_text(el: &Element, what: &str) -> crate::error::Res<String> {
    el_text(el).ok_or_else(|| Error::rejected(format!("{what} has a child element")))
}

/// A decimal number's binary64 value, or None if `t` is not one.
fn decimal(t: &str) -> Option<f64> {
    if !is_strict_decimal(t) {
        return None;
    }
    t.parse::<f64>().ok()
}

fn is_positive(t: &str) -> bool {
    let b = t.as_bytes();
    !b.is_empty() && (b'1'..=b'9').contains(&b[0]) && b.iter().all(|c| c.is_ascii_digit())
}

/// A product's metadata document: UTF-8 and in the XML subset (§2.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#21-objects>), its elements
/// nesting at most as deep as the budget `safe.max_xml_depth`.
pub fn parse_document(rules: &Bound, data: &[u8], what: &str) -> crate::error::Res<Element> {
    if data.starts_with(b"\xef\xbb\xbf") {
        return Err(Error::rejected(format!("{what} starts with a byte order mark")));
    }
    let s = std::str::from_utf8(data).map_err(|_| Error::Rejected(format!("{what} is not UTF-8")))?;
    xmltree::parse_within(s, what, rules.limit("max_xml_depth") as u64, XML_DEPTH)
}

/// The key of a product's metadata and the level (§2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#22-the-product-metadata>):
/// index into [`LEVELS`].
pub fn product_level(rules: &Bound, has: &dyn Fn(&str) -> bool) -> crate::error::Res<usize> {
    let found: Vec<usize> = (0..2).filter(|&k| has(LEVELS[k].0)).collect();
    rules.check("product", &mut rules::env([("metadata", num(found.len() as f64)), ("manifest", flag(has("manifest.safe")))]))?;
    Ok(found[0])
}

pub struct Image {
    /// the image file F
    pub text: String,
    /// its band file, F.jp2
    pub key: String,
    pub basename: String,
}

/// The image files of the product metadata whose root is `root` (§2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#22-the-product-metadata>, §2.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#23-image-files>): the bands,
/// and the granule directory `<g>`.
pub fn images(rules: &Bound, root: &Element, level: usize, has: &dyn Fn(&str) -> bool) -> crate::error::Res<(Vec<Image>, String)> {
    let (key, _, root_name, _) = LEVELS[level];
    rules.check("root_element", &mut rules::env([("what", text(key)), ("found", text(local(&root.name))), ("expected", text(root_name))]))?;
    let files: Vec<&Element> = path(root, GRANULE).into_iter().flat_map(|g| kids(g, "IMAGE_FILE")).collect();
    if files.is_empty() {
        return Err(Error::rejected(format!("{key}: no granule has an IMAGE_FILE")));
    }
    let mut images = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut g: Option<String> = None;
    for el in files {
        let f = layout_text(el, &format!("{key}: an IMAGE_FILE"))?;
        let parts: Vec<&str> = f.split('/').collect();
        let short: String = f.chars().take(200).collect();
        let form = parts.len() >= 4 && parts[0] == "GRANULE" && !parts.contains(&"");
        let other = form && g.as_deref().is_some_and(|x| x != parts[1]);
        if form && g.is_none() {
            g = Some(parts[1].to_string());
        }
        let twice = !seen.insert(f.clone());
        let band = form && parts[2] == "IMG_DATA";
        let present = has(&format!("{f}.jp2"));
        rules.check("image_file", &mut rules::env([("what", text(key)), ("file", text(&short)), ("form", flag(form)),
            ("other_granule", flag(other)), ("twice", flag(twice)), ("band", flag(band)), ("present", flag(present))]))?;
        if band {
            images.push(Image { key: format!("{f}.jp2"), basename: parts[parts.len() - 1].to_string(), text: f });
        }
    }
    rules.check("bands", &mut rules::env([("what", text(key)), ("bands", num(images.len() as f64))]))?;
    Ok((images, g.unwrap_or_default()))
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Geocoding {
    pub code: String,
    /// (r, NROWS, NCOLS) in document order
    pub sizes: Vec<(u64, u64, u64)>,
    /// r -> (ULX, ULY, XDIM, YDIM)
    pub positions: Vec<(u64, [f64; 4])>,
    pub cs_name: Option<String>,
    pub cs_code: Option<String>,
}

fn u32_text(rules: &Bound, t: &str, what: &str) -> crate::error::Res<u64> {
    let ok = is_positive(t) && t.len() <= 10 && t.parse::<u64>().is_ok_and(|v| v <= 0xFFFF_FFFF);
    let short: String = t.chars().take(40).collect();
    rules.check("u32_text", &mut rules::env([("what", text(what)), ("t", text(&format!("{short:?}"))), ("ok", flag(ok))]))?;
    Ok(t.parse().unwrap())
}

/// The tile geocoding (§2.4 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#24-the-tile-geocoding>).
pub fn geocoding(rules: &Bound, tile: &Element) -> crate::error::Res<Geocoding> {
    let tg = one(path(tile, "Geometric_Info/Tile_Geocoding"), "MTD_TL.xml: Geometric_Info/Tile_Geocoding")?;
    let code = layout_text(one(kids(tg, "HORIZONTAL_CS_CODE"), "Tile_Geocoding/HORIZONTAL_CS_CODE")?, "HORIZONTAL_CS_CODE")?;
    let epsg = code.strip_prefix("EPSG:").is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()));
    let short: String = code.chars().take(40).collect();
    rules.check("cs_code", &mut rules::env([("code", text(&format!("{short:?}"))), ("epsg", flag(epsg))]))?;
    let size_els = kids(tg, "Size");
    if size_els.is_empty() {
        return Err(Error::rejected("Tile_Geocoding has no Size"));
    }
    let mut sizes: Vec<(u64, u64, u64)> = Vec::new();
    let mut texts: Vec<(u64, String)> = Vec::new();
    for el in size_els {
        let rt = el.attr("resolution").ok_or_else(|| Error::rejected("a Size has no resolution"))?;
        let r = u32_text(rules, rt, "a Size's resolution")?;
        if sizes.iter().any(|s| s.0 == r) {
            return Err(Error::rejected(format!("two Sizes have the resolution {r}")));
        }
        let rows = u32_text(rules, &layout_text(one(kids(el, "NROWS"), "Size/NROWS")?, "NROWS")?, "NROWS")?;
        let cols = u32_text(rules, &layout_text(one(kids(el, "NCOLS"), "Size/NCOLS")?, "NCOLS")?, "NCOLS")?;
        sizes.push((r, rows, cols));
        texts.push((r, rt.to_string()));
    }
    let geos = kids(tg, "Geoposition");
    let mut positions = Vec::new();
    for (r, rt) in &texts {
        let el = one(geos.iter().copied().filter(|g| g.attr("resolution") == Some(rt.as_str())).collect(), &format!("Geoposition of resolution {rt}"))?;
        let mut vals = [0f64; 4];
        for (k, name) in ["ULX", "ULY", "XDIM", "YDIM"].iter().enumerate() {
            let t = layout_text(one(kids(el, name), &format!("Geoposition/{name}"))?, name)?;
            let v = decimal(&t);
            let short: String = t.chars().take(40).collect();
            rules.check("geoposition", &mut rules::env([("name", text(name)), ("t", text(&format!("{short:?}"))),
                ("finite", flag(v.is_some_and(f64::is_finite)))]))?;
            vals[k] = v.unwrap();
        }
        rules.check("dims", &mut rules::env([("xdim", num(vals[2])), ("ydim", num(vals[3]))]))?;
        positions.push((*r, vals));
    }
    let string = |n: &str| -> Option<String> {
        let k = kids(tg, n);
        if k.len() == 1 { el_text(k[0]) } else { None }
    };
    Ok(Geocoding { code, sizes, positions, cs_name: string("HORIZONTAL_CS_NAME"), cs_code: string("HORIZONTAL_CS_CODE") })
}

/// A band file's band name (§2.5 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#25-band-files>),
/// and whether it is ASCII letters and digits.
pub fn band_name(basename: &str, r: u64) -> (String, bool) {
    let suffix = format!("_{r}m");
    let b = basename.strip_suffix(&suffix).unwrap_or(basename);
    let name = b.rsplit('_').next().unwrap_or(b);
    (name.to_string(), !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_names() {
        assert_eq!(band_name("T32TNS_20240103T101329_B02_20m", 20), ("B02".into(), true));
        assert_eq!(band_name("T32TNS_20240103T101329_B02", 10), ("B02".into(), true));
        assert_eq!(band_name("T32TNS_B-2", 10).1, false);
    }
}
