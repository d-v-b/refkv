//! The VSI parser (src/formats/vsi/; formats/vsi/spec.md): every slide fixture it accepts is a valid
//! store IR whose objects (the `.vsi` file and its tile files, described in place) rebuild from
//! their leaves, and whose output references the source's bytes; its images
//! are the fixtures' (the generator's expected arrays are checked by formats/vsi/tests/test_vsi.py);
//! and one test per rejected fixture (each the role the schema names), the run driven as a host
//! drives it, its probes answered from the fixture directory.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use refkv_core::ir::check;
use refkv_core::ir::{Ir, OBJECT};
use refkv_core::out::{Out, Part};
use refkv_core::run::Format;
use refkv_core::run::store::{StoreFormat, StoreRun};
use refkv_core::formats::vsi::description::Description;
use refkv_core::project::vsi::plan::Source;

fn fixtures() -> PathBuf {
    common::fixtures_dir("vsi")
}

/// Runs the VSI store format on the `.vsi` at `path`, probing for its tile files beside it:
/// (the output, the IR, the files read by key), or the rejection.
fn run(path: &Path) -> refkv_core::error::Res<(Out, Ir, BTreeMap<String, Vec<u8>>)> {
    let (parsed, mut files) = parsed(path)?;
    let out = parsed.output("https://example.org/slides/", false)?;
    let ir = parsed.ir;
    // the files of the input: those the run made objects (a second tile file name found beside
    // the first is neither read nor an object)
    let objects: std::collections::HashSet<String> = ir.sources().objects.iter().map(|&o| ir.key(o)).collect();
    files.retain(|k, _| objects.contains(k));
    Ok((out, ir, files))
}

/// The run of `run`, before its projection, and the files read by key.
type Parsed = (refkv_core::run::store::StoreParsed, BTreeMap<String, Vec<u8>>);

fn parsed(path: &Path) -> refkv_core::error::Res<Parsed> {
    let dir = path.parent().unwrap();
    let key = path.file_name().unwrap().to_str().unwrap().to_string();
    let size = std::fs::metadata(path).unwrap().len();
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert(key.clone(), std::fs::read(path).unwrap());
    let mut run = StoreRun::new(StoreFormat::Vsi, vec![(key, size)], 4)?;
    let mut keys = vec![path.file_name().unwrap().to_str().unwrap().to_string()];
    while let Some(reqs) = run.poll()? {
        if reqs.is_empty() {
            for k in run.probes().to_vec() {
                let f = dir.join(&k);
                let data = std::fs::read(&f).ok();
                run.found(data.as_ref().map(|d| d.len() as u64))?;
                if let Some(d) = data {
                    keys.push(k.clone());
                    files.insert(k, d);
                }
            }
            continue;
        }
        for (k, q) in reqs.iter().enumerate() {
            let data = &files[&q.key];
            let parts = q.spans.iter().map(|&(a, b)| data[a as usize..b as usize].to_vec()).collect();
            run.complete(k, parts)?;
        }
    }
    Ok((run.finish()?, files))
}

fn entry(out: &Out) -> impl Fn(&str) -> Option<Vec<u8>> + '_ {
    |k: &str| out.entries.iter().find(|e| e.0 == k).map(|e| e.1.clone())
}

/// Every object is described in place, its leaves rebuild it from its own bytes, and the output
/// references the source's bytes, every reference within a file of the input.
fn check_slide(path: &Path, files: &BTreeMap<String, Vec<u8>>, out: &Out, ir: &Ir) {
    check::check(ir).unwrap_or_else(|m| panic!("{path:?}: {m}"));
    let src = ir.sources();
    assert_eq!(src.objects.len(), files.len(), "{path:?}");
    for &o in &src.objects {
        assert!(ir.kind[o as usize] == OBJECT && ir.in_place(o), "{path:?}: {} is not described in place", ir.key(o));
    }
    // the leaves of each object, read at virtual offsets (adjacent ones merged, across objects
    // too), rebuild the files end to end
    let mut rebuilt: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (mut v, mut n) in check::leaves(ir).unwrap() {
        while n > 0 {
            let (o, base) = src.at(ir, v).unwrap();
            let key = ir.key(o);
            let x = (v - base) as usize;
            let take = (n as usize).min(ir.len[o as usize] as usize - x);
            rebuilt.entry(key.clone()).or_default().extend_from_slice(&files[&key][x..x + take]);
            v += take as u64;
            n -= take as u64;
        }
    }
    for (k, b) in files {
        assert!(rebuilt.get(k).is_some_and(|r| r == b), "{path:?}: {k} is not rebuilt");
    }
    common::assert_source_referenced(out, ir, "vsi");
    // every reference names a range of a file, within it
    for (k, parts) in &out.refs {
        for p in parts {
            if let Part::Obj(key, o, n) = p {
                let size = files.get(key).map(|b| b.len() as u64).unwrap_or_else(|| panic!("{path:?}: {k} references {key}, not a file of the input"));
                assert!(o + n <= size, "{path:?}: {k} references [{o}, {}) of the {size}-byte {key}", o + n);
            }
        }
    }
}

