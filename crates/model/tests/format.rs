//! The file format: every field is documented, earlier forms open and are written in today's form, and stay as they are from then on.
use pn_model::serialize::{project_bytes, project_from_str};
use pn_model::validate::validate;
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

#[test]
fn every_field_is_documented() {
    let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/PROJECT_FORMAT.md")).unwrap();
    // what stands in backticks, taken apart into words
    let words: std::collections::HashSet<&str> = doc.split('`').skip(1).step_by(2).flat_map(|s| s.split(|c: char| !(c.is_alphanumeric() || c == '_'))).collect();
    let missing: Vec<&str> = pn_model::foreign::field_names().into_iter().filter(|n| !words.contains(n)).collect();
    assert!(missing.is_empty(), "docs/PROJECT_FORMAT.md does not mention {missing:?}");
    assert!(doc.contains(&format!("| `version`, `minor` | {}, {} |", pn_model::FORMAT, pn_model::FORMAT_MINOR)), "the version in the document");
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
