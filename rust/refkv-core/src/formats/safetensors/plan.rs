//! refkv's plan of a safetensors file or store (formats/safetensors/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#4-the-hierarchy>, §9.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#91-the-hierarchy>,
//! §9.2 <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#92-source-metadata>):
//! the convention's decisions, made from the parser's description alone (§8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#85-the-description>, §9.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#97-the-description>):
//! which tensors are presented, at which paths, and why the others are not; the groups their paths
//! make; each presented tensor's Zarr data type, fill value and element bits; the source metadata;
//! and, of a store, which shards are presented, the groups of their keys, whether each index agrees
//! with the shards, and which objects are referenced whole. The projection
//! (`src/formats/safetensors/project.rs`) writes the hierarchy from it; a layout that wants another
//! hierarchy makes its own from the description.

use crate::error::Error;

use crate::formats::safetensors::description::{Description, StoreDescription};
use crate::rules::{self, Rules};
use serde_json::{json, Map, Value as J};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn rules() -> &'static Rules {
    rules::of("safetensors")
}

/// refkv's plan of a file (or of a shard): `own`, the source metadata, each tensor with its `path`
/// or its `reason`; `arrays`, each presented tensor; `groups`, the groups the paths make; and
/// `unpresented`, the reason of each tensor not presented, in the header's order. Its source
/// metadata is as deep as the header nests a tensor's other members: it is copied and dropped a
/// level at a time.
#[derive(Debug)]
pub struct Plan {
    pub own: Map<String, J>,
    pub arrays: Vec<PlannedArray>,
    pub groups: BTreeSet<String>,
    pub unpresented: Vec<&'static str>,
}

impl Drop for Plan {
    fn drop(&mut self) {
        crate::infra::deep::drop_json(J::Object(std::mem::take(&mut self.own)));
    }
}

impl Clone for Plan {
    fn clone(&self) -> Plan {
        let own = self.own.iter().map(|(k, v)| (k.clone(), crate::infra::deep::clone_json(v))).collect();
        Plan { own, arrays: self.arrays.clone(), groups: self.groups.clone(), unpresented: self.unpresented.clone() }
    }
}

/// A presented tensor: its `path`, `index` (its position in the header), `offset` and
/// `length` (its bytes, from the file's start), `dtype`, Zarr `data_type`,
/// element `bits`, `fill` value and `shape`.
#[derive(Clone, Debug)]
pub struct PlannedArray {
    pub path: String,
    pub index: usize,
    pub offset: u64,
    pub length: u64,
    pub dtype: String,
    pub data_type: J,
    pub bits: u64,
    pub fill: J,
    pub shape: Vec<u64>,
}

/// refkv's plan of a store: `own`, the store's source metadata; `shards`, each presented shard;
/// `dirs`, the groups above them; `others`, each object referenced whole, its key and size; and
/// `unpresented`, the count of shards not presented.
#[derive(Clone, Debug)]
pub struct StorePlan {
    pub own: Map<String, J>,
    pub shards: Vec<PlannedShard>,
    pub dirs: BTreeSet<String>,
    pub others: Vec<(String, u64)>,
    pub unpresented: usize,
}

/// `own` holds the store's configurations, as deep as they nest: it drops a level at a time
/// (`crate::infra::deep`).
impl Drop for StorePlan {
    fn drop(&mut self) {
        crate::infra::deep::drop_json(J::Object(std::mem::take(&mut self.own)));
    }
}

/// A presented shard: its key, its group's path, and its file plan.
#[derive(Clone, Debug)]
pub struct PlannedShard {
    pub key: String,
    pub path: String,
    pub planned: Plan,
}

/// A tensor's path, its name with `/` between node names, or why it has none (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#41-paths>).
pub fn tensor_path(name: &str) -> Result<String, &'static str> {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == ".." || p.starts_with("__") || *p == "zarr.json") {
        return Err("name");
    }
    if parts[0] == crate::out::SOURCE_NODE {
        return Err("reserved");
    }
    Ok(name.to_string())
}

/// The proper prefixes of a path that end before one of its `/`: the groups that hold it.
fn groups_of(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(move |(i, _)| &path[..i])
}

