//! Jobs come into the render queue by no step of the history (`Document::queue_in`): undo takes back what was edited last, and they stay.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit as ed;
use pn_model::*;
use std::path::PathBuf;
use std::sync::Arc;

fn queue(d: &Document, name: &str, sequence: Id) -> Id {
    let put = |p: &mut Project| {
        let id = p.new_id();
        p.queue.push(RenderJob { id, name: name.into(), sequence, ..Default::default() });
        Ok(id)
    };
    d.queue_in(None, None, put).unwrap().0
}
fn jobs(p: &Project) -> Vec<&str> {
    p.queue.iter().map(|j| j.name.as_str()).collect()
}
fn note(d: &Document, text: &str) {
    d.edit(text, "", |p| Ok(p.notes = text.into())).unwrap()
}
/// What is there now: the notes, and the jobs.
#[track_caller]
fn is(d: &Document, notes: &str, queue: &[&str]) {
    let p = d.snapshot();
    assert_eq!((p.notes.as_str(), jobs(&p)), (notes, queue.to_vec()));
}
/// Every state of the history is sound, and no number means two things.
fn sound(d: &Document) {
    for i in 0..d.history().len() {
        let (p, q) = (d.state(i).unwrap(), d.peek_at(i).unwrap());
        assert!(*p == *q, "step {i}");
        assert!(validate::validate(&p).is_empty(), "step {i}: {:?}", validate::validate(&p));
    }
}
fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pounce-queued-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn undo_takes_back_the_edit_and_leaves_the_job() {
    let g = Rig::new(R24);
    let d = Document::new(g.p);
    ["one", "two", "three"].iter().for_each(|t| note(&d, t));
    d.undo();
    let (steps, rev) = (d.history().len(), d.revision());
    let id = queue(&d, "A", g.s);
    // no step: what can be undone and redone is what it was before
    assert_eq!((d.history().len(), d.undo_label().as_deref(), d.redo_label().as_deref()), (steps, Some("two"), Some("three")));
    assert!(d.revision() > rev && d.dirty());
    is(&d, "two", &["A"]);
    // wherever somebody looks or goes, it is there
    for i in 0..steps {
        assert_eq!((jobs(&d.state(i).unwrap()), jobs(&d.peek_at(i).unwrap())), (vec!["A"], vec!["A"]), "step {i}");
    }
    sound(&d);
    for (back, notes) in [(true, "one"), (true, ""), (false, "one"), (false, "two"), (false, "three")] {
        assert!(if back { d.undo() } else { d.redo() });
        is(&d, notes, &["A"]);
    }
    assert!(d.jump_to(0));
    is(&d, "", &["A"]);
    assert!(d.jump_to(3));
    // it is changed and removed by steps as every job is, and those are undone
    d.edit("Name", "", |p| Ok(p.queue[0].name = "B".into())).unwrap();
    d.edit("Remove from queue", "", |p| Ok(p.queue.clear())).unwrap();
    queue(&d, "C", g.s);
    for (back, notes, all) in [(true, "three", &["B", "C"][..]), (true, "three", &["A", "C"]), (true, "two", &["A", "C"]), (false, "three", &["A", "C"]), (false, "three", &["B", "C"]), (false, "three", &["C"])] {
        assert!(if back { d.undo() } else { d.redo() });
        is(&d, notes, all);
    }
    sound(&d);
    // a number that was given is given to nothing else, however far somebody goes back
    assert!(d.jump_to(0));
    let m = d.edit("Marker", "", |p| Ok(p.new_id())).unwrap();
    assert!(m > id && d.snapshot().queue.iter().all(|j| j.id < m), "{m} {id}");
}
/// Nothing but jobs comes so, and who saw another revision is refused.
#[test]
fn nothing_else_comes_with_it() {
    let g = Rig::new(R24);
    let d = Document::new(g.p);
    note(&d, "one");
    let before = d.snapshot();
    let put = |p: &mut Project| { p.notes = "two".into(); let id = p.new_id(); p.queue.push(RenderJob { id, ..Default::default() }); Ok(()) };
    assert!(d.queue_in(None, Some(d.revision() + 1), put).is_err() && d.queue_in(Some(d.opened() + 1), None, put).is_err());
    assert!(d.queue_in(None, None, |_| -> Result<()> { bail!("no") }).is_err());
    assert!(Arc::ptr_eq(&before, &d.snapshot()));
    let rev = d.revision();
    d.queue_in(None, None, |p| Ok(p.notes = "two".into())).unwrap();
    assert!(d.revision() == rev && Arc::ptr_eq(&before, &d.snapshot()), "no job, nothing done");
    d.queue_in(None, Some(rev), put).unwrap();
    assert_eq!((d.snapshot().notes.as_str(), d.snapshot().queue.len()), ("one", 1));
    // a gesture that is open ends with it, and what it did is kept
    d.gesture_begin("Drag");
    d.gesture(|p| Ok(p.notes = "dragged".into())).unwrap();
    queue(&d, "A", g.s);
    assert!(d.gesture(|p| Ok(p.notes = "further".into())).is_err());
    d.gesture_cancel();
    is(&d, "dragged", &["", "A"]);
    assert!(d.undo());
    is(&d, "one", &["", "A"]);
}
/// States that were put away on the disk have it as well when they are read back.
#[test]
fn states_that_were_put_away_have_it() {
    let g = Rig::new(R24);
    let d = Document::new(g.p);
    d.set_undo_limits(UndoLimits { window: 0, packed: 0, block: 256, ..Default::default() });
    (0..40).for_each(|i| note(&d, &format!("{i}")));
    queue(&d, "A", g.s);
    note(&d, "last");
    queue(&d, "B", g.s);
    for _ in 0..200 {
        if d.undo_room().window < 10 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(d.undo_room().window < 10, "{:?}", d.undo_room());
    assert_eq!(jobs(&d.state(3).unwrap()), ["A", "B"]);
    assert_eq!(jobs(&d.peek_at(4).unwrap()), ["A", "B"]);
    for i in (0..40).rev() {
        assert!(d.undo());
        is(&d, &format!("{i}"), &["A", "B"]);
    }
    while d.redo() {
        assert_eq!(jobs(&d.snapshot()), ["A", "B"]);
    }
    is(&d, "last", &["A", "B"]);
    d.end_undo();
}
/// Before its timeline was made there is no job of it; it comes back with the timeline.
#[test]
fn a_job_goes_with_its_timeline() {
    let g = Rig::new(R24);
    let d = Document::new(g.p);
    let s = d.edit("New timeline", "", |p| ed::new_sequence(p, "Other", R24, 64, 64, 1, 1)).unwrap();
    queue(&d, "A", s);
    assert!(d.undo());
    is(&d, "", &[]);
    assert!(d.redo());
    is(&d, "", &["A"]);
    sound(&d);
}
/// It is in the file, and there is something to save until it is.
#[test]
fn it_is_saved_with_the_project() {
    let dir = folder("saved");
    let f = dir.join("A.pounce");
    let g = Rig::new(R24);
    let d = Document::new(g.p);
    note(&d, "one");
    d.save(Some(&f)).unwrap();
    assert!(!d.dirty());
    queue(&d, "A", g.s);
    assert!(d.dirty());
    // back and forth: the state of the file, and a job that is not in it
    assert!(d.undo() && d.redo() && d.dirty());
    d.save(None).unwrap();
    assert!(!d.dirty());
    let e = Document::new(Project::default());
    e.open(&f).unwrap();
    is(&e, "one", &["A"]);
    assert!(!e.dirty());
    // undone, saved, opened: the edit is taken back and the job is there
    assert!(d.undo());
    d.save(None).unwrap();
    let e = Document::new(Project::default());
    e.open(&f).unwrap();
    is(&e, "", &["A"]);
    let _ = std::fs::remove_dir_all(dir);
}
/// Where several have a film open it goes to the others with the next save, as ever; also behind an undo.
#[test]
fn it_is_shared() {
    let dir = folder("shared");
    let f = dir.join("film.pounce");
    let g = Rig::new(R24);
    let first = Document::new(g.p);
    first.save(Some(&f)).unwrap();
    drop(first);
    let open = || {
        let d = Arc::new(Document::new(Project::default()));
        d.open(&f).unwrap();
        d
    };
    let a = open();
    a.share("Ann").unwrap();
    let b = open();
    b.shared().unwrap().call("Bo");
    note(&a, "one");
    queue(&a, "A", g.s);
    assert!(a.undo());
    is(&a, "", &["A"]);
    a.save(None).unwrap();
    b.refresh(&|_| None).unwrap();
    is(&b, "", &["A"]);
    // both at once: each has both, under numbers of their own
    queue(&b, "B", g.s);
    queue(&a, "C", g.s);
    b.save(None).unwrap();
    a.save(None).unwrap();
    b.refresh(&|_| None).unwrap();
    for d in [&a, &b] {
        let p = d.snapshot();
        let mut all = jobs(&p);
        all.sort_unstable();
        assert_eq!(all, ["A", "B", "C"]);
        assert!(validate::validate(&p).is_empty());
    }
    drop((a, b));
    let _ = std::fs::remove_dir_all(dir);
}
