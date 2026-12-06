//! The ND2 profile's description of a file (formats/nd2/spec.md §7.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#75-the-description>): the members
//! of the three chunks the convention reads as the schema (`src/formats/nd2/schema.json`) read
//! them, the loops as its flattening gave them, and the chunks the IR holds decoded for the source
//! metadata. refkv's plan (`plan.rs`) and projection (`project.rs`) read it. Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use crate::error::{Error, Res};
use crate::expr::V;
use crate::formats::nd2::schema;
use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};

/// The description: the image attributes, the loops, the picture metadata (null where the file
/// has none) and the decoded chunks.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub attributes: Attributes,
    pub loops: Vec<Loop>,
    pub picture: Option<Picture>,
    pub chunks: Vec<Chunk>,
}

impl crate::parsed::Description for Description {}

/// `SLxImageAttributes`'s members the schema reads, in its order.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attributes {
    pub ui_width: u64,
    pub ui_height: u64,
    pub ui_width_bytes: u64,
    pub ui_comp: u64,
    pub ui_bpc_in_memory: u64,
    pub ui_bpc_significant: f64,
    pub e_compression: u64,
    pub ui_tile_width: u64,
    pub ui_tile_height: u64,
}

/// The picture metadata's members the schema reads, in its order: each at its default where the
/// file has none, the calibration and the stage position null where absent.
#[derive(Clone, Debug, Serialize)]
pub struct Picture {
    #[serde(rename = "bCalibrated")]
    pub calibrated: bool,
    #[serde(rename = "dCalibration")]
    pub calibration: Option<f64>,
    #[serde(rename = "dAspect")]
    pub aspect: f64,
    #[serde(rename = "dStgLgCT11")]
    pub ct11: f64,
    #[serde(rename = "dStgLgCT12")]
    pub ct12: f64,
    #[serde(rename = "dStgLgCT21")]
    pub ct21: f64,
    #[serde(rename = "dStgLgCT22")]
    pub ct22: f64,
    #[serde(rename = "dXPos")]
    pub x_pos: Option<f64>,
    #[serde(rename = "dYPos")]
    pub y_pos: Option<f64>,
    #[serde(rename = "sPicturePlanes")]
    pub planes: Planes,
}

/// `sPicturePlanes`: its count and its planes `a0` to `a<uiCount - 1>`, both absent where the
/// file has no `sPicturePlanes` (its default, `{}`).
#[derive(Clone, Debug, Serialize)]
pub struct Planes {
    #[serde(rename = "uiCount", skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(rename = "sPlaneNew", skip_serializing_if = "Option::is_none")]
    pub planes: Option<IndexedPlanes>,
}

/// `sPlaneNew`'s planes, each by its index's digits (its member `a<digits>`), in the file's order:
/// a member named twice is the last one's, at the first one's place, as a JSON object's member is.
/// Each is found by its digits in constant time: a file may hold as many planes as its records.
#[derive(Clone, Debug, Default)]
pub struct IndexedPlanes {
    planes: Vec<(String, Plane)>,
    at: std::collections::HashMap<String, usize>,
}

impl IndexedPlanes {
    /// The planes `planes` (digits, plane) give, in their order.
    pub fn of(planes: impl IntoIterator<Item = (String, Plane)>) -> IndexedPlanes {
        let mut out = IndexedPlanes::default();
        for (digits, p) in planes {
            match out.at.get(&digits) {
                Some(&k) => out.planes[k].1 = p,
                None => {
                    out.at.insert(digits.clone(), out.planes.len());
                    out.planes.push((digits, p));
                }
            }
        }
        out
    }

    /// Plane `i`, if the file has it.
    pub fn get(&self, i: u64) -> Option<&Plane> {
        self.at.get(&i.to_string()).map(|&k| &self.planes[k].1)
    }
}

impl Serialize for IndexedPlanes {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(self.planes.len()))?;
        for (digits, p) in &self.planes {
            m.serialize_entry(&format!("a{digits}"), p)?;
        }
        m.end()
    }
}

/// A picture plane: its description, color (ABGR) and component count.
#[derive(Clone, Debug, Serialize)]
pub struct Plane {
    #[serde(rename = "sDescription")]
    pub description: String,
    #[serde(rename = "uiColor")]
    pub color: u64,
    #[serde(rename = "uiCompCount")]
    pub components: u64,
}

/// A loop as the description writes it: its kind, count and depth, and what its kind has.
#[derive(Clone, Debug, Serialize)]
pub struct Loop {
    pub kind: String,
    pub count: u64,
    pub depth: u32,
    #[serde(flatten)]
    pub along: Along,
}

/// What a loop has by its kind: a time loop's period (ms), a z loop's step (µm) and whether
/// `dZStep` is negative, any other loop's stage positions, each `[x, y]`, a coordinate absent
/// null. A value that is not finite is null.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Along {
    Time { period: f64 },
    Z { step: f64, flip: bool },
    Stage { stage: Vec<(Option<f64>, Option<f64>)> },
}

/// A chunk the IR holds decoded for the source metadata: its name, the element of its decoded
/// data, and its records and byte-array bytes (a lower bound of its JSON's size).
#[derive(Clone, Debug, Serialize)]
pub struct Chunk {
    #[serde(serialize_with = "name_text")]
    pub name: Vec<u8>,
    pub element: u32,
    pub records: u64,
}

/// A chunk's name as the description writes it: UTF-8, or each byte a Latin-1 character.
fn name_text<S: Serializer>(name: &[u8], s: S) -> Result<S::Ok, S::Error> {
    crate::infra::text::text_json(name).serialize(s)
}

/// A value of a member the schema checked to be present and a number.
fn number(v: &V, what: &str) -> Res<f64> {
    v.num().ok_or_else(|| Error::internal(format!("{what} is not a number")))
}

