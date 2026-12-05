//! Choosing a file's profile apart from parsing it (src/run/choose.rs; spec/zarrify.md §1.2
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): over every file fixture a
//! manifest gives a profile, the chooser, from the file's bytes alone, gives that profile. A profile
//! with no detector of its own (no place in the registry's `sniff` order) is still chosen by its
//! container's parser (its `chosen_by`), so the chooser gives the container for its files, until it
//! has one.

mod common;

use std::io::{Read, Seek, SeekFrom};

use refkv_core::formats::refinements::chosen_by;
use refkv_core::run::choose::choose;
use refkv_core::run::Format;

/// The profile the chooser should give a file the manifest gives `profile`: the profile itself,
/// when it has a detector; its container, when its container's parser still chooses it; None for a
/// profile no file input has.
fn expected(profile: &str) -> Option<&'static str> {
    let f = Format::from_name(profile)?;
    if Format::SNIFFED.contains(&f) {
        return Some(f.name());
    }
    chosen_by(profile).and_then(Format::from_name).filter(|c| Format::SNIFFED.contains(c)).map(Format::name)
}

#[test]
fn the_chooser_gives_each_file_fixture_its_manifests_profile() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let manifest = e.unwrap().path().join("conformance/manifest.jsonl");
        let Ok(text) = std::fs::read_to_string(&manifest) else { continue };
        for line in text.lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (Some(key), Some(profile)) = (v["input"].as_str(), v["plain"]["profile"].as_str()) else { continue };
            let path = common::fixture(key);
            if !path.is_file() {
                continue;
            }
            let Some(want) = expected(profile) else { continue };
            let mut file = std::fs::File::open(&path).unwrap();
            let size = file.metadata().unwrap().len();
            let got = choose(size, |o, n| {
                let mut b = vec![0; n as usize];
                file.seek(SeekFrom::Start(o)).unwrap();
                file.read_exact(&mut b).unwrap();
                Ok(b)
            });
            checked += 1;
            match got {
                Ok(Some((f, _))) if f.name() == want => {}
                other => wrong.push(format!("{key}: {:?}, not {want}", other.map(|c| c.map(|(f, _)| f.name())))),
            }
        }
    }
    assert!(checked > 1000, "only {checked} file fixtures");
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}
