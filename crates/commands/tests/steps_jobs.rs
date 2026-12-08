//! The history of a project across sessions, with jobs that came into the render queue by no step (`Document::queue_in`): the steps are there after a restart, and
//! the jobs in all of them.
use pn_commands::steps::Steps;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{Document, RenderJob};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

fn note(d: &Document, t: &str) {
    d.edit(t, "", |p| Ok(p.notes = t.into())).unwrap()
}
fn queue(d: &Document, n: &str) {
    let s = d.snapshot().active_sequence;
    d.queue_in(None, None, |p| { let id = p.new_id(); p.queue.push(RenderJob { id, name: n.into(), sequence: s, ..Default::default() }); Ok(()) }).unwrap();
}
/// The notes, and the jobs.
fn state(d: &Document) -> String {
    let p = d.snapshot();
    format!("{} {}", p.notes, p.queue.iter().map(|j| j.name.as_str()).collect::<String>())
}
/// What undo and redo go through, from the first step that has notes to the last.
fn walk(d: &Document) -> Vec<String> {
    while d.snapshot().notes != "one" && d.undo() {}
    let mut v = vec![state(d)];
    while d.redo() {
        v.push(state(d))
    }
    v
}
fn open(f: &Path) -> Arc<App> {
    let a = App::new(Engine::new());
    a.engine.doc.open(f).unwrap();
    a
}
#[test]
fn jobs_that_are_no_step_survive_a_restart() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("steps-jobs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, copy) = (dir.join("J.pounce"), dir.join("K.pounce"));
    let app = App::new(Engine::new());
    app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "T", "rate": "25"})).unwrap();
    let d = &app.engine.doc;
    let mut s = Steps::default();
    for t in ["one", "two", "three", "four"] {
        note(d, t);
        s.write(d).unwrap();
    }
    // a job while two steps are undone
    d.undo();
    d.undo();
    queue(d, "A");
    s.write(d).unwrap();
    d.redo();
    s.write(d).unwrap();
    d.redo();
    // one behind a step that was not written down yet, and one that a step removes
    note(d, "five");
    queue(d, "B");
    s.write(d).unwrap();
    d.edit("Remove from queue", "", |p| Ok(p.queue.retain(|j| j.name != "A"))).unwrap();
    s.write(d).unwrap();
    d.undo();
    d.save(Some(&file)).unwrap();
    s.write(d).unwrap();
    // the file of steps as it grew; and, of a copy, as it is written at once
    for f in [&file, &copy] {
        if f == &copy {
            d.save(Some(&copy)).unwrap();
            s.write(d).unwrap();
        }
        let o = open(f);
        let o = &o.engine.doc;
        assert_eq!(state(o), "five AB");
        assert!(Steps::default().bring_back(o).unwrap() >= 5, "{}", f.display());
        assert!(!o.dirty() && o.can_redo());
        assert_eq!(walk(o), ["one AB", "two AB", "three AB", "four AB", "five AB", "five B"], "{}", f.display());
    }
    // undone far back and saved there: the steps before and behind it are there
    while d.snapshot().notes != "two" && d.undo() {}
    d.save(None).unwrap();
    s.write(d).unwrap();
    let o = open(&copy);
    let o = &o.engine.doc;
    assert_eq!(state(o), "two AB");
    assert!(Steps::default().bring_back(o).unwrap() > 0);
    assert!(o.can_undo() && o.can_redo());
    // a job that comes in a session before the steps of earlier ones do: at once, or behind an edit
    for (edit, want) in [(false, &["one ABC", "two ABC", "three ABC", "four ABC", "five ABC", "five BC"][..]), (true, &["one ABCD", "two ABCD", "six ABCD"])] {
        let o = open(&copy);
        let o = &o.engine.doc;
        if edit {
            note(o, "six")
        }
        queue(o, if edit { "D" } else { "C" });
        let mut t = Steps::default();
        assert!(t.bring_back(o).unwrap() > 0, "{edit}");
        t.write(o).unwrap();
        o.save(None).unwrap();
        t.write(o).unwrap();
        let p = open(&copy);
        let p = &p.engine.doc;
        assert!(Steps::default().bring_back(p).unwrap() > 0, "{edit}");
        assert_eq!(walk(p), want);
        assert_eq!(walk(o), want);
    }
    let _ = std::fs::remove_dir_all(dir);
}
