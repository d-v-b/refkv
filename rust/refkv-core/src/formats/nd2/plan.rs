//! refkv's plan of an ND2 file (formats/nd2/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#4-the-image>): the decisions of
//! refkv's convention, made from the parser's description (§7.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#75-the-description>) alone, by the
//! schema's own derived quantities (`src/formats/nd2/schema.json`'s `derive`). The parser checked the file with
//! the same quantities; refkv's convention checks what only its output needs (the schema's
//! `convention_constraints`, [`admit`]) before it plans.

use crate::error::Error;

use crate::expr::V;
use crate::formats::nd2::description::{Description, Plane, Planes};
use crate::formats::nd2::schema::{self, Loop};

/// A loop of the plan: its kind, count and whether its index runs backward (a z loop whose
/// `dZStep` is negative).
pub struct PlanLoop {
    pub kind: String,
    pub count: u64,
    pub flip: bool,
}

/// refkv's decisions of an ND2 file.
pub struct Plan {
    pub width: u64,
    pub height: u64,
    pub width_bytes: u64,
    /// a row's samples' bytes, `R`
    pub row: u64,
    pub components: u64,
    pub bits: u64,
    /// `uiBpcSignificant`, which bounds the window
    pub significant: f64,
    pub compressed: bool,
    pub data_type: &'static str,
    pub loops: Vec<PlanLoop>,
    pub positions: u64,
    /// the frames the loops count, `N` (None where it is not a finite number)
    pub frames: Option<f64>,
    pub calibrated: bool,
    /// whether the time loop has a positive period and the z loop a positive step: whether their
    /// axes have a scale and a unit (§4.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#43-output>)
    pub timed: bool,
    pub stepped: bool,
    /// the scales along `x`, `y`, `z` and `t` (s), each 1 where the convention gives none (None
    /// where the schema's quantity is not a number)
    pub scales: [Option<f64>; 4],
    /// each position's `(x, y)` translation, or empty for none
    pub translations: Vec<(f64, f64)>,
    /// the channels' labels and colors (§4.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#42-channels>)
    pub labels: Vec<String>,
    pub colors: Vec<String>,
}

/// An object's members as the schema's values: the schema's expressions read the description's
/// members by the names its JSON gives them.
fn members<T: serde::Serialize>(v: &T) -> crate::error::Res<Vec<(String, V)>> {
    let j = serde_json::to_value(v).map_err(Error::internal)?;
    Ok(j.as_object().into_iter().flatten().map(|(k, x)| (k.clone(), V::from_json(x))).collect())
}

/// The schema's environment of a description, its derived quantities with it, and its loops as the
/// schema reads them, once refkv's convention admits it ([`admit`]).
fn checked(description: &Description, limits: &crate::limits::Limits) -> crate::error::Res<(crate::expr::Env, Vec<Loop>)> {
    let loops: Vec<Loop> = description.loops.iter().map(|l| l.schema()).collect();
    let picture = match &description.picture {
        None => schema::picture_defaults()?,
        Some(p) => members(p)?,
    };
    let mut env = schema::env(&members(&description.attributes)?);
    env.extend(picture);
    schema::loop_env(&mut env, &loops);
    schema::derive(&mut env)?;
    let (_, finite) = schema::translations(&env, &loops);
    env.insert("finite_translations".into(), V::Bool(finite));
    schema::convention_check(&env, &crate::rules::bound("nd2", limits))?;
    Ok((env, loops))
}

/// Refuses a file refkv's output cannot hold, whose parse the IR describes (formats/nd2/spec.md
/// §7.2 <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#72-rejection>): more than
/// `nd2.components` components, or two loops of one kind, which OME-NGFF's axes cannot hold; more
/// than `nd2.positions` positions or `nd2.position_channels` positions × components, whose images'
/// documents and channels the output holds, each a budget the caller's `limits` (those the parse
/// kept, `crate::ir::Ir::limits`) raise; or a scale or stage translation that is not finite, which
/// its coordinate transformations cannot hold.
pub fn admit(description: &Description, limits: &crate::limits::Limits) -> crate::error::Res<()> {
    checked(description, limits).map(drop)
}