/// The plan of a file (or of a shard) whose header the description `header` gives (§8.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#85-the-description>).
pub fn plan(header: &Description) -> crate::error::Res<Plan> {
    let r = rules();
    let n_header = header.header_length;
    let tensors = &header.tensors;
    let mut paths: Vec<Result<String, &'static str>> = tensors.iter().map(|t| tensor_path(&t.name)).collect();
    // a path that is another's group is no array's
    let held: BTreeSet<String> = paths.iter().filter_map(|p| p.as_deref().ok()).flat_map(groups_of).map(str::to_string).collect();
    for p in paths.iter_mut() {
        if p.as_ref().is_ok_and(|p| held.contains(p)) {
            *p = Err("path");
        }
    }
    let groups: BTreeSet<String> = paths.iter().filter_map(|p| p.as_deref().ok()).flat_map(groups_of).map(str::to_string).collect();
    let mut arrays = Vec::new();
    // each tensor's record, which drops a level at a time should the plan stop
    let mut listed = crate::infra::deep::Values::default();
    let mut unpresented = Vec::new();
    for (i, (t, p)) in tensors.iter().zip(&paths).enumerate() {
        let mut j = crate::infra::deep::Members::default();
        j.insert("name".into(), json!(t.name));
        j.insert("dtype".into(), json!(t.dtype));
        j.insert("shape".into(), json!(t.shape));
        j.insert("data_offsets".into(), json!(t.data_offsets));
        if let Some(extra) = &t.extra {
            j.insert("extra".into(), crate::infra::deep::clone_json(extra));
        }
        match p {
            Ok(p) => {
                j.insert("path".into(), json!(p));
                let dtype = t.dtype.as_str();
                let ty = r.entry("types", dtype).ok_or_else(|| Error::internal(format!("an unknown data type {dtype}")))?;
                let [begin, end] = t.data_offsets;
                arrays.push(PlannedArray {
                    path: p.clone(), index: i, offset: 8 + n_header + begin,
                    length: end - begin, dtype: dtype.to_string(), data_type: ty["dtype"].clone(), bits: ty["bits"].as_u64().unwrap_or(0),
                    fill: ty["fill"].clone(), shape: t.shape.clone(),
                });
            }
            Err(why) => {
                j.insert("reason".into(), json!(why));
                unpresented.push(*why);
            }
        }
        listed.push(J::Object(j.take()));
    }
    let mut own = Map::new();
    own.insert("header_length".into(), json!(n_header));
    if let Some(m) = header.metadata.as_ref().filter(|m| !m.is_null()) {
        own.insert("metadata".into(), m.clone());
    }
    own.insert("tensors".into(), J::Array(listed.take()));
    Ok(Plan { own, arrays, groups, unpresented })
}

/// The directory of a key: its prefix before its last `/` (the root's, empty).
fn dir_of(key: &str) -> &str {
    key.rfind('/').map_or("", |i| &key[..i])
}

/// The key of a sharded checkpoint's index.
fn is_index(key: &str) -> bool {
    key.ends_with(".safetensors.index.json")
}

/// The path of a shard's group, its key, or why it has none: a key segment that is not a Zarr
/// node name, or a first segment `refkv_source` (§9.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#91-the-hierarchy>).
fn shard_path(key: &str) -> crate::error::Res<String> {
    if key.split('/').any(|p| p.starts_with("__") || p == "zarr.json") {
        return Err(Error::rejected("name: a segment of its key is not a Zarr node name"));
    }
    if key.split('/').next() == Some(crate::out::SOURCE_NODE) {
        return Err(Error::rejected(format!("reserved: its key starts with {}", crate::out::SOURCE_NODE)));
    }
    Ok(key.to_string())
}

/// The plan of a store whose description is `description` (§9.7
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#97-the-description>) and
/// whose listing is `listing` (each key and size): `own`, the store's source metadata (§9.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#92-source-metadata>);
/// `shards`, each presented shard's `key`, `path` and `planned`, its file plan; `dirs`, the groups
/// above them; and `others`, each object referenced whole, `[key, size]`.
pub fn plan_store(description: &StoreDescription, listing: &[(String, u64)]) -> crate::error::Res<StorePlan> {
    let shards = &description.shards;
    // a shard whose key is another shard's directory has no group (S3 allows `a` and `a/b`)
    let shard_dirs: BTreeSet<&str> = shards.iter().map(|s| s.key.as_str()).flat_map(groups_of).collect();
    let mut files = Vec::new();
    let mut presented: Vec<PlannedShard> = Vec::new();
    let mut unpresented = 0;
    let mut tensors_of: HashMap<String, BTreeSet<String>> = HashMap::new();
    for s in shards {
        let key = s.key.as_str();
        let path = match s.error.as_deref() {
            Some(why) => Err(Error::rejected(why)),
            None if shard_dirs.contains(key) => Err(Error::rejected("path: its key is another shard's directory")),
            None => shard_path(key),
        };
        match path {
            Ok(path) => {
                let header = s.header.as_ref().ok_or_else(|| Error::internal("a shard with no header"))?;
                let planned = plan(header)?;
                let names = header.tensors.iter().map(|t| t.name.clone()).collect();
                tensors_of.insert(key.to_string(), names);
                files.push(json!({"key": key, "path": path}));
                presented.push(PlannedShard { key: key.to_string(), path, planned });
            }
            Err(why) => {
                files.push(json!({"key": key, "reason": why.to_string()}));
                unpresented += 1;
            }
        }
    }
    let mut indexes = Vec::new();
    let mut configs = Vec::new();
    let mut held = BTreeSet::new();
    for d in &description.documents {
        let key = d.key.as_str();
        let Some(text) = d.json.as_deref() else {
            let record = json!({"key": key, "problem": d.error});
            if is_index(key) { indexes.push(record) } else { configs.push(record) }
            continue;
        };
        held.insert(key);
        // as deep as it nests (`deep::from_str`; the document was read within `json_depth`). serde
        // holds no string with an unpaired surrogate escape: a document of one is null
        let value: J = crate::infra::deep::from_str(text, &crate::infra::json::Within::OWN).unwrap_or_default();
        if is_index(key) {
            indexes.push(index_record(key, &value, &tensors_of));
            crate::infra::deep::drop_json(value);
        } else {
            configs.push(crate::infra::deep::object([("key", json!(key)), ("config", value)]));
        }
    }
    let presented_keys: BTreeSet<&str> = presented.iter().map(|p| p.key.as_str()).collect();
    let others: Vec<(String, u64)> = listing.iter()
        .filter(|(k, size)| !held.contains(k.as_str()) && !presented_keys.contains(k.as_str()) && *size > 0)
        .cloned()
        .collect();
    let dirs: BTreeSet<String> = presented.iter().flat_map(|p| groups_of(&p.path)).map(str::to_string).collect();
    let mut own = Map::new();
    own.insert("files".into(), J::Array(files));
    if !indexes.is_empty() {
        own.insert("indexes".into(), J::Array(indexes));
    }
    if !configs.is_empty() {
        own.insert("configs".into(), J::Array(configs));
    }
    Ok(StorePlan { own, shards: presented, dirs, others, unpresented })
}