#[test]
fn accepted_slides_are_valid_store_irs_whose_leaves_rebuild_their_files() {
    let mut n = 0;
    for e in std::fs::read_dir(fixtures()).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_none_or(|x| x != "vsi") || path.file_name().unwrap().to_str().unwrap().starts_with("vsi_reject") {
            continue;
        }
        let (out, ir, files) = run(&path).unwrap_or_else(|m| panic!("{path:?}: {m}"));
        check_slide(&path, &files, &out, &ir);
        assert_eq!(out.summary["format"], "vsi");
        n += 1;
    }
    assert_eq!(n, 25);
}

/// The brightfield-like fixture: its images (two JPEG pyramids, a focus map from an IFD, the
/// macro image), their levels as Bio-Formats sizes them, the missing tile's chunk absent, and
/// the macro's chunk the strip with its shared JPEG prefix.
#[test]
fn the_rgb_jpeg_slide_is_a_bioformats2raw_layout_of_its_stacks_and_the_macro_image() {
    let (out, _, _) = run(&fixtures().join("vsi_rgb_jpeg.vsi")).unwrap();
    let get = entry(&out);
    let doc = |k: &str| -> serde_json::Value { serde_json::from_slice(&get(k).unwrap_or_else(|| panic!("no {k}"))).unwrap() };
    let root = doc("zarr.json");
    assert_eq!(root["attributes"]["ome"], serde_json::json!({"version": "0.5", "bioformats2raw.layout": 3}));
    assert_eq!(root["attributes"]["refkv_zarrified"]["source"]["url"], "https://example.org/slides/vsi_rgb_jpeg.vsi");
    assert_eq!(doc("OME/zarr.json")["attributes"]["ome"]["series"], serde_json::json!(["0", "1", "2", "3"]));
    let names: Vec<String> = (0..4).map(|k| doc(&format!("{k}/zarr.json"))["attributes"]["ome"]["multiscales"][0]["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Overview", "20x_BF_01", "20x FocusMap", "macro image"]);
    // the 20x stack: 300 × 200 in tiles of 64, three levels (150 × 100, 75 × 50), RGB JPEG
    let lv: Vec<serde_json::Value> = (0..3).map(|l| doc(&format!("1/{l}/zarr.json"))).collect();
    assert_eq!(lv[0]["shape"], serde_json::json!([3, 200, 300]));
    assert_eq!(lv[1]["shape"], serde_json::json!([3, 100, 150]));
    assert_eq!(lv[2]["shape"], serde_json::json!([3, 50, 75]));
    assert_eq!(lv[0]["chunk_grid"]["configuration"]["chunk_shape"], serde_json::json!([3, 64, 64]));
    assert_eq!(lv[0]["codecs"], serde_json::json!([{"name": "transpose", "configuration": {"order": [1, 2, 0]}}, {"name": "imagecodecs_jpeg"}]));
    assert_eq!(lv[0]["fill_value"], 238);
    let refs: BTreeMap<&str, &Vec<Part>> = out.refs.iter().map(|r| (r.0.as_str(), &r.1)).collect();
    assert!(refs.contains_key("1/0/c/0/0/0") && !refs.contains_key("1/0/c/0/1/2"), "the missing tile has no chunk");
    assert!(matches!(refs["1/0/c/0/0/0"].as_slice(), [Part::Obj(k, _, _)] if k == "_vsi_rgb_jpeg_/stack10002/frame_t.ets"));
    // the focus map: a 6 × 5 uint16 IFD, one chunk of its strip
    assert_eq!(doc("2/0/zarr.json")["shape"], serde_json::json!([5, 6]));
    assert!(matches!(refs["2/0/c/0/0"].as_slice(), [Part::Obj(k, _, 60)] if k == "vsi_rgb_jpeg.vsi"));
    // the macro: the JPEG strip's SOI, the shared prefix, the rest of the strip
    assert_eq!(doc("3/0/zarr.json")["shape"], serde_json::json!([3, 30, 80]));
    assert!(matches!(refs["3/0/c/0/0/0"].as_slice(), [Part::Obj(_, _, 2), Part::Data(1, 0, _), Part::Obj(_, _, _)]));
    let ms = &doc("1/zarr.json")["attributes"]["ome"]["multiscales"][0];
    assert_eq!(ms["axes"][1]["unit"], "micrometer");
    assert_eq!(ms["datasets"][1]["coordinateTransformations"][0]["scale"], serde_json::json!([1, 0.27 * 2.0, 0.27 * 2.0]));
    assert_eq!(ms["datasets"][0]["coordinateTransformations"][1]["translation"], serde_json::json!([0, 4600.0, 37000.0]));
    let omero = &doc("1/zarr.json")["attributes"]["ome"]["omero"]["channels"];
    assert_eq!(omero[0]["label"], "R");
    assert_eq!(omero[2]["color"], "0000FF");
}

