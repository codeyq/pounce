//! Copies of a film in a folder that a service keeps in step become one film again, and nobody's work goes with it: the state that two of them parted in is one of which it is
//! known, or nothing is done (`pn_model::synced`). The service is a few lines of this test (as in b_others_cloud); nothing is sent anywhere.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn files(d: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, d: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            match std::fs::symlink_metadata(&p) {
                Ok(m) if m.is_dir() => walk(root, &p, out),
                Ok(m) if m.is_file() => drop(out.insert(p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap_or_default())),
                _ => {}
            }
        }
    }
    let mut v = BTreeMap::new();
    walk(d, d, &mut v);
    v.retain(|k, _| !k.ends_with(".lock") && !k.contains(".tmp") && !k.ends_with(".new"));
    v
}
struct Service {
    macs: [PathBuf; 2],
    last: BTreeMap<String, Vec<u8>>,
}
impl Service {
    fn put(d: &Path, name: &str, b: &[u8]) {
        let f = d.join(name);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        let tmp = f.with_extension("service.tmp");
        std::fs::write(&tmp, b).unwrap();
        std::fs::rename(&tmp, &f).unwrap();
    }
    /// What one wrote the other one gets, also that it is gone; where both wrote, the first one's stays and the other one's is a copy beside it. Films of which there is one.
    fn sync(&mut self, n: usize) -> Vec<String> {
        let [a, b] = [files(&self.macs[0]), files(&self.macs[1])];
        let mut copies = vec![];
        for k in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            let (x, y, was) = (a.get(k), b.get(k), self.last.get(k));
            match (x, y) {
                _ if x == y => {}
                (None, Some(_)) if y == was => std::fs::remove_file(self.macs[1].join(k)).unwrap(),
                (Some(_), None) if x == was => std::fs::remove_file(self.macs[0].join(k)).unwrap(),
                (Some(x), _) if y == was => Service::put(&self.macs[1], k, x),
                (_, Some(y)) if x == was => Service::put(&self.macs[0], k, y),
                (Some(x), Some(y)) => {
                    let (stem, ext) = k.rsplit_once('.').unwrap_or((k, ""));
                    let name = format!("{stem} (Bo's conflicted copy {n}).{ext}");
                    for m in &self.macs {
                        Service::put(m, &name, y)
                    }
                    Service::put(&self.macs[1], k, x);
                    if k == STAYS {
                        copies.push(name)
                    }
                }
                _ => {}
            }
        }
        self.last = files(&self.macs[0]);
        copies
    }
}
const STAYS: &str = "Film.pounce";
struct Two {
    k: [Kit; 2],
    svc: Service,
}
fn me(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
impl Two {
    /// `inside`: the film is made in the folder; else it was made elsewhere, and put there.
    fn new(name: &str, inside: bool) -> Two {
        let a = empty(&format!("mend65-{name}"));
        let macs = ["a", "b"].map(|m| a.dir.join(m));
        for m in &macs {
            std::fs::create_dir_all(m.join(".stfolder")).unwrap();
        }
        let f = macs[0].join(STAYS);
        let made = if inside { f.clone() } else { a.dir.join("elsewhere.pounce") };
        a.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": made}));
        a.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
        for i in 0..4 {
            let o = a.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "25f"}, "mode": "append"}));
            a.ok("edit", json!({"op": "rename", "clips": [o["video"][0]], "name": format!("c{i}")}));
        }
        a.ok("project", json!({"op": "save"}));
        if !inside {
            a.ok("project", json!({"op": "close"}));
            std::fs::copy(&made, &f).unwrap();
        }
        let mut svc = Service { macs, last: BTreeMap::new() };
        svc.sync(0);
        let b = Kit { app: App::new(Engine::new()), dir: a.dir.clone() };
        let t = Two { k: [a, b], svc };
        t.open(0);
        t.open(1);
        t
    }
    fn open(&self, i: usize) {
        me(&self.k[i], "project", json!({"op": "open", "path": self.svc.macs[i].join(STAYS)}));
    }
    fn set(&self, i: usize, clip: usize, v: i64) {
        let p = self.k[i].p();
        let id = p.active().unwrap().video[0].clips.iter().find(|c| c.name == format!("c{clip}")).unwrap().id;
        me(&self.k[i], "param_set", json!({"target": format!("clip:{id}"), "values": {"opacity": v}}));
    }
    fn save(&self, i: usize) {
        me(&self.k[i], "project", json!({"op": "save"}));
    }
    fn values(&self, i: usize) -> [i64; 4] {
        let p = self.k[i].p();
        let s = p.active().unwrap();
        std::array::from_fn(|n| s.video[0].clips.iter().find(|c| c.name == format!("c{n}")).map_or(-1, |c| c.video.float(schemas::clip_video(), "opacity", Time::ZERO).round() as i64))
    }
    fn join(&self, i: usize) -> Value {
        self.k[i].ok("collab", json!({"op": "cloud", "step": "join"}))
    }
}
fn done(o: &Value) -> bool {
    o["joined"].as_array().is_some_and(|l| !l.is_empty() && l.iter().all(|j| j["done"] == true))
}
/// A film that was made elsewhere and put into the folder, by a version that notes nothing of its saves: both begin with it.
#[test]
fn a_film_that_was_put_into_the_folder() {
    let mut t = Two::new("put", false);
    for (i, clip) in [(0, 0), (1, 1)] {
        for v in [40, 50] {
            t.set(i, clip, v);
            t.save(i)
        }
    }
    assert_eq!(t.svc.sync(1).len(), 1);
    let o = t.join(0);
    assert!(done(&o), "{o}");
    assert_eq!(t.values(0), [50, 50, 100, 100], "{o}");
    // and where one of them has saved nothing of it yet
    let mut t = Two::new("put-unsaved", false);
    t.set(1, 1, 50);
    t.save(1);
    t.set(0, 0, 40);
    assert!(t.svc.sync(1).is_empty());
    let o = t.join(0);
    assert!(done(&o), "{o}");
    assert_eq!(t.values(0), [40, 50, 100, 100], "{o}");
}
/// One of them has the film open all the time: what they saved went to the other one, who went on from it.
#[test]
fn one_goes_on_from_what_the_other_one_saved() {
    let mut t = Two::new("goes-on", true);
    t.set(0, 0, 40);
    t.save(0);
    assert!(t.svc.sync(1).is_empty());
    t.open(1);
    // (back to what it was before: from any state before, that would be no change)
    t.set(1, 0, 100);
    t.set(1, 1, 50);
    t.save(1);
    t.set(0, 2, 60);
    t.save(0);
    assert_eq!(t.svc.sync(2).len(), 1);
    let o = t.join(0);
    assert!(done(&o), "{o}");
    assert_eq!(t.values(0), [100, 50, 60, 100], "{o}");
    // and what was not saved yet
    let mut t = Two::new("goes-on-unsaved", true);
    t.set(1, 1, 50);
    t.save(1);
    t.set(0, 2, 60);
    assert!(t.svc.sync(1).is_empty());
    let o = t.join(0);
    assert!(done(&o), "{o}");
    assert_eq!(t.values(0), [100, 50, 60, 100], "{o}");
}
/// What others wrote was replaced, and not brought in: it is in none of what is here, and comes with the next copy of theirs.
#[test]
fn what_was_replaced_comes_with_the_next_copy() {
    let mut t = Two::new("replaced", true);
    t.set(1, 1, 50);
    t.save(1);
    t.svc.sync(1);
    t.set(0, 2, 60);
    me(&t.k[0], "project", json!({"op": "save", "overwrite": true}));
    t.set(1, 3, 70);
    t.save(1);
    assert_eq!(t.svc.sync(2).len(), 1);
    let o = t.join(0);
    assert!(done(&o), "{o}");
    assert_eq!(t.values(0), [100, 50, 60, 70], "{o}");
}
/// A copy that one of them has brought in lies in the folder of the other one too, who has the film with it in by then: brought in there as well, it undoes nothing that was done since.
#[test]
fn a_copy_that_was_brought_in_on_the_other_computer() {
    let mut t = Two::new("twice", true);
    t.set(0, 0, 40);
    t.save(0);
    t.set(1, 1, 50);
    t.save(1);
    assert_eq!(t.svc.sync(1).len(), 1);
    assert!(done(&t.join(0)));
    t.save(0);
    // (what came with the copy is put back to what it was before)
    t.set(0, 1, 100);
    t.save(0);
    t.svc.sync(2);
    t.open(1);
    let o = t.join(1);
    assert!(done(&o), "{o}");
    assert_eq!(t.values(1), [40, 100, 100, 100], "{o}");
    // (brought in, and taken back before it was saved: it is not in it)
    let mut t = Two::new("taken-back", true);
    t.set(0, 0, 40);
    t.save(0);
    t.set(1, 1, 50);
    t.save(1);
    t.svc.sync(1);
    assert!(done(&t.join(0)));
    t.k[0].ok("history", json!({"op": "undo"}));
    t.set(0, 2, 60);
    t.save(0);
    t.svc.sync(2);
    t.open(1);
    let o = t.join(1);
    assert!(done(&o), "{o}");
    assert_eq!(t.values(1), [40, 50, 60, 100], "{o}");
}
/// Two of them by chance: each changes clips of their own, saves, keeps states, opens the film again, as often as they like between two visits of the service. Whatever one of them
/// set last is there when they are one film, or it is said that nothing was done.
#[test]
fn nobodys_work_goes() {
    let (from, to) = std::env::var("PN_SYNCED_SEEDS").ok().and_then(|s| s.split_once("..").and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).unwrap_or((1u64, 7u64));
    let (mut joined, mut not) = (0, 0);
    for seed in from..to {
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut dice = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 20) % n
        };
        let mut t = Two::new(&format!("chance-{seed}"), dice(2) == 0);
        let mut want = [100i64; 4];
        let mut v = 0;
        for round in 1..=4 {
            for i in 0..2 {
                // (one of them does nothing in some rounds)
                if dice(5) == 0 {
                    continue;
                }
                for _ in 0..1 + dice(7) {
                    match dice(6) {
                        0 => {
                            t.save(i);
                            t.open(i)
                        }
                        1 => {
                            t.save(i);
                            let _ = pn_commands::versions::keep(&t.k[i].p(), true);
                        }
                        2 => t.save(i),
                        _ => {
                            let clip = i + 2 * dice(2) as usize;
                            v = v % 90 + 1;
                            // (now and then what it was at the beginning)
                            want[clip] = if dice(4) == 0 { 100 } else { v };
                            t.set(i, clip, want[clip])
                        }
                    }
                }
                t.save(i)
            }
            let copies = t.svc.sync(round);
            let who = dice(2) as usize;
            t.open(who);
            if !copies.is_empty() {
                let o = t.join(who);
                if !done(&o) {
                    println!("seed {seed} round {round}: {o}");
                    not += 1;
                    break;
                }
                joined += 1;
                assert_eq!(t.values(who), want, "seed {seed} round {round}: {o}");
                t.save(who);
                assert!(t.svc.sync(10 + round).is_empty());
            }
            t.open(1 - who);
            for i in 0..2 {
                assert_eq!(t.values(i), want, "seed {seed} round {round}");
            }
        }
    }
    println!("{joined} joined, {not} where nobody knows");
    assert!(joined > 0 && not == 0, "{joined} {not}");
}
