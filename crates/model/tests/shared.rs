//! One film on storage that several computers share, open in several of them at the same time (collab-shared-locks): what is locked, who is there, what others have
//! saved; and nothing that was saved is ever lost, also when a process dies in the middle of it.
use pn_base::*;
use pn_model::doc::shared::{self, Thing};
use pn_model::merge3::{Conflict, Side};
use pn_model::serialize::{load_project, saves_of};
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-shared-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn none(_: &Conflict) -> Option<Side> {
    None
}
fn film(d: &Path) -> (PathBuf, Id, Vec<Id>) {
    let f = d.join("film.pounce");
    let doc = Document::new(Project::default());
    let (s, ids) = doc
        .edit("begin", "", |p| {
            let s = edit::new_sequence(p, "Cut", FrameRate::new(25, 1), 64, 64, 2, 1)?;
            let mut ids = vec![];
            for i in 0..8 {
                let b = p.new_id();
                p.bins.push(Bin { id: b, name: format!("bin {i}"), ..Default::default() });
                ids.push(p.add_media(MediaItem { name: format!("m{i}"), path: format!("/nowhere/m{i}.mov"), bin: b, offline: true, ..Default::default() }));
            }
            Ok((s, ids))
        })
        .unwrap();
    doc.save(Some(&f)).unwrap();
    (f, s, ids)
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
fn bin(d: &Document, name: &str) -> Id {
    d.edit("bin", "", |p| {
        let id = p.new_id();
        p.bins.push(Bin { id, name: name.into(), ..Default::default() });
        Ok(id)
    })
    .unwrap()
}
fn names(p: &Project) -> BTreeSet<String> {
    p.bins.iter().map(|b| b.name.clone()).collect()
}
/// (of one process two documents are two openings: what they say of themselves is theirs)
fn shared(n: &str) -> (PathBuf, Id, Vec<Id>, Arc<Document>, Arc<Document>) {
    let d = dir(n);
    let (f, s, ids) = film(&d);
    let a = open(&f);
    a.share("Ann").unwrap();
    let b = open(&f);
    b.shared().expect("whoever opens it has it open with the others").call("Bo");
    b.shared().unwrap().say("timeline Cut");
    (f, s, ids, a, b)
}
#[test]
fn who_is_there_and_what_is_locked() {
    let (f, s, ids, a, b) = shared("there");
    let x = a.shared().unwrap();
    let mut here: Vec<(String, bool, String)> = x.present().into_iter().map(|p| (p.who.name, p.me, p.at)).collect();
    here.sort();
    assert_eq!(here, [("Ann".to_string(), true, String::new()), ("Bo".into(), false, "timeline Cut".into())]);
    let p = a.snapshot();
    let y = b.shared().unwrap();
    let line = Thing::of(&p, "timeline", s);
    x.lock(&p, &line, "Cut").unwrap();
    let e = y.lock(&b.snapshot(), &line, "Cut").unwrap_err().to_string();
    assert!(e.contains("is locked by Ann") && e.contains("nothing was locked"), "{e}");
    let of = |l: Vec<shared::Held>| l.into_iter().map(|h| (h.thing.kind, h.thing.id, h.name, h.by.name, h.mine)).collect::<Vec<_>>();
    assert_eq!(of(y.locks(&b.snapshot())), [("timeline".to_string(), s, "Cut".into(), "Ann".into(), false)]);
    assert_eq!(of(x.locks(&p))[0].4, true);
    assert_eq!(of(y.of_others(&b.snapshot())).len(), 1);
    assert!(!y.unlock(&p, &line) && x.unlock(&p, &line) && y.locks(&p).is_empty());
    y.lock(&p, &Thing::of(&p, "media", ids[0]), "m0").unwrap();
    // who closes it holds nothing
    drop(y);
    drop(b);
    assert!(x.locks(&p).is_empty() && x.present().len() == 1);
    // others find it open
    assert!(pn_model::lock::holder(&f).is_none(), "for those who share it, nobody holds it");
    // a name that is free again after it
    a.stop_sharing().unwrap();
    assert!(!shared::is_shared(&f) && a.shared().is_none());
    note(&a, ids[0], "alone");
    a.save(None).unwrap();
}
/// **What goes to the others by itself does not cost what was undone.** They have saved in the very moment in which it goes (it was looked before, and nothing was there): nothing is written, nothing comes in, and it
/// can be redone still. (It was saved with theirs in it: 1 of 20 of commands b_others_five `who_has_joined_goes_along`.) Who saves themselves brings in what is there, as ever.
#[test]
fn what_goes_out_by_itself_spares_what_was_undone() {
    let (f, _, ids, a, b) = shared("spare");
    let waits = |e: AnyError| e.is::<shared::UndoneWaits>();
    note(&b, ids[0], "by b");
    b.save(None).unwrap();
    assert!(b.undo() && b.dirty() && b.can_redo());
    // nothing has to come in: what was undone goes out
    b.go_out(true).unwrap();
    assert!(b.can_redo() && notes(&load_project(&f).unwrap(), ids[0]).is_empty());
    assert!(b.redo());
    b.save(None).unwrap();
    assert!(b.undo());
    a.refresh(&none).unwrap();
    note(&a, ids[1], "by a");
    a.save(None).unwrap();
    for _ in 0..2 {
        assert!(b.go_out(true).is_err_and(waits) && b.come_in(true).is_err_and(waits));
        assert!(b.can_redo() && notes(&b.snapshot(), ids[1]).is_empty() && notes(&load_project(&f).unwrap(), ids[0]) == "by b");
    }
    assert!(b.redo() && notes(&b.snapshot(), ids[0]) == "by b");
    // nothing can be redone: it comes in
    b.come_in(true).unwrap();
    assert_eq!(notes(&b.snapshot(), ids[1]), "by a");
    note(&b, ids[2], "more");
    assert!(b.undo());
    note(&a, ids[1], "again");
    a.save(None).unwrap();
    // and whoever saves has it
    b.save(None).unwrap();
    assert_eq!(notes(&b.snapshot(), ids[1]), "again");
}
#[test]
fn what_others_saved_comes_in() {
    let (f, _, ids, a, b) = shared("in");
    note(&a, ids[0], "by a");
    bin(&a, "of a");
    a.save(None).unwrap();
    note(&b, ids[1], "by b");
    bin(&b, "of b");
    // b saves: what a has saved is in it
    b.save(None).unwrap();
    let p = load_project(&f).unwrap();
    assert_eq!((notes(&p, ids[0]).as_str(), notes(&p, ids[1]).as_str()), ("by a", "by b"));
    assert!(names(&p).is_superset(&["of a".to_string(), "of b".into()].into()) && !b.dirty());
    assert_eq!(*b.snapshot(), { let mut q = p.clone(); q.foreign = b.snapshot().foreign.clone(); q });
    // a looks
    assert!(a.changed_on_disk().is_some());
    let r = a.refresh(&none).unwrap();
    assert!(r.changed && r.open.is_empty() && !a.dirty() && names(&a.snapshot()).contains("of b"));
    assert!(!a.refresh(&none).unwrap().changed);
    let last = a.history().pop().unwrap();
    assert_eq!((last.actor.as_str(), last.label.as_str()), ("others", "Changes of others"));
    // undo does not go behind it
    assert!(!a.can_undo() && a.undo_stops() && !a.undo() && a.undo_label().is_none());
    let e = a.jump_if(None, 1).unwrap_err().to_string();
    assert!(e.contains("undo does not go behind it"), "{e}");
    assert_eq!(a.step_if(None, -3).unwrap(), 0);
    // one's own after it, as ever
    note(&a, ids[2], "later");
    assert!(a.undo() && a.redo() && notes(&a.snapshot(), ids[2]) == "later");
    assert_eq!(a.step_if(None, -9).unwrap(), 1);
    assert_eq!(notes(&a.snapshot(), ids[1]), "by b", "what others did stays");
}
#[test]
fn what_both_changed_is_listed_and_nothing_is_written() {
    let (f, _, ids, a, b) = shared("both");
    note(&a, ids[0], "by a");
    a.save(None).unwrap();
    note(&b, ids[0], "by b");
    note(&b, ids[1], "beside");
    let bytes = std::fs::read(&f).unwrap();
    let e = b.save(None).unwrap_err().to_string();
    assert!(e.contains(&format!("media:{} notes", ids[0])) && e.contains("nothing was written") && e.contains("collab(op=refresh"), "{e}");
    assert_eq!(std::fs::read(&f).unwrap(), bytes);
    assert_eq!((notes(&b.snapshot(), ids[0]).as_str(), notes(&b.snapshot(), ids[1]).as_str()), ("by b", "beside"), "nothing is lost here");
    let r = b.refresh(&none).unwrap();
    assert_eq!((r.changed, r.open.len()), (true, 1));
    let r = b.refresh(&|_| Some(Side::Ours)).unwrap();
    assert_eq!((r.open.len(), r.settled.len()), (0, 1));
    b.save(None).unwrap();
    assert_eq!(notes(&load_project(&f).unwrap(), ids[0]), "by b");
    // a lock keeps others from changing a thing; what they have changed all the same (before they knew of it) is as any other change: nothing is decided by itself
    a.refresh(&none).unwrap();
    let p = a.snapshot();
    let t = Thing::of(&p, "media", ids[3]);
    a.shared().unwrap().lock(&p, &t, "m3").unwrap();
    note(&a, ids[3], "held");
    note(&b, ids[3], "not held");
    b.save(None).unwrap();
    let e = a.save(None).unwrap_err().to_string();
    assert!(e.contains(&format!("media:{} notes", ids[3])) && e.contains("nothing was written"), "{e}");
    let r = a.refresh(&|_| Some(Side::Ours)).unwrap();
    a.save(None).unwrap();
    assert_eq!(notes(&load_project(&f).unwrap(), ids[3]), "held");
    // what lost is a state of the film
    assert_eq!((r.kept.len(), r.kept[0].0, notes(&load_project(&r.kept[0].1).unwrap(), ids[3]).as_str()), (1, Side::Theirs, "not held"));
    assert!(pn_model::backups::put_apart(&r.kept[0].1).is_some() && r.kept[0].1.starts_with(saves_of(&f)));
    // nobody decides against it: theirs holds, and one's own is kept
    note(&b, ids[3], "mine");
    let x = b.refresh(&none).unwrap();
    assert!(x.open.len() == 1 && x.open[0].text.contains("(locked by Ann"), "{:?}", x.open);
    let e = b.refresh(&|_| Some(Side::Ours)).unwrap_err().to_string();
    assert!(e.contains("is locked by Ann") && e.contains("nothing was changed") && notes(&b.snapshot(), ids[3]) == "mine", "{e}");
    let r = b.refresh(&|_| Some(Side::Theirs)).unwrap();
    assert_eq!((notes(&b.snapshot(), ids[3]).as_str(), r.kept.len(), r.kept[0].0), ("held", 1, Side::Ours));
    assert_eq!(notes(&load_project(&r.kept[0].1).unwrap(), ids[3]), "mine");
}
/// Every edit is asked whether somebody has locked what it changes.
#[test]
fn what_others_have_locked_is_not_edited() {
    let (_, _, ids, a, b) = shared("guard");
    let (x, y) = (ids[0], ids[1]);
    for d in [&a, &b] {
        d.guard_shared(move |s, before, after| {
            for h in s.of_others(before) {
                ensure!(before.media.get(&h.thing.id) == after.media.get(&h.thing.id), "{} is locked by {}", h.name, h.by);
            }
            Ok(())
        });
    }
    note(&b, x, "before");
    let p = a.snapshot();
    a.shared().unwrap().lock(&p, &Thing::of(&p, "media", x), "m0").unwrap();
    b.shared().unwrap().look_again();
    let e = b.edit("n", "", |p| Ok(p.media_mut(x)?.notes = "no".into())).unwrap_err().to_string();
    assert!(e.contains("m0 is locked by Ann"), "{e}");
    b.gesture_begin("drag");
    assert!(b.gesture(|p| Ok(p.media_mut(x)?.notes = "no".into())).is_err());
    b.gesture_cancel();
    assert!(b.jump_if(None, 0).is_err(), "nor by undo");
    assert_eq!(notes(&b.snapshot(), x), "before");
    note(&b, y, "free");
    note(&a, x, "mine");
    a.shared().unwrap().unlock_all();
    b.shared().unwrap().look_again();
    note(&b, x, "yes");
}
/// A version that knows nothing of it finds a lock; and when it writes all the same, what it changed is asked, and comes in when somebody says so.
#[test]
fn somebody_without_a_turn() {
    let (f, _, ids, a, b) = shared("intruder");
    let lock = std::fs::read_dir(f.parent().unwrap()).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(".lock")).unwrap();
    assert!(std::fs::read_to_string(&lock).unwrap().contains("\"shared\":true"));
    let mut p = load_project(&f).unwrap();
    Arc::make_mut(p.media.get_mut(&ids[0]).unwrap()).notes = "from a version before".into();
    pn_model::serialize::save_project(&p, &f).unwrap();
    note(&a, ids[1], "a");
    let e = format!("{:#}", a.save(None).unwrap_err());
    assert!(e.contains(&format!("media:{}", ids[0])), "{e}");
    a.refresh(&|_| Some(pn_model::merge3::Side::Theirs)).unwrap();
    a.save(None).unwrap();
    note(&b, ids[2], "b");
    b.save(None).unwrap();
    let q = load_project(&f).unwrap();
    assert_eq!([0, 1, 2].map(|i| notes(&q, ids[i])), ["from a version before", "a", "b"]);
    // the folder went (somebody tidied up): it is as a film that nobody shares, and nothing is written over
    std::fs::remove_dir_all(shared::folder(&f)).unwrap();
    note(&a, ids[4], "a2");
    let r = a.save(None);
    if r.is_err() {
        assert_eq!(notes(&a.snapshot(), ids[4]), "a2");
    }
    assert_eq!(notes(&load_project(&f).unwrap(), ids[2]), "b");
}
/// Work that a machine had not saved when it died, gone on with after others have saved: theirs and its own are in the film. What it was begun from is found among the
/// states that are kept; where it is not, nothing is written.
#[test]
fn work_of_a_machine_that_died() {
    for kept in [true, false] {
        let (f, _, ids, a, b) = shared(if kept { "died" } else { "died-gone" });
        note(&b, ids[5], "saved before");
        b.save(None).unwrap();
        note(&b, ids[1], "unsaved");
        let work = b.autosave().unwrap().unwrap();
        drop(b);
        note(&a, ids[0], "meanwhile");
        bin(&a, "meanwhile");
        a.save(None).unwrap();
        if !kept {
            let all: Vec<PathBuf> = std::fs::read_dir(f.parent().unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".saves")).collect();
            all.iter().for_each(|d| drop(std::fs::remove_dir_all(d)));
        }
        let c = Arc::new(Document::new(Project::default()));
        c.switch(Ready::again(&work, &f).unwrap());
        assert!(c.shared().is_some());
        note(&c, ids[2], "gone on with");
        let bytes = std::fs::read(&f).unwrap();
        match c.save(None) {
            Ok(_) => {
                assert!(kept);
                let p = load_project(&f).unwrap();
                assert_eq!([0, 1, 2, 5].map(|i| notes(&p, ids[i])), ["meanwhile", "unsaved", "gone on with", "saved before"]);
                assert!(names(&p).contains("meanwhile") && !c.dirty());
            }
            Err(e) => {
                assert!(!kept && e.to_string().contains("nothing was written"), "{kept}: {e:#}");
                assert_eq!(std::fs::read(&f).unwrap(), bytes);
            }
        }
        assert!(notes(&load_project(&f).unwrap(), ids[0]) == "meanwhile", "{kept}");
    }
}
/// Whose a number is stays said, in whatever order they save and bring in what others did: everybody says the same of it.
#[test]
fn whose_numbers_stay_theirs() {
    let d = dir("whose");
    let (f, _, _) = film(&d);
    let a = open(&f);
    a.share("a").unwrap();
    let docs = [a, open(&f), open(&f)];
    let mut x = 77u64;
    let mut rnd = |n: usize| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 33) as usize % n };
    for i in 0..120 {
        let k = rnd(3);
        match rnd(4) {
            0 => drop(docs[k].refresh(&none).unwrap()),
            1 => { bin(&docs[k], &format!("{k}/undone {i}")); docs[k].undo(); }
            _ => { bin(&docs[k], &format!("{k}/{i}")); docs[k].save(None).unwrap(); }
        }
        if i == 60 {
            // (one of them comes again)
            drop(docs[1].save(None));
        }
    }
    for d in &docs {
        d.save(None).unwrap();
        d.refresh(&none).unwrap();
    }
    let film = load_project(&f).unwrap();
    let mut whose: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    for b in film.bins.iter().filter(|b| b.name.contains('/')) {
        let o = film.origins.of(b.id).expect("noted");
        whose.entry(b.name.split('/').next().unwrap().into()).or_default().insert(o.0);
        for d in &docs {
            assert_eq!(d.snapshot().origins.of(b.id), Some(o), "{}", b.name);
        }
    }
    assert!(whose.len() == 3 && whose.values().all(|v| v.len() == 1), "{whose:?}");
    assert_eq!(whose.values().flatten().collect::<BTreeSet<_>>().len(), 3, "{whose:?}");
}
/// A film that is damaged by something else is not brought in, and not written over.
#[test]
fn what_is_damaged_is_not_brought_in() {
    let (f, _, ids, a, _b) = shared("damaged");
    let t = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, &t[..t.len() / 2]).unwrap();
    note(&a, ids[0], "x");
    assert!(a.save(None).is_err());
    assert_eq!(std::fs::read_to_string(&f).unwrap(), &t[..t.len() / 2]);
    assert_eq!(notes(&a.snapshot(), ids[0]), "x");
}
// ------------------------------------------------------------------ processes
/// Saves edit after edit, each a bin of its own and a word on a medium that is its own; what came back from a save is said in a file. It ends by itself after `n`, or
/// dies at a step of writing.
#[test]
fn the_child() {
    let (Some(d), Ok(k)) = (std::env::var_os("PN_SHARED_DIR"), std::env::var("PN_SHARED_WHO")) else { return };
    let d = PathBuf::from(d);
    let f = d.join("film.pounce");
    let n: usize = std::env::var("PN_SHARED_N").unwrap().parse().unwrap();
    let from: usize = std::env::var("PN_SHARED_FROM").unwrap().parse().unwrap();
    let me: usize = k.split('-').next().unwrap().parse().unwrap();
    let doc = open(&f);
    assert!(doc.shared().is_some());
    let m = *doc.snapshot().media.keys().nth(me).unwrap();
    fault::die_at(std::env::var("PN_SHARED_AT").unwrap().parse().unwrap());
    for i in from..from + n {
        let label = format!("{k}/{i}");
        bin(&doc, &label);
        note(&doc, m, &label);
        // (somebody else may hold the turn for long on a busy machine)
        let mut r = doc.save(None);
        for _ in 0..20 {
            if r.is_ok() {
                break;
            }
            r = doc.save(None);
        }
        r.unwrap();
        use std::io::Write;
        let mut o = std::fs::OpenOptions::new().create(true).append(true).open(d.join(format!("said-{k}"))).unwrap();
        o.write_all(format!("{label}\n").as_bytes()).unwrap();
    }
    fault::die_at(0);
}
fn child(d: &Path, who: &str, n: usize, from: usize, die: u64) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_child", "--quiet", "--nocapture"])
        .env("PN_SHARED_DIR", d)
        .env("PN_SHARED_WHO", who)
        .env("PN_SHARED_N", n.to_string())
        .env("PN_SHARED_FROM", from.to_string())
        .env("PN_SHARED_AT", die.to_string())
        .env("POUNCE_HOME", d.join(format!("home-{}", who.split('-').next().unwrap())))
        .stdout(std::process::Stdio::null())
        .stderr(std::fs::File::create(d.join(format!("err-{who}-{from}"))).unwrap())
        .spawn()
        .unwrap()
}
fn said(d: &Path) -> Vec<String> {
    std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("said-")).flat_map(|e| std::fs::read_to_string(e.path()).unwrap().lines().map(String::from).collect::<Vec<_>>()).collect()
}
/// All that was said to be saved is in the film, once; nothing is damaged; nobody stands in the way.
fn whole(d: &Path, what: &str) -> usize {
    let p = load_project(&d.join("film.pounce")).unwrap_or_else(|e| panic!("{what}: {e:#}"));
    assert!(p.foreign.repairs().is_empty() && validate::validate(&p).is_empty(), "{what}: {:?} {:?}", p.foreign.repairs(), validate::validate(&p));
    let all: Vec<String> = p.bins.iter().map(|b| b.name.clone()).filter(|n| n.contains('/')).collect();
    let set: BTreeSet<&String> = all.iter().collect();
    assert_eq!(set.len(), all.len(), "{what}: something came twice: {all:?}");
    let s = said(d);
    let lost: Vec<&String> = s.iter().filter(|x| !set.contains(x)).collect();
    assert!(lost.is_empty(), "{what}: lost {lost:?}");
    s.len()
}
#[test]
fn two_processes_lose_nothing() {
    for n in [2, 4] {
        let d = dir(&format!("two-{n}"));
        let (f, _, ids) = film(&d);
        let a = open(&f);
        a.share("parent").unwrap();
        let v: Vec<_> = (0..n).map(|k| child(&d, &format!("{k}-x"), 25, 0, 0)).collect();
        for (k, mut c) in v.into_iter().enumerate() {
            assert!(c.wait().unwrap().success(), "{k}: {}", std::fs::read_to_string(d.join(format!("err-{k}-x-0"))).unwrap());
        }
        assert_eq!(whole(&d, "two"), 25 * n);
        let p = load_project(&f).unwrap();
        for k in 0..n {
            assert_eq!(notes(&p, ids[k]), format!("{k}-x/24"));
        }
        // who had it open all the time has all of it now, under the same numbers
        a.refresh(&none).unwrap();
        assert!(names(&a.snapshot()).len() == 8 + 25 * n && !a.dirty());
        let numbers = |p: &Project| p.bins.iter().map(|b| (b.id, b.name.clone())).collect::<BTreeSet<_>>();
        assert_eq!(numbers(&a.snapshot()), numbers(&p));
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        assert!(v["origins"].as_array().unwrap().len() <= 513);
    }
}
/// Three of them, one after the other of which dies at some step of writing, and comes again.
#[test]
fn a_machine_that_dies_in_the_middle_loses_nothing_of_others() {
    let d = dir("dies");
    let (f, _, _) = film(&d);
    let a = open(&f);
    a.share("parent").unwrap();
    let steady = child(&d, "0-steady", 60, 0, 0);
    let mut deaths = 0;
    for turn in 0..40u64 {
        // (every step of a save, and of the claims)
        let who = format!("{}-{turn}", 1 + turn % 2);
        let mut c = child(&d, &who, 3, 0, 1 + turn * 3 % 97);
        use std::os::unix::process::ExitStatusExt;
        let s = c.wait().unwrap();
        deaths += s.signal().is_some() as usize;
        if s.signal().is_none() {
            assert!(s.success(), "{who}: {}", std::fs::read_to_string(d.join(format!("err-{who}-0"))).unwrap());
        }
        whole(&d, &format!("after {turn}"));
    }
    let mut steady = steady;
    assert!(steady.wait().unwrap().success(), "{}", std::fs::read_to_string(d.join("err-0-steady-0")).unwrap());
    let n = whole(&d, "at the end");
    assert!(deaths > 20 && n >= 60, "{deaths} died, {n} saves");
    // nobody stands in the way: who is left saves at once
    a.refresh(&none).unwrap();
    let t0 = std::time::Instant::now();
    bin(&a, "at/last");
    a.save(None).unwrap();
    assert!(t0.elapsed().as_secs() < 15, "{:?}", t0.elapsed());
    let p = a.shared().unwrap();
    assert_eq!(p.present().len(), 1);
    let left: Vec<String> = std::fs::read_dir(shared::folder(&f)).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n == "turn" || n.ends_with(".taking")).collect();
    assert!(left.is_empty(), "{left:?}");
}
