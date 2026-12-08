//! A film that several share (collab-live): what somebody has saved and then undoes is gone for everybody, and nobody is told that the film is another one.
use pn_base::*;
use pn_model::merge3::{Conflict, Side};
use pn_model::serialize::load_project;
use pn_model::*;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

fn none(_: &Conflict) -> Option<Side> {
    None
}
fn open(f: &std::path::Path) -> Arc<Document> {
    let d = Arc::new(Document::new(Project::default()));
    d.open(f).unwrap();
    d
}
fn bin(d: &Document, name: &str) {
    d.edit("bin", "", |p| {
        let id = p.new_id();
        p.bins.push(Bin { id, name: name.into(), ..Default::default() });
        Ok(())
    })
    .unwrap()
}
fn names(d: &Document) -> BTreeSet<String> {
    d.snapshot().bins.iter().map(|b| b.name.clone()).collect()
}
fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}
/// (Where each of them takes its numbers from is a matter of chance: which of the two has the higher ones decided whether it went well.)
#[test]
fn what_was_saved_and_is_undone_is_gone_for_all() {
    let dir: PathBuf = std::env::temp_dir().join(format!("pn-b-others-shared-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    for n in 0..12 {
        let f = dir.join(format!("film-{n}.pounce"));
        Document::new(Project::default()).save(Some(&f)).unwrap();
        let a = open(&f);
        a.share("a").unwrap();
        let b = open(&f);
        // one's own earlier work, as the others have it
        bin(&a, "a0");
        a.save(None).unwrap();
        bin(&b, "b0");
        b.save(None).unwrap();
        a.refresh(&none).unwrap();
        bin(&a, "a1");
        a.save(None).unwrap();
        b.refresh(&none).unwrap();
        assert_eq!(names(&b), set(&["a0", "a1", "b0"]));
        // a undoes what it has saved, and saves that: b has it, and has not "another film"
        assert!(a.undo());
        a.save(None).unwrap();
        let r = b.refresh(&none).unwrap_or_else(|e| panic!("{n}: {e:#}"));
        assert!(r.open.is_empty() && names(&b) == set(&["a0", "b0"]), "{n}: {:?}", names(&b));
        // the same, where another one has saved meanwhile: it is joined before it is written
        bin(&a, "a2");
        a.save(None).unwrap();
        b.refresh(&none).unwrap();
        assert!(a.undo());
        bin(&b, "b1");
        b.save(None).unwrap();
        a.save(None).unwrap_or_else(|e| panic!("{n}: {e:#}"));
        assert_eq!(names(&a), set(&["a0", "b0", "b1"]), "{n}");
        b.refresh(&none).unwrap_or_else(|e| panic!("{n}: {e:#}"));
        assert_eq!(names(&b), names(&a), "{n}");
        let p = load_project(&f).unwrap();
        assert!(p.bins.len() == 3 && validate::validate(&p).is_empty(), "{n}");
        // and goes on: numbers are given once
        bin(&a, "a3");
        a.save(None).unwrap();
        bin(&b, "b2");
        b.save(None).unwrap();
        a.refresh(&none).unwrap();
        let ids: BTreeSet<Id> = a.snapshot().bins.iter().map(|b| b.id).collect();
        assert_eq!((ids.len(), names(&a)), (5, set(&["a0", "a3", "b0", "b1", "b2"])), "{n}");
        assert_eq!(names(&b), names(&a), "{n}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
