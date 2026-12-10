//! core-undo: the files of older steps. Whatever happens to them, what is open stays as it is, and what cannot be given is said.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::sync::{Mutex, MutexGuard};

static ONE: Mutex<()> = Mutex::new(());
fn alone() -> MutexGuard<'static, ()> {
    // (in a folder of its own: some of these tests shut it, and other tests that run beside this one write there too)
    static HOME: std::sync::Once = std::sync::Once::new();
    HOME.call_once(|| {
        let d = std::env::temp_dir().join(format!("pn-undo-files-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        set_cache_dir(Some(d))
    });
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
/// Steps that each carry something of their own, 24 KB that cannot be made smaller, so that each has a file of its own.
fn film(limits: UndoLimits, steps: usize) -> (Document, Vec<ProjectRef>) {
    let g = Rig::new(R24);
    let d = Document::new(g.p);
    d.set_undo_limits(limits);
    let mut all = vec![d.snapshot()];
    for k in 0..steps {
        step(&d, k);
        all.push(d.snapshot())
    }
    (d, all)
}
fn step(d: &Document, k: usize) {
    let mut x = 0x9e37_79b9_7f4a_7c15u64 ^ k as u64;
    let text: String = (0..24 << 10)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            char::from(b'!' + (x >> 20) as u8 % 90)
        })
        .collect();
    d.edit(&format!("Note {k}"), "", |p| {
        p.notes = text;
        Ok(())
    })
    .unwrap();
}
const TINY: UndoLimits = UndoLimits { window: 0, packed: 0, most: 128 << 20, block: 4096, free: 0 };

