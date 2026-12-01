//! core-undo: what a process that ended without tidying up has left is removed by the next one that writes, and nothing else.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use std::path::PathBuf;
use std::process::Command;

fn steps(d: &Document, n: usize) {
    for k in 0..n {
        d.edit(&format!("{k}"), "", |p| {
            p.notes = format!("{k}").repeat(3000);
            Ok(())
        })
        .unwrap();
    }
}
const TINY: UndoLimits = UndoLimits { window: 0, packed: 0, most: 128 << 20, block: 64, free: 0 };
/// In a process of its own: it leaves in the middle of its work.
#[test]
fn child() {
    if std::env::var_os("UNDO_CHILD").is_none() {
        return;
    }
    let d = Document::new(Rig::new(R24).p);
    d.set_undo_limits(TINY);
    steps(&d, 12);
    for p in d.undo_files() {
        println!("left {}", p.display())
    }
    std::process::exit(0)
}
#[test]
fn what_the_dead_have_left_is_swept() {
    let o = Command::new(std::env::current_exe().unwrap()).args(["--exact", "child", "--nocapture"]).env("UNDO_CHILD", "1").output().unwrap();
    let left: Vec<PathBuf> = String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.split_once("left ").map(|x| x.1.into())).collect();
    assert!(left.len() > 3 && left.iter().all(|p| p.exists()), "{left:?} {}", String::from_utf8_lossy(&o.stderr));
    // whose they are: the process and when it began
    let dir = left[0].parent().unwrap().to_path_buf();
    let mut other = Command::new("/bin/sleep").arg("60").spawn().unwrap();
    let pid = other.id();
    let began = sys::process_began(pid as i32).unwrap();
    let (me, mine) = (std::process::id(), sys::process_began(std::process::id() as i32).unwrap());
    let put = |n: String| {
        let p = dir.join(n);
        std::fs::write(&p, b"PNSTEPS1").unwrap();
        p
    };
    let alive = [put(format!("{pid}-{began}-1-0.steps")), put(format!("{me}-{mine}-900000-0.steps"))];
    let dead = [put(format!("{pid}-{}-1-0.steps", began - 1)), put(format!("{me}-{}-1-0.steps", mine - 1)), put("99999999-1764400000-1-0.steps".into())];
    let theirs = [put("notes.steps".into()), put("99999999-1764400000-1.steps".into()), put("99999999-1764400000-1-0.pounce".into()), put("99999999-1764400000-1-0.steps.bak".into())];
    let outside = [dir.parent().unwrap().join("99999999-1764400000-1-0.steps"), dir.parent().unwrap().join("spool").join("99999999-1764400000-1-0.steps")];
    for p in &outside {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"PNSTEPS1").unwrap()
    }
    let d = Document::new(Rig::new(R24).p);
    d.set_undo_limits(TINY);
    // nothing is swept before something is written
    assert!(left.iter().chain(&dead).all(|p| p.exists()));
    steps(&d, 6);
    let there = |l: &[PathBuf]| l.iter().filter(|p| p.exists()).count();
    assert!(!d.undo_files().is_empty() && there(&d.undo_files()) == d.undo_files().len());
    let found = (there(&left), there(&alive), there(&dead), there(&theirs), there(&outside));
    other.kill().unwrap();
    other.wait().unwrap();
    for p in alive.iter().chain(&theirs).chain(&outside) {
        let _ = std::fs::remove_file(p);
    }
    assert_eq!(found, (0, 2, 0, 4, 2));
}
