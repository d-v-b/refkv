//! The GRIB projection (formats/grib/spec.md §3
//! <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#3-the-hierarchy>–§4
//! <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#4-georeferencing>, and the
//! chunks of the profile's §8.5 <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#85-chunks>)
//! from a valid store IR and the parser's description of the file (formats/grib/spec.md §8.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#87-the-description>): a group
//! per grid, holding its coordinates and an array per variable, whose chunks are the file's
//! messages, one field each. refkv's plan ([`plan`]) decides which fields are presented.

/// The names this convention gives arrays and dimensions (`names.rs`, beside the parser's modules).
pub mod names;

use crate::error::Error;

use crate::infra::url::object_url;
use crate::formats::grib::description::{Description, Field};
use crate::formats::grib::meta::{gaussian_latitude, Earth, GaussianRows, Grid, Projection, ReducedRows};
use crate::out::{array_json, convention, gzip_array, group_doc, root_property, Out, Part, CONVENTION_KEY};
use crate::project::geo::{proj_cmo, spatial_cmo};
use serde_json::{json, Map, Value as J};
use std::collections::{BTreeMap, BTreeSet};

const PROFILE: &str = "grib";
/// The most values of a coordinate's chunk (conventions §9
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>).
const COORD_CHUNK: u64 = 1 << 17;
const DEGREE: &str = "ANGLEUNIT[\"degree\",0.0174532925199433]";