#[test]
fn damaged_files_lose_no_state_that_is_open() {
    let _one = alone();
    for how in ["removed", "cut off", "altered", "emptied", "another", "no right"] {
        let (d, all) = film(TINY, 30);
        assert_eq!(d.undo_room().lost, 0);
        let files = d.undo_files();
        assert!(files.len() >= 25, "{}", files.len());
        // files of steps in the middle
        let hit = &files[8..14];
        for p in hit {
            let b = std::fs::read(p).unwrap();
            match how {
                "removed" => std::fs::remove_file(p).unwrap(),
                "cut off" => std::fs::write(p, &b[..b.len() - 1]).unwrap(),
                "altered" => {
                    let mut b = b;
                    let n = b.len() / 2;
                    b[n] ^= 1;
                    std::fs::write(p, b).unwrap()
                }
                "emptied" => std::fs::write(p, b"").unwrap(),
                "another" => std::fs::write(p, std::fs::read(&files[20]).unwrap()).unwrap(),
                _ => set_mode(p, 0),
            }
        }
        let now = d.snapshot();
        assert!(*now == *all[30]);
        // a jump to one of them is refused, with the reason, and nothing happens
        let at = (1..30).find(|i| d.state(*i).is_none()).expect("none of them was hit");
        assert_eq!(d.history().len(), 30, "what cannot be given is no step any more");
        let left = d.history();
        let (pos, rev) = (d.position().0, d.revision());
        // (the next one was in the next of these files)
        let e = format!("{:#}", d.jump_if(Some(rev), at).unwrap_err());
        assert!(e.contains("cannot be read back") && e.contains("nothing was changed"), "{how}: {e}");
        assert!(*d.snapshot() == *now && d.position().0 == pos - 1 && d.history().len() == left.len() - 1);
        let said = d.undo_news().unwrap().to_string();
        assert!(said.contains("cannot be read back") && d.undo_news().is_none(), "{said}");
        // undo passes over the others, and each state on the way is one that was there
        let mut seen = vec![30];
        while d.undo() {
            let p = d.snapshot();
            let i = all.iter().position(|a| **a == *p).unwrap_or_else(|| panic!("{how}: a state that never was"));
            assert!(i < *seen.last().unwrap());
            seen.push(i)
        }
        assert_eq!((seen.last(), d.position().0), (Some(&0), 0), "{how}");
        let r = d.undo_room();
        assert_eq!((r.lost, seen.len(), d.history().len()), (31 - seen.len(), 31 - r.lost, 31 - r.lost), "{how} {r:?}");
        assert!((4..=8).contains(&r.lost) && !r.lost_why.is_empty(), "{how} {r:?}");
        // and forward again, to the last one
        while d.redo() {}
        assert!(*d.snapshot() == *now);
        // it goes on as always
        step(&d, 100);
        assert!(d.undo() && *d.snapshot() == *now);
        eprintln!("{how}: {} steps are lost, {}", r.lost, r.lost_why);
        if how == "no right" {
            hit.iter().filter(|p| p.exists()).for_each(|p| set_mode(p, 0o600))
        }
    }
}
/// A move is one revision, also when it passes over states that cannot be read, and each that there is is told: who follows counts them.
#[test]
fn each_revision_is_told_when_states_are_lost() {
    let _one = alone();
    let (d, _) = film(TINY, 24);
    let told = std::sync::Arc::new(Mutex::new(vec![]));
    let (log, first) = (told.clone(), d.revision());
    d.listen(move |_, rev| log.lock().unwrap().push(rev));
    d.undo_files()[4..10].iter().for_each(|p| std::fs::remove_file(p).unwrap());
    let mut n = 0;
    while d.undo() {
        n += 1
    }
    assert!(d.undo_room().lost > 2 && n + d.undo_room().lost == 24, "{n} {:?}", d.undo_room());
    assert_eq!(*told.lock().unwrap(), (first + 1..=d.revision()).collect::<Vec<_>>());
    assert_eq!(d.revision(), first + n as u64);
    // none is left that can be read: that is one too
    let (d, _) = film(TINY, 12);
    let told = std::sync::Arc::new(Mutex::new(vec![]));
    let (log, first) = (told.clone(), d.revision());
    d.listen(move |_, rev| log.lock().unwrap().push(rev));
    d.undo_files().iter().for_each(|p| std::fs::remove_file(p).unwrap());
    for _ in 0..14 {
        d.undo();
    }
    let l = told.lock().unwrap().clone();
    assert!(d.undo_room().lost > 5 && l == (first + 1..=d.revision()).collect::<Vec<_>>(), "{l:?} {first} {}", d.revision());
}
/// Every file of the session is gone: what is open is there, and what is done from then on can be undone.
#[test]
fn without_any_file_it_goes_on() {
    let _one = alone();
    let g = {
        let mut g = Rig::new(R24);
        (0..200).for_each(|i| drop(g.put(i * 30, 100, 120)));
        g
    };
    let (s, id) = (g.s, g.seq().video[0].clips[50].id);
    let d = Document::new(g.p);
    d.set_undo_limits(UndoLimits { block: 512, ..TINY });
    let ripple = |_: usize| d.edit("Ripple", "", |p| trim(p, s, id, false, R24.from_frame(1), true, true).map(drop)).unwrap();
    (0..40).for_each(ripple);
    let files = d.undo_files();
    assert!(files.len() > 40, "{}", files.len());
    files.iter().for_each(|p| std::fs::remove_file(p).unwrap());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let now = d.snapshot();
    // some of them, and then new ones: they need nothing of what is lost
    for _ in 0..8 {
        d.undo();
    }
    assert!(d.undo_room().lost > 0 && d.position().0 == 0 && d.can_redo());
    // (it was read while its file was there, and is put away once more)
    let below = d.snapshot();
    d.redo();
    let from = d.position().0;
    let here = d.snapshot();
    let mut all = vec![here.clone()];
    for k in 0..30 {
        ripple(k);
        all.push(d.snapshot())
    }
    for k in (0..30).rev() {
        assert!(d.undo() && *d.snapshot() == *all[k], "{k}");
    }
    assert_eq!(d.position().0, from);
    assert!(*here == *now || from < 40);
    let r = d.undo_room();
    assert!(r.window <= 3, "{r:?}");
    while d.undo() {}
    assert!(*d.snapshot() == *below && d.undo_room().lost == r.lost, "{:?}", d.undo_room());
    while d.redo() {}
    assert!(*d.snapshot() == *all[30]);
}
fn set_mode(p: &std::path::Path, m: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap()
}
#[test]
fn a_full_disk_is_told_once_and_the_oldest_go_only_then() {
    let _one = alone();
    // (more than any disk has free)
    let full = UndoLimits { free: u64::MAX / 4, most: 400 << 10, ..TINY };
    let (d, all) = film(full, 8);
    let r = d.undo_room();
    assert!(r.files == 0 && r.packed_bytes > 100 << 10 && r.gone == 0 && r.full.contains("MB are free on the disk"), "{r:?}");
    let said = d.undo_news().unwrap().to_string();
    assert!(said.contains("cannot be put on the disk") && d.undo_news().is_none(), "{said}");
    // all of it is there
    while d.undo() {}
    assert!(*d.snapshot() == *all[0]);
    while d.redo() {}
    assert!(*d.snapshot() == *all[8]);
    // more than memory may take: the oldest go, no more than it takes
    let (d, all) = film(full, 60);
    let r = d.undo_room();
    assert!(r.gone > 10 && r.steps + r.gone == 61 && r.steps > 8 && r.packed_bytes <= 500 << 10 && r.why.contains("MB are free on the disk"), "{r:?}");
    assert!(d.undo_news().is_some() && d.undo_news().is_none());
    for k in (r.gone..60).rev() {
        assert!(d.undo() && *d.snapshot() == *all[k], "{k}");
    }
    assert!(!d.undo() && d.history()[0].label == format!("Note {}", r.gone - 1));
    while d.redo() {}
    assert!(*d.snapshot() == *all[60]);
    // tried again, and as full as before: that is no news
    let l = d.undo_room();
    std::thread::sleep(std::time::Duration::from_millis(5100));
    d.set_undo_limits(UndoLimits { most: 1 << 20, ..full });
    step(&d, 300);
    step(&d, 301);
    assert!(d.undo_news().is_none() && d.undo_room().gone == l.gone && !d.undo_room().full.is_empty());
    d.step_if(None, -2).unwrap();
    // there is room again: nothing more goes, and it is news when there is none another time
    d.set_undo_limits(UndoLimits { most: 400 << 10, ..TINY });
    std::thread::sleep(std::time::Duration::from_millis(5100));
    for k in 60..120 {
        step(&d, k)
    }
    let q = d.undo_room();
    assert!(q.gone == r.gone && q.files > 30 && q.full.is_empty(), "{q:?}");
    d.set_undo_limits(full);
    step(&d, 200);
    step(&d, 201);
    assert!(matches!(d.undo_news(), Some(UndoNews::Full(_))));
    for _ in 0..62 {
        assert!(d.undo());
    }
    assert!(*d.snapshot() == *all[60]);
}
/// A write that breaks off, a folder that cannot be written to.
#[test]
fn what_is_not_written_whole_is_not_there() {
    let _one = alone();
    for place in ["undo.write", "undo.half"] {
        let (d, all) = film(UndoLimits { packed: 64 << 10, ..TINY }, 2);
        fault::arm(place, 1);
        for k in 2..20 {
            step(&d, k)
        }
        assert_eq!(fault::left(place), 0, "{place}");
        let r = d.undo_room();
        assert!(r.full.contains("os error 28") && r.gone == 0, "{place} {r:?}");
        assert!(matches!(d.undo_news(), Some(UndoNews::Full(_))));
        // (nothing but the files it knows)
        let known = d.undo_files();
        let mine = known.first().and_then(|p| p.parent()).map(|p| p.to_path_buf()).unwrap_or_else(|| cache_dir().join("undo"));
        let there: Vec<_> = std::fs::read_dir(&mine).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !known.contains(p) && p.to_string_lossy().contains(&format!("/{}-", std::process::id()))).collect();
        assert!(there.is_empty(), "{place}: {there:?}");
        while d.undo() {}
        assert!(*d.snapshot() == *all[0]);
    }
    let dir = cache_dir().join("undo");
    std::fs::create_dir_all(&dir).unwrap();
    set_mode(&dir, 0o500);
    let (d, all) = film(TINY, 6);
    set_mode(&dir, 0o700);
    let r = d.undo_room();
    assert!(r.files == 0 && r.full.contains("os error 13") && r.gone == 0, "{r:?}");
    while d.undo() {}
    assert!(*d.snapshot() == *all[0]);
}
/// What nothing needs any more goes at once: steps that were undone and replaced, another project, the end of the process.
#[test]
fn files_go_with_their_steps() {
    let _one = alone();
    let (d, _) = film(TINY, 20);
    let all = d.undo_files();
    for p in &all {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o600);
        // nothing that could be taken for a project
        assert!(p.extension().is_some_and(|x| x == "steps") && serialize::load_project(p).is_err() && std::fs::read(p).unwrap().starts_with(b"PNSTEPS1"));
    }
    for _ in 0..18 {
        d.undo();
    }
    step(&d, 50);
    step(&d, 51);
    let kept = d.undo_files();
    let gone = all.iter().filter(|p| !p.exists()).count();
    assert!(kept.len() < 10 && gone >= 14, "{} {gone}", kept.len());
    assert!(all.iter().filter(|p| p.exists()).all(|p| kept.contains(p)));
    d.reset(Project::default());
    assert!(kept.iter().all(|p| !p.exists()));
    let (d, _) = film(TINY, 10);
    let l = d.undo_files();
    assert!(!l.is_empty());
    d.end_undo();
    assert!(l.iter().all(|p| !p.exists()));
    // and none is written after that
    step(&d, 77);
    step(&d, 78);
    assert!(d.undo_files().iter().all(|p| !p.exists()));
}
