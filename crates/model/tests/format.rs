//! The file format: every field is documented, earlier forms open and are written in today's form, and stay as they are from then on.
use pn_model::serialize::{project_bytes, project_from_str};
use pn_model::validate::validate;
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

#[test]
fn every_field_is_documented() {
    let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/PROJECT_FORMAT.md")).unwrap();
    // what stands in backticks, taken apart into words
    let words: std::collections::HashSet<&str> =
        doc.split('`').skip(1).step_by(2).flat_map(|s| s.split(|c: char| !(c.is_alphanumeric() || c == '_'))).collect();
    let missing: Vec<&str> = pn_model::foreign::field_names().into_iter().filter(|n| !words.contains(n)).collect();
    assert!(missing.is_empty(), "docs/PROJECT_FORMAT.md does not mention {missing:?}");
    assert!(
        doc.contains(&format!("| `version`, `minor` | {}, {} |", pn_model::FORMAT, pn_model::FORMAT_MINOR)),
        "the version in the document"
    );
}
/// Timelines are written beside a tree of values of the rest: byte for byte what the whole tree is.
#[test]
fn the_bytes_are_those_of_the_tree_of_values() {
    let mut n = 0;
    for dir in [DIR, concat!(env!("CARGO_MANIFEST_DIR"), "/tests/damaged")] {
        for e in std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "pounce")) {
            let Ok(p) = project_from_str(&std::fs::read_to_string(e.path()).unwrap(), None) else { continue };
            for base in [None, Some(Path::new("/")), Some(Path::new(DIR))] {
                assert!(project_bytes(&p, base).unwrap() == pn_model::serialize::tree_bytes(&p, base).unwrap(), "{}", e.path().display());
            }
            n += 1
        }
    }
    let empty = pn_model::Project::default();
    assert_eq!(project_bytes(&empty, None).unwrap(), pn_model::serialize::tree_bytes(&empty, None).unwrap());
    assert!(n > 4, "{n} files");
}
/// Every form a version of Pounce has written.
#[test]
fn earlier_files_open_and_settle() {
    let mut n = 0;
    for e in std::fs::read_dir(DIR).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "pounce")) {
        let f = e.path();
        let text = std::fs::read_to_string(&f).unwrap();
        let p = project_from_str(&text, None).unwrap_or_else(|e| panic!("{}: {e:#}", f.display()));
        assert_eq!(validate(&p), Vec::<String>::new(), "{}", f.display());
        let clips = p.sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum::<usize>();
        assert!(clips > 0, "{}", f.display());
        // today's form
        let a = project_bytes(&p, None).unwrap();
        let v: serde_json::Value = serde_json::from_str(&a).unwrap();
        assert_eq!(v["minor"], pn_model::FORMAT_MINOR, "{}", f.display());
        // which stays: opened and written again it is the same, byte for byte
        let mut q = project_from_str(&a, None).unwrap();
        assert!(q.foreign.notes.iter().all(|n| !n.contains("newer")), "{:?}", q.foreign.notes);
        assert_eq!(project_bytes(&q, None).unwrap(), a, "{}", f.display());
        // nothing of the content went: every number and word of the old file is in the new one
        let old: serde_json::Value = serde_json::from_str(&text).unwrap();
        fn leaves(v: &serde_json::Value, at: &str, out: &mut Vec<(String, String)>) {
            match v {
                serde_json::Value::Object(o) => o.iter().for_each(|(k, x)| leaves(x, &format!("{at}/{k}"), out)),
                serde_json::Value::Array(l) => l.iter().enumerate().for_each(|(i, x)| leaves(x, &format!("{at}/{i}"), out)),
                x => out.push((at.into(), x.to_string())),
            }
        }
        let (mut x, mut y) = (vec![], vec![]);
        leaves(&old, "", &mut x);
        leaves(&v, "", &mut y);
        let y: std::collections::HashMap<_, _> = y.into_iter().collect();
        let gone: Vec<_> = x.iter().filter(|(k, v)| y.get(k).is_none_or(|w| w != v) && k != "/minor").collect();
        assert!(gone.is_empty(), "{}: {gone:?}", f.display());
        q.name = "x".into();
        n += 1;
    }
    assert!(n >= 2, "{n} fixtures");
}
/// Every field has the minor version that it came with: what the types have and the published version before had not stands in the row of that version in
/// the table of earlier forms. (`fields-1.13.txt`: `foreign::field_names` of the version that wrote 1.13.)
#[test]
fn every_new_field_has_its_version() {
    let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/PROJECT_FORMAT.md")).unwrap();
    let now = pn_model::foreign::field_names();
    let list = |v: &str| std::fs::read_to_string(Path::new(DIR).join(format!("fields-{v}.txt"))).unwrap();
    // what the version after it had, or what there is now
    for (v, after) in [("1.6", Some("1.7")), ("1.7", Some("1.8")), ("1.8", Some("1.9")), ("1.9", Some("1.10")), ("1.10", Some("1.11")), ("1.11", Some("1.12")), ("1.12", Some("1.13")), ("1.13", None)] {
        let row = doc.lines().find(|l| l.starts_with(&format!("| {v} |"))).unwrap_or_else(|| panic!("a row of {v}"));
        let said: std::collections::BTreeSet<&str> = row.split('|').nth(2).unwrap().split('`').skip(1).step_by(2).collect();
        let (before, then) = (list(v), after.map(list));
        let before: std::collections::BTreeSet<&str> = before.lines().collect();
        let then: Vec<&str> = then.as_ref().map_or_else(|| now.iter().copied().collect(), |t| t.lines().collect());
        let new: Vec<&str> = then.iter().filter(|n| !before.contains(*n)).copied().collect();
        // (of the version that is being made all may have names that are there already)
        // (and 1.13 had new words for a field that there was)
        assert!((after.is_none() || v == "1.12" || !new.is_empty()) && new.iter().all(|n| said.contains(n)), "the row of {v} says {said:?}, new are {new:?}");
        // (what stands beside something for older versions may have no field of its own)
        let none: Vec<&&str> = said.iter().filter(|n| !now.contains(*n) && !pn_model::twin::TWINS.iter().any(|t| t.1 == **n)).collect();
        assert!(none.is_empty(), "fields that are not there: {none:?}");
    }
    assert_eq!(pn_model::FORMAT_MINOR, 14, "a list and a row of the version that was published");
}
#[test]
#[ignore = "writes the names of the fields that there are: FIELDS=file"]
fn names_of_fields() {
    std::fs::write(std::env::var("FIELDS").unwrap(), pn_model::foreign::field_names().iter().map(|n| format!("{n}\n")).collect::<String>()).unwrap()
}
/// Files before minor version 7 had recordings of a sound field folded down: those that clips use are named once, when the file is opened, until it is saved.
#[test]
fn sound_fields_of_before_are_named() {
    use pn_model::*;
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fields-of-before");
    std::fs::create_dir_all(&d).unwrap();
    let mut p = Project::default();
    // a sound field beside stereo, of which the stereo is heard; the field of another one; a field of a recording that no clip uses
    let mut add = |n: &str, layouts: &[&str]| {
        let audio = layouts
            .iter()
            .map(|l| AudioStream {
                layout: (*l).into(),
                channels: if *l == "stereo" { 2 } else { 4 },
                sample_rate: 48000,
                ..Default::default()
            })
            .collect();
        p.add_media(MediaItem {
            name: n.into(),
            path: d.join(n).to_string_lossy().into(),
            offline: true,
            info: MediaInfo { audio, ..Default::default() },
            ..Default::default()
        })
    };
    let (phone, field, _) =
        (add("phone.mov", &["stereo", "ambisonic 1"]), add("field.wav", &["ambisonic 1 b-format"]), add("unused.wav", &["ambisonic 1"]));
    let clip = |p: &mut Project, media, stream, start: i64| {
        std::sync::Arc::new(Clip {
            id: p.new_id(),
            media,
            stream,
            start: pn_base::Time::SECOND * start,
            dur: pn_base::Time::SECOND,
            ..Default::default()
        })
    };
    let clips = vec![clip(&mut p, phone, 0, 0), clip(&mut p, field, 0, 1)];
    let id = p.new_id();
    let s = p.add_sequence(Sequence {
        audio: vec![std::sync::Arc::new(Track { id, kind: TrackKind::Audio, clips, ..Default::default() })],
        ..Default::default()
    });
    let said = |p: &Project, minor: u32| {
        let mut v: serde_json::Value = serde_json::from_str(&project_bytes(p, None).unwrap()).unwrap();
        v["minor"] = serde_json::json!(minor);
        project_from_str(&v.to_string(), None)
            .unwrap()
            .foreign
            .notes
            .iter()
            .filter(|n| n.contains("sound field"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(said(&p, 7).is_empty(), "a file of now");
    let n = said(&p, 6);
    assert!(n.len() == 1 && n[0].starts_with("1 recording(s) of a sound field") && n[0].ends_with(&format!(": media:{field}")), "{n:?}");
    // the field of the phone is chosen
    let q = p.seq_mut(s).unwrap();
    let t = std::sync::Arc::make_mut(&mut q.audio[0]);
    std::sync::Arc::make_mut(&mut t.clips[0]).stream = 1;
    let n = said(&p, 3);
    assert!(n.len() == 1 && n[0].starts_with("2 recording(s)"), "{n:?}");
}
/// Files before minor version 9 had masks of skin, hair, clothes and parts of faces that are found otherwise now: the media that have any, by a grade, another version of it or their group,
/// are named once, when the file is opened, until it is saved. Other masks are none of them.
#[test]
fn masks_of_people_of_before_are_named() {
    use pn_model::*;
    use std::sync::Arc;
    let mut p = Project::default();
    let media: Vec<_> = ["hair.jpg", "lips.jpg", "set.jpg", "sky.jpg", "plain.jpg"].iter().map(|n| p.add_media(MediaItem { name: (*n).into(), path: format!("/nowhere/{n}"), offline: true, ..Default::default() })).collect();
    let mut grade = |of: OutlineOf| {
        let (id, w) = (p.new_id(), p.new_id());
        let window = Window { id: w, kind: WindowType::Matte, outline: Some(Outline { of, ..Default::default() }), ..Default::default() };
        Arc::new(Grade { nodes: vec![Node { id, inputs: vec![0], windows: vec![window], ..Default::default() }], output: id, ..Default::default() })
    };
    let (hair, lips, skin, sky) = (grade(OutlineOf::Hair), grade(OutlineOf::Lips), grade(OutlineOf::Skin), grade(OutlineOf::Sky));
    let group = p.new_id();
    p.groups.push(GradeGroup { id: group, name: "Set".into(), post: Some(skin), ..Default::default() });
    let mut clips: Vec<Clip> = media.iter().enumerate().map(|(i, m)| Clip { id: p.new_id(), media: *m, start: pn_base::Time::SECOND * i as i64, dur: pn_base::Time::SECOND, ..Default::default() }).collect();
    clips[0].grade = Some(hair);
    clips[1].versions = vec![lips];
    clips[2].group = group;
    clips[3].grade = Some(sky);
    let id = p.new_id();
    p.add_sequence(Sequence { video: vec![Arc::new(Track { id, kind: TrackKind::Video, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() })], ..Default::default() });
    let said = |minor: u32| {
        let mut v: serde_json::Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
        v["minor"] = serde_json::json!(minor);
        let q = project_from_str(&v.to_string(), None).unwrap();
        q.foreign.notes.iter().filter(|n| n.contains("masks of skin")).cloned().collect::<Vec<_>>()
    };
    assert!(said(9).is_empty(), "a file of now");
    let n = said(8);
    let names = media[..3].iter().map(|m| format!("media:{m}")).collect::<Vec<_>>().join(", ");
    assert!(n.len() == 1 && n[0].starts_with("3 media have masks of skin") && n[0].ends_with(&format!(": {names}")), "{n:?}")
}