/// The multidimensional fixture: t, c and z axes from the tile coordinates, the channel names
/// and colors from the tree, the z step, and the 12-bit background as the fill value.
#[test]
fn a_stack_with_t_z_and_c_dimensions_has_the_axes_and_channels_of_its_tree() {
    let (out, _, _) = run(&fixtures().join("vsi_raw_tzc.vsi")).unwrap();
    let get = entry(&out);
    let doc = |k: &str| -> serde_json::Value { serde_json::from_slice(&get(k).unwrap()).unwrap() };
    let a = doc("0/0/zarr.json");
    assert_eq!(a["shape"], serde_json::json!([2, 2, 3, 30, 40]));
    assert_eq!(a["dimension_names"], serde_json::json!(["t", "c", "z", "y", "x"]));
    assert_eq!(a["fill_value"], 4095);
    assert_eq!(a["codecs"], serde_json::json!([{"name": "bytes", "configuration": {"endian": "little"}}]));
    let g = doc("0/zarr.json");
    let ms = &g["attributes"]["ome"]["multiscales"][0];
    assert_eq!(ms["datasets"][0]["coordinateTransformations"][0]["scale"], serde_json::json!([1, 1, 0.2, 0.065, 0.065]));
    let ch = &g["attributes"]["ome"]["omero"]["channels"];
    assert_eq!((ch[0]["label"].as_str(), ch[0]["color"].as_str()), (Some("Cy5"), Some("FF0000")));
    assert_eq!(ch[1]["window"], serde_json::json!({"min": 0.0, "max": 65535.0, "start": 86.0, "end": 170.0}));
    let own = &g["attributes"]["refkv_zarrified"]["vsi"];
    assert_eq!(own["tile_file"], "_vsi_raw_tzc_/stack1/frame_t_0.ets");
    assert_eq!(own["dimensions"], serde_json::json!([{"coordinate": 2, "meaning": "t"}, {"coordinate": 3, "meaning": "z"}, {"coordinate": 4, "meaning": "c"}]));
    // the 13 of the images, and the `.vsi` file and the tile file whole, which none of them is
    assert_eq!(out.refs.len(), 15);
    assert!(out.refs.iter().any(|r| r.0 == "0/0/c/1/1/2/0/0"));
    for k in ["vsi_raw_tzc.vsi", "_vsi_raw_tzc_/stack1/frame_t_0.ets"] {
        assert!(out.refs.iter().any(|r| r.0 == format!("refkv_source/objects/{k}")), "{k}");
    }
}

#[test]
fn the_root_holds_the_tree_as_json_and_the_stacks() {
    let (out, _, _) = run(&fixtures().join("vsi_metadata_edges.vsi")).unwrap();
    let get = entry(&out);
    let root: serde_json::Value = serde_json::from_slice(&get("zarr.json").unwrap()).unwrap();
    let own = &root["attributes"]["refkv_zarrified"]["vsi"];
    assert_eq!(own["file"]["key"], "vsi_metadata_edges.vsi");
    assert_eq!(own["stacks"][0]["name"], "µm édge");
    let fields = own["tree"]["fields"].as_array().unwrap();
    assert_eq!(fields[0]["tag"], 2);
    let coll = &fields[1];
    assert_eq!((coll["tag"].as_u64(), coll["tag2"].as_u64(), coll["name"].as_str()), (Some(2000), Some(0), Some("Collection volume")));
    let stack = coll["fields"].as_array().unwrap().iter().find(|f| f["tag"] == 2001).unwrap();
    let props = stack["fields"].as_array().unwrap().iter().find(|f| f["tag"] == 2005).unwrap();
    let blob = props["fields"].as_array().unwrap().iter().find(|f| f["tag"] == 2024).unwrap();
    assert_eq!(blob["value"], serde_json::json!({"bytes": 1280}));
    let unit = props["fields"].as_array().unwrap().iter().find(|f| f["tag"] == 2020).unwrap();
    assert_eq!(unit["value"], "10^-3m^1");
    // millimeters, no origin: a scale in millimeters and no translation
    let g: serde_json::Value = serde_json::from_slice(&get("0/zarr.json").unwrap()).unwrap();
    let ms = &g["attributes"]["ome"]["multiscales"][0];
    assert_eq!(ms["axes"][0]["unit"], "millimeter");
    assert_eq!(ms["datasets"][0]["coordinateTransformations"].as_array().unwrap().len(), 1);
}

