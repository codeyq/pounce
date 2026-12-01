//! Cards copied into several places with checksums, a list of what was done, and lists of checksums held against what lies there (media-clone-verify),
//! as a person and an agent call it. (What is copied how: engine/src/clones.rs.)
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn card(k: &Kit) -> PathBuf {
    let d = k.dir.join("CARD A");
    std::fs::create_dir_all(d.join("CLIP")).unwrap();
    let wav = |hz: f32| {
        let f = d.join(format!("CLIP/C{hz:04}.WAV"));
        let s: Vec<f32> = (0..24_000).flat_map(|n| [(n as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * 0.2; 2]).collect();
        pn_audio::offline::write_wav(&f, 48_000, 2, 24, &s).unwrap();
    };
    wav(300.0);
    wav(700.0);
    std::fs::write(d.join("CLIP/C0300.XML"), b"<a/>").unwrap();
    d
}
fn all(v: &Value, key: &str) -> Vec<bool> {
    v["places"].as_array().unwrap().iter().map(|p| p[key].as_bool().unwrap()).collect()
}
/// Two sums, three places: each has everything and its own list that holds; the list for people has a line for every file in every place; what is imported
/// is from the first place, once; nothing is imported by clone.
#[test]
fn a_card_goes_into_several_places() {
    for sum in ["xxh64", "md5"] {
        let k = empty(&format!("b-clone-{sum}"));
        let c = card(&k);
        let to = [k.dir.join("Disk 1"), k.dir.join("Disk 2"), k.dir.join("Disk 3")];
        to.iter().for_each(|t| std::fs::create_dir_all(t).unwrap());
        let report = k.dir.join("copies.csv");
        let dry = k.ok("media_manage", json!({"op": "clone", "paths": [c], "to": to[0], "also": [to[1], to[2]], "name": "DAY 1", "dry_run": true}));
        assert!(dry["folders"].as_array().unwrap().len() == 3 && !to[0].join("DAY 1").exists(), "{dry}");
        let r = k.ok("media_manage", json!({"op": "clone", "paths": [c], "to": to[0], "also": [to[1], to[2]], "name": "DAY 1", "verify": sum, "report": report}));
        assert_eq!((r["proven"].as_bool(), r["complete"].as_bool(), all(&r, "proven")), (Some(true), Some(true), vec![true; 3]), "{r}");
        assert!(k.p().media.is_empty(), "clone imports nothing");
        for (t, p) in to.iter().zip(r["places"].as_array().unwrap()) {
            assert_eq!((Path::new(p["folder"].as_str().unwrap()), p["copied"].as_u64(), p["verified"].as_u64()), (&*t.join("DAY 1"), Some(3), Some(3)), "{p}");
            let v = k.ok("media_manage", json!({"op": "verify", "path": p["checksums"]}));
            assert_eq!((v["ok"].as_bool(), v["files"].as_u64(), v["bad_count"].as_u64()), (Some(true), Some(3), Some(0)), "{v}");
            let text = std::fs::read_to_string(p["checksums"].as_str().unwrap()).unwrap();
            assert_eq!(text.matches(if sum == "md5" { "<md5>" } else { "<xxhash64be>" }).count(), 3, "{text}");
        }
        let text = std::fs::read_to_string(&report).unwrap();
        for n in ["C0300.WAV", "C0700.WAV", "C0300.XML"] {
            assert_eq!(text.matches(n).count(), 3, "{n}: {text}");
        }
        assert_eq!(text.matches("copied").count(), 9, "{text}");
        // the same again: it is there already, and that is said
        let r = k.ok("media_ingest", json!({"paths": [c], "to": to[0], "also": [to[1]], "name": "DAY 1", "verify": sum}));
        assert_eq!((r["copied"].as_u64(), r["already_there"].as_u64(), r["proven"].as_bool(), r["imported"].as_array().map(Vec::len)), (Some(0), Some(3), Some(true), Some(2)), "{r}");
        assert!(k.p().media.values().all(|m| Path::new(&m.path).starts_with(&to[0])));
        for kind in ["html", "pdf"] {
            let f = k.dir.join(format!("copies.{kind}"));
            k.ok("media_manage", json!({"op": "clone", "paths": [c], "to": k.dir.join(kind), "report": f}));
            assert!(std::fs::metadata(&f).unwrap().len() > 500, "{kind}");
        }
    }
}
/// One bit that flips on a disk is found, in the file that has it; a file that is gone too; a folder stands for the lists in it.
#[test]
fn a_flipped_bit_is_found() {
    let k = empty("b-clone-bit");
    let c = card(&k);
    let r = k.ok("media_manage", json!({"op": "clone", "paths": [c], "to": k.dir.join("Disk"), "name": "X"}));
    let folder = PathBuf::from(r["folder"].as_str().unwrap());
    let of = |v: &Value| -> Vec<String> { v["bad"].as_array().unwrap().iter().map(|b| format!("{} {}", b["file"].as_str().unwrap(), b["state"].as_str().unwrap().split(':').next().unwrap())).collect() };
    assert_eq!(k.ok("media_manage", json!({"op": "verify", "path": folder}))["ok"], true);
    let f = folder.join("CARD A/CLIP/C0700.WAV");
    let mut d = std::fs::read(&f).unwrap();
    d[40_000] ^= 4;
    std::fs::write(&f, d).unwrap();
    std::fs::remove_file(folder.join("CARD A/CLIP/C0300.XML")).unwrap();
    let v = k.ok("media_manage", json!({"op": "verify", "path": folder}));
    let mut bad = of(&v);
    bad.sort();
    assert!(v["ok"] == false && bad.len() == 2 && bad[0].contains("C0300.XML missing") && bad[1].contains("C0700.WAV differs"), "{v}");
    let e = k.no("media_manage", json!({"op": "verify", "path": c}));
    assert!(e.contains("no checksum list"), "{e}");
}
/// A place that cannot be written does not keep the others from theirs: what is there is imported, and nobody is told that all is proven.
#[test]
fn a_place_that_fails_is_said() {
    let k = empty("b-clone-fail");
    let c = card(&k);
    let (a, b) = (k.dir.join("Disk 1"), k.dir.join("Disk 2"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::write(&b, b"a file, no folder").unwrap();
    let r = k.ok("media_ingest", json!({"paths": [c], "to": a, "also": [b], "name": "X"}));
    assert_eq!((r["proven"].as_bool(), r["complete"].as_bool(), all(&r, "proven")), (Some(false), Some(false), vec![true, false]), "{r}");
    assert!(r["places"][1]["error"].as_str().is_some_and(|e| !e.is_empty()) && r["imported"].as_array().unwrap().len() == 2, "{r}");
    // the first one fails: the copies of the second are imported
    let k = empty("b-clone-fail2");
    let c = card(&k);
    let (a, b) = (k.dir.join("Disk 1"), k.dir.join("Disk 2"));
    std::fs::write(&a, b"a file, no folder").unwrap();
    let r = k.ok("media_ingest", json!({"paths": [c], "to": a, "also": [b], "name": "X"}));
    assert!(r["proven"] == false && k.p().media.values().all(|m| Path::new(&m.path).starts_with(&b)) && k.p().media.len() == 2, "{r}");
    // none of them
    let e = k.no("media_manage", json!({"op": "clone", "paths": [c], "to": a, "name": "X"}));
    assert!(e.contains("Disk 1"), "{e}");
    // two places that are one
    let e = k.no("media_manage", json!({"op": "clone", "paths": [c], "to": b, "also": [b], "name": "X"}));
    assert!(e.contains("one place"), "{e}");
    // a list that is none, before anything is copied
    let e = k.no("media_manage", json!({"op": "clone", "paths": [c], "to": k.dir.join("Z"), "report": k.dir.join("x.doc")}));
    assert!(e.contains(".csv") && !k.dir.join("Z").exists(), "{e}");
}
