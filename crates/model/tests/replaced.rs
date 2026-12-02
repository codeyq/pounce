//! What a document knows of files that were replaced under the names of its media: it is of the session, never saved, never undone, and what is
//! published follows it.
use parking_lot::{Condvar, Mutex};
use pn_base::*;
use pn_model::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Files as the test says they are.
#[derive(Default)]
struct Eyes {
    now: Mutex<HashMap<String, Lies>>,
    asked: Mutex<Vec<Looked>>,
    /// It does not answer.
    stuck: (Mutex<bool>, Condvar),
}
impl Looker for Eyes {
    fn look(&self, m: &MediaItem, how: Looked) -> Lies {
        self.asked.lock().push(how);
        let mut g = self.stuck.0.lock();
        while *g {
            self.stuck.1.wait(&mut g);
        }
        self.now.lock().get(&m.path).cloned().unwrap_or(Lies::Imported)
    }
}
fn info(secs: i64, mtime: i64) -> MediaInfo {
    MediaInfo {
        duration: Time::SECOND * secs,
        file_size: 1000 + secs as u64,
        mtime_ns: mtime,
        fingerprint: secs as u64,
        ..Default::default()
    }
}
/// A document with one item, the file of which is there.
fn rig(name: &str) -> (Arc<Document>, Arc<Eyes>, Id, String) {
    let d = std::env::temp_dir().join(format!("pn-replaced-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("a.mov").to_string_lossy().into_owned();
    std::fs::write(&f, "a").unwrap();
    let doc = Arc::new(Document::default());
    let eyes = Arc::new(Eyes::default());
    doc.set_looker(eyes.clone());
    let id = doc
        .edit("import", "", |p| Ok(p.add_media(MediaItem { name: "a".into(), path: f.clone(), info: info(10, 7), ..Default::default() })))
        .unwrap();
    doc.refresh_media(Looked::Glance);
    (doc, eyes, id, f)
}
fn other(secs: i64) -> Lies {
    Lies::Replaced(Change::Other, info(secs, 8), String::new())
}
fn secs(d: &Document, id: Id) -> i64 {
    d.snapshot().media[&id].info.duration.0 / FLICKS
}
#[test]
fn what_is_published_is_what_is_there() {
    let (d, eyes, id, f) = rig("published");
    let (rev, seen) = (d.revision(), d.changes());
    assert!(!d.refresh_media(Looked::Glance), "nothing is new");
    eyes.now.lock().insert(f.clone(), other(4));
    let told = Arc::new(Mutex::new(0));
    let t = told.clone();
    d.listen(move |p, _| *t.lock() += p.media.values().any(|m| m.info.duration == Time::SECOND * 4) as i32);
    assert!(d.refresh_media(Looked::Glance) && !d.refresh_media(Looked::Glance));
    // a change of the session: whoever listens hears it, and nobody's revision is out of date
    assert_eq!((secs(&d, id), *told.lock(), d.revision()), (4, 1, rev));
    assert!(d.changes() > seen);
    let m = d.snapshot().media[&id].clone();
    assert_eq!((m.imported().duration, m.info.file_size), (Time::SECOND * 10, 1004));
    assert_ne!(m.info.stamp(), m.imported().stamp());
    // every way to another state has it
    d.edit("rate", "", |p| Ok(p.media_mut(id)?.rating = 2)).unwrap();
    assert_eq!(secs(&d, id), 4);
    for _ in 0..2 {
        assert!(d.undo());
    }
    assert!(d.snapshot().media.is_empty() && d.redo());
    assert_eq!(secs(&d, id), 4);
    d.gesture_begin("drag");
    d.gesture(|p| Ok(p.media_mut(id)?.rating = 3)).unwrap();
    d.gesture_cancel();
    assert_eq!(secs(&d, id), 4);
    // the first one is back
    eyes.now.lock().clear();
    assert!(d.refresh_media(Looked::Glance));
    assert!(secs(&d, id) == 10 && d.snapshot().media[&id].replaced.is_none());
}
#[test]
fn what_was_imported_is_saved() {
    let (d, eyes, id, f) = rig("saved");
    let file = Path::new(&f).with_extension("pounce");
    d.save(Some(&file)).unwrap();
    assert!(!d.dirty());
    eyes.now.lock().insert(f.clone(), other(4));
    d.refresh_media(Looked::Glance);
    assert!(!d.dirty(), "nobody changed the project");
    d.edit("rate", "", |p| Ok(p.media_mut(id)?.rating = 2)).unwrap();
    d.save(None).unwrap();
    let p = serialize::load_project(&file).unwrap();
    assert_eq!((p.media[&id].info.duration, p.media[&id].rating), (Time::SECOND * 10, 2));
    // also what is copied out of a snapshot
    let v = serde_json::to_value(&*d.snapshot()).unwrap();
    let q: Project = serde_json::from_value(v).unwrap();
    assert!(q.media[&id].info.duration == Time::SECOND * 10 && q.media[&id].replaced.is_none());
    // a document that takes the state over knows what it knows
    let e = Document::new(Project::clone(&d.snapshot()));
    assert_eq!(secs(&e, id), 4);
    e.edit("rate", "", |p| Ok(p.media_mut(id)?.rating = 1)).unwrap();
    assert_eq!(serde_json::to_value(&*e.snapshot()).unwrap()["media"].to_string().matches("\"duration\"").count(), 1);
}
/// An edit that reads the file again makes it the one of the project, and it can be undone.
#[test]
fn naming_it_again_adopts_it() {
    let (d, eyes, id, f) = rig("adopts");
    eyes.now.lock().insert(f.clone(), other(4));
    d.refresh_media(Looked::Glance);
    let read = info(4, 8);
    // (with what else the probe of the link knows)
    let read = MediaInfo { reel: "A1".into(), ..read };
    d.edit("link", "", |p| Ok(p.media_mut(id)?.info = read.clone())).unwrap();
    let m = d.snapshot().media[&id].clone();
    assert!(m.replaced.is_none() && m.imported().reel == "A1");
    d.undo();
    let m = d.snapshot().media[&id].clone();
    assert!(
        m.replaced.is_some() && m.imported().duration == Time::SECOND * 10,
        "what was imported is there again, and another file under its name"
    );
    // an item of another project comes with what was imported there
    let e = Document::default();
    e.edit("paste", "", |p| {
        p.next_id = 100;
        Ok(drop(p.media.insert(id, m.clone())))
    })
    .unwrap();
    assert!(secs(&e, id) == 10 && e.snapshot().media[&id].replaced.is_none());
}
/// A copy has another time; a file that gets another time while it is open was written to.
#[test]
fn touched_and_written() {
    let touched = |t: i64| Lies::Replaced(Change::Touched, info(10, t), String::new());
    let (d, eyes, id, f) = rig("touched");
    let change = |d: &Document| d.snapshot().media[&id].replaced.as_ref().map(|r| r.change);
    // it was seen as it was imported
    eyes.now.lock().insert(f.clone(), touched(9));
    d.refresh_media(Looked::Glance);
    assert_eq!(change(&d), Some(Change::Written));
    d.refresh_media(Looked::Closely);
    assert_eq!(change(&d), Some(Change::Written), "it stays so");
    assert_eq!(
        (d.replaced_news(true).len(), d.replaced_news(true).len(), d.replaced_news(false).len()),
        (1, 0, 1),
        "agents and the person hear it once each"
    );
    // the project is opened with it: a copy
    let e = Arc::new(Document::default());
    e.set_looker(eyes.clone());
    e.edit("import", "", |p| Ok(p.add_media(MediaItem { path: f.clone(), info: info(10, 7), ..Default::default() }))).unwrap();
    e.refresh_media(Looked::Closely);
    assert_eq!(change(&e), Some(Change::Touched));
    assert!(e.replaced_news(true).is_empty() && e.snapshot().media[&id].info.mtime_ns == 9);
    eyes.now.lock().insert(f.clone(), touched(10));
    e.refresh_media(Looked::Glance);
    assert_eq!((change(&e), e.replaced_news(true).len()), (Some(Change::Written), 1));
}
/// A volume that does not answer holds up the first who asks for a moment, and nobody after them; what it says in the end is known.
#[test]
fn nobody_waits_for_a_dead_volume() {
    let (d, eyes, id, f) = rig("dead");
    eyes.now.lock().insert(f.clone(), other(4));
    *eyes.stuck.0.lock() = true;
    let most = Duration::from_millis(200);
    d.refresh_soon(Looked::Glance, most);
    let n = eyes.asked.lock().len();
    std::thread::sleep(most);
    // (the quickest of many: what the machine does meanwhile takes time of its own)
    let quickest = (0..20)
        .map(|_| {
            let t = Instant::now();
            d.refresh_soon(Looked::Glance, most);
            t.elapsed()
        })
        .min()
        .unwrap();
    assert!(quickest < most / 2, "everybody waits for the dead volume: {quickest:?}");
    assert_eq!((eyes.asked.lock().len(), secs(&d, id)), (n, 10), "one look at a time");
    *eyes.stuck.0.lock() = false;
    eyes.stuck.1.notify_all();
    let end = Instant::now() + Duration::from_secs(60);
    while secs(&d, id) != 4 {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    // and from then on it is looked at again
    eyes.now.lock().insert(f, other(6));
    while secs(&d, id) != 6 {
        assert!(Instant::now() < end);
        d.refresh_soon(Looked::Glance, Duration::from_secs(10));
    }
}
/// What an agent asks finds what is replaced, and does not mark what is gone: that is the watch's, as before.
#[test]
fn a_question_marks_nothing_as_gone() {
    let (d, _eyes, id, f) = rig("gone");
    std::fs::remove_file(&f).unwrap();
    d.refresh_soon(Looked::Glance, Duration::from_secs(60));
    assert!(!d.snapshot().media[&id].offline);
    d.refresh_media(Looked::Glance);
    assert!(d.snapshot().media[&id].offline);
}
/// What an agent's looks know already is not learned again and again; what is new is, every time.
#[test]
fn a_look_learns_what_is_new() {
    let (d, eyes, id, f) = rig("new");
    let most = Duration::from_secs(20);
    for _ in 0..3 {
        for _ in 0..3 {
            d.refresh_soon(Looked::Glance, most);
            assert_eq!(secs(&d, id), 10);
        }
        eyes.now.lock().insert(f.clone(), other(4));
        d.refresh_soon(Looked::Glance, most);
        assert_eq!(secs(&d, id), 4);
        d.refresh_soon(Looked::Glance, most);
        assert_eq!(secs(&d, id), 4);
        eyes.now.lock().clear();
        d.refresh_soon(Looked::Glance, most);
        assert_eq!(secs(&d, id), 10);
        // an item that an edit made is asked for itself
        d.edit("rate", "", |p| Ok(p.media_mut(id)?.rating += 1)).unwrap();
    }
    assert!(d.undo());
    eyes.now.lock().insert(f.clone(), other(6));
    d.refresh_soon(Looked::Glance, most);
    assert_eq!(secs(&d, id), 6);
}
