//! Mends of what judge eighteen found in sharing : what is written over a shared film by something that does not share it, the lock of a
//! film that several have open, locks of bins in bins, merges of projects of before. Tests that remove folders remove them in target/scratch/b19 alone.
use pn_base::*;
use pn_model::doc::shared::{self, Thing};
use pn_model::edit as ed;
use pn_model::merge3::{Conflict, Side};
use pn_model::serialize::{self, load_project};
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn dir(n: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b19/t").join(format!("{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn none(_: &Conflict) -> Option<Side> {
    None
}
fn open(f: &Path) -> Arc<Document> {
    let d = Arc::new(Document::new(Project::default()));
    d.open(f).unwrap();
    d
}
fn note(d: &Document, m: Id, text: &str) {
    d.edit("note", "", |p| Ok(p.media_mut(m)?.notes = text.into())).unwrap()
}
fn notes(p: &Project, m: Id) -> String {
    p.media[&m].notes.to_string()
}
/// A film of eight media, shared by Ann; Bo has it open as well.
fn shared_film(n: &str) -> (PathBuf, Vec<Id>, Arc<Document>, Arc<Document>) {
    let d = dir(n);
    let f = d.join("film.pounce");
    let doc = Document::new(Project::default());
    let ids = doc
        .edit("begin", "", |p| {
            ed::new_sequence(p, "Cut", R, 64, 64, 2, 1)?;
            Ok((0..8).map(|i| p.add_media(MediaItem { name: format!("m{i}"), path: format!("/nowhere/m{i}.mov"), offline: true, ..Default::default() })).collect::<Vec<Id>>())
        })
        .unwrap();
    doc.save(Some(&f)).unwrap();
    drop(doc);
    let a = open(&f);
    a.share("Ann").unwrap();
    let b = open(&f);
    b.shared().unwrap().call("Bo");
    (f, ids, a, b)
}
fn beside(f: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(shared::folder(f)).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
// ------------------------------------------------------------------ what the last save wrote
/// Beside a shared film lies what its last save wrote, once, and that it was that save: after every save of either of them, also after one that was refused.
#[test]
fn what_the_last_save_wrote_lies_beside_it() {
    let (f, m, a, b) = shared_film("last");
    for (i, d) in [&a, &b, &a, &b].into_iter().enumerate() {
        note(d, m[i], "x");
        d.save(None).unwrap();
        let film = std::fs::read(&f).unwrap();
        let copies: Vec<String> = beside(&f).into_iter().filter(|n| n.starts_with("saved-")).collect();
        assert_eq!(copies, [format!("saved-{:016x}.pounce", hash64(&film, 0))], "{i}");
        assert_eq!(std::fs::read(shared::folder(&f).join(&copies[0])).unwrap(), film);
        let said: serde_json::Value = serde_json::from_slice(&std::fs::read(shared::folder(&f).join("saved")).unwrap()).unwrap();
        assert_eq!((said["hash"].as_str().unwrap(), &said["was"]), (&format!("{:016x}", hash64(&film, 0))[..], &serde_json::Value::Null));
    }
}
/// A copy of one save ago is put back in the place of the film (a person, a tool that syncs): what it would take away is asked of whoever has it open, also of one
/// who has not seen the last save; what those who share it had is kept; decided for it, the film holds it again.
#[test]
fn an_older_copy_is_asked_of_everybody() {
    let (f, m, a, b) = shared_film("older");
    let before = std::fs::read(&f).unwrap();
    note(&a, m[0], "Ann's");
    a.save(None).unwrap();
    std::fs::write(f.with_extension("tmp"), &before).unwrap();
    std::fs::rename(f.with_extension("tmp"), &f).unwrap();
    // Bo saw only what was before: Ann's is brought in first, and what the copy takes away of it is asked
    let r = b.refresh(&none).unwrap();
    let asked: Vec<String> = r.open.iter().map(|c| format!("{} {}", c.object, c.field)).collect();
    assert!(r.strange && asked == [format!("media:{} notes", m[0])], "{r:?}");
    let kept = r.kept.iter().find(|k| k.0 == Side::Ours).map(|k| k.1.clone()).expect("what was saved last is kept");
    assert!(String::from_utf8_lossy(&std::fs::read(&kept).unwrap()).contains("Ann's"));
    assert_eq!(notes(&b.snapshot(), m[0]), "Ann's", "Bo has what Ann saved");
    // nothing is written before somebody decides
    note(&b, m[1], "Bo's");
    assert!(format!("{:#}", b.save(None).unwrap_err()).contains("others have saved other values"));
    let r = b.refresh(&|_| Some(Side::Ours)).unwrap();
    assert!(r.open.is_empty() && r.kept.iter().any(|k| k.0 == Side::Theirs), "what lost is kept: {r:?}");
    b.save(None).unwrap();
    let p = load_project(&f).unwrap();
    assert_eq!((notes(&p, m[0]), notes(&p, m[1])), ("Ann's".into(), "Bo's".into()));
    // Ann: what Bo saved is a save of those who share it
    let r = a.refresh(&none).unwrap();
    assert!(!r.strange && r.open.is_empty() && notes(&a.snapshot(), m[1]) == "Bo's", "{r:?}");
}
/// Something that does not share it adds a medium and changes a note: the medium comes in, the note is asked; decided for theirs, both are in the film and what Ann
/// had is kept.
#[test]
fn what_a_stranger_adds_comes_in_and_what_it_changes_is_asked() {
    let (f, m, a, _b) = shared_film("adds");
    let mut p = load_project(&f).unwrap();
    let new = p.add_media(MediaItem { name: "theirs".into(), path: "/nowhere/theirs.mov".into(), offline: true, ..Default::default() });
    let bin = p.new_id();
    p.bins.push(Bin { id: bin, name: "theirs".into(), ..Default::default() });
    Arc::make_mut(p.media.get_mut(&m[2]).unwrap()).notes = "theirs".into();
    serialize::save_project(&p, &f).unwrap();
    let r = a.refresh(&none).unwrap();
    let asked: Vec<String> = r.open.iter().map(|c| format!("{} {}", c.object, c.field)).collect();
    assert!(r.strange && asked == [format!("media:{} notes", m[2])], "{r:?}");
    let r = a.refresh(&|_| Some(Side::Theirs)).unwrap();
    assert!(r.open.is_empty() && r.kept.iter().any(|k| k.0 == Side::Ours), "{r:?}");
    let s = a.snapshot();
    assert!(s.media.values().any(|x| x.name == "theirs") && s.bins.iter().any(|b| b.name == "theirs") && notes(&s, m[2]) == "theirs", "{new}");
    a.save(None).unwrap();
    // (it is not asked again)
    assert!(a.refresh(&none).unwrap().open.is_empty());
}
/// Opened after something else wrote it while nobody had it open: what it changed of the last save of those who share it is asked at the first look.
#[test]
fn opened_after_a_stranger_wrote_it() {
    let (f, m, a, b) = shared_film("opened-after");
    note(&a, m[3], "Ann's");
    a.save(None).unwrap();
    drop((a, b));
    let mut p = load_project(&f).unwrap();
    Arc::make_mut(p.media.get_mut(&m[3]).unwrap()).notes = "of a version before".into();
    serialize::save_project(&p, &f).unwrap();
    let c = open(&f);
    assert!(c.shared().is_some());
    let r = c.refresh(&none).unwrap();
    assert!(r.strange && r.open.iter().any(|x| x.object == format!("media:{}", m[3])), "{r:?}");
}
/// What is put over a shared film that something else wrote, on purpose (`overwrite`): it is there, and what stood there is kept apart.
#[test]
fn put_over_on_purpose() {
    let (f, m, a, _b) = shared_film("over");
    let mut p = load_project(&f).unwrap();
    Arc::make_mut(p.media.get_mut(&m[4]).unwrap()).notes = "of somebody".into();
    serialize::save_project(&p, &f).unwrap();
    note(&a, m[5], "Ann's");
    assert!(a.save(None).is_err());
    a.save_over(None).unwrap();
    let q = load_project(&f).unwrap();
    assert_eq!((notes(&q, m[4]), notes(&q, m[5])), (String::new(), "Ann's".into()));
    assert!(a.kept_apart().is_some_and(|k| String::from_utf8_lossy(&std::fs::read(k).unwrap()).contains("of somebody")));
}
/// When it is not shared any more, nothing of what the saves wrote is left beside it.
#[test]
fn unshared_nothing_is_left() {
    let (f, m, a, b) = shared_film("unshared");
    note(&a, m[0], "x");
    a.save(None).unwrap();
    drop(b);
    a.stop_sharing().unwrap();
    assert!(!shared::folder(&f).exists(), "{:?}", std::fs::read_dir(shared::folder(&f)).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>()));
}
// ------------------------------------------------------------------ the lock of a film
fn lock_of(f: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(f.with_file_name(format!(".{}.lock", f.file_name().unwrap().to_string_lossy()))).ok()?).ok()
}
/// The lock beside a shared film is given up by the last one who has it open alone: whoever closes it before gives it to one who has it still.
#[test]
fn the_last_one_gives_the_lock_up() {
    for first in [true, false] {
        let (f, _, a, b) = shared_film(&format!("lock-{first}"));
        let _ = if first { a.beat() } else { b.beat() };
        let (x, y) = if first { (a, b) } else { (b, a) };
        drop(x);
        let l = lock_of(&f).expect("it is there while somebody has it open");
        assert!(l["pid"] == std::process::id() && l["boot"] == pn_model::claims::boot() && l["shared"] == true, "{l}");
        // (a call that is under way holds the sharing a moment longer: it is no heir of its own)
        let held = y.shared();
        drop(y);
        assert!(lock_of(&f).is_none(), "the last one gave it up");
        drop(held);
    }
}
// ------------------------------------------------------------------ weak places of the authors' tests (the judge's switches)
/// What this computer calls itself is a name of chance kept in its library, never what it is called: another library on the same Mac (a copy of a disk in another
/// Mac) is another computer of the same name. (Switch `mac`.)
#[test]
fn a_computer_is_known_by_a_name_of_chance() {
    if let Some(out) = std::env::var_os("PN_M19_MAC") {
        std::fs::write(out, pn_model::claims::mac()).unwrap();
        return;
    }
    let mine = pn_model::claims::mac().to_string();
    assert!(mine.len() == 32 && mine.bytes().all(|b| b.is_ascii_hexdigit()) && mine != sys::host_name(), "{mine}");
    let d = dir("mac");
    let of = |home: &Path, n: &str| {
        let out = d.join(n);
        let s = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_computer_is_known_by_a_name_of_chance", "--quiet"])
            .env("PN_M19_MAC", &out)
            .env("POUNCE_HOME", home)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(s.success());
        std::fs::read_to_string(out).unwrap()
    };
    let here = std::env::var_os("POUNCE_HOME").map(PathBuf::from).unwrap();
    assert_eq!(of(&here, "again"), mine, "kept");
    let other = of(&d.join("another-library"), "other");
    assert!(other != mine && other.len() == 32 && other != sys::host_name(), "{other}");
}
/// A lock that was lost while nobody heard of this computer is told when it is there again. (Switch `news`.)
#[test]
fn locks_that_were_lost_are_told() {
    let (f, m, a, b) = shared_film("news");
    let p = a.snapshot();
    a.shared().unwrap().lock(&p, &Thing::of(&p, "media", m[0]), "m0").unwrap();
    // (taken by Bo meanwhile: Ann was not heard of)
    let file = std::fs::read_dir(shared::folder(&f)).unwrap().flatten().map(|e| e.path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with("lock-media")).unwrap();
    let bo = std::fs::read_dir(shared::folder(&f)).unwrap().flatten().map(|e| e.path()).find(|p| std::fs::read_to_string(p).unwrap_or_default().contains("\"Bo\"")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&bo).unwrap()).unwrap();
    v["what"] = serde_json::json!({"name": "m0"});
    std::fs::write(&file, v.to_string()).unwrap();
    let lost = a.shared().unwrap().beat();
    let news = a.shared().unwrap().news();
    assert!(lost.len() == 1 && news.iter().any(|n| n.contains("m0")), "{lost:?} {news:?}");
    assert!(a.shared().unwrap().news().is_empty(), "told once");
    drop(b);
}
/// A lock that somebody else has taken meanwhile is theirs when it is asked for again: refused, and said whose. (Switch `still`.)
#[test]
fn a_lock_that_others_took_is_not_believed_ones_own() {
    let (f, m, a, b) = shared_film("still");
    let p = a.snapshot();
    let t = Thing::of(&p, "media", m[1]);
    a.shared().unwrap().lock(&p, &t, "m1").unwrap();
    let file = std::fs::read_dir(shared::folder(&f)).unwrap().flatten().map(|e| e.path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with("lock-media")).unwrap();
    let bo = std::fs::read_dir(shared::folder(&f)).unwrap().flatten().map(|e| e.path()).find(|p| std::fs::read_to_string(p).unwrap_or_default().contains("\"Bo\"")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&bo).unwrap()).unwrap();
    v["what"] = serde_json::json!({"name": "m1"});
    std::fs::write(&file, v.to_string()).unwrap();
    let e = format!("{:#}", a.shared().unwrap().lock(&p, &t, "m1").unwrap_err());
    assert!(e.contains("locked by Bo"), "{e}");
    drop(b);
}
/// Work that was taken up after a crash is of those who made it: an agent that would give it up is told whose it is. (Switch `taken`.)
#[test]
fn work_taken_up_is_of_who_made_it() {
    let (f, m, a, b) = shared_film("taken");
    pn_model::doc::acting_as("person", || note(&b, m[1], "the person's"));
    let work = b.autosave().unwrap().unwrap();
    drop(b);
    let c = Arc::new(Document::new(Project::default()));
    c.switch(Ready::again(&work, &f).unwrap());
    assert!(c.taken_up().is_some() && notes(&c.snapshot(), m[1]) == "the person's");
    assert_eq!(c.unsaved_by_others("agent:x", &format!("media:{}", m[1])), ["person"]);
    drop(a);
}
/// Both put the same new tracks into another order, the known ones as they were: whoever gave the numbers decides, whichever is named first. (Switch `any`.)
#[test]
fn new_things_that_both_have_stand_by_who_gave_them() {
    let doc = Document::new(Project::default());
    let s = doc.edit("begin", "", |p| ed::new_sequence(p, "Cut", R, 64, 64, 1, 1)).unwrap();
    let base = (*doc.snapshot()).clone();
    doc.edit("tracks", "", |p| {
        for n in ["t1", "t2"] {
            ed::add_track(p, s, TrackKind::Video, None, n)?;
        }
        Ok(())
    })
    .unwrap();
    let x = (*doc.snapshot()).clone();
    let mut y = x.clone();
    Arc::make_mut(y.sequences.get_mut(&s).unwrap()).video.swap(1, 2);
    let names = |p: &Project| p.sequences[&s].video.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let one = pn_model::ways::join(&base, &x, &y, &none).unwrap();
    let other = pn_model::ways::join(&base, &y, &x, &none).unwrap();
    assert!(one.open.is_empty() && other.open.is_empty());
    assert_eq!(names(&one.p), names(&other.p));
}
/// What others saved and was brought in is in the file: it is nobody's unsaved work at a door. (What the person made after it is.)
#[test]
fn what_others_saved_is_no_unsaved_work() {
    let (_f, m, a, b) = shared_film("brought");
    note(&b, m[0], "Bo's");
    b.save(None).unwrap();
    assert!(a.refresh(&none).unwrap().changed && notes(&a.snapshot(), m[0]) == "Bo's");
    assert!(a.unsaved_of_others("agent:x").is_empty(), "{:?}", a.unsaved_of_others("agent:x"));
    // (made before what others saved comes in: that step is in the history among the person's)
    pn_model::doc::acting_as("person", || note(&a, m[1], "the person's"));
    note(&b, m[2], "Bo's again");
    b.save(None).unwrap();
    assert!(a.refresh(&none).unwrap().changed && a.dirty());
    assert_eq!(a.unsaved_of_others("agent:x"), ["person"]);
}