/// An index's record (§9.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#92-source-metadata>): its
/// `metadata`, and how its `weight_map` disagrees with the presented shards beside it, whose
/// headers decide.
fn index_record(key: &str, value: &J, tensors_of: &HashMap<String, BTreeSet<String>>) -> J {
    let dir = dir_of(key);
    let mut problems = Vec::new();
    let mut listed: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    match value["weight_map"].as_object() {
        None => problems.push("it has no weight_map object".to_string()),
        Some(map) => {
            for (tensor, file) in map {
                let Some(file) = file.as_str() else {
                    problems.push(format!("{tensor:?} names no file"));
                    continue;
                };
                let shard = if dir.is_empty() { file.to_string() } else { format!("{dir}/{file}") };
                match tensors_of.get(&shard) {
                    None => problems.push(format!("{tensor:?} is in {file:?}, which is not a presented shard")),
                    Some(names) if !names.contains(tensor) => problems.push(format!("{tensor:?} is not in {file:?}")),
                    Some(_) => {
                        listed.entry(file).or_default().insert(tensor.as_str());
                    }
                }
            }
            for (file, set) in &listed {
                let shard = if dir.is_empty() { file.to_string() } else { format!("{dir}/{file}") };
                if let Some(names) = tensors_of.get(&shard) {
                    let missing = names.iter().filter(|n| !set.contains(n.as_str())).count();
                    if missing > 0 {
                        problems.push(format!("{missing} tensors of {file:?} are not in its weight_map"));
                    }
                }
            }
        }
    }
    let count = problems.len();
    problems.truncate(20);
    let mut r = json!({"key": key, "agrees": count == 0});
    if let Some(m) = value.get("metadata") {
        r["metadata"] = m.clone();
    }
    if count > 0 {
        r["problems"] = json!(problems);
        r["problem_count"] = json!(count);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name is a tensor's path when its segments are Zarr node names and its first is not
    /// `refkv_source`.
    #[test]
    fn tensor_paths() {
        assert_eq!(tensor_path("a/b.c"), Ok("a/b.c".into()));
        for (name, why) in [("", "name"), ("a//b", "name"), ("./a", "name"), ("__x", "name"), ("a/zarr.json", "name"), ("refkv_source/x", "reserved")] {
            assert_eq!(tensor_path(name), Err(why), "{name}");
        }
    }

    /// A tensor whose path is another's group is not presented, and a shard whose key is another
    /// shard's directory neither.
    #[test]
    fn a_path_that_is_a_group_is_no_arrays() {
        use crate::formats::safetensors::description::{Elements, Shard, Tensor};
        let t = |name: &str| Tensor { name: name.into(), dtype: "U8".into(), shape: vec![1], data_offsets: [0, 1], extra: None };
        let header = Description {
            header_length: 2, metadata: None, tensors: vec![t("a"), t("a/b")], elements: Elements { length: 1, header: 2, tensors: vec![Some(5), Some(6)] },
        };
        let p = plan(&header).unwrap();
        assert_eq!(p.own["tensors"][0]["reason"], "path");
        assert_eq!(p.arrays.len(), 1);
        assert_eq!(p.groups, BTreeSet::from(["a".to_string()]));
        let shard = |key: &str, object, header, error: Option<&str>| Shard { key: key.into(), object, header, error: error.map(str::to_string) };
        let store = StoreDescription { shards: vec![shard("a", 1, Some(header), None), shard("a/b", 2, None, Some("short"))], documents: Vec::new(), ignored: Vec::new() };
        let s = plan_store(&store, &[("a".into(), 9), ("a/b".into(), 3)]).unwrap();
        assert_eq!(s.own["files"][0]["reason"], "path: its key is another shard's directory");
        assert_eq!(s.own["files"][1]["reason"], "short");
        assert_eq!(s.others, vec![("a".to_string(), 9), ("a/b".to_string(), 3)]);
    }
}
