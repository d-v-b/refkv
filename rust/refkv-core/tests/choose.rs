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

/// Each file fixture a format's manifest gives a profile, by its key in key order, and the profile.
fn file_fixtures() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let manifest = e.unwrap().path().join("conformance/manifest.jsonl");
        let Ok(text) = std::fs::read_to_string(&manifest) else { continue };
        for line in text.lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (Some(key), Some(profile)) = (v["input"].as_str(), v["plain"]["profile"].as_str()) else { continue };
            if common::fixture(key).is_file() {
                out.push((key.to_string(), profile.to_string()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn the_chooser_gives_each_file_fixture_its_manifests_profile() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for (key, profile) in file_fixtures() {
        let Some(want) = expected(&profile) else { continue };
        let mut file = std::fs::File::open(common::fixture(&key)).unwrap();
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
    assert!(checked > 1000, "only {checked} file fixtures");
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Drives a chooser over `data`, the host holding its first `held` bytes: the ranges it read, and
/// its choice.
fn driven(data: &[u8], held: usize) -> (Vec<(u64, u64)>, Option<&'static str>) {
    use refkv_core::run::choose::{Choice, Chooser};
    let mut c = Chooser::new(data[..held].to_vec(), data.len() as u64);
    let mut reads = Vec::new();
    loop {
        match c.step().unwrap() {
            Choice::Read(r) => {
                for (o, n) in r {
                    reads.push((o, n));
                    c.feed(o, data[o as usize..(o + n) as usize].to_vec());
                }
            }
            Choice::Chosen(f) => return (reads, Some(f.name())),
            Choice::None => return (reads, None),
        }
    }
}

#[test]
fn the_chooser_reads_the_first_bytes_it_needs_past_those_held() {
    let signed = std::fs::read(common::fixture(&signed())).unwrap();
    let (_, profile) = driven(&signed, 0);
    assert!(profile.is_some() && signed.len() > 8);
    let none = vec![0u8; 100_000];
    let cases: [(&[u8], usize, Option<(u64, u64)>, Option<&str>); 7] = [
        // a signature: the first 552 bytes, past those held
        (&signed, 0, Some((0, 552.min(signed.len() as u64))), profile),
        (&signed, 8, Some((8, 552.min(signed.len() as u64) - 8)), profile),
        (&signed, signed.len(), None, profile),
        // no profile: the first 552 bytes, then the first 65,600 for the late signatures
        (&none, 0, Some((0, 552)), None),
        (&none, 1000, Some((1000, 64_600)), None),
        (&none, 70_000, None, None),
        // a file shorter than 552 bytes: all of it
        (&none[..10], 0, Some((0, 10)), None),
    ];
    for (data, held, first, want) in cases {
        let (reads, got) = driven(data, held);
        assert_eq!(got, want, "held {held}");
        assert_eq!(reads.first().copied(), first, "held {held}");
        assert!(reads.iter().all(|&(o, _)| o >= held as u64), "held {held}: {reads:?} reads held bytes");
        if std::ptr::eq(data, none.as_slice()) && held < 552 {
            assert_eq!(reads.len(), 2, "held {held}: {reads:?}");
        }
    }
}

#[test]
fn a_host_that_gives_fewer_first_bytes_than_asked_is_an_internal_error() {
    use refkv_core::run::choose::{Choice, Chooser};
    let mut c = Chooser::new(Vec::new(), 100_000);
    assert_eq!(c.step().unwrap(), Choice::Read(vec![(0, 552)]));
    c.feed(0, vec![0; 100]);
    let e = c.step().unwrap_err().to_string();
    assert!(e.contains("the host gave 100 of the file's first 552 bytes"), "{e}");
}

/// The chooser over the fixture `key` within the caller's limits `set`: its choice, and what it
/// asked for (`Chooser::reads`).
fn chosen_within(key: &str, set: &[(&str, u64)]) -> refkv_core::error::Res<(Option<&'static str>, (u64, u64))> {
    use refkv_core::run::choose::{Choice, Chooser};
    let data = std::fs::read(common::fixture(key)).unwrap();
    let limits = refkv_core::limits::Limits::new(set.iter().copied()).unwrap();
    let mut c = Chooser::limited(Vec::new(), data.len() as u64, &limits);
    loop {
        match c.step()? {
            Choice::Read(r) => {
                for (o, n) in r {
                    c.feed(o, data[o as usize..(o + n) as usize].to_vec());
                }
            }
            Choice::Chosen(f) => return Ok((Some(f.name()), c.reads())),
            Choice::None => return Ok((None, c.reads())),
        }
    }
}

/// The first file fixture, in key order, that the chooser gives a profile: one whose detector reads
/// past the file's first bytes, a round of reads (refused at `choose_rounds` 0), or one whose
/// signature is in them (one read). The fixtures are the formats' own, found by what the chooser
/// does with them, not named.
fn needs_a_round() -> String {
    first_chosen(|key| chosen_within(key, &[("choose_rounds", 0)]).is_err())
}

/// See [`needs_a_round`].
fn signed() -> String {
    first_chosen(|key| matches!(chosen_within(key, &[]), Ok((_, (1, _)))))
}

/// The first file fixture, in key order, that the chooser gives a profile and `pred` holds of.
fn first_chosen(pred: impl Fn(&str) -> bool) -> String {
    file_fixtures().into_iter().map(|(key, _)| key)
        .find(|key| matches!(chosen_within(key, &[]), Ok((Some(_), _))) && pred(key))
        .expect("a file fixture the chooser reads so")
}

/// The chooser reads within the caller's limits (spec/zarrify.md §1.10
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>): each range it asks for
/// is a request of its bytes, and raised limits choose as the defaults do.
#[test]
fn the_chooser_reads_within_the_callers_limits() {
    let (needs_a_round, signed) = (needs_a_round(), signed());
    for key in [needs_a_round.as_str(), signed.as_str()] {
        let data = std::fs::read(common::fixture(key)).unwrap();
        let mut asked = (0, 0);
        let plain = choose(data.len() as u64, |o, n| {
            asked = (asked.0 + 1, asked.1 + n);
            Ok(data[o as usize..(o + n) as usize].to_vec())
        }).unwrap().map(|(f, _)| f.name());
        assert_eq!(chosen_within(key, &[]).unwrap(), (plain, asked), "{key}");
        let raised = [("choose_rounds", 1 << 62), ("requests", 1 << 62), ("bytes_read", 1 << 62)];
        assert_eq!(chosen_within(key, &raised).unwrap(), (plain, asked), "{key}");
        let exact = [("choose_rounds", 16), ("requests", asked.0), ("bytes_read", asked.1)];
        assert_eq!(chosen_within(key, &exact).unwrap(), (plain, asked), "{key}");
    }
}

#[test]
fn a_choice_past_choose_rounds_is_refused_naming_it() {
    assert_eq!(chosen_within(&needs_a_round(), &[("choose_rounds", 0)]).err(), Some(refkv_core::error::Error::over("choose_rounds",
        "the profile could not be chosen in 0 rounds of reads: name the input's profile, which is then not chosen, or raise the limit")));
}

#[test]
fn a_choice_past_requests_is_refused_naming_it() {
    assert_eq!(chosen_within(&signed(), &[("requests", 0)]).err(), Some(refkv_core::error::Error::over("requests", "more than 0 reads")));
}

#[test]
fn a_choice_past_bytes_read_is_refused_naming_it() {
    assert_eq!(chosen_within(&signed(), &[("bytes_read", 10)]).err(), Some(refkv_core::error::Error::over("bytes_read", "more than 10 read")));
}
