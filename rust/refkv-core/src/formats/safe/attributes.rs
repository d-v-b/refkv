//! The attributes refkv's SAFE convention writes from a product's metadata: the source metadata
//! it copies from the XML (formats/safe/spec.md §6.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#61-values>–§6.3
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#63-the-source-metadata-node>)
//! and its GeoZarr grids (§5 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#5-georeferencing-geozarr>).

use crate::formats::safe::product::{el_text, kids, path, Geocoding};
use crate::infra::text::is_strict_decimal;
use crate::infra::xmltree::Element;
use serde_json::{Map, Value as J, json};

const MAX_RECORDS: usize = 64;

// ---- the GeoZarr attributes (§5 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#5-georeferencing-geozarr>)

pub fn multiscales_cmo() -> J {
    json!({"uuid": "d35379db-88df-4056-af3a-620245f8e347",
           "schema_url": "https://raw.githubusercontent.com/zarr-conventions/multiscales/refs/tags/v0.1/schema.json",
           "spec_url": "https://github.com/zarr-conventions/multiscales/blob/v0.1/README.md",
           "name": "multiscales", "description": "Multiscale layout of zarr datasets"})
}

/// `proj:wkt2` for a WGS 84 / UTM zone's CRS code (§5.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#52-resolution-groups>), else None.
pub fn wkt2(code: &str) -> Option<String> {
    let d = code.strip_prefix("EPSG:")?;
    if d.len() != 5 || !d.bytes().all(|c| c.is_ascii_digit()) || d.starts_with('0') {
        return None;
    }
    let c: i64 = d.parse().ok()?;
    let (z, h) = if (32601..=32660).contains(&c) {
        (c - 32600, "N")
    } else if (32701..=32760).contains(&c) {
        (c - 32700, "S")
    } else {
        return None;
    };
    let deg = r#"ANGLEUNIT["degree",0.0174532925199433]"#;
    let m = r#"LENGTHUNIT["metre",1]"#;
    let lon = 6 * z - 183;
    let fn_ = if h == "N" { 0 } else { 10000000 };
    Some(format!(
        concat!(
            r#"PROJCRS["WGS 84 / UTM zone {z}{h}",BASEGEOGCRS["WGS 84",ENSEMBLE["World Geodetic System 1984 ensemble","#,
            r#"MEMBER["World Geodetic System 1984 (Transit)"],MEMBER["World Geodetic System 1984 (G730)"],"#,
            r#"MEMBER["World Geodetic System 1984 (G873)"],MEMBER["World Geodetic System 1984 (G1150)"],"#,
            r#"MEMBER["World Geodetic System 1984 (G1674)"],MEMBER["World Geodetic System 1984 (G1762)"],"#,
            r#"MEMBER["World Geodetic System 1984 (G2139)"],MEMBER["World Geodetic System 1984 (G2296)"],"#,
            r#"ELLIPSOID["WGS 84",6378137,298.257223563,{m}],ENSEMBLEACCURACY[2.0]],"#,
            r#"PRIMEM["Greenwich",0,{deg}],ID["EPSG",4326]],"#,
            r#"CONVERSION["UTM zone {z}{h}",METHOD["Transverse Mercator",ID["EPSG",9807]],"#,
            r#"PARAMETER["Latitude of natural origin",0,{deg},ID["EPSG",8801]],"#,
            r#"PARAMETER["Longitude of natural origin",{lon},{deg},ID["EPSG",8802]],"#,
            r#"PARAMETER["Scale factor at natural origin",0.9996,SCALEUNIT["unity",1],ID["EPSG",8805]],"#,
            r#"PARAMETER["False easting",500000,{m},ID["EPSG",8806]],"#,
            r#"PARAMETER["False northing",{fn_},{m},ID["EPSG",8807]]],"#,
            r#"CS[Cartesian,2],AXIS["(E)",east,ORDER[1],{m}],"#,
            r#"AXIS["(N)",north,ORDER[2],{m}],ID["EPSG",{c}]]"#
        ),
        z = z, h = h, m = m, deg = deg, lon = lon, fn_ = fn_, c = c
    ))
}

// ---- values (§6.1 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#61-values>)

fn float_json(v: f64) -> J {
    if v.is_nan() {
        return json!("NaN");
    }
    if v.is_infinite() {
        return json!(if v > 0.0 { "Infinity" } else { "-Infinity" });
    }
    json!(v)
}