/// refkv's plan of the file the description describes, under the caller's `limits`, once it
/// admits it ([`admit`]).
pub fn plan(description: &Description, limits: &crate::limits::Limits) -> crate::error::Res<Plan> {
    let (env, loops) = checked(description, limits)?;
    let get = |k: &str| env.get(k).and_then(|v| v.num());
    let num = |k: &str| get(k).unwrap_or(0.0);
    let bits = num("uiBpcInMemory") as u64;
    let data_type = match bits {
        8 => "uint8",
        16 => "uint16",
        32 => "float32",
        b => return Err(Error::internal(format!("{b} bits"))),
    };
    let components = num("uiComp") as u64;
    let (translations, _) = schema::translations(&env, &loops);
    let (labels, colors) = channels(description.picture.as_ref().map(|p| &p.planes), components);
    Ok(Plan {
        width: num("uiWidth") as u64,
        height: num("uiHeight") as u64,
        width_bytes: num("uiWidthBytes") as u64,
        row: num("R") as u64,
        components,
        bits,
        significant: num("uiBpcSignificant"),
        compressed: env.get("compressed").is_some_and(|v| v.truthy()),
        data_type,
        loops: loops.iter().map(|l| PlanLoop { kind: l.kind.clone(), count: l.count as u64, flip: l.flip }).collect(),
        positions: num("P") as u64,
        frames: get("N").filter(|x| x.is_finite()),
        calibrated: env.get("calibrated").is_some_and(|v| v.truthy()),
        timed: get("t_scale").is_some_and(|x| x > 0.0),
        stepped: get("z_scale").is_some_and(|x| x > 0.0),
        scales: [get("scale_x"), get("scale_y"), get("scale_z"), get("scale_t")],
        translations: translations.unwrap_or_default(),
        labels,
        colors,
    })
}

