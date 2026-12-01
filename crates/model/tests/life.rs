//! V-6, N1 of round 14: every change of a document asks the life of the request that it is for.
use pn_base::life::{self, Life};
use pn_base::*;
use pn_model::*;

#[test]
fn a_document_changes_for_no_request_that_is_over() {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-model-life-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = Document::new(Project { name: "one".into(), ..Default::default() });
    let step = |n: &str| doc.edit("Step", "", |p| Ok(p.notes = n.to_string()));
    step("a").unwrap();
    step("b").unwrap();
    let file = dir.join("film.pounce");
    doc.save(Some(&file)).unwrap();
    step("c").unwrap();
    let state = || (doc.revision(), doc.snapshot().notes.clone(), doc.history().len(), std::fs::read(&file).unwrap());
    let before = state();
    let same = |what: &str, e: Result<()>, l: &Life| {
        let e = e.expect_err(what);
        assert!(e.is::<life::Cancelled>() && e.to_string().starts_with("cancelled"), "{what}: {e:#}");
        assert!(state() == before && l.did().is_empty(), "{what}");
    };
    for stopped in [false, true] {
        let l = Life::new();
        if stopped { l.stop() } else { l.end() }
        life::of(l.clone(), || {
            same("a step", step("d"), &l);
            same("undo", doc.step_if(None, -1).map(drop), &l);
            same("jump", doc.jump_if(None, 0).map(drop), &l);
            same("save", doc.save(None).map(drop), &l);
        });
    }
    // it ends while the step is being made
    let l = Life::new();
    let e = life::of(l.clone(), || {
        doc.edit("Step", "", |p| {
            l.end();
            Ok(p.notes = "e".into())
        })
    });
    same("within", e, &l);
    // one that was stopped may keep its part, where it says so
    let l = Life::new();
    l.stop();
    life::of(l.clone(), || life::part(|| step("f"))).unwrap();
    assert!(doc.snapshot().notes == "f" && l.did() == ["the step 'Step' of the project"], "{:?}", l.did());
    // a save that was begun is done to its end: the file, its backup and what is known of it
    let l = Life::new();
    life::of(l.clone(), || {
        doc.save(None).unwrap();
        doc.undo();
    });
    assert!(l.did()[0].ends_with("film.pounce") && l.did().last().unwrap() == "undo of 1 steps of the project", "{:?}", l.did());
    std::fs::remove_dir_all(dir).unwrap();
}