/// The probe batches of the run on the `.vsi` at `path`: each key asked for, and whether it is
/// beside the file.
fn probe_batches(path: &Path) -> Vec<Vec<(String, bool)>> {
    let dir = path.parent().unwrap();
    let key = path.file_name().unwrap().to_str().unwrap().to_string();
    let data = std::fs::read(path).unwrap();
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::from([(key.clone(), data.clone())]);
    let mut run = StoreRun::new(StoreFormat::Vsi, vec![(key, data.len() as u64)], 4).unwrap();
    let mut batches = Vec::new();
    while let Some(reqs) = run.poll().unwrap() {
        if reqs.is_empty() {
            let mut batch = Vec::new();
            for k in run.probes().to_vec() {
                let data = std::fs::read(dir.join(&k)).ok();
                run.found(data.as_ref().map(|d| d.len() as u64)).unwrap();
                batch.push((k.clone(), data.is_some()));
                if let Some(d) = data {
                    files.insert(k, d);
                }
            }
            batches.push(batch);
            continue;
        }
        for (k, q) in reqs.iter().enumerate() {
            let data = &files[&q.key];
            run.complete(k, q.spans.iter().map(|&(a, b)| data[a as usize..b as usize].to_vec()).collect()).unwrap();
        }
    }
    batches
}

/// Copies the fixture `name`, its `.vsi` and the tile file `tiles` under `_<name>_`, to a directory
/// of its own, with `patch` applied to the tile file; runs it and removes the directory.
fn run_patched(name: &str, tiles: &str, case: &str, patch: impl FnOnce(&mut Vec<u8>)) -> refkv_core::error::Res<Out> {
    let dir = std::env::temp_dir().join(format!("refkv-vsi-{case}-{}", std::process::id()));
    let tiles = Path::new(&format!("_{name}_")).join(tiles);
    std::fs::create_dir_all(dir.join(&tiles).parent().unwrap()).unwrap();
    std::fs::copy(fixtures().join(format!("{name}.vsi")), dir.join(format!("{name}.vsi"))).unwrap();
    let mut ets = std::fs::read(fixtures().join(&tiles)).unwrap();
    patch(&mut ets);
    std::fs::write(dir.join(&tiles), &ets).unwrap();
    let got = run(&dir.join(format!("{name}.vsi")));
    std::fs::remove_dir_all(&dir).unwrap();
    got.map(|(out, ..)| out)
}

/// The offset of the size of coordinate `c` in a tile file's ETS header.
fn size_at(ets: &[u8], c: usize) -> usize {
    u64::from_le_bytes(ets[16..24].try_into().unwrap()) as usize + 188 + 4 * c
}