/// Labels and colors (formats/nd2/spec.md §4.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#42-channels>): each plane's, where
/// the planes are `a0` to `a<uiCount - 1>`, each of one or three components, together the image's;
/// else `C<k>` in white.
fn channels(planes: Option<&Planes>, comp: u64) -> (Vec<String>, Vec<String>) {
    let count = planes.and_then(|p| p.count).unwrap_or(0);
    let ps: Vec<&Plane> = match planes.and_then(|p| p.planes.as_ref()) {
        Some(indexed) => (0..count).map_while(|i| indexed.get(i)).collect(),
        None => Vec::new(),
    };
    let k = |p: &Plane| p.components;
    if count >= 1 && ps.len() as u64 == count && ps.iter().all(|p| k(p) == 1 || k(p) == 3) && ps.iter().map(|p| k(p)).sum::<u64>() == comp {
        let (mut labels, mut colors) = (Vec::new(), Vec::new());
        for p in ps {
            let desc = p.description.as_str();
            if k(p) == 3 {
                for (l, c) in &crate::out::RGBA[..3] {
                    labels.push(format!("{desc} {l}"));
                    colors.push(c.to_string());
                }
            } else {
                let abgr = p.color;
                labels.push(desc.to_string());
                colors.push(format!("{:02X}{:02X}{:02X}", abgr & 255, (abgr >> 8) & 255, (abgr >> 16) & 255));
            }
        }
        return (labels, colors);
    }
    ((0..comp).map(|k| format!("C{k}")).collect(), vec!["FFFFFF".to_string(); comp as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::nd2::description::{Along, Attributes, IndexedPlanes, Loop as DescribedLoop, Picture};

    /// The plan of a description takes the schema's derived quantities: a time loop's period in
    /// seconds, a calibrated image's scales, and the planes' labels and colors.
    #[test]
    fn a_plan_derives_the_convention_from_the_description() {
        let attributes = Attributes {
            ui_width: 5, ui_height: 6, ui_width_bytes: 20, ui_comp: 2, ui_bpc_in_memory: 16, ui_bpc_significant: 12.0,
            e_compression: 2, ui_tile_width: 0, ui_tile_height: 0,
        };
        let plane = |description: &str, color: u64| Plane { description: description.into(), color, components: 1 };
        let d = Description {
            attributes: attributes.clone(),
            loops: vec![
                DescribedLoop { kind: "t".into(), count: 3, depth: 0, along: Along::Time { period: 2500.0 } },
                DescribedLoop { kind: "z".into(), count: 4, depth: 1, along: Along::Z { step: 0.5, flip: true } },
            ],
            picture: Some(Picture {
                calibrated: true, calibration: Some(0.25), aspect: 2.0, ct11: 1.0, ct12: 0.0, ct21: 0.0, ct22: 1.0,
                x_pos: None, y_pos: None,
                planes: Planes {
                    count: Some(2),
                    planes: Some(IndexedPlanes::of(vec![("0".into(), plane("DAPI", 16711680)), ("1".into(), plane("GFP", 65280))])),
                },
            }),
            chunks: Vec::new(),
        };
        let p = plan(&d, &crate::limits::Limits::default()).unwrap();
        assert_eq!((p.row, p.compressed, p.data_type, p.positions, p.frames), (20, false, "uint16", 1, Some(12.0)));
        assert_eq!(p.scales, [Some(0.25), Some(0.5), Some(0.5), Some(2.5)]);
        assert!(p.calibrated && p.timed && p.stepped && p.translations.is_empty());
        assert_eq!((p.labels, p.colors), (vec!["DAPI".to_string(), "GFP".into()], vec!["0000FF".to_string(), "00FF00".into()]));
        let none = Description { attributes, loops: Vec::new(), picture: None, chunks: Vec::new() };
        let p = plan(&none, &crate::limits::Limits::default()).unwrap();
        assert_eq!((p.calibrated, p.timed, p.stepped, p.labels), (false, false, false, vec!["C0".to_string(), "C1".into()]));
    }

    /// A calibrated image of one frame: calibration `cal`, aspect `aspect`, camera matrix entry
    /// `ct22`, and a stage position `pos`.
    fn calibrated(cal: f64, aspect: f64, ct22: f64, pos: Option<(f64, f64)>) -> Description {
        let attributes = Attributes {
            ui_width: 5, ui_height: 6, ui_width_bytes: 10, ui_comp: 1, ui_bpc_in_memory: 16, ui_bpc_significant: 16.0,
            e_compression: 2, ui_tile_width: 0, ui_tile_height: 0,
        };
        let picture = Picture {
            calibrated: true, calibration: Some(cal), aspect, ct11: 1.0, ct12: 0.0, ct21: 0.0, ct22,
            x_pos: pos.map(|p| p.0), y_pos: pos.map(|p| p.1), planes: Planes { count: None, planes: None },
        };
        Description { attributes, loops: Vec::new(), picture: Some(picture), chunks: Vec::new() }
    }

    /// refkv's convention refuses a scale that is not finite (formats/nd2/spec.md §7.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#72-rejection>): `dCalibration ×
    /// dAspect` past binary64.
    #[test]
    fn a_scale_that_is_not_finite_is_refused() {
        assert!(admit(&calibrated(0.5, 2.0, 1.0, Some((3.0, 4.0))), &crate::limits::Limits::default()).is_ok());
        let m = admit(&calibrated(1e308, 10.0, 1.0, None), &crate::limits::Limits::default()).unwrap_err().to_string();
        assert_eq!(m, "a scale is not finite");
        assert!(plan(&calibrated(1e308, 10.0, 1.0, None), &crate::limits::Limits::default()).is_err());
    }

    /// refkv's convention refuses a stage translation that is not finite (formats/nd2/spec.md §7.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#72-rejection>): the camera
    /// matrix's inverse of a stage position past binary64.
    #[test]
    fn a_stage_translation_that_is_not_finite_is_refused() {
        let m = admit(&calibrated(1.0, 1.0, 10.0, Some((1e308, 0.0))), &crate::limits::Limits::default()).unwrap_err().to_string();
        assert_eq!(m, "a stage position is not finite");
    }
}