/// A text as a value: a decimal number as a JSON number (an integer exact, from -2^63 to
/// 2^64 - 1), else the string.
pub fn typed(t: &str) -> J {
    if !is_strict_decimal(t) {
        return json!(t);
    }
    if t.contains(['.', 'e', 'E']) {
        return float_json(t.parse::<f64>().unwrap());
    }
    // the manifests' integers are of 64 bits at most: one outside is text
    crate::infra::number::int_text(t, i64::MIN as i128, u64::MAX as i128).unwrap_or_else(|| json!(t))
}

/// The value of the one element of `els`, or None (absent).
fn value(els: &[&Element]) -> Option<J> {
    if els.len() != 1 {
        return None;
    }
    el_text(els[0]).map(|t| typed(&t))
}

fn string(els: &[&Element]) -> Option<J> {
    if els.len() != 1 {
        return None;
    }
    el_text(els[0]).map(J::String)
}

/// A measure: {"value", "unit"} when the element has a unit, else its value.
fn measure(els: &[&Element]) -> Option<J> {
    let v = value(els)?;
    Some(match els[0].attr("unit") {
        Some(u) => json!({"value": v, "unit": u}),
        None => v,
    })
}

/// An index attribute read as an integer: one to nine digits.
fn index(t: Option<&str>) -> Option<u64> {
    let t = t?;
    (!t.is_empty() && t.len() <= 9 && t.bytes().all(|c| c.is_ascii_digit())).then(|| t.parse().unwrap())
}

fn by_index<'a>(els: Vec<&'a Element>, name: &str, i: u64) -> Vec<&'a Element> {
    els.into_iter().filter(|e| index(e.attr(name)) == Some(i)).collect()
}

fn put(out: &mut Map<String, J>, key: &str, v: Option<J>) {
    match v {
        Some(J::Object(m)) if m.is_empty() => {}
        Some(J::Array(a)) if a.is_empty() => {}
        Some(v) => {
            out.insert(key.to_string(), v);
        }
        None => {}
    }
}

/// One record per element, or None (absent) past 64.
fn records(els: &[&Element], names: &[&str]) -> Option<J> {
    if els.len() > MAX_RECORDS {
        return None;
    }
    Some(J::Array(els.iter().map(|el| {
        let mut rec = Map::new();
        for n in names {
            put(&mut rec, n, value(&kids(el, n)));
        }
        J::Object(rec)
    }).collect()))
}

fn characteristics(metadata: &Element) -> Option<&Element> {
    let found = path(metadata, "General_Info/Product_Image_Characteristics");
    (found.len() == 1).then(|| found[0])
}

/// A band array's source metadata (§6.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#62-band-arrays>).
pub fn band_metadata(metadata: &Element, l2a: bool, image_text: &str, name: &str, siz_b64: &str) -> J {
    let mut s = Map::new();
    s.insert("IMAGE_FILE".into(), json!(image_text));
    let x = characteristics(metadata);
    let nb = name.as_bytes();
    let pb = if nb.len() == 3 && nb[0] == b'B' && nb[1].is_ascii_digit() && nb[2].is_ascii_digit() {
        Some(if nb[1] == b'0' { format!("B{}", nb[2] as char) } else { name.to_string() })
    } else if name == "B8A" {
        Some("B8A".to_string())
    } else {
        None
    };
    if let (Some(x), Some(pb)) = (x, pb.as_deref()) {
        let infos: Vec<&Element> = path(x, "Spectral_Information_List/Spectral_Information").into_iter()
            .filter(|e| e.attr("physicalBand") == Some(pb) && index(e.attr("bandId")).is_some()).collect();
        if infos.len() == 1 {
            let info = infos[0];
            let i = index(info.attr("bandId")).unwrap();
            s.insert("bandId".into(), json!(i));
            s.insert("physicalBand".into(), json!(pb));
            put(&mut s, "RESOLUTION", value(&kids(info, "RESOLUTION")));
            let wl = kids(info, "Wavelength");
            if wl.len() == 1 {
                let mut w = Map::new();
                for n in ["MIN", "MAX", "CENTRAL"] {
                    put(&mut w, n, measure(&kids(wl[0], n)));
                }
                put(&mut s, "Wavelength", Some(J::Object(w)));
            }
            put(&mut s, "PHYSICAL_GAINS", value(&by_index(kids(x, "PHYSICAL_GAINS"), "bandId", i)));
            put(&mut s, "SOLAR_IRRADIANCE", measure(&by_index(path(x, "Reflectance_Conversion/Solar_Irradiance_List/SOLAR_IRRADIANCE"), "bandId", i)));
            if l2a {
                put(&mut s, "BOA_QUANTIFICATION_VALUE", measure(&path(x, "QUANTIFICATION_VALUES_LIST/BOA_QUANTIFICATION_VALUE")));
                put(&mut s, "BOA_ADD_OFFSET", value(&by_index(path(x, "BOA_ADD_OFFSET_VALUES_LIST/BOA_ADD_OFFSET"), "band_id", i)));
            } else {
                put(&mut s, "QUANTIFICATION_VALUE", measure(&kids(x, "QUANTIFICATION_VALUE")));
                put(&mut s, "RADIO_ADD_OFFSET", value(&by_index(path(x, "Radiometric_Offset_List/RADIO_ADD_OFFSET"), "band_id", i)));
            }
        }
    }
    if let (Some(x), true) = (x, l2a) {
        if name == "AOT" || name == "WVP" {
            put(&mut s, &format!("{name}_QUANTIFICATION_VALUE"), measure(&path(x, &format!("QUANTIFICATION_VALUES_LIST/{name}_QUANTIFICATION_VALUE"))));
        } else if name == "SCL" {
            put(&mut s, "Scene_Classification_List", records(&path(x, "Scene_Classification_List/Scene_Classification_ID"),
                &["SCENE_CLASSIFICATION_TEXT", "SCENE_CLASSIFICATION_INDEX"]));
        }
    }
    s.insert("siz".into(), json!(siz_b64));
    J::Object(s)
}