/// A float of the description as its JSON gives it: a non-finite one is null there.
fn read(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

/// A float of the description as the projection reads it: NaN for none, and for a non-finite one,
/// which the description's JSON gives as null.
fn f(v: Option<f64>) -> f64 {
    v.and_then(read).unwrap_or(f64::NAN)
}

/// `f` of a value.
fn nan(v: f64) -> f64 {
    f(Some(v))
}

/// A field's value of its fixed surface `k`, as the description's JSON gives it (`read`).
fn surface(x: &Field, k: usize) -> Option<f64> {
    x.surfaces[k].1.and_then(read)
}

/// A grid's projection, each of its floats as the projection reads it (`nan`).
fn projection_read(p: &Projection) -> Projection {
    match *p {
        Projection::LatLon { lat0, lon0, dlat, dlon } => Projection::LatLon { lat0: nan(lat0), lon0: nan(lon0), dlat: nan(dlat), dlon: nan(dlon) },
        Projection::Rotated { lat0, lon0, dlat, dlon, pole_lat, pole_lon, angle } => Projection::Rotated {
            lat0: nan(lat0), lon0: nan(lon0), dlat: nan(dlat), dlon: nan(dlon), pole_lat: nan(pole_lat), pole_lon: nan(pole_lon), angle: nan(angle),
        },
        Projection::Gaussian { lon0, dlon, rows } => Projection::Gaussian { lon0: nan(lon0), dlon: nan(dlon), rows },
        Projection::Lambert { lat0, lon0, lad, lov, dx, dy, latin1, latin2, south } => Projection::Lambert {
            lat0: nan(lat0), lon0: nan(lon0), lad: nan(lad), lov: nan(lov), dx: nan(dx), dy: nan(dy), latin1: nan(latin1), latin2: nan(latin2), south,
        },
        Projection::Polar { lat0, lon0, lad, lov, dx, dy, south } => Projection::Polar {
            lat0: nan(lat0), lon0: nan(lon0), lad: nan(lad), lov: nan(lov), dx: nan(dx), dy: nan(dy), south,
        },
        Projection::Mercator { lat0, lon0, lad, dx, dy } => Projection::Mercator { lat0: nan(lat0), lon0: nan(lon0), lad: nan(lad), dx: nan(dx), dy: nan(dy) },
        Projection::Reduced { rows, lon0, ref counts } => {
            let rows = match rows {
                ReducedRows::Regular { lat0, dlat } => ReducedRows::Regular { lat0: nan(lat0), dlat: nan(dlat) },
                rows => rows,
            };
            Projection::Reduced { rows, lon0: nan(lon0), counts: counts.clone() }
        }
        Projection::Unstructured { grid, reference, uuid } => Projection::Unstructured { grid, reference, uuid },
    }
}

/// A level value as an ordered key (its bits, NaN-free values compare as numbers).
fn level_key(v: f64) -> i128 {
    let b = v.to_bits() as i64;
    (if b < 0 { b ^ i64::MAX } else { b }) as i128
}

/// A duration's text: hours, minutes or seconds, whichever divides it.
fn duration(s: i64) -> String {
    if s % 3600 == 0 {
        format!("{}h", s / 3600)
    } else if s % 60 == 0 {
        format!("{}min", s / 60)
    } else {
        format!("{s}s")
    }
}

/// The name of a field's fixed surfaces (its level dimension's, when it has values), and its
/// units (formats/grib/spec.md §3.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#32-names>).
fn level_name(centre: u64, first: u64, second: u64) -> (String, Option<&'static str>) {
    let one = |k: u64| names::surface(centre, k as u8).map_or_else(|| (format!("level{k}"), None), |(n, u)| (n.to_string(), u));
    let (a, u) = one(first);
    if second == 255 {
        return (a, u);
    }
    if second == first {
        return (format!("{a}Layer"), u);
    }
    let (b, _) = one(second);
    let mut c = b.chars();
    let b = c.next().map(|x| x.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default();
    (format!("{a}To{b}"), u)
}

/// A variable: the fields of one identity (formats/grib/spec.md §3.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#31-variables>).
struct Variable<'a> {
    fields: Vec<&'a Field>,
    name: String,
    level: Option<String>,
    member: bool,
}

/// The CRS's WKT2 (formats/grib/spec.md §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#4-georeferencing>), from a
/// grid's description: its Earth and projection.
fn wkt2(g: &Grid) -> Option<String> {
    // a non-finite value, null in the description's JSON, gives no ellipsoid
    let ellipsoid = match g.earth? {
        Earth::Sphere(r) => format!("ELLIPSOID[\"sphere\",{},0,LENGTHUNIT[\"metre\",1]]", read(r)?),
        Earth::Ellipsoid { a, inverse_flattening } => {
            format!("ELLIPSOID[\"ellipsoid\",{},{},LENGTHUNIT[\"metre\",1]]", read(a)?, read(inverse_flattening)?)
        }
    };
    let geog = format!("DATUM[\"GRIB\",{ellipsoid}],PRIMEM[\"Greenwich\",0,{DEGREE}]");
    let par = |name: &str, v: f64, id: u32| format!("PARAMETER[\"{name}\",{v},{DEGREE},ID[\"EPSG\",{id}]]");
    let meters = |name: &str, id: u32| format!("PARAMETER[\"{name}\",0,LENGTHUNIT[\"metre\",1],ID[\"EPSG\",{id}]]");
    let projected = |method: &str, id: u32, parameters: String| {
        format!(
            "PROJCRS[\"GRIB\",BASEGEOGCRS[\"GRIB\",{geog}],CONVERSION[\"GRIB\",METHOD[\"{method}\",ID[\"EPSG\",{id}]],{parameters}],\
             CS[Cartesian,2],AXIS[\"easting\",east,ORDER[1],LENGTHUNIT[\"metre\",1]],AXIS[\"northing\",north,ORDER[2],LENGTHUNIT[\"metre\",1]]]"
        )
    };
    let ellipsoidal = format!("CS[ellipsoidal,2],AXIS[\"latitude\",north,ORDER[1],{DEGREE}],AXIS[\"longitude\",east,ORDER[2],{DEGREE}]");
    Some(match projection_read(g.projection.as_ref()?) {
        Projection::LatLon { .. } | Projection::Gaussian { .. } | Projection::Reduced { .. } => format!("GEOGCRS[\"GRIB\",{geog},{ellipsoidal}]"),
        Projection::Rotated { pole_lat, pole_lon, angle, .. } => {
            let par = |name: &str, v: f64| format!("PARAMETER[\"{name} (GRIB convention)\",{v},{DEGREE}]");
            format!(
                "GEOGCRS[\"GRIB rotated\",BASEGEOGCRS[\"GRIB\",{geog}],DERIVINGCONVERSION[\"Pole rotation (GRIB convention)\",\
                 METHOD[\"Pole rotation (GRIB convention)\"],{},{},{}],{ellipsoidal}]",
                par("Latitude of the southern pole", pole_lat),
                par("Longitude of the southern pole", lon180(pole_lon)),
                par("Axis rotation", angle),
            )
        }
        Projection::Lambert { lov, latin1, latin2, .. } => projected(
            "Lambert Conic Conformal (2SP)",
            9802,
            format!(
                "{},{},{},{},{},{}",
                par("Latitude of false origin", latin1, 8821),
                par("Longitude of false origin", lon180(lov), 8822),
                par("Latitude of 1st standard parallel", latin1, 8823),
                par("Latitude of 2nd standard parallel", latin2, 8824),
                meters("Easting at false origin", 8826),
                meters("Northing at false origin", 8827),
            ),
        ),
        Projection::Polar { lad, lov, south, .. } => projected(
            "Polar Stereographic (variant B)",
            9829,
            format!(
                "{},{},{},{}",
                par("Latitude of standard parallel", lad, 8832),
                // a south pole's `y` runs towards it along LoV (`polar`), so PROJ's along the meridian
                // opposite
                par("Longitude of origin", lon180(lov + if south { 180.0 } else { 0.0 }), 8833),
                meters("False easting", 8806),
                meters("False northing", 8807),
            ),
        ),
        Projection::Mercator { lad, .. } => projected(
            "Mercator (variant B)",
            9805,
            format!(
                "{},{},{},{}",
                par("Latitude of 1st standard parallel", lad, 8823),
                par("Longitude of natural origin", 0.0, 8802),
                meters("False easting", 8806),
                meters("False northing", 8807),
            ),
        ),
        Projection::Unstructured { .. } => return None,
    })
}

/// A longitude in [−180, 180).
fn lon180(l: f64) -> f64 {
    (l + 180.0).rem_euclid(360.0) - 180.0
}

/// `r(d)` of formats/grib/spec.md §4 <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#4-georeferencing>: degrees as radians.
fn radians(d: f64) -> f64 {
    d * (std::f64::consts::PI / 180.0)
}

/// An Earth's semi-major axis and eccentricity.
fn axis_and_eccentricity(earth: Option<&Earth>) -> (f64, f64) {
    // each value as the description's JSON gives it (`read`): a sphere of a non-finite radius,
    // like no Earth the profile models, has no axis
    let (a, inverse_flattening) = match earth {
        Some(&Earth::Sphere(radius)) if radius.is_finite() => return (radius, 0.0),
        Some(&Earth::Ellipsoid { a, inverse_flattening }) => (nan(a), nan(inverse_flattening)),
        Some(&Earth::Sphere(_)) | None => (f64::NAN, f64::NAN),
    };
    let fl = 1.0 / inverse_flattening;
    (a, libm::sqrt(fl * (2.0 - fl)))
}

/// `m(x)` of formats/grib/spec.md §4 <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#4-georeferencing> (Snyder's 14-15).
fn big_m(x: f64, e: f64) -> f64 {
    libm::cos(x) / libm::sqrt(1.0 - e * e * libm::sin(x) * libm::sin(x))
}

/// `t(x)` of formats/grib/spec.md §4 <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#4-georeferencing> (Snyder's 15-9).
fn big_t(x: f64, e: f64) -> f64 {
    let s = libm::sin(x);
    libm::tan(std::f64::consts::FRAC_PI_4 - x / 2.0) / libm::pow((1.0 - e * s) / (1.0 + e * s), e / 2.0)
}

/// The Lambert conformal conic projection's forward map (Snyder, *Map Projections: A Working
/// Manual*, 1987, eqs. 15-1 to 15-10, 14-15): the easting and northing in meters of a latitude
/// and longitude in degrees, the origin at (`latin1`, `lov`), computed in the order written with
/// musl's libm functions (formats/grib/spec.md §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#4-georeferencing>), so that every
/// host gets the same bits.
pub fn lambert(lat: f64, lon: f64, latin1: f64, latin2: f64, lov: f64, earth: Option<&Earth>) -> (f64, f64) {
    use libm::{log, pow, sin};
    let (p, p1, p2) = (radians(lat), radians(latin1), radians(latin2));
    let (a, e) = axis_and_eccentricity(earth);
    let m = |x: f64| big_m(x, e);
    let t = |x: f64| big_t(x, e);
    let n = if p1 == p2 { sin(p1) } else { (log(m(p1)) - log(m(p2))) / (log(t(p1)) - log(t(p2))) };
    let ff = m(p1) / (n * pow(t(p1), n));
    let rho = a * ff * pow(t(p), n);
    let rho0 = a * ff * pow(t(p1), n);
    let theta = n * radians(lon180(lon - lov));
    (rho * sin(theta), rho0 - rho * libm::cos(theta))
}

/// The polar stereographic projection's forward map (Snyder, eqs. 21-33 to 21-36, with 14-15 and
/// 15-9, for its polar aspect): the easting and northing in meters of a latitude and longitude in
/// degrees, true to scale at `lad`. Whichever the pole, `y` runs towards it along `lov` and `x` from
/// it towards the meridian 90° east of `lov` as seen from above that pole, as NCEP's south-polar
/// grids have it: Snyder's south pole with its central meridian at `lov + 180`.
pub fn polar(lat: f64, lon: f64, lad: f64, lov: f64, south: bool, earth: Option<&Earth>) -> (f64, f64) {
    use libm::{pow, sqrt};
    let sign = if south { -1.0 } else { 1.0 };
    let (a, e) = axis_and_eccentricity(earth);
    let t = big_t(radians(sign * lat), e);
    let rho = if lad.abs() == 90.0 {
        2.0 * a * t / sqrt(pow(1.0 + e, 1.0 + e) * pow(1.0 - e, 1.0 - e))
    } else {
        let c = radians(sign * lad);
        a * big_m(c, e) * t / big_t(c, e)
    };
    let theta = radians(lon180(lon - lov));
    (sign * rho * libm::sin(theta), -rho * libm::cos(theta))
}

/// The Mercator projection's forward map (Snyder, eqs. 7-6 and 7-7, with 14-15 and 15-9): the
/// easting and northing in meters of a latitude and longitude in degrees, true to scale at `lad`,
/// the central meridian Greenwich.
pub fn mercator(lat: f64, lon: f64, lad: f64, earth: Option<&Earth>) -> (f64, f64) {
    let (a, e) = axis_and_eccentricity(earth);
    let k = a * big_m(radians(lad), e);
    (k * radians(lon180(lon)), -k * libm::log(big_t(radians(lat), e)))
}

/// A dimension's coordinate.
enum Axis {
    /// the index of regular steps: its first value and step
    Regular(f64, f64),
    /// values listed, as the rows of a Gaussian grid
    Listed(Vec<f64>),
}

/// A dimension of a grid, and its coordinate, when it has one: its name, its length, its axis, its
/// units and its standard name.
struct Dimension {
    name: &'static str,
    len: u64,
    axis: Option<(Axis, &'static str, &'static str)>,
}

/// A grid's dimensions, each with its coordinate (y, then x; or one of points), and its affine
/// transform, when it has one.
fn axes(g: &Grid) -> (Vec<Dimension>, Option<J>) {
    let (ny, nx) = (g.ny, g.nx);
    let regular = |y: (&'static str, f64, f64, &'static str, &'static str), x: (&'static str, f64, f64, &'static str, &'static str)| {
        (
            vec![
                Dimension { name: y.0, len: ny, axis: Some((Axis::Regular(y.1, y.2), y.3, y.4)) },
                Dimension { name: x.0, len: nx, axis: Some((Axis::Regular(x.1, x.2), x.3, x.4)) },
            ],
            Some(json!([x.2, 0.0, x.1, 0.0, y.2, y.1])),
        )
    };
    let projected = |(x0, y0): (f64, f64), dx: f64, dy: f64| {
        regular(("y", y0, dy, "m", "projection_y_coordinate"), ("x", x0, dx, "m", "projection_x_coordinate"))
    };
    let earth = g.earth.as_ref();
    match g.projection.as_ref().map(projection_read) {
        Some(Projection::LatLon { lat0, lon0, dlat, dlon }) => regular(
            ("latitude", lat0, dlat, "degrees_north", "latitude"),
            ("longitude", lon0, dlon, "degrees_east", "longitude"),
        ),
        Some(Projection::Rotated { lat0, lon0, dlat, dlon, .. }) => regular(
            ("rlat", lat0, dlat, "degrees", "grid_latitude"),
            ("rlon", lon0, dlon, "degrees", "grid_longitude"),
        ),
        Some(Projection::Gaussian { lon0, dlon, ref rows }) => (
            vec![
                Dimension { name: "latitude", len: ny, axis: Some((Axis::Listed(gaussian_rows(rows, ny)), "degrees_north", "latitude")) },
                Dimension { name: "longitude", len: nx, axis: Some((Axis::Regular(lon0, dlon), "degrees_east", "longitude")) },
            ],
            None,
        ),
        Some(Projection::Lambert { lat0, lon0, lad: _, lov, dx, dy, latin1, latin2, .. }) => projected(lambert(lat0, lon0, latin1, latin2, lov, earth), dx, dy),
        Some(Projection::Polar { lat0, lon0, lad, lov, dx, dy, south }) => projected(polar(lat0, lon0, lad, lov, south, earth), dx, dy),
        Some(Projection::Mercator { lat0, lon0, lad, dx, dy }) => projected(mercator(lat0, lon0, lad, earth), dx, dy),
        _ => (vec![Dimension { name: "point", len: g.points, axis: None }], None),
    }
}

/// The latitudes of `count` rows of a Gaussian grid.
fn gaussian_rows(rows: &GaussianRows, count: u64) -> Vec<f64> {
    let (parallels, first, step) = (rows.parallels, rows.first as i64, rows.step);
    (0..count as i64).map(|j| gaussian_latitude(parallels, (first + j * step) as u64)).collect()
}

/// The latitude and longitude of each point of a reduced grid, in the file's order.
fn reduced_positions(rows: &ReducedRows, lon0: f64, counts: &[u64]) -> (Vec<f64>, Vec<f64>) {
    let lat: Vec<f64> = match rows {
        ReducedRows::Gaussian(rows) => gaussian_rows(rows, counts.len() as u64),
        &ReducedRows::Regular { lat0, dlat } => (0..counts.len()).map(|j| lat0 + j as f64 * dlat).collect(),
    };
    let total = counts.iter().sum::<u64>() as usize;
    let (mut lats, mut lons) = (Vec::with_capacity(total), Vec::with_capacity(total));
    for (&c, &l) in counts.iter().zip(&lat) {
        let step = 360.0 / c as f64;
        for i in 0..c {
            lats.push(l);
            lons.push(lon0 + i as f64 * step);
        }
    }
    (lats, lons)
}

/// An array of float64 values the archive holds whole, little-endian and deflated.
fn values_array(out: &mut Out, path: &str, dims: &[&str], shape: &[u64], values: &[f64], attributes: J) {
    let codecs = json!([{"name": "bytes", "configuration": {"endian": "little"}}, {"name": "gzip", "configuration": {"level": crate::out::GZIP_LEVEL}}]);
    let mut doc = array_json(shape, "float64", json!(shape), codecs, dims);
    doc["fill_value"] = json!("NaN");
    doc["attributes"] = attributes;
    out.json(&format!("{path}/zarr.json"), &doc);
    let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    out.chunk(&format!("{path}/c/{}", vec!["0"; shape.len()].join("/")), crate::out::gzip(&raw));
}

/// A coordinate of a reduced grid: float64 values over `point`, little-endian and deflated, in
/// chunks of at most `COORD_CHUNK`.
fn point_array(out: &mut Out, path: &str, values: &[f64], units: &str, standard: &str) {
    let c = values.len().min(COORD_CHUNK as usize);
    let codecs = json!([{"name": "bytes", "configuration": {"endian": "little"}}, {"name": "gzip", "configuration": {"level": crate::out::GZIP_LEVEL}}]);
    let mut doc = array_json(&[values.len() as u64], "float64", json!([c]), codecs, &["point"]);
    doc["fill_value"] = json!("NaN");
    doc["attributes"] = json!({"units": units, "standard_name": standard});
    out.json(&format!("{path}/zarr.json"), &doc);
    for (q, chunk) in values.chunks(c).enumerate() {
        let raw: Vec<u8> = chunk.iter().flat_map(|v| v.to_le_bytes()).collect();
        out.chunk(&format!("{path}/c/{q}"), crate::out::gzip(&raw));
    }
}

/// A field's chunk (formats/grib/spec.md §8.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#85-chunks>): its message, when
/// the message holds it alone; else a message of its own, made of its sections between a new
/// section 0 and a `7777`.
fn chunk_parts(field: &Field, messages: &[(u64, u64)], key: &str) -> Vec<Part> {
    let (start, length) = messages[field.message];
    if field.single {
        return vec![Part::Obj(key.to_string(), start, length)];
    }
    let parts = &field.parts;
    let total = 16 + parts.iter().map(|p| p.1).sum::<u64>() + 4;
    let mut s0 = b"GRIB\0\0".to_vec();
    s0.push(field.discipline);
    s0.push(2);
    s0.extend_from_slice(&total.to_be_bytes());
    let mut out = vec![Part::Lit(s0)];
    out.extend(parts.iter().map(|&(o, len)| Part::Obj(key.to_string(), o, len)));
    out.push(Part::Lit(b"7777".to_vec()));
    out
}

/// refkv's plan of the file the description `d` describes (formats/grib/spec.md §2.6
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#26-what-is-not-presented>): its
/// fields, each with the `reason` it is not presented, if any (what of it the parser does not
/// interpret, else the convention's: a packing the codec does not decode, a predefined or missing
/// bitmap, or values that are not its grid's points); the root's source metadata, `own`; and the
/// summary's `counts`. A file with no field presented is rejected.
#[derive(Clone, Debug)]
pub struct Plan {
    /// each field's reason it is not presented, if any, in the description's order
    pub reasons: Vec<Option<&'static str>>,
    pub own: J,
    pub counts: Map<String, J>,
}

/// refkv's plan of the file the description `d` describes, its rules bound to the caller's
/// `limits` (the parse's).
pub fn plan(d: &Description, limits: &crate::limits::Limits) -> crate::error::Res<Plan> {
    let rules = crate::rules::bound(PROFILE, limits);
    let mut reasons_of: Vec<Option<&'static str>> = Vec::with_capacity(d.fields.len());
    // whether a field before it in its message gave a bitmap, which indicator 254 reuses
    let (mut message, mut had_bitmap) = (usize::MAX, false);
    for x in &d.fields {
        if x.message != message {
            (message, had_bitmap) = (x.message, false);
        }
        let bitmap = x.bitmap;
        let points = d.grid(&x.grid).map_or(0, |g| g.points);
        let reason = x.unread.or_else(|| {
            if !crate::formats::grib::meta::DECODED.contains(&x.packing) {
                Some("packing")
            } else if (1..=253).contains(&bitmap) || (bitmap == 254 && !had_bitmap) {
                Some("bitmap")
            } else if bitmap == 255 && x.values != points {
                Some("values")
            } else {
                None
            }
        });
        had_bitmap |= bitmap == 0;
        reasons_of.push(reason);
    }
    let fields = &d.fields;
    let presented = reasons_of.iter().filter(|r| r.is_none()).count();
    let reasons: BTreeSet<&str> = reasons_of.iter().flatten().copied().collect();
    let reasons: Vec<&str> = reasons.into_iter().collect();
    let env = crate::rules::env([("count", crate::rules::num(presented as f64)), ("fields", crate::rules::num(fields.len() as f64)), ("reasons", crate::rules::text(&reasons.join(", ")))]);
    rules.check("fields", env)?;
    let unpresented: Vec<J> = fields.iter().zip(&reasons_of).filter_map(|(f, r)| r.map(|r| (f, r)))
        .map(|(f, r)| json!({"message": f.message, "field": f.field, "reason": r})).collect();
    let own = json!({"messages": d.messages.len(), "fields": fields.len(), "index": d.index_key, "unpresented": unpresented});
    let mut counts = Map::new();
    counts.insert("batches".into(), json!(d.reads.batches));
    Ok(Plan { reasons: reasons_of, own, counts })
}

/// The projection of the file the description `d` describes, through refkv's plan ([`plan`]).
pub fn project(d: &Description, planned: &Plan, url: &str) -> crate::error::Res<Out> {
    let file_key = d.file_key.clone();
    let file_url = object_url(url, &file_key);
    let messages = &d.messages;
    let fields: Vec<&Field> = d.fields.iter().zip(&planned.reasons).filter(|(_, r)| r.is_none()).map(|(x, _)| x).collect();
    let mut out = Out::new(url);
    let mut prop = root_property(PROFILE, &file_url);
    prop.insert(PROFILE.into(), planned.own.clone());
    let mut root = Map::new();
    root.insert("zarr_conventions".into(), json!([convention(PROFILE)]));
    root.insert(CONVENTION_KEY.into(), J::Object(prop));
    out.json("zarr.json", &group_doc(root));

    // the grids, in the order of their first fields, each with its fields in order (one pass: a
    // file may have as many grids as fields)
    let mut grids: Vec<(&str, Vec<&Field>)> = Vec::new();
    let mut grid_at: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for &x in &fields {
        let g = x.grid.as_str();
        let k = *grid_at.entry(g).or_insert_with(|| {
            grids.push((g, Vec::new()));
            grids.len() - 1
        });
        grids[k].1.push(x);
    }
    let mut summary = Vec::new();
    let mut refs: Vec<(String, Vec<Part>)> = Vec::new();
    let grid_count = grids.len();
    for (gi, (gkey, in_grid)) in grids.into_iter().enumerate() {
        let group = format!("grid{gi}");
        let g = d.grid(gkey).ok_or_else(|| Error::internal("a field's grid is not described"))?;
        let (dimensions, transform) = axes(g);
        let positions = match &g.projection {
            Some(p @ Projection::Reduced { .. }) => match projection_read(p) {
                Projection::Reduced { rows, lon0, counts } => Some(reduced_positions(&rows, lon0, &counts)),
                _ => None,
            },
            _ => None,
        };

        // the variables, by identity, in the order of their first fields
        let mut order: Vec<String> = Vec::new();
        let mut by: BTreeMap<String, Vec<&Field>> = BTreeMap::new();
        for x in &in_grid {
            let has = |k: usize| surface(x, k).is_some();
            let id = format!("{}:{}{}", x.identity, has(0) as u8, has(1) as u8);
            if !by.contains_key(&id) {
                order.push(id.clone());
            }
            by.entry(id).or_default().push(x);
        }
        let mut taken: BTreeSet<String> = ["time", "step", "valid_time", "number"].into_iter().map(String::from).collect();
        taken.extend(dimensions.iter().map(|d| d.name.to_string()));
        if positions.is_some() {
            taken.extend(["latitude".to_string(), "longitude".to_string()]);
        }
        // a field whose cell an earlier one of its identity holds goes to the next copy, an array
        // of its own (formats/grib/spec.md §3.1
        // <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#31-variables>)
        let mut copies: Vec<Vec<&Field>> = Vec::new();
        for id in &order {
            let mut cells: BTreeMap<String, usize> = BTreeMap::new();
            let first = copies.len();
            for x in by.remove(id).unwrap_or_default() {
                // each value as the description's JSON writes it
                let cell = format!("{}|{}|{}|{}|{}", json!(x.reference), json!(x.step), json!(x.surfaces[0].1), json!(x.surfaces[1].1), json!(x.member));
                let c = cells.entry(cell).or_insert(0);
                if first + *c >= copies.len() {
                    copies.push(Vec::new());
                }
                copies[first + *c].push(x);
                *c += 1;
            }
        }
        let mut variables: Vec<Variable> = Vec::new();
        for fs in copies {
            let x = fs[0];
            let centre = x.centre;
            let (d, c, num) = (x.discipline, x.category, x.number);
            let short = names::parameter(centre, d, c, num).map_or_else(|| format!("d{d}_c{c}_p{num}"), |p| p.0.to_string());
            let (s1, s2) = (x.surfaces[0].0 as u64, x.surfaces[1].0 as u64);
            let (lname, _) = level_name(centre, s1, s2);
            let mut base = if s1 == 255 { short } else { format!("{short}_{lname}") };
            if let Some(q) = &x.qualifier {
                base.push('_');
                base.push_str(q);
            }
            if let Some((p, l)) = x.statistic {
                base.push('_');
                base.push_str(&names::statistic(p));
                if let Some(l) = l {
                    base.push_str(&duration(l));
                }
            }
            let mut name = base.clone();
            let mut k = 2;
            while taken.contains(&name) {
                name = format!("{base}_{k}");
                k += 1;
            }
            taken.insert(name.clone());
            let level = surface(x, 0).is_some().then_some(lname);
            let member = x.member.is_some();
            variables.push(Variable { fields: fs, name, level, member });
        }

        // the group's dimension coordinates: the union of its fields' values
        let times: Vec<i64> = in_grid.iter().map(|x| x.reference).collect::<BTreeSet<_>>().into_iter().collect();
        let steps: Vec<i64> = in_grid.iter().filter_map(|x| x.step).collect::<BTreeSet<_>>().into_iter().collect();
        let members: Vec<u64> = in_grid.iter().filter_map(|x| x.member.map(u64::from)).collect::<BTreeSet<_>>().into_iter().collect();
        let mut levels: BTreeMap<String, BTreeSet<(i128, i128)>> = BTreeMap::new();
        let mut level_values: BTreeMap<(i128, i128), (f64, f64)> = BTreeMap::new();
        let mut level_units: BTreeMap<String, Option<&str>> = BTreeMap::new();
        let mut layered: BTreeSet<String> = BTreeSet::new();
        for v in &variables {
            let Some(l) = &v.level else { continue };
            for x in &v.fields {
                let (a, b) = (f(x.surfaces[0].1), f(x.surfaces[1].1));
                let k = (level_key(a), level_key(b));
                level_values.insert(k, (a, b));
                levels.entry(l.clone()).or_default().insert(k);
                if !b.is_nan() {
                    layered.insert(l.clone());
                }
            }
            let x = v.fields[0];
            level_units.insert(l.clone(), level_name(x.centre, x.surfaces[0].0 as u64, x.surfaces[1].0 as u64).1);
        }
        // a level dimension sorts by the first surface's value, then the second's
        let levels: BTreeMap<String, Vec<(i128, i128)>> = levels.into_iter().map(|(k, s)| {
            let mut v: Vec<(i128, i128)> = s.into_iter().collect();
            v.sort_by(|p, q| level_values[p].0.total_cmp(&level_values[q].0).then(level_values[p].1.total_cmp(&level_values[q].1)));
            (k, v)
        }).collect();

        // the group: its georeferencing (§4 <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#4-georeferencing>)
        let mut a = Map::new();
        let names: Vec<&str> = dimensions.iter().map(|d| d.name).collect();
        let lengths: Vec<u64> = dimensions.iter().map(|d| d.len).collect();
        match &g.projection {
            Some(Projection::Unstructured { grid, reference, uuid }) => {
                a.insert("GRIB_numberOfGridUsed".into(), json!(grid));
                a.insert("GRIB_numberOfGridInReference".into(), json!(reference));
                a.insert("GRIB_uuidOfHGrid".into(), json!(uuid.iter().map(|x| format!("{x:02x}")).collect::<String>()));
            }
            Some(Projection::Reduced { .. }) => {
                if let Some(w) = wkt2(g) {
                    a.insert("zarr_conventions".into(), json!([proj_cmo()]));
                    a.insert("proj:wkt2".into(), json!(w));
                }
            }
            _ => {
                a.insert("zarr_conventions".into(), json!([proj_cmo(), spatial_cmo()]));
                if let Some(w) = wkt2(g) {
                    a.insert("proj:wkt2".into(), json!(w));
                }
                a.insert("spatial:dimensions".into(), json!(names));
                if let Some(t) = transform {
                    a.insert("spatial:transform".into(), t);
                }
                a.insert("spatial:shape".into(), json!(lengths));
                a.insert("spatial:registration".into(), json!("node"));
            }
        }
        out.json(&format!("{group}/zarr.json"), &group_doc(a));

        // the coordinates (§3.3 <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#33-coordinates>)
        let tv: Vec<f64> = times.iter().map(|&t| t as f64).collect();
        values_array(&mut out, &format!("{group}/time"), &["time"], &[tv.len() as u64], &tv,
                     json!({"units": "seconds since 1970-01-01T00:00:00Z", "calendar": "proleptic_gregorian", "standard_name": "forecast_reference_time", "long_name": "initial time of forecast"}));
        let sv: Vec<f64> = steps.iter().map(|&s| s as f64).collect();
        values_array(&mut out, &format!("{group}/step"), &["step"], &[sv.len() as u64], &sv,
                     json!({"units": "seconds", "standard_name": "forecast_period", "long_name": "time since forecast_reference_time"}));
        let valid: Vec<f64> = times.iter().flat_map(|&t| steps.iter().map(move |&s| (t + s) as f64)).collect();
        values_array(&mut out, &format!("{group}/valid_time"), &["time", "step"], &[tv.len() as u64, sv.len() as u64], &valid,
                     json!({"units": "seconds since 1970-01-01T00:00:00Z", "calendar": "proleptic_gregorian", "standard_name": "time", "long_name": "time"}));
        if !members.is_empty() {
            let mv: Vec<f64> = members.iter().map(|&m| m as f64).collect();
            values_array(&mut out, &format!("{group}/number"), &["number"], &[mv.len() as u64], &mv,
                         json!({"units": "1", "standard_name": "realization", "long_name": "ensemble member numerical id"}));
        }
        for (l, ks) in &levels {
            let firsts: Vec<f64> = ks.iter().map(|k| level_values[k].0).collect();
            let mut attrs = Map::new();
            if let Some(u) = level_units.get(l).copied().flatten() {
                attrs.insert("units".into(), json!(u));
            }
            attrs.insert("long_name".into(), json!(l));
            if layered.contains(l) {
                attrs.insert("bounds".into(), json!(format!("{l}_bounds")));
                let b: Vec<f64> = ks.iter().flat_map(|k| [level_values[k].0, level_values[k].1]).collect();
                values_array(&mut out, &format!("{group}/{l}_bounds"), &[l, "bounds"], &[ks.len() as u64, 2], &b, json!({}));
            }
            values_array(&mut out, &format!("{group}/{l}"), &[l], &[firsts.len() as u64], &firsts, J::Object(attrs));
        }
        for d in &dimensions {
            let (dim, len) = (d.name, d.len);
            match &d.axis {
                Some((Axis::Regular(first, step), units, standard)) => {
                    let filters = vec![json!({"name": "numcodecs.delta", "configuration": {"dtype": "<u4"}})];
                    let attributes = json!({"units": units, "standard_name": standard, "scale_factor": step, "add_offset": first});
                    gzip_array(&mut out, &format!("{group}/{dim}"), "uint32", len, COORD_CHUNK, dim, filters, attributes, |q, c| {
                        let mut raw = Vec::with_capacity((c * 4) as usize);
                        raw.extend_from_slice(&((q * c) as u32).to_le_bytes());
                        for _ in 1..c {
                            raw.extend_from_slice(&1u32.to_le_bytes());
                        }
                        raw
                    });
                }
                Some((Axis::Listed(values), units, standard)) => {
                    values_array(&mut out, &format!("{group}/{dim}"), &[dim], &[len], values, json!({"units": units, "standard_name": standard}));
                }
                None => {}
            }
        }
        if let Some((lats, lons)) = &positions {
            point_array(&mut out, &format!("{group}/latitude"), lats, "degrees_north", "latitude");
            point_array(&mut out, &format!("{group}/longitude"), lons, "degrees_east", "longitude");
        }

        // the variables' arrays and chunks (§3.1 <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#31-variables>)
        for v in &variables {
            let x = v.fields[0];
            let mut dims: Vec<String> = vec!["time".into(), "step".into()];
            let mut shape = vec![times.len() as u64, steps.len() as u64];
            if let Some(l) = &v.level {
                dims.push(l.clone());
                shape.push(levels[l].len() as u64);
            }
            if v.member {
                dims.push("number".into());
                shape.push(members.len() as u64);
            }
            dims.extend(names.iter().map(|d| d.to_string()));
            shape.extend(lengths.iter().copied());
            let chunk_shape: Vec<u64> = shape.iter().enumerate().map(|(k, &s)| if k + lengths.len() >= shape.len() { s } else { 1 }).collect();
            let dim_refs: Vec<&str> = dims.iter().map(String::as_str).collect();
            let mut doc = array_json(&shape, "float64", json!(chunk_shape), json!([{"name": "refkv.grib"}]), &dim_refs);
            doc["fill_value"] = json!("NaN");
            let centre = x.centre;
            let (d, c, num) = (x.discipline, x.category, x.number);
            let mut attrs = Map::new();
            if let Some((_, long, units)) = names::parameter(centre, d, c, num) {
                attrs.insert("long_name".into(), json!(long));
                attrs.insert("units".into(), json!(units));
            }
            attrs.insert("coordinates".into(), json!(if positions.is_some() { "valid_time latitude longitude" } else { "valid_time" }));
            attrs.insert("GRIB_centre".into(), json!(centre));
            attrs.insert("GRIB_discipline".into(), json!(d));
            attrs.insert("GRIB_parameterCategory".into(), json!(c));
            attrs.insert("GRIB_parameterNumber".into(), json!(num));
            attrs.insert("GRIB_productDefinitionTemplateNumber".into(), json!(x.product));
            attrs.insert("GRIB_typeOfFirstFixedSurface".into(), json!(x.surfaces[0].0));
            attrs.insert("GRIB_typeOfSecondFixedSurface".into(), json!(x.surfaces[1].0));
            if let Some((p, l)) = x.statistic {
                attrs.insert("GRIB_typeOfStatisticalProcessing".into(), json!(p));
                attrs.insert("GRIB_lengthOfTimeRange".into(), json!(l));
            }
            doc["attributes"] = J::Object(attrs);
            out.json(&format!("{group}/{}/zarr.json", v.name), &doc);
            for x in &v.fields {
                let t = times.binary_search(&x.reference).unwrap_or(0);
                let s = steps.binary_search(&x.step.unwrap_or(0)).unwrap_or(0);
                let mut coords = vec![t, s];
                if let Some(l) = &v.level {
                    let k = (level_key(f(x.surfaces[0].1)), level_key(f(x.surfaces[1].1)));
                    coords.push(levels[l].iter().position(|q| *q == k).unwrap_or(0));
                }
                if v.member {
                    coords.push(members.binary_search(&x.member.map_or(0, u64::from)).unwrap_or(0));
                }
                coords.extend(lengths.iter().map(|_| 0));
                let key = format!("{group}/{}/c/{}", v.name, coords.iter().map(|c| c.to_string()).collect::<Vec<_>>().join("/"));
                refs.push((key, chunk_parts(x, messages, &file_key)));
            }
            summary.push(json!({"path": format!("{group}/{}", v.name), "shape": shape, "fields": v.fields.len()}));
        }
    }
    let count = refs.len();
    for (k, p) in refs {
        if crate::out::payload_size(&p) > crate::out::MAX_PAYLOAD {
            return Err(Error::rejected(format!("{k}: a reference payload of more than {} bytes", crate::out::MAX_PAYLOAD)));
        }
        out.refs(&k, p);
    }
    for k in out.entries.iter().map(|e| &e.0).chain(out.refs.iter().map(|r| &r.0)) {
        super::store::check_key(k)?;
    }
    let mut unpresented: BTreeMap<String, u64> = BTreeMap::new();
    for r in planned.reasons.iter().flatten() {
        *unpresented.entry(r.to_string()).or_default() += 1;
    }
    let mut summary = json!({
        "messages": messages.len(), "fields": d.fields.len(), "grids": grid_count, "arrays": summary,
        "chunks": count, "unpresented": unpresented, "index": d.index_key,
    });
    if let Some(m) = summary.as_object_mut() {
        m.extend(planned.counts.clone());
    }
    out.summary = summary;
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    // a GRIB file's run parses nothing: refkv's plan is the store run's (`StoreConvention`)
    type Plan = ();
    fn plan(&self, _: &crate::ir::Ir, _: &Description, _: &crate::out::Chunking) -> crate::error::Res<()> {
        Ok(())
    }
    fn write(&self, _: &crate::ir::Ir, _: &Description, _: &str, _: &crate::project::Copied, _chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        Err(Error::rejected("a GRIB file is zarrified as a store run"))
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = Description;
    type Plan = Plan;
    fn plan(&self, ir: &crate::ir::Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        plan(description, ir.limits())
    }
    fn write(&self, ir: &crate::ir::Ir, description: &Description, url: &str, _copied: &crate::project::Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(description, &plan, url)
    }
}
