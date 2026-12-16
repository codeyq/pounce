//! core-scale, "lazy timeline loading": the timelines of a file that are not open are read when they are first used, as the rest of the file was; the
//! file is written as before, also while some are not read; edits, undo and unsaved work go on as with all of them read.
use pn_base::*;
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("pounce-read-later-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}
/// (timelines, clips in each, media); the second timeline holds the first as a compound clip.
fn film(timelines: usize, clips: usize, media: usize) -> Project {
    let mut p = Project { name: "Large".into(), ..Project::for_new() };
    let r = FrameRate::new(25, 1);
    let ids: Vec<Id> = (0..media)
        .map(|i| {
            let info = MediaInfo { container: "mov".into(), duration: Time::SECOND * 60, fingerprint: i as u64 + 1, video: vec![VideoStream { width: 3840, height: 2160, rate: r, frames: 1500, ..Default::default() }], ..Default::default() };
            p.add_media(MediaItem { name: format!("C{i:04}.MP4"), path: format!("/no/such/disk/C{i:04}.MP4"), info, offline: true, ..Default::default() })
        })
        .collect();
    let mut seqs = vec![];
    for t in 0..timelines {
        let mut s = Sequence { name: format!("Reel {t}"), rate: r, width: 1920, height: 1080, ..Default::default() };
        for kind in [TrackKind::Video, TrackKind::Audio] {
            let list = (0..clips / 2).map(|i| Arc::new(Clip { id: p.new_id(), media: ids[(t * 37 + i) % ids.len()], name: format!("C{i:04}"), start: r.from_frame(50 * i as i64), dur: r.from_frame(50), ..Default::default() })).collect();
            let track = Arc::new(Track { id: p.new_id(), kind, clips: list, ..Default::default() });
            if kind == TrackKind::Video { s.video.push(track) } else { s.audio.push(track) }
        }
        if t == 1 {
            let inner = seqs[0];
            let c = Clip { id: p.new_id(), kind: ClipKind::Compound, sequence: inner, name: "Inside".into(), start: r.from_frame(50 * clips as i64), dur: r.from_frame(50), ..Default::default() };
            Arc::make_mut(&mut s.video[0]).clips.push(Arc::new(c));
        }
        seqs.push(p.add_sequence(s));
    }
    p.active_sequence = seqs[timelines - 1];
    p
}
fn saved(p: Project, f: &Path) -> String {
    Document::new(p).save(Some(f)).unwrap();
    std::fs::read_to_string(f).unwrap()
}
/// The file read whole: a copy that nobody noted.
fn read_whole(f: &Path) -> Project {
    let g = f.with_extension("whole.pounce");
    std::fs::write(&g, std::fs::read(f).unwrap()).unwrap();
    let p = serialize::load_project(&g).unwrap();
    assert_eq!(p.sequences.unread(), 0);
    std::fs::remove_file(&g).unwrap();
    p
}
/// What a project is, every timeline read, without the place of its file.
fn whole(p: &Project) -> String {
    let mut q = p.clone();
    q.path.clear();
    q.sequences.values().for_each(drop);
    serialize::project_bytes(&q, None).unwrap()
}

#[test]
fn timelines_that_are_not_open_are_read_when_first_used() {
    let d = dir("first");
    let f = d.0.join("large.pounce");
    let p = film(30, 100, 300);
    let text = saved(p.clone(), &f);
    let q = serialize::load_project(&f).unwrap();
    // the open one is read, and nothing else
    assert_eq!((q.sequences.len(), q.sequences.unread()), (30, 29));
    assert!(q.sequences.is_read(&q.active_sequence));
    let names: Vec<String> = q.active().unwrap().video[0].clips.iter().map(|c| c.name.clone()).collect();
    assert_eq!(names.len(), 50);
    // written again while they are not read: the same file
    assert!(serialize::project_bytes(&q, f.parent()).unwrap() == text, "written as it was read");
    assert_eq!(q.sequences.unread(), 29);
    // one that is asked for is read, once, in every state that has it, and is what was saved
    let first = *q.sequences.all_keys().next().unwrap();
    let copy = q.clone();
    let s = q.seq(first).unwrap().clone();
    assert_eq!((q.sequences.unread(), copy.sequences.unread()), (28, 28));
    assert!(Arc::ptr_eq(&s, copy.seq(first).unwrap()));
    assert_eq!(*s, **p.seq(first).unwrap());
    // all of them: the project that was saved, as it is read whole
    assert!(whole(&q) == whole(&read_whole(&f)));
    assert_eq!(q.sequences.unread(), 0);
}

#[test]
fn edits_undo_and_unsaved_work_leave_the_others_unread() {
    let d = dir("edits");
    let f = d.0.join("large.pounce");
    let p = film(12, 40, 50);
    let text = saved(p.clone(), &f);
    let first = read_whole(&f);
    let doc = Document::default();
    doc.open(&f).unwrap();
    let a = doc.snapshot().active_sequence;
    let clip = doc.snapshot().active().unwrap().video[0].clips[3].id;
    assert_eq!(doc.snapshot().sequences.unread(), 11, "opened");
    doc.edit("Rename", "", |p| Ok(p.clip_mut(a, clip)?.name = "Renamed".into())).unwrap();
    assert_eq!(doc.snapshot().sequences.unread(), 11, "an edit of the open timeline reads no other");
    // what is not saved is written beside, as it is
    let journal = serialize::journal_bytes(&serde_json::json!({}), &doc.snapshot()).unwrap();
    assert_eq!(doc.snapshot().sequences.unread(), 11);
    let back: serde_json::Value = serde_json::from_slice(&journal).unwrap();
    let mut all = (*doc.snapshot()).clone();
    all.sequences = all.sequences.detached();
    let want: serde_json::Value = serde_json::from_slice(&serialize::journal_tree(&serde_json::json!({}), &all).unwrap()).unwrap();
    assert!(back == want, "unsaved work holds every timeline");
    assert!(doc.undo());
    assert_eq!(doc.snapshot().sequences.unread(), 11);
    assert!(serialize::project_bytes(&doc.snapshot(), f.parent()).unwrap() == text, "undone: as the file");
    // a timeline that is not open is changed: it is read for it, and undo gives it back as it was read
    let other = *doc.snapshot().sequences.all_keys().find(|k| **k != a && !doc.snapshot().sequences.is_read(k)).unwrap();
    let was = doc.snapshot().seq(other).unwrap().clone();
    let c = was.audio[0].clips[0].id;
    doc.edit("Rename", "", |p| Ok(p.clip_mut(other, c)?.name = "There".into())).unwrap();
    assert!(doc.snapshot().sequences.unread() >= 9);
    assert!(doc.undo());
    assert!(Arc::ptr_eq(doc.snapshot().seq(other).unwrap(), &was));
    assert!(doc.redo());
    doc.save(None).unwrap();
    let q = serialize::load_project(&f).unwrap();
    assert_eq!(q.seq(other).unwrap().clip(c).unwrap().name, "There");
    assert!(whole(&q) == whole(&read_whole(&f)));
    // and but for that clip as the film was
    let now = read_whole(&f);
    let n = now.sequences.values().filter(|s| s.id != other && ***s != **first.seq(s.id).unwrap()).count();
    assert_eq!((n, now.sequences.len()), (0, 12));
}

/// A film that is opened is read once, and what is known of its file is of the bytes that were read: the text of a film read later is made the rest of
/// the file in its place (`timelines::leave_out`), and a file that is only touched is not changed on disk; one that is written is.
#[test]
fn an_opened_film_knows_its_file_by_the_bytes_that_were_read() {
    let d = dir("known");
    for later in [true, false] {
        let f = d.0.join(if later { "large.pounce" } else { "large.whole.pounce" });
        let text = saved(film(8, 20, 30), &d.0.join("large.pounce"));
        if !later {
            std::fs::write(&f, &text).unwrap();
        }
        let doc = Document::new(Project::default());
        doc.switch(Ready::read(&f).unwrap());
        assert_eq!(doc.snapshot().sequences.unread() > 0, later, "read later: {later}");
        assert!(whole(&doc.snapshot()) == whole(&read_whole(&f)), "read later: {later}");
        let touched = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(touched).unwrap();
        assert_eq!(doc.changed_on_disk(), None, "read later: {later}: touched, not changed");
        std::fs::write(&f, text.replacen("Reel 0", "Reel X", 1)).unwrap();
        assert!(doc.changed_on_disk().is_some(), "read later: {later}: written by somebody");
    }
}
#[test]
fn only_a_file_of_this_build_is_read_later() {
    let d = dir("whole");
    let f = d.0.join("large.pounce");
    let text = saved(film(6, 20, 10), &f);
    assert_eq!(serialize::load_project(&f).unwrap().sequences.unread(), 5);
    // another build of the same version, which may know other fields: read whole
    sys::note(&f, older::FIELDS, "0000000000000000").unwrap();
    assert_eq!(serialize::load_project(&f).unwrap().sequences.unread(), 0);
    // a copy that nobody noted (another program wrote it, or it came from elsewhere)
    let g = d.0.join("copy.pounce");
    std::fs::write(&g, &text).unwrap();
    let q = serialize::load_project(&g).unwrap();
    assert_eq!(q.sequences.unread(), 0);
    assert!(whole(&q) == whole(&read_whole(&f)));
}
