//! One film on storage that five people share, all of them at work in it at the same time (collab-live): whatever they do and in whatever order they save, all end with the
//! same film, nobody's work is lost (what loses where two changed one thing is kept as a state of the film), and everybody's undo takes back their own steps alone.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::load_project;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FIVE: usize = 5;
/// All that they work on, by names that nothing else has.
type Dump = BTreeMap<String, String>;
fn dump(p: &Project) -> Dump {
    let mut d = Dump::new();
    for b in p.bins.iter().filter(|b| !b.trash) {
        d.insert(format!("bin {}", b.name), String::new());
    }
    for s in p.sequences.values() {
        for m in &s.markers {
            d.insert(format!("marker {}", m.name), format!("{}", s.rate.to_frame_round(m.t)));
            d.insert(format!("note of {}", m.name), m.note.clone());
        }
        // (on which track a clip lies is not its own: where two were put at one place by two of them, one goes to a track above)
        for t in &s.video {
            for c in &t.clips {
                let x = |k: &str| c.video.float(schemas::clip_video(), k, Time::ZERO);
                let was = d.insert(format!("clip {}", c.name), format!("{}+{}", s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.dur)));
                assert!(was.is_none(), "'{}' is there twice: {:?}", c.name, s.video.iter().flat_map(|t| t.clips.iter().map(move |k| (t.id, k))).filter(|x| x.1.name == c.name).map(|(t, k)| (t, k.id, p.origins.of(k.id), s.rate.to_frame_round(k.start))).collect::<Vec<_>>());
                for k in ["opacity", "rotation"] {
                    d.insert(format!("{k} of {}", c.name), format!("{}", x(k)));
                }
            }
        }
    }
    d
}
/// What differs: as it was, as it is.
fn differs(a: &Dump, b: &Dump) -> BTreeMap<String, (Option<String>, Option<String>)> {
    a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k)).map(|k| (k.clone(), (a.get(k).cloned(), b.get(k).cloned()))).collect()
}
type Delta = BTreeMap<String, (Option<String>, Option<String>)>;
struct One {
    k: Kit,
    me: usize,
    n: usize,
    /// What their steps did that undo can take back, the newest last.
    did: Vec<Delta>,
    x: u64,
}
struct World {
    film: PathBuf,
    /// Who changed what, by name.
    touched: BTreeMap<String, BTreeSet<usize>>,
    kept: BTreeSet<PathBuf>,
    /// How often both had changed one thing; undo was refused; undo went behind what others did.
    both: usize,
    refused: usize,
    undone: usize,
    behind: usize,
}
fn long(clip: Option<&String>) -> Option<&str> {
    clip.and_then(|x| x.split_once('+')).map(|x| x.1)
}
/// Undo has made it what it was. (A clip that comes back behind a place where another one rippled meanwhile comes to lie where it would be now, as long as it was; one that
/// the step had moved, and that went along with such a place since then, goes back as far as the step had moved it.)
fn as_it_was(before: &Dump, k: &str, (was, new): &(Option<String>, Option<String>), now: &Option<String>) -> bool {
    let start = |x: Option<&String>| x.and_then(|x| x.split_once('+')).and_then(|x| x.0.parse::<i64>().ok());
    let along = || match [start(before.get(k)), start(new.as_ref()), start(now.as_ref()), start(was.as_ref())] {
        [Some(here), Some(put), Some(now), Some(was)] => here - put == now - was,
        _ => !before.contains_key(k) && now.is_some(),
    };
    was == now || k.starts_with("clip ") && long(was.as_ref()) == long(now.as_ref()) && along()
}
fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
impl One {
    fn rnd(&mut self, n: usize) -> usize {
        self.x = self.x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.x >> 33) as usize % n
    }
    fn run(&self, tool: &str, a: Value) -> Result<Value> {
        let logs = std::env::var_os("PN_FIVE_LOG").is_some();
        let before = if logs { self.dump() } else { Dump::new() };
        let r = self.k.run_as(&person(), tool, a.clone());
        // (PN_FIVE_LOG=1: what each of them did)
        if logs {
            let h = self.k.app.engine.doc.history();
            println!("{}: {tool} {a} {} | {}", self.me, r.as_ref().map_or_else(|e| format!("NO {}", format!("{e:#}").chars().take(160).collect::<String>()), |o| o["taken_back"].to_string()), h.iter().map(|h| format!("{}{}{}", if h.current { ">" } else { "" }, &h.actor[..1.min(h.actor.len())], h.label)).collect::<Vec<_>>().join(", "));
            println!("    {:?}", differs(&before, &self.dump()))
        }
        r
    }
    fn dump(&self) -> Dump {
        dump(&self.k.p())
    }
    fn pick(&mut self, kind: &str) -> Option<(String, Id)> {
        let p = self.k.p();
        let s = p.active()?;
        let all: Vec<(String, Id)> = match kind {
            "clip" => s.video.iter().flat_map(|t| &t.clips).map(|c| (c.name.clone(), c.id)).collect(),
            _ => s.markers.iter().map(|m| (m.name.clone(), m.id)).collect(),
        };
        let i = self.rnd(all.len().max(1));
        all.get(i).cloned()
    }
    /// A step of the history.
    fn step(&mut self, w: &mut World, tool: &str, a: Value) {
        let before = self.dump();
        let at = self.k.app.engine.doc.position().1;
        let r = self.run(tool, a.clone());
        let d = differs(&before, &self.dump());
        match r {
            // (what it asked for was so already: no step)
            Ok(_) if self.k.app.engine.doc.position().1 == at => assert!(d.is_empty(), "{tool} {a}: {d:?}"),
            Err(e) => {
                let e = format!("{e:#}");
                assert!(d.is_empty(), "{tool} {a}: refused, and done: {d:?}");
                assert!(e.contains("is locked by") || e.contains("overlap") || e.contains("before the start") || e.contains("room"), "{tool} {a}: {e}");
            }
            Ok(_) => {
                for k in d.keys() {
                    w.touched.entry(k.clone()).or_default().insert(self.me);
                }
                self.did.push(d)
            }
        }
    }
    fn edit(&mut self, w: &mut World) {
        self.n += 1;
        let name = format!("{}/{}", self.me, self.n);
        let at = 25 * self.rnd(24);
        match self.rnd(9) {
            0 => self.step(w, "media_set", json!({"op": "bin_create", "name": name})),
            1 => self.step(w, "marker", json!({"op": "add", "at": format!("{at}f"), "name": name, "note": "new"})),
            2 | 3 => {
                let t = 1 + self.rnd(3);
                let put = json!({"source": {"kind": "generator", "generator": "solid", "duration": "25f"}, "mode": "overwrite", "at": format!("{at}f"), "track": format!("V{t}")});
                self.step(w, "batch", json!({"ops": [{"tool": "place", "args": put}, {"tool": "edit", "args": {"op": "rename", "clips": ["$0.video.0"], "name": name}}]}))
            }
            4 => {
                if let Some((_, id)) = self.pick("marker") {
                    self.step(w, "marker", json!({"op": "set", "id": format!("marker:{id}"), "note": name}))
                }
            }
            5 | 6 => {
                if let Some((_, id)) = self.pick("clip") {
                    let (key, v) = [("opacity", self.n % 100), ("rotation", self.n % 170)][self.rnd(2)];
                    let v = v + 1;
                    self.step(w, "param_set", json!({"target": format!("clip:{id}"), "values": {key: v}}))
                }
            }
            7 => {
                if let Some((_, id)) = self.pick("clip") {
                    self.step(w, "edit", json!({"op": "delete", "clips": [format!("clip:{id}")]}))
                }
            }
            _ => {
                if let Some((_, id)) = self.pick("clip") {
                    let dt = [-50, -25, 25, 50][self.rnd(4)];
                    self.step(w, "edit", json!({"op": "move", "clips": [format!("clip:{id}")], "dt": format!("{dt}f")}))
                }
            }
        }
    }
    /// Their own last step goes, and nothing else. Whether it did.
    fn undo(&mut self, w: &mut World) -> bool {
        let before = self.dump();
        let others = self.k.app.engine.doc.undo_stops();
        let r = self.run("history", json!({"op": "undo"}));
        let d = differs(&before, &self.dump());
        match r {
            Err(e) => {
                let e = format!("{e:#}");
                assert!(d.is_empty(), "undo was refused, and did {d:?}");
                assert!(e.contains("cannot be taken back") || e.contains("no step of") || e.contains("nothing to undo") || e.contains("is locked by"), "{e}");
                w.refused += 1;
                false
            }
            Ok(o) => {
                // their last step; those before it only where others have overruled all that it did, so that nothing of it is left to take back
                let own = loop {
                    let x = self.did.pop().unwrap_or_else(|| panic!("{} has undone something of somebody else: {d:?} {o}", self.me));
                    if !d.is_empty() && d.iter().all(|(k, (_, now))| x.get(k).is_some_and(|step| as_it_was(&before, k, step, now))) {
                        break x;
                    }
                    let overruled = x.iter().all(|(k, (_, new))| before.get(k) != new.as_ref());
                    assert!(overruled, "{}: undo passed over {x:?} and did {d:?}: {o}", self.me);
                    if d.is_empty() {
                        break x;
                    }
                };
                for (k, (_, now)) in &d {
                    let step = own.get(k).unwrap_or_else(|| panic!("{}: undo took back {k}, which that step did not touch: {d:?}, {own:?}: {o}", self.me));
                    assert!(as_it_was(&before, k, step, now), "{}: {k} was {:?} and is {now:?}", self.me, step.0);
                    w.touched.entry(k.clone()).or_default().insert(self.me);
                }
                w.undone += 1;
                w.behind += others as usize;
                true
            }
        }
    }
    /// What others have saved comes in; what both changed is decided by chance.
    fn refresh(&mut self, w: &mut World) {
        let prefer = ["mine", "theirs"][self.rnd(2)];
        let o = match self.run("collab", json!({"op": "refresh"})) {
            Ok(o) if o["done"] == false => {
                w.both += 1;
                match self.run("collab", json!({"op": "refresh", "prefer": prefer})) {
                    Ok(o) => o,
                    // (what others have locked stays as they have it)
                    Err(e) if e.to_string().contains("is locked by") => self.run("collab", json!({"op": "refresh", "prefer": "theirs"})).unwrap(),
                    Err(e) => panic!("{e:#}"),
                }
            }
            Ok(o) => o,
            Err(e) => panic!("{e:#}"),
        };
        for x in o["kept"].as_array().into_iter().flatten() {
            w.kept.insert(x["path"].as_str().unwrap().into());
        }
    }
    fn save(&mut self, w: &mut World) {
        for _ in 0..8 {
            match self.run("project", json!({"op": "save"})) {
                Ok(_) => return,
                Err(e) if e.to_string().contains("others have saved other values") => self.refresh(w),
                Err(e) => panic!("{e:#}"),
            }
        }
        panic!("{} never gets to save", self.me)
    }
}
fn begin(name: &str) -> (Kit, PathBuf) {
    let a = empty(name);
    let f = a.dir.join("film.pounce");
    a.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": f}));
    a.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 3, "audio_tracks": 1}));
    for i in 0..6 {
        let o = a.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "25f"}, "mode": "overwrite", "at": format!("{}f", i * 75), "track": "V1"}));
        a.ok("edit", json!({"op": "rename", "clips": [o["video"][0]], "name": format!("base {i}")}));
    }
    a.ok("project", json!({"op": "save"}));
    a.ok("collab", json!({"op": "share", "name": "0"}));
    (a, f)
}
fn five(name: &str, seed: u64) -> (Vec<One>, World) {
    let (a, f) = begin(name);
    let dir = a.dir.clone();
    let mut all = vec![One { k: a, me: 0, n: 0, did: vec![], x: seed }];
    // (what was made before they came is nobody's to undo here)
    let reopened = Kit { app: App::new(Engine::new()), dir: dir.clone() };
    all[0].k = reopened;
    for i in 1..FIVE {
        all.push(One { k: Kit { app: App::new(Engine::new()), dir: dir.clone() }, me: i, n: 0, did: vec![], x: seed.wrapping_mul(31).wrapping_add(i as u64 * 7919) })
    }
    for o in &all {
        o.run("project", json!({"op": "open", "path": f})).unwrap();
        o.run("collab", json!({"op": "share", "name": format!("{}", o.me)})).unwrap();
    }
    (all, World { film: f, touched: BTreeMap::new(), kept: BTreeSet::new(), both: 0, refused: 0, undone: 0, behind: 0 })
}
/// They save and look until nobody has anything new.
fn settle(all: &mut [One], w: &mut World) {
    for _ in 0..12 {
        for o in all.iter_mut() {
            o.run("collab", json!({"op": "unlock"})).unwrap();
        }
        for o in all.iter_mut() {
            o.refresh(w);
            o.save(w)
        }
        for o in all.iter_mut() {
            o.refresh(w)
        }
        if all.iter().all(|o| !o.k.app.engine.doc.dirty() && o.k.app.engine.doc.changed_on_disk().is_none()) {
            return;
        }
    }
    panic!("they never come to an end")
}
fn one_film(all: &[One], w: &World, what: &str) -> Dump {
    let film = load_project(&w.film).unwrap();
    assert!(validate::validate(&film).is_empty() && film.foreign.repairs().is_empty(), "{what}: {:?} {:?}", validate::validate(&film), film.foreign.repairs());
    let d = dump(&film);
    for o in all {
        let x = differs(&d, &o.dump());
        assert!(x.is_empty(), "{what}: {} has another film: {x:?}", o.me);
    }
    d
}
/// How often both had changed a thing, undo was refused, done, and went behind others.
fn session(seed: u64, steps: usize) -> [usize; 4] {
    let (mut all, mut w) = five(&format!("five-{seed}"), seed);
    let mut x = seed ^ 0x9e37_79b9;
    let mut rnd = |n: usize| {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (x >> 33) as usize % n
    };
    for _ in 0..steps {
        let o = &mut all[rnd(FIVE)];
        match rnd(12) {
            0..=5 => o.edit(&mut w),
            6 => drop(o.undo(&mut w)),
            7 | 8 => o.save(&mut w),
            9 | 10 => o.refresh(&mut w),
            _ => {
                // (a lock that is asked for while another one has it is refused, and that is all)
                if let Some((_, id)) = o.pick("clip") {
                    let _ = o.run("collab", json!({"op": "lock", "objects": [format!("clip:{id}")]}));
                }
                if o.rnd(2) == 0 {
                    o.run("collab", json!({"op": "unlock"})).unwrap();
                }
            }
        }
    }
    // what each of them has at the end of their work
    let mine: Vec<Dump> = all.iter().map(One::dump).collect();
    settle(&mut all, &mut w);
    let film = one_film(&all, &w, &format!("seed {seed}"));
    let kept: Vec<Dump> = w.kept.iter().map(|f| dump(&load_project(f).unwrap())).collect();
    for (k, who) in &w.touched {
        // what one of them alone worked on is as they left it; where it lost against another one it is in a state that was kept
        if let [one] = who.iter().copied().collect::<Vec<_>>()[..] {
            let (was, is) = (mine[one].get(k), film.get(k));
            // (a clip that was made behind a place where another one rippled moves along: it is there, as long as it was)
            let along = k.starts_with("clip ") && is.is_some() && long(was) == long(is);
            assert!(was == is || along || was.is_some() && kept.iter().any(|d| d.get(k) == was) || was.is_none() && !w.kept.is_empty(), "seed {seed}: {k} of {one} was {was:?} and is {is:?}; {} states were kept", kept.len());
        }
    }
    // everybody's undo, now that all of it is one film: back by two, and forth again
    for o in &mut all {
        let before = o.dump();
        let n = [o.did.len().min(2), 0][(o.did.is_empty()) as usize];
        let mut done = vec![];
        for _ in 0..n {
            let top = o.did.last().cloned();
            if !o.undo(&mut w) {
                break;
            }
            done.push(top.unwrap())
        }
        for d in done.iter().rev() {
            o.run("history", json!({"op": "redo"})).unwrap_or_else(|e| panic!("seed {seed}: {} cannot redo: {e:#}: {} undone; {:?}", o.me, done.len(), o.k.app.engine.doc.history().iter().rev().take(9).map(|h| (h.label.clone(), h.actor.clone(), h.current)).collect::<Vec<_>>()));
            o.did.push(d.clone())
        }
        assert_eq!(differs(&before, &o.dump()), Delta::new(), "seed {seed}: {} after {} back and forth", o.me, done.len());
    }
    settle(&mut all, &mut w);
    one_film(&all, &w, &format!("seed {seed}, after undo and redo"));
    let dir = all[0].k.dir.clone();
    let out = [w.both, w.refused, w.undone, w.behind];
    drop(all);
    let _ = std::fs::remove_dir_all(dir);
    out
}
/// PN_FIVE_SEEDS=from..to runs others.
#[test]
fn five_people_end_with_one_film() {
    let seeds = std::env::var("PN_FIVE_SEEDS").ok().and_then(|s| s.split_once("..").map(|(a, b)| a.parse().unwrap()..b.parse().unwrap())).unwrap_or(1..7u64);
    let (n, t) = (seeds.clone().count(), Instant::now());
    let mut sum = [0; 4];
    for seed in seeds {
        let r = session(seed, 160);
        sum.iter_mut().zip(r).for_each(|(a, b)| *a += b)
    }
    println!("{n} sessions in {:?}: both changed one thing {} times, undo refused {}, done {}, from under what others did {}", t.elapsed(), sum[0], sum[1], sum[2], sum[3]);
    // (it was about something)
    assert!(sum[0] >= n && sum[2] >= 5 * n && sum[3] >= n, "{sum:?}");
}
/// ⌘Z, ⌘Z, ⇧⌘Z, ⇧⌘Z go back and forth over one's own steps, also where what others saved has come in between and after them.
#[test]
fn undo_goes_back_step_by_step_from_under_others() {
    let (mut all, mut w) = five("five-undo", 3);
    let mark = |o: &mut One, w: &mut World, n: &str| o.step(w, "marker", json!({"op": "add", "at": "10f", "name": n}));
    let names = |o: &One| o.dump().keys().filter_map(|k| k.strip_prefix("marker ").map(str::to_string)).collect::<Vec<_>>().join(" ");
    let [a, b, ..] = &mut all[..] else { panic!() };
    mark(a, &mut w, "a1");
    mark(a, &mut w, "a2");
    a.save(&mut w);
    b.refresh(&mut w);
    mark(b, &mut w, "b1");
    b.save(&mut w);
    a.refresh(&mut w);
    mark(a, &mut w, "a3");
    assert_eq!(names(a), "a1 a2 a3 b1");
    let go = |o: &One, op: &str| o.run("history", json!({"op": op}));
    for want in ["a1 a2 b1", "a1 b1", "b1"] {
        let o = go(a, "undo").unwrap();
        assert_eq!(names(a), want, "{o}");
    }
    let e = go(a, "undo").unwrap_err().to_string();
    assert!(e.contains("no step of 'person'"), "{e}");
    for (want, next) in [("a1 b1", true), ("a1 a2 b1", true), ("a1 a2 a3 b1", false)] {
        let o = go(a, "redo").unwrap();
        assert_eq!((names(a).as_str(), o["redo"].is_string()), (want, next), "{o}");
    }
    assert!(go(a, "redo").unwrap_err().to_string().contains("nothing to redo"));
    // back again, the same way, and something new on it
    go(a, "undo").unwrap();
    let o = go(a, "undo").unwrap();
    assert_eq!((names(a).as_str(), o["redo"].as_str().map(|s| s.contains("Take back"))), ("a1 b1", Some(false)), "the step is called what it is: {o}");
    mark(a, &mut w, "a4");
    assert_eq!(names(a), "a1 a4 b1");
    go(a, "undo").unwrap();
    go(a, "undo").unwrap();
    assert_eq!(names(a), "b1");
    a.save(&mut w);
    b.refresh(&mut w);
    assert_eq!(names(b), "b1", "what was taken back is taken back for everybody");
    go(b, "undo").unwrap();
    assert_eq!(names(b), "");
}
/// A clip that another one has put elsewhere is theirs to place: undo of one's own move does not push it about.
#[test]
fn undo_leaves_what_others_have_moved() {
    let (mut all, mut w) = five("five-moved", 5);
    let [a, b, ..] = &mut all[..] else { panic!() };
    let of = |o: &One| o.dump().get("clip base 4").cloned().unwrap();
    let id = a.k.p().active().unwrap().video[0].clips.iter().find(|c| c.name == "base 4").unwrap().id;
    let go = |o: &One, dt: &str| drop(o.run("edit", json!({"op": "move", "clips": [format!("clip:{id}")], "dt": dt})).unwrap());
    assert_eq!(of(a), "300+25");
    go(b, "-50f");
    b.save(&mut w);
    go(a, "-25f");
    assert_eq!(a.run("collab", json!({"op": "refresh"})).unwrap()["done"], false);
    a.run("collab", json!({"op": "refresh", "prefer": "theirs"})).unwrap();
    assert_eq!(of(a), "250+25");
    let e = a.run("history", json!({"op": "undo"})).unwrap_err().to_string();
    assert!(e.contains("cannot be taken back") && e.contains("Changes of others") && of(a) == "250+25", "{e}: {}", of(a));
}
/// A step of which nothing is left to take back makes none: the step that stands there has taken back nothing by it, and is undone in its turn.
#[test]
fn nothing_is_left_of_a_step() {
    let (all, _w) = five("five-nothing", 5);
    let a = &all[0];
    let id = a.k.p().active().unwrap().video[0].clips[0].id;
    let set = |c: &Ctx, v: i64| drop(a.k.run_as(c, "param_set", json!({"target": format!("clip:{id}"), "values": {"opacity": v}, "label": format!("to {v}")})).unwrap());
    let agent = Ctx { actor: "agent:t", ..Ctx::none() };
    set(&agent, 80);
    set(&person(), 50);
    set(&agent, 80);
    a.run("marker", json!({"op": "add", "at": "10f", "name": "last"})).unwrap();
    let (n, i) = (a.k.app.engine.doc.history().len(), a.k.app.engine.doc.history().iter().position(|h| h.label == "to 50").unwrap());
    a.run("history", json!({"op": "revert", "index": i})).unwrap();
    assert_eq!(a.k.app.engine.doc.history().len(), n);
    let o = a.run("history", json!({"op": "undo", "actor": "person"})).unwrap();
    assert!(o["taken_back"][0]["index"] == n - 1 && !a.dump().contains_key("marker last"), "{o}");
}
/// Who has joined has what others save, and they what is made here, without a word.
#[test]
fn who_has_joined_goes_along() {
    let (all, _w) = five("five-live", 9);
    let (a, b) = (&all[0], &all[1]);
    let until = |what: &str, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_millis(50))
        }
    };
    let has = |o: &One, n: &str| o.dump().contains_key(&format!("marker {n}"));
    let mark = |o: &One, n: &str| drop(o.run("marker", json!({"op": "add", "at": "10f", "name": n})).unwrap());
    // not asked for: nothing comes by itself
    mark(a, "early");
    a.run("project", json!({"op": "save"})).unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!has(b, "early"));
    for o in [a, b] {
        let x = o.run("collab", json!({"op": "join", "name": format!("{}", o.me)})).unwrap();
        assert!(x["sharing"]["live"].is_string() && x["joined"].is_string(), "{x}");
    }
    until("what was saved before comes in", &|| has(b, "early"));
    mark(a, "of a");
    until("what a makes comes to b", &|| has(b, "of a"));
    mark(b, "of b");
    until("and the other way", &|| has(a, "of b"));
    // a drag, and what was undone and may be redone, are not disturbed
    mark(b, "undone");
    until("saved", &|| !b.k.app.engine.doc.dirty());
    until("there", &|| has(a, "undone"));
    b.run("history", json!({"op": "undo"})).unwrap();
    assert!(!has(b, "undone"));
    mark(a, "meanwhile");
    until("a has saved it", &|| !a.k.app.engine.doc.dirty());
    std::thread::sleep(Duration::from_millis(3000));
    assert!(!has(b, "meanwhile") && b.k.app.engine.doc.can_redo(), "what was undone can be redone still");
    b.run("history", json!({"op": "redo"})).unwrap();
    until("then it comes", &|| has(b, "meanwhile") && has(b, "undone"));
    b.run("history", json!({"op": "undo"})).unwrap();
    // what both changed waits for somebody
    let o = a.run("collab", json!({"op": "leave"})).unwrap();
    assert!(o["left"].is_string(), "{o}");
    b.run("collab", json!({"op": "leave"})).unwrap();
    for o in [a, b] {
        o.run("collab", json!({"op": "refresh", "prefer": "mine"})).unwrap();
        o.run("project", json!({"op": "save"})).unwrap();
    }
    a.run("collab", json!({"op": "refresh"})).unwrap();
    let id = |o: &One| o.k.p().active().unwrap().markers.iter().find(|m| m.name == "of a").unwrap().id;
    let note = |o: &One, t: &str| drop(o.run("marker", json!({"op": "set", "id": format!("marker:{}", id(o)), "note": t})).unwrap());
    note(a, "by a");
    a.run("project", json!({"op": "save"})).unwrap();
    note(b, "by b");
    b.run("collab", json!({"op": "join"})).unwrap();
    std::thread::sleep(Duration::from_millis(4000));
    let said = |o: &One| o.k.p().active().unwrap().markers.iter().find(|m| m.name == "of a").unwrap().note.clone();
    assert_eq!((said(b).as_str(), said(a).as_str()), ("by b", "by a"), "nobody has decided");
    let e = b.run("collab", json!({"op": "leave"})).unwrap_err().to_string();
    assert!(e.contains("others have saved other values") && e.contains("You have not left"), "{e}");
    b.run("collab", json!({"op": "refresh", "prefer": "theirs"})).unwrap();
    assert_eq!(said(b), "by a");
    assert!(b.run("collab", json!({"op": "list"})).unwrap()["sharing"]["live"].is_string());
    b.run("collab", json!({"op": "leave"})).unwrap();
    assert!(b.run("collab", json!({"op": "list"})).unwrap()["sharing"]["live"].is_null());
}
// ------------------------------------------------------------------ processes
const LIMIT: Duration = Duration::from_secs(180);
/// One of the five, as a process of its own: it works with the others, waits until all are done, and says what film it has.
#[test]
fn the_child() {
    let (Some(d), Ok(me)) = (std::env::var_os("PN_FIVE_DIR"), std::env::var("PN_FIVE_WHO")) else { return };
    let (d, me, t0) = (PathBuf::from(d), me.parse::<usize>().unwrap(), Instant::now());
    let f = d.join("film.pounce");
    let mut o = One { k: Kit { app: App::new(Engine::new()), dir: d.clone() }, me, n: 0, did: vec![], x: 77 + me as u64 * 7919 };
    let mut w = World { film: f.clone(), touched: BTreeMap::new(), kept: BTreeSet::new(), both: 0, refused: 0, undone: 0, behind: 0 };
    o.run("project", json!({"op": "open", "path": f})).unwrap();
    o.run("collab", json!({"op": "share", "name": me.to_string()})).unwrap();
    // (a busy machine: somebody else saves at the moment)
    let patient = |f: &mut dyn FnMut() -> Result<Value>| loop {
        match f() {
            Err(e) if e.to_string().contains("at the moment") && t0.elapsed() < LIMIT => std::thread::sleep(Duration::from_millis(20)),
            r => return r,
        }
    };
    let look = |o: &mut One, w: &mut World| {
        let r = patient(&mut || o.run("collab", json!({"op": "refresh"}))).unwrap();
        if r["done"] == false {
            w.both += 1;
            let r = patient(&mut || o.run("collab", json!({"op": "refresh", "prefer": "theirs"}))).unwrap();
            for x in r["kept"].as_array().into_iter().flatten() {
                w.kept.insert(x["path"].as_str().unwrap().into());
            }
        }
    };
    let save = |o: &mut One, w: &mut World| loop {
        match patient(&mut || o.run("project", json!({"op": "save"}))) {
            Ok(_) => return,
            Err(e) if e.to_string().contains("others have saved other values") && t0.elapsed() < LIMIT => look(o, w),
            Err(e) => panic!("{e:#}"),
        }
    };
    for _ in 0..60 {
        match o.rnd(8) {
            0..=4 => o.edit(&mut w),
            5 => drop(o.undo(&mut w)),
            6 => look(&mut o, &mut w),
            _ => save(&mut o, &mut w),
        }
    }
    // (made by this one alone, and never by another one touched)
    o.run("media_set", json!({"op": "bin_create", "name": format!("last of {me}")})).unwrap();
    save(&mut o, &mut w);
    let all = |what: &str| {
        std::fs::write(d.join(format!("{what}-{me}")), "").unwrap();
        while (0..FIVE).any(|i| !d.join(format!("{what}-{i}")).exists()) {
            assert!(t0.elapsed() < LIMIT, "the others do not come: {what}");
            std::thread::sleep(Duration::from_millis(20))
        }
    };
    all("done");
    for i in 0..3 {
        look(&mut o, &mut w);
        save(&mut o, &mut w);
        all(&format!("round{i}"));
    }
    look(&mut o, &mut w);
    let out = json!({"film": o.dump(), "touched": w.touched, "both": w.both, "undone": w.undone, "behind": w.behind});
    std::fs::write(d.join(format!("film-{me}.json")), out.to_string()).unwrap();
}
#[test]
fn five_processes_end_with_one_film() {
    let (a, f) = begin("five-processes");
    let d = a.dir.clone();
    drop(a);
    let t0 = Instant::now();
    let mut all: Vec<_> = (0..FIVE)
        .map(|i| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "the_child", "--quiet", "--nocapture"])
                .env("PN_FIVE_DIR", &d)
                .env("PN_FIVE_WHO", i.to_string())
                .env("POUNCE_HOME", d.join(format!("home-{i}")))
                .stdout(std::process::Stdio::null())
                .stderr(std::fs::File::create(d.join(format!("err-{i}"))).unwrap())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut left: BTreeSet<usize> = (0..FIVE).collect();
    let mut bad = vec![];
    while !left.is_empty() {
        for i in left.clone() {
            if let Some(s) = all[i].try_wait().unwrap() {
                left.remove(&i);
                if !s.success() {
                    bad.push(format!("{i}: {}", std::fs::read_to_string(d.join(format!("err-{i}"))).unwrap_or_default()))
                }
            }
        }
        if t0.elapsed() > LIMIT + Duration::from_secs(20) || !bad.is_empty() {
            for i in &left {
                let _ = std::process::Command::new("/bin/kill").args(["-TERM", &all[*i].id().to_string()]).status();
            }
            for i in &left {
                let _ = all[*i].wait();
            }
            panic!("after {:?}: {left:?} had not ended; {bad:?}", t0.elapsed())
        }
        std::thread::sleep(Duration::from_millis(50))
    }
    let film = dump(&load_project(&f).unwrap());
    let (mut both, mut behind) = (0, 0);
    for i in 0..FIVE {
        let v: Value = serde_json::from_slice(&std::fs::read(d.join(format!("film-{i}.json"))).unwrap()).unwrap();
        let x: Dump = serde_json::from_value(v["film"].clone()).unwrap();
        assert_eq!(differs(&film, &x), Delta::new(), "{i} has another film");
        assert!(film.contains_key(&format!("bin last of {i}")));
        both += v["both"].as_u64().unwrap();
        behind += v["behind"].as_u64().unwrap();
    }
    println!("five processes in {:?}: both changed one thing {both} times, undo went behind others {behind} times", t0.elapsed());
    let _ = std::fs::remove_dir_all(Path::new(&d));
}