/// A second `c` dimension of one value, and a tile record's coordinate of one value that no
/// dimension describes, are accepted, and every tile is a chunk: a coordinate's size, not that it
/// is there, is what the layout cannot place (formats/vsi/spec.md §9.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#93-tiles-and-levels>).
#[test]
fn a_coordinate_the_image_does_not_present_is_accepted_when_it_has_one_value() {
    let cases: [(&str, &[(usize, i32)]); 2] =
        [("vsi_reject_second_c_dimension", &[(2, 2), (3, 1)]), ("vsi_reject_undescribed_coordinate", &[(2, 1)])];
    for (name, sizes) in cases {
        let out = run_patched(name, "stack10002/frame_t.ets", "one-value", |ets| {
            for &(c, v) in sizes {
                let at = size_at(ets, c);
                ets[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
        })
        .unwrap();
        let tiles = out.refs.iter().filter(|r| r.0.starts_with("0/0/c/")).count();
        assert_eq!(tiles, 6, "{name}");
    }
}

/// An image of 64 levels and a `c` dimension of 1024 channels, the most of each (formats/vsi/spec.md
/// §9.3 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#93-tiles-and-levels>), is
/// accepted, with an array for each level and an entry of the `omero` for each channel.
#[test]
fn the_most_levels_and_channels_are_accepted() {
    let out = run_patched("vsi_jpeg2000_c", "stack10002/frame_t_0.ets", "limits", |ets| {
        let at = |b: &[u8], o: usize| i32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
        let directory = u64::from_le_bytes(ets[32..40].try_into().unwrap()) as usize;
        let (coordinates, count) = (at(ets, 12), at(ets, 40));
        // the size of the `c` dimension, coordinate 2, and the last tile's level, its last coordinate
        let size = size_at(ets, 2);
        ets[size..size + 4].copy_from_slice(&1024i32.to_le_bytes());
        let last = directory + (count - 1) * (20 + 4 * coordinates) + 4 * coordinates;
        ets[last..last + 4].copy_from_slice(&63i32.to_le_bytes());
    })
    .unwrap();
    let get = entry(&out);
    let json = |key: &str| get(key).map(|b| serde_json::from_slice::<serde_json::Value>(&b).unwrap());
    let (image, ome) = (0..8)
        .filter_map(|k| json(&format!("{k}/zarr.json")).map(|d| (k, d["attributes"]["ome"].clone())))
        .find(|(_, o)| o["omero"]["channels"].as_array().is_some_and(|c| c.len() == 1024))
        .unwrap();
    assert_eq!(ome["multiscales"][0]["datasets"].as_array().unwrap().len(), 64);
    for level in 0..65 {
        let array = json(&format!("{image}/{level}/zarr.json"));
        assert_eq!(array.map(|a| a["shape"][0].clone()), (level < 64).then(|| serde_json::json!(1024)), "level {level}");
    }
}

#[test]
fn a_stacks_frame_t_0_ets_is_probed_only_when_its_frame_t_ets_is_absent() {
    // every stack's frame_t.ets in one batch, then the frame_t_0.ets of each stack whose
    // frame_t.ets is absent; a host is never asked for a file beside one found (formats/vsi/spec.md
    // §9.2 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#92-the-tile-files>)
    let asked = |name: &str| probe_batches(&fixtures().join(name));
    let yes = |k: &str| (k.to_string(), true);
    let no = |k: &str| (k.to_string(), false);
    // each stack's frame_t.ets is there
    let types = asked("vsi_raw_types.vsi");
    assert_eq!(types.len(), 1);
    assert_eq!(types[0], (0..8).map(|i| yes(&format!("_vsi_raw_types_/stack1000{i}/frame_t.ets"))).collect::<Vec<_>>());
    // both names are there: frame_t_0.ets is not asked for
    assert_eq!(asked("vsi_metadata_edges.vsi"), vec![vec![yes("_vsi_metadata_edges_/stack10002/frame_t.ets")]]);
    // only frame_t_0.ets is there: it is asked for in a second batch
    assert_eq!(asked("vsi_raw_tzc.vsi"), vec![vec![no("_vsi_raw_tzc_/stack1/frame_t.ets")], vec![yes("_vsi_raw_tzc_/stack1/frame_t_0.ets")]]);
}

#[test]
fn sniff_finds_a_vsi_file_before_a_tiff() {
    let head = std::fs::read(fixtures().join("vsi_raw_tzc.vsi")).unwrap();
    assert_eq!(Format::sniff(&head[..552]), Some(Format::Vsi));
    assert_eq!(Format::sniff(b"II*\0\x08\0\0\0\0\0\0\0"), Some(Format::Tiff));
}

#[test]
fn a_vsi_file_run_is_refused() {
    let data = std::fs::read(fixtures().join("vsi_raw_tzc.vsi")).unwrap();
    assert_eq!(refkv_core::run::run_bytes(Format::Vsi, &data).err().map(String::from).as_deref(), Some("a VSI file is zarrified as a store run, with its tile files"));
}

#[test]
fn a_listing_of_more_than_the_vsi_file_is_refused() {
    let r = StoreRun::new(StoreFormat::Vsi, vec![("a.vsi".into(), 100), ("b.ets".into(), 100)], 1);
    assert!(r.err().unwrap().to_string().starts_with("a VSI run starts from the .vsi file alone"));
    let r = StoreRun::new(StoreFormat::Vsi, vec![("a.tif".into(), 100)], 1);
    assert!(r.err().unwrap().to_string().contains("is not the name of a .vsi file"));
}

/// PNG and BMP tiles are chunks of imagecodecs-zarr's codecs of those names (formats/vsi/spec.md
/// §4.1 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#41-the-pyramid>), and each
/// chunk is one tile, its samples named R, G, B whatever `component_order` says.
#[test]
fn png_and_bmp_tiles_are_chunks_of_their_imagecodecs_codecs() {
    let transpose = serde_json::json!({"name": "transpose", "configuration": {"order": [1, 2, 0]}});
    for (file, k, codecs, shape, chunk) in [
        ("vsi_png.vsi", 0, serde_json::json!([transpose, {"name": "imagecodecs_png"}]), [3, 100, 150], [3, 64, 64]),
        ("vsi_png.vsi", 2, serde_json::json!([transpose, {"name": "imagecodecs_png"}]), [4, 24, 40], [4, 16, 16]),
        ("vsi_bmp.vsi", 0, serde_json::json!([transpose, {"name": "imagecodecs_bmp"}]), [3, 50, 70], [3, 20, 30]),
    ] {
        let (out, _, _) = run(&fixtures().join(file)).unwrap();
        let get = entry(&out);
        let doc = |key: &str| -> serde_json::Value { serde_json::from_slice(&get(key).unwrap()).unwrap() };
        let a = doc(&format!("{k}/0/zarr.json"));
        assert_eq!(a["codecs"], codecs, "{file} {k}");
        assert_eq!(a["shape"], serde_json::json!(shape), "{file} {k}");
        assert_eq!(a["chunk_grid"]["configuration"]["chunk_shape"], serde_json::json!(chunk), "{file} {k}");
        let group = doc(&format!("{k}/zarr.json"));
        assert_eq!(group["attributes"]["ome"]["omero"]["channels"][0]["label"], "R", "{file} {k}");
        assert!(out.refs.iter().any(|r| r.0 == format!("{k}/0/c/0/0/0") && matches!(r.1.as_slice(), [Part::Obj(_, _, _)])), "{file} {k}");
    }
    // one sample: no transpose
    for (file, k, name) in [("vsi_png.vsi", 1, "imagecodecs_png"), ("vsi_bmp.vsi", 1, "imagecodecs_bmp")] {
        let (out, _, _) = run(&fixtures().join(file)).unwrap();
        let a: serde_json::Value = serde_json::from_slice(&entry(&out)(&format!("{k}/0/zarr.json")).unwrap()).unwrap();
        assert_eq!(a["codecs"], serde_json::json!([{"name": name}]), "{file} {k}");
    }
}

/// A slide's IFD images the layout cannot present are left out, each recorded with its reason
/// (formats/vsi/spec.md §4.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#44-ifd-images-that-are-not-presented>),
/// and its pyramid is presented: its one image, `s`, at `0`.
fn assert_left_out(file: &str, recorded: serde_json::Value) {
    let (out, _, _) = run(&fixtures().join(file)).unwrap_or_else(|m| panic!("{file}: {m}"));
    let get = entry(&out);
    let doc = |k: &str| -> serde_json::Value { serde_json::from_slice(&get(k).unwrap_or_else(|| panic!("{file}: no {k}"))).unwrap() };
    assert_eq!(doc("zarr.json")["attributes"]["refkv_zarrified"]["vsi"]["not_presented"], recorded, "{file}");
    assert_eq!(out.summary["notPresented"], recorded.as_array().unwrap().len(), "{file}");
    assert_eq!(doc("OME/zarr.json")["attributes"]["ome"]["series"], serde_json::json!(["0"]), "{file}");
    assert_eq!(doc("0/zarr.json")["attributes"]["ome"]["multiscales"][0]["name"], "s", "{file}");
    assert_eq!(doc("0/0/zarr.json")["shape"], serde_json::json!([16, 24]), "{file}");
    assert!(get("1/zarr.json").is_none(), "{file}");
}

macro_rules! left_out_macro {
    ($name:ident, $file:expr, $ifd:expr, $reason:expr) => {
        #[test]
        fn $name() {
            assert_left_out($file, serde_json::json!([{"id": null, "name": "macro image", "ifd": $ifd, "reason": $reason}]));
        }
    };
}

left_out_macro!(a_macro_image_of_no_pixels_is_left_out, "vsi_left_out_macro_size.vsi", 0, "IFD 0 (macro image) is 0 × 8");
left_out_macro!(a_macro_image_of_another_compression_is_left_out, "vsi_left_out_macro_compression.vsi", 0, "IFD 0 (macro image) has compression 5");
left_out_macro!(a_macro_image_of_other_samples_is_left_out, "vsi_left_out_macro_samples.vsi", 0, "IFD 0 (macro image) has 2 samples per pixel");
left_out_macro!(a_macro_image_of_other_bits_is_left_out, "vsi_left_out_macro_bits.vsi", 0, "IFD 0 (macro image) has 16 bits per sample");
left_out_macro!(a_planar_macro_image_is_left_out, "vsi_left_out_macro_planar.vsi", 0, "IFD 0 (macro image) has PlanarConfiguration 2");
left_out_macro!(a_macro_image_of_another_sample_format_is_left_out, "vsi_left_out_macro_format.vsi", 0, "IFD 0 (macro image) has SampleFormat 3");
left_out_macro!(a_jpeg_macro_image_of_two_strips_is_left_out, "vsi_left_out_macro_strips.vsi", 0, "IFD 0 (macro image) has 2 strips");
left_out_macro!(a_macro_image_with_strips_and_tiles_is_left_out, "vsi_left_out_macro_strips_and_tiles.vsi", 0, "IFD 0 (macro image) has both strips and tiles");
left_out_macro!(a_macro_image_too_long_for_a_reference_is_left_out, "vsi_left_out_macro_reference.vsi", 0, "IFD 0 (macro image): its strips do not fit in a reference of 65519 bytes");
left_out_macro!(a_macro_image_whose_strip_is_outside_the_file_is_left_out, "vsi_left_out_macro_strip_outside.vsi", 0, "IFD 0 (macro image): a strip (266 bytes at 2482) is outside the 2492-byte .vsi file");
left_out_macro!(a_macro_image_the_chain_lacks_is_left_out, "vsi_left_out_macro_no_ifd.vsi", 9, "macro image: the .vsi file has no IFD 9");
left_out_macro!(a_macro_image_outside_the_tree_is_left_out, "vsi_left_out_macro_outside_the_tree.vsi", 0, "IFD 0 (macro image) is not inside the metadata tree");

#[test]
fn a_stacks_ifd_image_is_left_out_as_the_macro_image_is_in_the_order_of_the_images() {
    assert_left_out(
        "vsi_left_out_stack_and_macro.vsi",
        serde_json::json!([
            {"id": 10003, "name": "20x FocusMap", "ifd": 2, "reason": "IFD 2 (20x FocusMap) has PlanarConfiguration 2"},
            {"id": null, "name": "macro image", "ifd": 0, "reason": "IFD 0 (macro image) has compression 5"},
        ]),
    );
}

/// With the macro image the one image and left out, the slide has no image: the root has no
/// `ome` and there is no `OME` group, and the rest is recorded.
#[test]
fn a_slide_whose_one_image_is_left_out_has_no_image() {
    let (out, _, _) = run(&fixtures().join("vsi_left_out_only_image.vsi")).unwrap();
    let get = entry(&out);
    let root: serde_json::Value = serde_json::from_slice(&get("zarr.json").unwrap()).unwrap();
    assert!(root["attributes"].get("ome").is_none());
    assert!(get("OME/zarr.json").is_none());
    assert_eq!(root["attributes"]["refkv_zarrified"]["vsi"]["not_presented"][0]["reason"], "IFD 0 (macro image) has compression 5");
}

/// A slide that leaves nothing out has no `not_presented` member.
#[test]
fn a_slide_that_leaves_nothing_out_records_nothing() {
    let (out, _, _) = run(&fixtures().join("vsi_rgb_jpeg.vsi")).unwrap();
    let root: serde_json::Value = serde_json::from_slice(&entry(&out)("zarr.json").unwrap()).unwrap();
    assert!(root["attributes"]["refkv_zarrified"]["vsi"].get("not_presented").is_none());
    assert_eq!(out.summary["notPresented"], 0);
}

/// Each image of an accepted fixture's plan (`vsi::plan`, made from its description) finds its
/// arrays' descriptions by the elements the description names (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): a pyramid, by
/// its tile file's `ets` element (the description's `header`), whose descriptions are its levels,
/// indexed from 0, each tile the plan lists a row of its level's, the tile's element; an IFD image,
/// by its IFD's struct (the description's `element`), whose description has no index and a row for
/// each strip the plan lists. The IFDs the plan names by index are among them: an image's, a
/// stack's thumbnail, an image left out.
#[test]
fn every_accepted_fixtures_plan_finds_its_descriptions() {
    let (mut pyramids, mut levels, mut ifd_images, mut thumbnails, mut left_out, mut unkeyed) = (0, 0, 0, 0, 0, 0);
    for e in std::fs::read_dir(fixtures()).unwrap() {
        let path = e.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if !name.ends_with(".vsi") || name.starts_with("vsi_reject") {
            continue;
        }
        let parsed = parsed(&path).unwrap_or_else(|m| panic!("{name}: {m}")).0;
        let description: &Description = parsed.description.get().unwrap_or_else(|m| panic!("{name}: {m}"));
        let plan = refkv_core::project::vsi::plan::plan(description, &Default::default()).unwrap_or_else(|m| panic!("{name}: {m}"));
        let ir = &parsed.ir;
        let s = &ir.stored;
        let described = |key: u32| -> Vec<usize> { (0..s.arrays.len()).filter(|&k| s.arrays[k].element == key).collect() };
        let rows = |k: usize| -> Vec<u32> { (0..s.map.len()).filter(|&r| s.map.array[r] == k as u32).map(|r| s.map.element[r].unwrap()).collect() };
        // each main-chain IFD's struct, where its image is described there, by its index
        let by_index: Vec<Option<u32>> = description
            .ifds
            .iter()
            .filter(|f| !f.exif)
            .map(|f| f.element.filter(|&e| !described(e).is_empty()))
            .collect();
        assert_eq!(by_index.len(), plan.file.ifds, "{name}");
        // an IFD's key: its struct, whose one description has no index
        let ifd = |index: usize, at: &str| -> Option<usize> {
            let key = by_index[index]?;
            assert!(ir.path(key).rsplit('/').nth(1).is_some_and(|n| n == "ifds"), "{at}: {}", ir.path(key));
            let [k] = described(key)[..] else { panic!("{at}: not one description") };
            assert_eq!(s.arrays[k].index, None, "{at}");
            Some(k)
        };
        for (i, im) in plan.images.iter().enumerate() {
            let at = format!("{name} image {i}");
            let key = match &im.source {
                Source::Pyramid(ets) => description.tile_files.iter().find(|f| f.key == ets.key).map(|f| f.header),
                Source::Ifd(f) => by_index[f.index],
            }
            .unwrap_or_else(|| panic!("{at}: no key"));
            match &im.source {
                Source::Pyramid(ets) => {
                    assert_eq!(ir.path(key), format!("{}/ets", ets.key), "{at}");
                    let found = described(key);
                    let indexes: Vec<Option<u64>> = found.iter().map(|&k| s.arrays[k].index).collect();
                    assert_eq!(indexes, (0..ets.levels.len() as u64).map(Some).collect::<Vec<_>>(), "{at}");
                    // each tile the plan lists is a row of its level's description
                    let held: Vec<Vec<u32>> = found.iter().map(|&k| rows(k)).collect();
                    for t in &ets.tiles {
                        let (element, level) = (t[0] as u32, t[3] as usize);
                        assert!(s.arrays[found[level]].grid.is_some() && held[level].contains(&element), "{at}: tile {t:?}");
                    }
                    pyramids += 1;
                    levels += found.len();
                }
                Source::Ifd(f) => {
                    let k = ifd(f.index, &at).unwrap_or_else(|| panic!("{at}: no description"));
                    assert_eq!(s.arrays[k].element, key, "{at}");
                    assert!(s.arrays[k].grid.is_some(), "{at}");
                    let strips: Vec<u32> = f.strips.iter().map(|t| t[0] as u32).collect();
                    assert_eq!(rows(k), strips, "{at}");
                    ifd_images += 1;
                }
            }
            // a stack's thumbnail, which no image presents
            if let Some(index) = im.stack.as_ref().and_then(|s| s.coarse_ifd) {
                assert!(ifd(index as usize, &at).is_some(), "{at}: no description of the thumbnail");
                thumbnails += 1;
            }
        }
        // an image left out is described where its IFD has elements
        for (i, im) in plan.not_presented.iter().enumerate() {
            match by_index.get(im.ifd).copied().flatten() {
                Some(_) => assert!(ifd(im.ifd, &format!("{name} left out {i}")).is_some()),
                None => unkeyed += 1,
            }
            left_out += 1;
        }
    }
    // the images left out with no key: an IFD the chain lacks, and one outside the tree
    assert_eq!((pyramids, levels, ifd_images, thumbnails, left_out, unkeyed), (35, 58, 12, 35, 15, 2));
}

macro_rules! reject {
    ($name:ident, $file:expr, $msg:expr) => {
        #[test]
        fn $name() {
            match run(&fixtures().join($file)) {
                Err(m) => assert!(m.to_string().starts_with($msg), "{m}"),
                Ok(_) => panic!("{} was accepted", $file),
            }
        }
    };
}

// one test per case of formats/vsi/conformance/rejects.json (build.rs)
include!(concat!(env!("OUT_DIR"), "/rejects_vsi.rs"));

/// Every `vsi_reject_*` fixture has a test above.
#[test]
fn every_reject_fixture_has_a_test() {
    let src = include_str!(concat!(env!("OUT_DIR"), "/rejects_vsi.rs"));
    for e in std::fs::read_dir(fixtures()).unwrap() {
        let path = e.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name.starts_with("vsi_reject") && name.ends_with(".vsi") {
            assert!(src.contains(&format!("\"{name}\"")), "{name} has no test");
        }
    }
}

/// The `.vsi` file `data` with a chain of `n` property sets (extended fields of type 1, each a
/// container filling its region) as the new last field of its root container, each holding the
/// next.
fn with_nested_containers(data: &[u8], n: usize) -> Vec<u8> {
    let mut b = data.to_vec();
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let flags = u32_at(&b, 8 + 16);
    // the root's last field, whose region runs to the file's end, now runs to the chain
    let mut p = 8 + 24;
    for _ in 1..flags & 0x0fff_ffff {
        p = 8 + u32_at(&b, p + 8) as usize;
    }
    let end = (b.len() - 8) as u32;
    b[p + 8..p + 12].copy_from_slice(&end.to_le_bytes());
    b[8 + 16..8 + 20].copy_from_slice(&(flags + 1).to_le_bytes());
    for k in 0..n {
        for v in [(1u32 << 28) | 1, 99, 0, 0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        let count: u32 = if k + 1 == n { 0 } else { 1 };
        b.extend_from_slice(&24u16.to_le_bytes());
        b.extend_from_slice(&21321u16.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&(24 * count as i64).to_le_bytes());
        b.extend_from_slice(&count.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
    }
    b
}

/// A slide whose metadata tree nests far deeper than the default limit reads once the caller
/// raises `vsi.max_depth`, the tree written into the root and the description, on a thread whose
/// stack is small.
#[test]
fn a_deeply_nested_tree_reads_with_its_depth_limit_raised() {
    let data = std::fs::read(fixtures().join("vsi_left_out_only_image.vsi")).unwrap();
    common::on_small_stack(move || {
        let n = 3_000;
        let files = BTreeMap::from([("s.vsi".to_string(), with_nested_containers(&data, n))]);
        let (out, description) = common::store_read(StoreFormat::Vsi, &files, &[("vsi.max_depth", 1 << 62)]).unwrap();
        let tree = r#"{"tag":99,"type":1,"fields":[{"tag":99,"type":1,"fields":"#;
        assert!(common::entry_text(&out, "zarr.json").contains(tree));
        assert!(description.matches(r#"{"tag":99,"type":1,"fields":"#).count() >= n);
        let refused = common::store_read(StoreFormat::Vsi, &files, &[]).err();
        assert_eq!(refused.and_then(|e| e.limit()), Some("vsi.max_depth"));
    });
}