/// The root's source metadata (§6.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#63-the-source-metadata-node>).
pub fn root_metadata(metadata: &Element, tile: &Element, geo: &Geocoding) -> J {
    let mut s = Map::new();
    let info = path(metadata, "General_Info/Product_Info");
    for n in ["PRODUCT_URI", "PROCESSING_LEVEL", "PRODUCT_TYPE", "PROCESSING_BASELINE"] {
        let els: Vec<&Element> = info.iter().flat_map(|e| kids(e, n)).collect();
        put(&mut s, n, string(&els));
    }
    if let Some(x) = characteristics(metadata) {
        put(&mut s, "Special_Values", records(&kids(x, "Special_Values"), &["SPECIAL_VALUE_TEXT", "SPECIAL_VALUE_INDEX"]));
        put(&mut s, "U", value(&path(x, "Reflectance_Conversion/U")));
    }
    for n in ["TILE_ID", "SENSING_TIME"] {
        put(&mut s, n, string(&path(tile, &format!("General_Info/{n}"))));
    }
    put(&mut s, "HORIZONTAL_CS_NAME", geo.cs_name.clone().map(J::String));
    put(&mut s, "HORIZONTAL_CS_CODE", geo.cs_code.clone().map(J::String));
    J::Object(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        for (t, want) in [("12", json!(12)), ("-0", json!(0)), ("+007", json!(7)), ("1.5", json!(1.5)), ("2E3", json!(2000.0)),
                          ("9007199254740992", json!(9007199254740992u64)), ("-12345678901234567", json!(-12345678901234567i64)),
                          ("18446744073709551615", json!(u64::MAX)), ("-9223372036854775808", json!(i64::MIN)),
                          ("1e999", json!("Infinity")), ("x", json!("x")), ("1.", json!("1.")), ("05.10", json!(5.1))] {
            assert_eq!(typed(t), want, "{t}");
        }
    }

    /// An integer outside -2^63 to 2^64 - 1, wider than the manifests' integers, is its text.
    #[test]
    fn an_integer_past_64_bits_is_its_text() {
        for t in ["18446744073709551616", "-9223372036854775809", "-00012345678901234567890"] {
            assert_eq!(typed(t), json!(t), "{t}");
        }
    }

    #[test]
    fn wkt2_of_utm_zones() {
        assert!(wkt2("EPSG:32632").unwrap().starts_with(r#"PROJCRS["WGS 84 / UTM zone 32N""#));
        assert!(wkt2("EPSG:32756").unwrap().contains(r#"PARAMETER["False northing",10000000,"#));
        assert!(wkt2("EPSG:32601").unwrap().contains(r#"PARAMETER["Longitude of natural origin",-177,"#));
        assert_eq!(wkt2("EPSG:4326"), None);
        assert_eq!(wkt2("EPSG:032632"), None);
    }
}