/// A value of a member the schema checked to be absent or a number.
fn maybe(v: &V) -> Option<f64> {
    match v {
        V::Num(_) | V::Int(_) => v.num(),
        _ => None,
    }
}

/// A member of the schema's reading of an object.
fn member<'a>(o: &'a V, name: &str) -> &'a V {
    static ABSENT: V = V::Absent;
    match o {
        V::Obj(m) => m.iter().find(|(n, _)| n == name).map_or(&ABSENT, |(_, v)| v),
        _ => &ABSENT,
    }
}

impl Attributes {
    /// The attributes of the schema's reading of `SLxImageAttributes`.
    pub fn of(v: &V) -> Res<Attributes> {
        let int = |k: &str| number(member(v, k), k).map(|x| x as u64);
        Ok(Attributes {
            ui_width: int("uiWidth")?,
            ui_height: int("uiHeight")?,
            ui_width_bytes: int("uiWidthBytes")?,
            ui_comp: int("uiComp")?,
            ui_bpc_in_memory: int("uiBpcInMemory")?,
            ui_bpc_significant: number(member(v, "uiBpcSignificant"), "uiBpcSignificant")?,
            e_compression: int("eCompression")?,
            ui_tile_width: int("uiTileWidth")?,
            ui_tile_height: int("uiTileHeight")?,
        })
    }
}

impl Picture {
    /// The picture metadata of the schema's reading of `SLxPictureMetadata`.
    pub fn of(v: &V) -> Res<Picture> {
        let num = |k: &str| number(member(v, k), k);
        let calibrated = match member(v, "bCalibrated") {
            V::Bool(b) => *b,
            _ => return Err(Error::internal("bCalibrated is not a flag")),
        };
        Ok(Picture {
            calibrated,
            calibration: maybe(member(v, "dCalibration")),
            aspect: num("dAspect")?,
            ct11: num("dStgLgCT11")?,
            ct12: num("dStgLgCT12")?,
            ct21: num("dStgLgCT21")?,
            ct22: num("dStgLgCT22")?,
            x_pos: maybe(member(v, "dXPos")),
            y_pos: maybe(member(v, "dYPos")),
            planes: Planes::of(member(v, "sPicturePlanes"))?,
        })
    }
}

impl Planes {
    /// The schema's reading of `sPicturePlanes`: its count and planes, or neither (its default).
    fn of(v: &V) -> Res<Planes> {
        let count = match member(v, "uiCount") {
            V::Absent => None,
            c => Some(number(c, "uiCount")? as u64),
        };
        let planes = match member(v, "sPlaneNew") {
            V::Obj(m) => {
                let planes = m.iter().map(|(digits, p)| Ok((digits.clone(), Plane::of(p)?))).collect::<Res<Vec<_>>>()?;
                Some(IndexedPlanes::of(planes))
            }
            V::Absent => None,
            _ => return Err(Error::internal("sPlaneNew is not an object")),
        };
        Ok(Planes { count, planes })
    }
}

impl Plane {
    fn of(v: &V) -> Res<Plane> {
        let description = match member(v, "sDescription") {
            V::Str(s) => s.clone(),
            _ => return Err(Error::internal("sDescription is not a string")),
        };
        Ok(Plane {
            description,
            color: number(member(v, "uiColor"), "uiColor")? as u64,
            components: number(member(v, "uiCompCount"), "uiCompCount")? as u64,
        })
    }
}

/// A value as the description writes it: null where it is not finite.
fn finite(x: Option<f64>) -> Option<f64> {
    x.filter(|x| x.is_finite())
}

impl Loop {
    /// A loop of the schema's flattening.
    pub fn of(l: &schema::Loop) -> Loop {
        let along = match l.kind.as_str() {
            "t" => Along::Time { period: l.scale },
            "z" => Along::Z { step: l.scale, flip: l.flip },
            _ => Along::Stage { stage: l.stage.clone() },
        };
        Loop { kind: l.kind.clone(), count: l.count as u64, depth: l.depth, along }
    }

    /// The loop as the schema's expressions read it, of what the description writes: its count
    /// whole, a period or step that is not finite 0, and a stage coordinate that is not finite
    /// absent.
    pub fn schema(&self) -> schema::Loop {
        let (scale, flip, stage) = match &self.along {
            Along::Time { period } => (finite(Some(*period)).unwrap_or(0.0), false, Vec::new()),
            Along::Z { step, flip } => (finite(Some(*step)).unwrap_or(0.0), *flip, Vec::new()),
            Along::Stage { stage } => (0.0, false, stage.iter().map(|&(x, y)| (finite(x), finite(y))).collect()),
        };
        schema::Loop { kind: self.kind.clone(), count: self.count as f64, scale, depth: self.depth, flip, stage }
    }
}

#[cfg(test)]
mod tests {
    use super::{IndexedPlanes, Plane};

    fn plane(description: &str) -> Plane {
        Plane { description: description.into(), color: 0, components: 1 }
    }

    /// A member named twice is the last one's, at the first one's place; a plane is found by its
    /// index.
    #[test]
    fn planes_keep_the_first_place_and_the_last_value_of_a_member() {
        let planes = IndexedPlanes::of([("1", "a"), ("0", "b"), ("1", "c")].map(|(d, p)| (d.to_string(), plane(p))));
        let json = serde_json::to_value(&planes).unwrap();
        assert_eq!(json.as_object().unwrap().keys().collect::<Vec<_>>(), ["a1", "a0"]);
        assert_eq!(planes.get(1).map(|p| p.description.as_str()), Some("c"));
        assert_eq!(planes.get(0).map(|p| p.description.as_str()), Some("b"));
        assert!(planes.get(2).is_none());
    }
}
