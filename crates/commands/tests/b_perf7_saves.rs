//! What a save does for timelines that nothing was done to since the last one: nothing . Seen by a copy that was spoilt behind Pounce's back, with the same size and date: who
//! reads it finds that out, and makes another.
mod common;
use common::*;
use pn_base::*;
use serde_json::json;
use std::path::PathBuf;

#[test]
fn a_save_compares_only_the_timelines_that_changed() {
    let k = empty("perf7-saves");
    k.ok("project", json!({"op": "new", "name": "Plain", "rate": "25", "size": [320, 180], "discard": true}));
    let made = |name: &str| -> Id {
        k.ok("timeline", json!({"op": "create", "name": name, "rate": "25", "size": [320, 180]}));
        k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
        k.p().active_sequence
    };
    let (a, b, c) = (made("One"), made("Two"), made("Three"));
    // the third shows the second
    k.ok("place", json!({"source": {"kind": "compound", "timeline": format!("timeline:{b}")}, "mode": "append"}));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("p.pounce")}));
    let copies = |of: Id| -> Vec<PathBuf> { k.ok("timeline_backup", json!({"op": "list", "timeline": format!("timeline:{of}")}))["backups"].as_array().unwrap().iter().map(|b| PathBuf::from(b["path"].as_str().unwrap())).collect() };
    let older = || {
        for f in [a, b, c].into_iter().flat_map(|x| copies(x).into_iter().rev().collect::<Vec<_>>()) {
            let at: u64 = f.file_stem().unwrap().to_str().unwrap().parse().unwrap();
            std::fs::rename(&f, f.with_file_name(format!("{}.pounce", at - 700))).unwrap();
        }
    };
    let touch = |of: Id, name: &str| drop(k.ok("marker", json!({"op": "add", "at": "1s", "name": name, "timeline": format!("timeline:{of}")})));
    let save = || drop(k.ok("project", json!({"op": "save"})));
    let spoil = |of: Id| {
        let f = copies(of)[0].clone();
        let m = std::fs::metadata(&f).unwrap();
        std::fs::write(&f, vec![b'x'; m.len() as usize]).unwrap();
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(m.modified().unwrap()).unwrap();
    };
    let n = || [a, b, c].map(|x| copies(x).len());
    assert_eq!(n(), [1, 1, 1], "kept when it was saved");
    older();
    save();
    assert_eq!(n(), [1, 1, 1], "the newest copies are the same");
    // the first is changed; the others are what they were, and nobody looks at them
    [b, c].into_iter().for_each(spoil);
    touch(a, "m1");
    save();
    assert_eq!(n(), [2, 1, 1]);
    touch(a, "m2");
    save();
    assert_eq!(n(), [2, 1, 1], "within ten minutes not again");
    // what is in it is changed: so is what shows it
    touch(b, "m3");
    save();
    assert_eq!(n(), [2, 2, 2], "the second, and the third that shows it");
    let read = |of: Id| pn_model::serialize::load_project(&copies(of)[0]).unwrap();
    assert!(read(b).seq(b).unwrap().markers.iter().any(|m| m.name == "m3"));
    assert!(read(c).seq(b).unwrap().markers.iter().any(|m| m.name == "m3"), "as it is shown now");
    // a state that comes back by undo is another state than the copy
    older();
    save();
    assert_eq!(n(), [3, 2, 2], "ten minutes later, what was done to the first since");
    k.ok("history", json!({"op": "undo"}));
    save();
    assert_eq!(n(), [3, 3, 3]);
    assert!(!read(b).seq(b).unwrap().markers.iter().any(|m| m.name == "m3"));
    // a copy that went is made again
    older();
    save();
    let gone = copies(a)[0].clone();
    std::fs::remove_file(&gone).unwrap();
    save();
    assert_eq!(copies(a).len(), 3, "in place of the one that went");
    assert!(read(a).seq(a).unwrap().markers.iter().any(|m| m.name == "m2"));
}
