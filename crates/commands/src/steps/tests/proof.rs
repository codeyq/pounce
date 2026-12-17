//! The history on the disk is a person's work. What is written now is held against what Pounce 0.18.0 writes and reads (`before`): the same edits, at random, and
//! after a restart the same films at every step back and forth; a history of that version goes on; a process that is killed, or a disk that is full, at any
//! write leaves films that were there and never a mixture; what is edited while it is written is in it; a history of another film is none. Films are compared,
//! not lines.
use super::*;
#[path = "before.rs"]
mod before;
use pn_base::{fault, output};
use std::collections::BTreeSet;

const R: FrameRate = FrameRate::new(25, 1);
const REELS: usize = 9;
/// Files of a test and a library of its own, gone with it.
struct Place {
    dir: PathBuf,
    _home: Home,
}
impl Place {
    fn new(name: &str) -> Place {
        let home = Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-steps-proof-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("film")).unwrap();
        Place { dir, _home: home }
    }
    /// Nine timelines of titles and of sound that lies beside the film; the open one is the last, the others are read when they are first used.
    fn film(&self) -> PathBuf {
        film_in(&self.dir.join("film"), true)
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// `beside`: its sound lies beside it (and has another name where the folder is moved).
fn film_in(d: &Path, beside: bool) -> PathBuf {
    let mut p = Project::for_new();
    let m: Vec<Id> = (0..3)
        .map(|i| {
            let f = d.join(format!("sound {i}.wav"));
            let tone: Vec<f32> = (0..9600).map(|k| ((k + i * 7) as f32 * 0.05).sin() * 0.2).collect();
            pn_audio::offline::write_wav(&f, 48_000, 1, 16, &tone).unwrap();
            let a = AudioStream { codec: "pcm_s16le".into(), sample_rate: 48000, channels: 1, duration: R.from_frame(5000), ..Default::default() };
            let info = MediaInfo { container: "wav".into(), duration: R.from_frame(5000), audio: vec![a], ..Default::default() };
            let path = if beside { f.to_string_lossy().into_owned() } else { format!("/no/such/disk/sound {i}.wav") };
            p.add_media(MediaItem { name: format!("sound {i}.wav"), path, info, offline: !beside, ..Default::default() })
        })
        .collect();
    for n in 0..REELS {
        let (mut v, mut a) = (vec![], vec![]);
        for i in 0..6i64 {
            let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("t{i}"), start: R.from_frame(50 * i), dur: R.from_frame(50), ..Default::default() };
            c.gen_params.set_text("text", "x");
            v.push(Arc::new(c));
            a.push(Arc::new(Clip { id: p.new_id(), media: m[(n + i as usize) % 3], name: format!("s{i}"), start: R.from_frame(50 * i), dur: R.from_frame(50), src_in: R.from_frame(100), ..Default::default() }));
        }
        let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
        let (video, audio) = (vec![track(TrackKind::Video, v), track(TrackKind::Video, vec![])], vec![track(TrackKind::Audio, a)]);
        p.active_sequence = p.add_sequence(Sequence { name: format!("Reel {n}"), rate: R, width: 320, height: 180, video, audio, ..Default::default() });
    }
    let f = d.join("Film.pounce");
    pn_model::Document::new(p).save(Some(&f)).unwrap();
    f
}
fn app(f: &Path) -> Arc<App> {
    let a = App::new(Engine::new());
    a.engine.doc.open(f).unwrap();
    a
}
fn call(a: &App, actor: &str, tool: &str, args: Value) -> Result<Value> {
    a.call(&Ctx { actor, ..Ctx::none() }, tool, args).map(|o| o.json)
}
/// Numbers that are the same in every run.
struct Dice(u64);
impl Dice {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}
/// Something that a person or an agent does, drawn for the film as it is. (What cannot be done is refused and leaves it as it is.)
fn drawn(d: &mut Dice, p: &Project, n: usize) -> (&'static str, Value) {
    let ids: Vec<Id> = p.sequences.all_keys().copied().collect();
    let any = ids[d.next(ids.len())];
    let tl = format!("timeline:{any}");
    // (looked up in a copy: what the edit uses it reads itself)
    let clips = |id: Id| p.sequences.apart(&id, |s| s.video.first().map(|t| t.clips.iter().map(|c| (c.id, R.to_frame_round(c.start + c.dur / 2))).collect::<Vec<_>>()).unwrap_or_default()).unwrap_or_default();
    let of = clips(any);
    let (c, mid) = of.get(d.next(of.len())).copied().unwrap_or((1, 0));
    let k = d.next(of.len().saturating_sub(1));
    let two: Vec<String> = of.iter().skip(k).take(2).map(|c| format!("clip:{}", c.0)).collect();
    let c = format!("clip:{c}");
    let media = format!("media:{}", p.media.keys().nth(d.next(p.media.len())).unwrap());
    match d.next(34) {
        0..=2 => ("marker", json!({"op": "add", "at": format!("{}f", d.next(200)), "name": format!("m{n}"), "timeline": tl})),
        3 | 4 => ("param_set", json!({"target": c, "values": {"opacity": d.next(100)}, "timeline": tl})),
        5 => ("keyframe", json!({"op": "add", "target": c, "param": "opacity", "at": format!("{mid}f"), "value": d.next(100), "timeline": tl})),
        6 => ("edit", json!({"op": "split", "clips": [c], "at": format!("{mid}f"), "timeline": tl})),
        7 => ("edit", json!({"op": "delete", "clips": [c], "timeline": tl})),
        8 => ("trim", json!({"op": "ripple", "clip": c, "edge": "tail", "delta": "-3f", "timeline": tl})),
        9 => ("title", json!({"op": "add", "text": format!("T{n}"), "at": format!("{}f", d.next(200)), "dur": "1s", "track": "V2", "timeline": tl})),
        10 | 11 => ("compound", json!({"op": "create", "clips": two, "name": format!("C{n}"), "timeline": tl})),
        12 => ("snapshot", json!({"op": "add", "name": format!("S{n}")})),
        13 | 14 => ("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1f", "name": format!("b{n}"), "timeline": tl}}, {"tool": "media_set", "args": {"op": "set", "ids": [media], "values": {"rating": d.next(5)}}}]})),
        15..=19 => ("history", json!({"op": "undo", "count": 1 + d.next(3)})),
        20..=22 => ("history", json!({"op": "redo", "count": 1 + d.next(2)})),
        23 => ("timeline", json!({"op": "duplicate", "timeline": tl, "name": format!("D{n}")})),
        24 => ("timeline", json!({"op": "delete", "timeline": tl})),
        25 => ("timeline", json!({"op": "create", "name": format!("N{n}"), "rate": "25", "size": [320, 180]})),
        26 => ("timeline", json!({"op": "rename", "timeline": tl, "name": format!("R{n}")})),
        27 => ("timeline", json!({"op": "activate", "timeline": tl})),
        28 => ("media_set", json!({"op": "set", "ids": [media], "values": {"name": format!("M{n}")}})),
        29 => ("media_set", json!({"op": "bin_create", "name": format!("B{n}")})),
        30 => ("grade", json!({"op": "cdl_set", "clips": [c], "sat": 1.0 + d.next(9) as f64 / 10.0, "timeline": tl})),
        31 => ("track", json!({"op": "add", "kind": "video", "timeline": tl})),
        32 => ("link", json!({"op": "set", "target": format!("{c}.opacity"), "expression": format!("{} + 1", d.next(50)), "timeline": tl})),
        _ => match p.snapshots.get(d.next(p.snapshots.len())) {
            Some(s) => ("snapshot", json!({"op": "restore", "id": s.uid})),
            None => ("marker", json!({"op": "add", "at": "0f", "name": format!("z{n}")})),
        },
    }
}
/// The states of a history, the first one first.
fn states(d: &pn_model::Document) -> Vec<(String, String, ProjectRef)> {
    d.history().iter().enumerate().map(|(i, h)| (h.label.clone(), h.actor.clone(), d.state(i).unwrap())).collect()
}
/// What is the same film: everything but where its file lies and what that is called, and whether its media were there when somebody looked.
#[track_caller]
fn same(what: &str, a: &Project, b: &Project) {
    let bare = |p: &Project| {
        let mut p = Project { path: String::new(), name: String::new(), ..p.clone() };
        p.media.values_mut().filter(|m| m.offline).for_each(|m| Arc::make_mut(m).offline = false);
        p
    };
    assert!(bare(a) == bare(b), "{what}: another film\n{}", diff::project(a, b));
}
/// The history that came back is `truth` (its newest `KEEP`), and goes to its first step and to its last.
#[track_caller]
fn holds(what: &str, d: &pn_model::Document, truth: &[(String, String, ProjectRef)]) {
    let is = states(d);
    assert_eq!(is.len(), truth.len(), "{what}: steps");
    for (i, (a, b)) in is.iter().zip(truth).enumerate() {
        assert!(i == 0 || (&a.0, &a.1) == (&b.0, &b.1), "{what}: step {i} is {:?}, was {:?}", (&a.0, &a.1), (&b.0, &b.1));
        same(&format!("{what}, step {i} of {} ({})", is.len(), a.0), &a.2, &b.2);
    }
    let at = d.position().0;
    while d.undo() {}
    same(&format!("{what}: undone to the first step"), &d.snapshot(), &truth[0].2);
    while d.redo() {}
    same(&format!("{what}: done again to the last"), &d.snapshot(), &truth[truth.len() - 1].2);
    while d.position().0 > at {
        assert!(d.undo())
    }
}
fn put(p: &Project, text: &str) {
    let f = file_of(p);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, text).unwrap();
}

/// The same random edits of a film, written as now and as 0.18.0 writes them, each whenever it comes to it (after one edit or several, after an undo, between
/// saves), then a restart: whichever of the two reads whichever file, every state is the one that was there.
#[test]
fn the_same_films_come_back_as_from_the_version_before() {
    let seeds: Vec<u64> = match std::env::var("STEPS_SEED").ok().and_then(|s| s.parse().ok()) {
        Some(s) => vec![s],
        None => (1..=6).collect(),
    };
    let (mut all_back, whole) = (0, seeds.len() > 1);
    for seed in seeds {
        let w = Place::new(&format!("same-{seed}"));
        let f = w.film();
        let a = app(&f);
        let doc = &a.engine.doc;
        let (mut now, mut then) = (Steps::default(), before::Steps::default());
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let together = seed % 2 == 0;
        let (mut done, mut kinds, mut starts) = (0, BTreeSet::new(), vec![]);
        let as_before = |s: &mut before::Steps| {
            before::NAME.set("steps-018");
            s.write(doc).unwrap();
            before::NAME.set("steps")
        };
        for n in 0..260 {
            let (tool, args) = drawn(&mut d, &doc.snapshot(), n);
            let who = if d.next(2) == 0 { "person" } else { "agent:t" };
            if call(&a, who, tool, args.clone()).is_ok() {
                done += 1;
                kinds.insert(format!("{tool} {}", args["op"].as_str().unwrap_or("")));
            }
            // (a job that comes into the queue is no step: every step has it)
            // (where both write just before it and just after it their lines say the same, and they know the same films again; else a film that was saved between
            // a line and its job is in the lines of one of them alone, as it always was)
            let job = d.next(14) == 0;
            if job && together {
                now.write(doc).unwrap();
                as_before(&mut then)
            }
            if job {
                doc.queue_in(None, None, |p| { let id = p.new_id(); p.queue.push(RenderJob { id, name: format!("J{n}"), sequence: p.active_sequence, ..Default::default() }); Ok(()) }).unwrap();
            }
            if d.next(3) > 0 || job && together {
                now.write(doc).unwrap()
            }
            if d.next(3) > 0 || job && together {
                as_before(&mut then)
            }
            if d.next(12) == 0 {
                doc.save(None).unwrap();
            }
            // another start at any moment (the film on the disk is the one that was saved last, which may be a step that a new branch has cut off since: each
            // version brings back what is there, and nothing where it is none of the steps)
            if n % 23 == 11 {
                now.write(doc).unwrap();
                as_before(&mut then);
                let home = crate::versions::home(&doc.snapshot());
                let text = |n: &str| std::fs::read_to_string(home.join(n)).unwrap();
                let (x, y) = (text("steps"), text("steps-018"));
                let start = |of_now: bool| {
                    let b = app(&f);
                    put(&b.engine.doc.snapshot(), if of_now { &x } else { &y });
                    let k = if of_now { Steps::default().bring_back(&b.engine.doc).unwrap() } else { before::Steps::default().bring_back(&b.engine.doc).unwrap() };
                    (b, k)
                };
                let ((b, k), (c, l)) = (start(true), start(false));
                assert!(k == l || l == 0 || !together && k == 0, "seed {seed}, another start after edit {n}: {k} steps, {l} as before");
                if k == l {
                    holds(&format!("seed {seed}, another start after edit {n}"), &b.engine.doc, &states(&c.engine.doc))
                } else if k > 0 {
                    // (the film is one of the steps but for what is no part of a state: the timeline that was looked at, the next number; jobs may have come since it was saved. 0.18.0 finds it nowhere)
                    let apart = |p: &Project| Project { active_sequence: 0, next_id: 0, origins: Default::default(), queue: vec![], ..p.clone() };
                    let (is, was) = (states(&b.engine.doc), states(doc));
                    assert_eq!(is.len(), was.len(), "seed {seed}, another start after edit {n}");
                    is.iter().zip(&was).enumerate().for_each(|(i, (a, b))| same(&format!("seed {seed}, another start after edit {n}, step {i}"), &apart(&a.2), &apart(&b.2)))
                }
                starts.push(k);
                put(&doc.snapshot(), &x);
            }
        }
        assert!(done > 200 && kinds.len() > 18, "seed {seed}: {done} done, {kinds:?}");
        // (saved with some steps undone, every other time)
        for _ in 0..seed % 2 * 3 {
            doc.undo();
        }
        doc.save(None).unwrap();
        now.write(doc).unwrap();
        as_before(&mut then);
        let truth = states(doc);
        let (at, n) = (doc.position().0, truth.len());
        assert!(n > 60, "seed {seed}: {n} steps");
        let home = crate::versions::home(&doc.snapshot());
        let read = |n: &str| std::fs::read_to_string(home.join(n)).unwrap();
        let (of_now, of_then) = (read("steps"), read("steps-018"));
        println!("seed {seed}: {done} edits, {n} steps, at {at}; {} kB as now, {} as before; steps at other starts {starts:?}", of_now.len() >> 10, of_then.len() >> 10);
        for (of, text) in [("now", &of_now), ("before", &of_then)] {
            let b = app(&f);
            put(&b.engine.doc.snapshot(), text);
            let back = Steps::default().bring_back(&b.engine.doc).unwrap();
            assert_eq!(back, at, "seed {seed}: what {of} wrote, read now: steps before the one that is open");
            holds(&format!("seed {seed}: written as {of}, read now"), &b.engine.doc, &truth);
        }
        // what 0.18.0 makes of them: of its own all; of one of now all, where the film was saved at its last step and no job came after that was written (it
        // knows the last line alone, by the film it leads to), else it begins a new history. Never another film
        for (of, text) in [("now", &of_now), ("before", &of_then)] {
            let b = app(&f);
            put(&b.engine.doc.snapshot(), text);
            let back = before::Steps::default().bring_back(&b.engine.doc).unwrap();
            let what = format!("seed {seed}: written as {of}, read by 0.18.0");
            if of == "before" || back > 0 {
                holds(&what, &b.engine.doc, &truth);
                all_back += (of == "now") as usize
            } else {
                assert!(at + 1 < n || text.lines().any(|l| l.starts_with("{\"came\"")), "{what}: none of it");
                assert_eq!((back, b.engine.doc.history().len()), (0, 1), "{what}");
                same(&what, &b.engine.doc.snapshot(), &truth[at].2)
            }
        }
        // and it goes on: some more edits on the history that came back, another restart
        let b = app(&f);
        put(&b.engine.doc.snapshot(), &of_then);
        let e = &b.engine.doc;
        let mut s = Steps::default();
        s.bring_back(e).unwrap();
        for n in 0..12 {
            let (tool, args) = drawn(&mut d, &e.snapshot(), 1000 + n);
            _ = call(&b, "person", tool, args);
            s.write(e).unwrap();
        }
        e.save(None).unwrap();
        s.write(e).unwrap();
        let truth = states(e);
        let c = app(&f);
        Steps::default().bring_back(&c.engine.doc).unwrap();
        holds(&format!("seed {seed}: gone on from what 0.18.0 wrote"), &c.engine.doc, &truth);
    }
    println!("0.18.0 brought all back of {all_back} of those that are written as now");
    // (without a job, and saved at the last step: all)
    if whole {
        let w = Place::new("same-plain");
        let f = w.film();
        let a = app(&f);
        let mut s = Steps::default();
        for (i, what) in SCRIPT.iter().enumerate() {
            one(&a, what, i + 1);
            s.write(&a.engine.doc).unwrap();
        }
        let truth = states(&a.engine.doc);
        let b = app(&f);
        assert!(before::Steps::default().bring_back(&b.engine.doc).unwrap() > 3);
        holds("written as now, read by 0.18.0", &b.engine.doc, &truth)
    }
}

/// What 0.18.0 wrote of a film comes back where its film stays, where it was saved in between (with steps undone, too), where its folder is moved and where
/// it is copied, as that version itself brings it back there, to its first step and to its last.
#[test]
fn a_history_of_the_version_before_comes_back_where_it_did() {
    let mut came = vec![];
    for beside in [false, true] {
        for way in ["stays", "saved in between", "saved with steps undone", "moved", "copied"] {
            let w = Place::new(&format!("went-{beside}-{}", way.replace(' ', "-")));
            let f = film_in(&w.dir.join("film"), beside);
            let what = format!("{way}, sound beside it: {beside}");
            let truth = {
                let a = app(&f);
                let doc = &a.engine.doc;
                let (mut s, mut d) = (before::Steps::default(), Dice(77 + beside as u64));
                for n in 0..40 {
                    let (tool, args) = drawn(&mut d, &doc.snapshot(), n);
                    _ = call(&a, "person", tool, args);
                    s.write(doc).unwrap();
                    if way.starts_with("saved") && n % 11 == 5 {
                        doc.save(None).unwrap();
                        s.write(doc).unwrap()
                    }
                }
                for _ in 0..if way == "saved with steps undone" { 4 } else { 0 } {
                    doc.undo();
                }
                doc.save(None).unwrap();
                s.write(doc).unwrap();
                states(doc)
            };
            let (from, to) = (w.dir.join("film"), w.dir.join("film elsewhere"));
            let g = match way {
                "moved" => {
                    std::fs::rename(&from, &to).unwrap();
                    to.join("Film.pounce")
                }
                "copied" => {
                    std::fs::create_dir_all(&to).unwrap();
                    for e in std::fs::read_dir(&from).unwrap().map(|e| e.unwrap()).filter(|e| e.path().is_file()) {
                        std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
                    }
                    to.join("Film.pounce")
                }
                _ => f.clone(),
            };
            let back = |now: bool| -> (Arc<App>, usize) {
                let a = app(&g);
                crate::versions::settle(&a.engine.doc.snapshot());
                let file = file_of(&a.engine.doc.snapshot());
                let was = std::fs::read_to_string(&file).ok();
                let n = if now { Steps::default().bring_back(&a.engine.doc).unwrap() } else { before::Steps::default().bring_back(&a.engine.doc).unwrap() };
                // (what reading it added to it is taken away again: the next one finds it as it was)
                if let Some(t) = was {
                    std::fs::write(&file, t).unwrap()
                }
                (a, n)
            };
            let ((old, n), (new, m)) = (back(false), back(true));
            assert_eq!(m, n, "{what}: steps before the one that is open");
            holds(&what, &new.engine.doc, &states(&old.engine.doc));
            if !matches!(way, "moved" | "copied") || way == "moved" && !beside {
                holds(&format!("{what}, as it was"), &new.engine.doc, &truth);
                assert!(truth.len() > 15, "{what}: {}", truth.len())
            }
            came.push(format!("{what}: {} steps", states(&new.engine.doc).len()));
        }
    }
    println!("{came:#?}");
}

/// Steps that the film of `killed_at_any_write` comes with.
const OLD: usize = 6;
/// What the process does that is killed: edits, each written, two saves and a new branch between them.
const SCRIPT: [&str; 16] = ["mark", "reel", "mark", "compound", "save", "undo", "undo", "mark", "snapshot", "batch", "save", "delete", "undo", "mark", "reel", "save"];
/// One of them; false: a save.
fn one(a: &App, what: &str, n: usize) -> bool {
    let p = a.engine.doc.snapshot();
    let ids: Vec<Id> = p.sequences.all_keys().copied().collect();
    let reel = ids[n % (REELS - 1)];
    let clip = |id: Id, i: usize| p.sequences.apart(&id, |s| format!("clip:{}", s.video[0].clips[i].id)).unwrap();
    let (tool, args) = match what {
        "save" => {
            a.engine.doc.save(None).unwrap();
            return false;
        }
        "undo" => ("history", json!({"op": "undo"})),
        "reel" => ("param_set", json!({"target": clip(reel, 1), "values": {"opacity": 10 + n}, "timeline": format!("timeline:{reel}")})),
        "compound" => ("compound", json!({"op": "create", "clips": [clip(p.active_sequence, 2), clip(p.active_sequence, 3)], "name": "Both"})),
        "snapshot" => ("snapshot", json!({"op": "add", "name": format!("S{n}")})),
        "delete" => ("timeline", json!({"op": "delete", "timeline": format!("timeline:{reel}")})),
        "batch" => ("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1f", "name": format!("b{n}")}}, {"tool": "media_set", "args": {"op": "bin_create", "name": format!("B{n}")}}]})),
        _ => ("marker", json!({"op": "add", "at": format!("{}f", 3 * n), "name": format!("m{n}")})),
    };
    call(a, "person", tool, args.clone()).unwrap_or_else(|e| panic!("{tool} {args}: {e:#}"));
    true
}
/// A state as bytes, without where its file lies.
fn bytes(p: &Project) -> Vec<u8> {
    serde_json::to_vec(&Project { name: String::new(), ..p.clone() }).unwrap()
}
#[test]
#[ignore = "a part of killed_at_any_write: the process that dies"]
fn part_that_dies() {
    let Some(d) = std::env::var_os("STEPS_DIR").map(PathBuf::from) else { return };
    let at: u64 = std::env::var("STEPS_AT").unwrap().parse().unwrap();
    let a = app(&d.join("film/Film.pounce"));
    let doc = &a.engine.doc;
    std::fs::create_dir_all(d.join("states")).unwrap();
    let was = |n: usize| std::fs::write(d.join(format!("states/{n:03}")), bytes(&doc.snapshot())).unwrap();
    was(0);
    if at == 0 { fault::listen(true); } else { fault::die_at(at) }
    let mut s = Steps::default();
    for (n, what) in SCRIPT.iter().enumerate() {
        if *what == "undo" {
            std::fs::write(d.join("branch"), "").unwrap()
        }
        if one(&a, what, n + 1) {
            was(n + 1)
        }
        s.write(doc).unwrap();
    }
    std::fs::write(d.join("steps"), fault::listen(false).len().to_string()).unwrap();
    std::process::exit(0)
}
#[test]
#[ignore = "a part of killed_at_any_write: what the next process finds"]
fn part_that_finds() {
    let Some(d) = std::env::var_os("STEPS_DIR").map(PathBuf::from) else { return };
    let f = d.join("film/Film.pounce");
    let mut bad = vec![];
    let known = |bad: &mut Vec<String>, what: &str, p: &Project, all: &[Vec<u8>]| -> usize {
        all.iter().rposition(|x| *x == bytes(p)).unwrap_or_else(|| {
            bad.push(format!("{what}: a film that never was"));
            0
        })
    };
    let mut names: Vec<PathBuf> = std::fs::read_dir(d.join("states")).unwrap().map(|e| e.unwrap().path()).collect();
    names.sort();
    let mut all: Vec<Vec<u8>> = names.iter().map(|n| std::fs::read(n).unwrap()).collect();
    let a = app(&f);
    let doc = &a.engine.doc;
    // (the film as it came, or as one of the saves left it)
    let saved: Vec<Vec<u8>> = [0].into_iter().chain(SCRIPT.iter().enumerate().filter(|x| *x.1 == "save").map(|x| x.0)).filter_map(|n| std::fs::read(d.join(format!("states/{n:03}"))).ok()).collect();
    known(&mut bad, "the film itself", &doc.snapshot(), &saved);
    let mut s = Steps::default();
    let n = s.bring_back(doc).unwrap();
    // (a save that was not made: what was done since stands behind the film, to be done again)
    let came = doc.history().len() - 1;
    // (what was there before it began is there as long as the film is one of its steps: until a new branch is begun after an undo)
    if came < OLD && !d.join("branch").exists() {
        bad.push(format!("{came} steps came back of the {OLD} that there were before"))
    }
    let mut last = 0;
    for (i, x) in states(doc).iter().enumerate() {
        let at = known(&mut bad, &format!("step {i} ({})", x.0), &x.2, &all);
        if i > 0 && at <= last {
            bad.push(format!("step {i} ({}) is out of its order", x.0))
        }
        last = at
    }
    // it goes on: the next edit is written, and is there after another start, with all that came back
    let there = doc.history().len() - (doc.history().len() - 1 - doc.position().0);
    one(&a, "mark", 99);
    all.push(bytes(&doc.snapshot()));
    s.write(doc).unwrap();
    doc.save(None).unwrap();
    s.write(doc).unwrap();
    let b = app(&f);
    let back = Steps::default().bring_back(&b.engine.doc).unwrap();
    if back != there {
        bad.push(format!("{n} steps came back, {there} with the one that is open; after one more and another start {back} came back"))
    }
    for (i, x) in states(&b.engine.doc).iter().enumerate() {
        known(&mut bad, &format!("gone on, step {i} ({})", x.0), &x.2, &all);
    }
    std::fs::write(d.join("said"), format!("{came}\n{}", bad.join("\n"))).unwrap();
    std::process::exit(0)
}
/// The process is killed at a write of the history (or of a save between them), in the middle of a line too: what comes back are films that were there, in their
/// order, the film is one that was saved, and the history goes on. (Some forty moments; `STEPS_ALL=1`: every one.)
#[test]
fn killed_at_any_write_it_comes_back_with_films_that_were_there() {
    use std::os::unix::process::ExitStatusExt;
    let run = |d: &Path, part: &str, at: u64| {
        let mut c = std::process::Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", &format!("steps::proof::{part}"), "--ignored", "--test-threads=1"]).env("STEPS_DIR", d).env("STEPS_AT", at.to_string()).env("POUNCE_HOME", d.join("home"));
        let mut p = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(120);
        loop {
            if let Some(s) = p.try_wait().unwrap() {
                return s;
            }
            if std::time::Instant::now() > end {
                _ = p.kill();
                panic!("{part} at {at} did not end")
            }
            std::thread::sleep(Duration::from_millis(10))
        }
    };
    let w = Place::new("killed");
    // (the film comes with a history of six steps that 0.18.0 wrote: the first write of it writes all anew)
    let stage = |n: u64| {
        let d = w.dir.join(format!("at-{n}"));
        std::fs::create_dir_all(d.join("film")).unwrap();
        std::fs::create_dir_all(d.join("states")).unwrap();
        let f = film_in(&d.join("film"), false);
        let a = app(&f);
        let mut s = before::Steps::default();
        for i in 0..=OLD {
            if i > 0 {
                one(&a, "mark", i);
            }
            std::fs::write(d.join(format!("states/-{i:02}")), bytes(&a.engine.doc.snapshot())).unwrap();
            s.write(&a.engine.doc).unwrap();
        }
        a.engine.doc.save(None).unwrap();
        s.write(&a.engine.doc).unwrap();
        let from = file_of(&a.engine.doc.snapshot());
        let to = d.join("home").join(from.strip_prefix(support_dir()).unwrap());
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(&from, &to).unwrap();
        d
    };
    let d = stage(0);
    assert!(run(&d, "part_that_dies", 0).success());
    let total: u64 = std::fs::read_to_string(d.join("steps")).unwrap().parse().unwrap();
    assert!(total > 40, "{total} steps of writing");
    let every = if std::env::var_os("STEPS_ALL").is_some() { 1 } else { (total / 30).max(1) };
    let (mut bad, mut back) = (vec![], vec![]);
    // (the first dozen in any case: there all of it is written anew)
    for n in (1..=total).filter(|n| *n <= 12 || n % every == 0) {
        let d = stage(n);
        let s = run(&d, "part_that_dies", n);
        // (how many steps the saves take differs by a few)
        if s.success() && n + 5 > total {
            break;
        }
        assert_eq!(s.signal(), Some(9), "at {n}: {s:?}");
        assert!(run(&d, "part_that_finds", 0).success(), "at {n}: what is left cannot be looked at");
        let said = std::fs::read_to_string(d.join("said")).unwrap();
        let mut l = said.lines();
        back.push(l.next().unwrap().parse::<usize>().unwrap());
        bad.extend(l.filter(|l| !l.is_empty()).map(|l| format!("killed at {n} of {total}: {l}")));
        std::fs::remove_dir_all(&d).unwrap();
    }
    println!("{total} steps of writing; steps that came back: {back:?}");
    assert!(bad.is_empty(), "{bad:#?}");
    // (none come back where a new branch cut off the step that the film on the disk is: it is none of them then)
    assert!(back.iter().filter(|n| **n > 0).count() * 2 > back.len(), "{back:?}");
}
/// The disk of the library is full after any number of bytes of the history: what is there then is films that were there; when there is room again every step
/// is written, those that could not be written before too.
#[test]
fn a_full_disk_loses_no_step_that_is_still_open() {
    let mut size = 0;
    for n in 0..=24u64 {
        let w = Place::new(&format!("full-{n}"));
        let f = w.film();
        let home = own_home().unwrap().to_path_buf();
        let a = app(&f);
        let doc = &a.engine.doc;
        let mut s = Steps::default();
        if n > 0 {
            output::simulate_full(&home, Some(size * n / 24))
        }
        let mut failed = 0;
        for (i, what) in SCRIPT.iter().enumerate() {
            one(&a, what, i + 1);
            failed += s.write(doc).is_err() as usize;
        }
        let truth = states(doc);
        let all: Vec<Vec<u8>> = truth.iter().map(|x| bytes(&x.2)).collect();
        if n == 0 {
            size = std::fs::metadata(file_of(&doc.snapshot())).unwrap().len() + 64;
            assert_eq!(failed, 0)
        } else {
            // (another process that opens it while the disk is full)
            let b = app(&f);
            Steps::default().bring_back(&b.engine.doc).unwrap_or(0);
            for (i, x) in states(&b.engine.doc).iter().enumerate() {
                assert!(all.contains(&bytes(&x.2)) || i == 0, "full after {} of {size}: step {i} ({}) is a film that never was", size * n / 24, x.0)
            }
            output::simulate_full(&home, None);
            assert!(failed > 0 || n > 20, "full after {} of {size}: nothing failed", size * n / 24);
        }
        one(&a, "mark", 98);
        s.write(doc).unwrap();
        doc.save(None).unwrap();
        s.write(doc).unwrap();
        let truth = states(doc);
        let c = app(&f);
        Steps::default().bring_back(&c.engine.doc).unwrap();
        holds(&format!("full after {} of {size}, {failed} writes failed", size * n / 24), &c.engine.doc, &truth);
    }
}
/// Edits one right after the other while the history is being written by another thread, as the window writes it: every one is in it. (How many edits go by between two writes is a matter of
/// this Mac and what else it does, 12 to 4,895 writes for the same 300 edits: then it is edited on, at each write, until it was written often enough to ask something. One right after the
/// other they would come quicker than they are written, and be more than are kept.)
#[test]
fn what_is_edited_while_it_is_written_is_in_it() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    for seed in [5u64, 6] {
        let w = Place::new(&format!("meanwhile-{seed}"));
        let f = w.film();
        let a = app(&f);
        let doc = &a.engine.doc;
        let (over, writes) = (AtomicBool::new(false), AtomicUsize::new(0));
        let mut s = std::thread::scope(|t| {
            let writer = sys::spawn_in(t, "steps.written", sys::Qos::UserInitiated, || {
                let mut s = Steps::default();
                while !over.load(SeqCst) {
                    s.write(doc).unwrap();
                    writes.fetch_add(1, SeqCst);
                }
                s
            });
            let mut d = Dice(seed * 1001);
            let (mut n, began) = (0, std::time::Instant::now());
            let goes_on = || !writer.is_finished() && began.elapsed() < std::time::Duration::from_secs(180);
            while (n < 300 || writes.load(SeqCst) <= 20) && goes_on() {
                let was = writes.load(SeqCst);
                let (tool, args) = drawn(&mut d, &doc.snapshot(), n);
                _ = call(&a, if n % 2 == 0 { "person" } else { "agent:t" }, tool, args);
                n += 1;
                while n > 300 && writes.load(SeqCst) == was && goes_on() {
                    std::thread::sleep(std::time::Duration::from_micros(200))
                }
            }
            println!("seed {seed}: {n} edits, {} writes, {} steps", writes.load(SeqCst), doc.history().len());
            over.store(true, SeqCst);
            writer.join().unwrap()
        });
        s.write(doc).unwrap();
        doc.save(None).unwrap();
        s.write(doc).unwrap();
        let truth = states(doc);
        assert!(writes.load(SeqCst) > 20 && truth.len() > 60, "{} writes, {} steps", writes.load(SeqCst), truth.len());
        let b = app(&f);
        Steps::default().bring_back(&b.engine.doc).unwrap();
        holds(&format!("seed {seed}"), &b.engine.doc, &truth);
    }
}
/// The film was edited elsewhere since: its history is none. Edited here before the history was looked at: what was undone is cut off. A line that was damaged,
/// and one that ends anywhere: nothing comes back that never was, and the history goes on.
#[test]
fn a_history_that_does_not_fit_the_film_is_none() {
    let w = Place::new("fits");
    let f = w.film();
    let a = app(&f);
    let doc = &a.engine.doc;
    let mut s = Steps::default();
    for (i, what) in SCRIPT.iter().enumerate() {
        one(&a, what, i + 1);
        s.write(doc).unwrap();
    }
    for _ in 0..2 {
        doc.undo();
    }
    doc.save(None).unwrap();
    s.write(doc).unwrap();
    let truth = states(doc);
    let (at, film) = (doc.position().0, std::fs::read(&f).unwrap());
    assert!(at > 3 && at + 2 < truth.len() + 1);
    let text = std::fs::read_to_string(file_of(&doc.snapshot())).unwrap();
    drop(a);
    // edited here before anybody looked at it, as 0.18.0 does it with its own
    let b = app(&f);
    put(&b.engine.doc.snapshot(), &text);
    one(&b, "mark", 50);
    let mut z = Steps::default();
    assert_eq!(z.bring_back(&b.engine.doc).unwrap(), at);
    let is = states(&b.engine.doc);
    assert_eq!(is.len(), at + 2, "what led to the film that was opened, and the new step; what was undone is cut");
    (0..=at).for_each(|i| same(&format!("step {i}"), &is[i].2, &truth[i].2));
    z.write(&b.engine.doc).unwrap();
    b.engine.doc.save(None).unwrap();
    z.write(&b.engine.doc).unwrap();
    let is = states(&b.engine.doc);
    let c = app(&f);
    Steps::default().bring_back(&c.engine.doc).unwrap();
    holds("cut and gone on", &c.engine.doc, &is);
    // edited elsewhere (nobody wrote the step)
    // (in a timeline that its steps did not touch, and in one that they did)
    for what in ["reel", "mark"] {
        std::fs::write(&f, &film).unwrap();
        let e = app(&f);
        one(&e, what, 4);
        e.engine.doc.save(None).unwrap();
        let g = app(&f);
        put(&g.engine.doc.snapshot(), &text);
        assert_eq!((Steps::default().bring_back(&g.engine.doc).unwrap(), g.engine.doc.history().len()), (0, 1), "{what}: another film than any of its steps");
    }
    // a line that is damaged and is a line all the same; one that ends anywhere
    let all: Vec<Vec<u8>> = truth.iter().map(|x| bytes(&x.2)).collect();
    let look = |what: &str, t: &str| -> usize {
        std::fs::write(&f, &film).unwrap();
        let h = app(&f);
        put(&h.engine.doc.snapshot(), t);
        let mut s = Steps::default();
        let n = s.bring_back(&h.engine.doc).unwrap_or(0);
        for (i, x) in states(&h.engine.doc).iter().enumerate() {
            assert!(all.contains(&bytes(&x.2)), "{what}: step {i} ({}) is a film that never was", x.0)
        }
        one(&h, "mark", 70);
        s.write(&h.engine.doc).unwrap();
        h.engine.doc.save(None).unwrap();
        s.write(&h.engine.doc).unwrap();
        let is = states(&h.engine.doc);
        let i = app(&f);
        Steps::default().bring_back(&i.engine.doc).unwrap();
        holds(&format!("{what}, gone on"), &i.engine.doc, &is);
        n
    };
    let lines: Vec<&str> = text.lines().collect();
    for k in 1..lines.len() {
        // (a number in it is another one)
        let Some(x) = lines[k].find("\"opacity\"").or_else(|| lines[k].find("\"t\":")) else { continue };
        let Some(y) = lines[k][x..].find(|c: char| c.is_ascii_digit()) else { continue };
        let l = format!("{}7{}", &lines[k][..x + y], &lines[k][x + y..]);
        let t = lines.iter().enumerate().map(|(i, o)| if i == k { &l[..] } else { o }).collect::<Vec<_>>().join("\n") + "\n";
        look(&format!("line {k} damaged"), &t);
    }
    let (mut came, n) = (vec![], text.len());
    for k in 0..40 {
        let mut cut = n - 1 - k * n / 160;
        while !text.is_char_boundary(cut) {
            cut -= 1
        }
        came.push(look(&format!("the first {cut} bytes of {n}"), &text[..cut]));
    }
    assert!(came.iter().any(|n| *n > 0), "{came:?}");
}

/// What a line is worth that was damaged on the disk and is a line all the same (a number in it is another one). Lines of now say by what their state is known:
/// nothing comes of one that is damaged. Lines of 0.18.0 say it in a way that costs the whole film for each of them, and neither that version nor this one looks:
/// what is damaged in them is believed, as it was.
#[test]
fn a_damaged_line_is_told_where_it_says_what_it_leads_to() {
    let mut never = vec![];
    for (wrote, read) in [("now", "now"), ("0.18.0", "0.18.0"), ("0.18.0", "now")] {
        let w = Place::new(&format!("damaged-{wrote}-{read}"));
        let f = w.film();
        let a = app(&f);
        let doc = &a.engine.doc;
        let (mut s, mut z) = (Steps::default(), before::Steps::default());
        for i in 1..8 {
            one(&a, "mark", i);
            if wrote == "now" { s.write(doc).unwrap() } else { z.write(doc).unwrap() }
        }
        doc.save(None).unwrap();
        let all: Vec<Vec<u8>> = states(doc).iter().map(|x| bytes(&x.2)).collect();
        let text = std::fs::read_to_string(file_of(&doc.snapshot())).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let (mut films, mut tried) = (0, 0);
        for k in 1..lines.len() - 1 {
            let Some(x) = lines[k].find("\"t\":") else { continue };
            let Some(y) = lines[k][x..].find(|c: char| c.is_ascii_digit()) else { continue };
            let l = format!("{}7{}", &lines[k][..x + y], &lines[k][x + y..]);
            let t = lines.iter().enumerate().map(|(i, o)| if i == k { &l[..] } else { o }).collect::<Vec<_>>().join("\n") + "\n";
            let b = app(&f);
            put(&b.engine.doc.snapshot(), &t);
            _ = if read == "now" { Steps::default().bring_back(&b.engine.doc) } else { before::Steps::default().bring_back(&b.engine.doc) };
            tried += 1;
            films += states(&b.engine.doc).iter().any(|x| !all.contains(&bytes(&x.2))) as usize
        }
        assert!(tried > 3, "{tried}");
        never.push((wrote, read, films, tried));
    }
    println!("written by, read by, histories with a film that never was, of so many that were damaged: {never:?}");
    assert_eq!(never[0].2, 0, "{never:?}");
    assert!(never[1].2 > 0 && never[2].2 <= never[1].2, "{never:?}");
}

/// By hand, in a release build, the load beside the numbers: what a step costs the thread that writes it, and what the record holds between two steps, as now and
/// as in 0.18.0: a large film (1,000 shots in the open timeline, about 24 in each of 99 others, 5,000 media). In turns.
/// cargo test --release -p pn-commands --lib -- --ignored --nocapture steps::proof::measure
#[test]
#[ignore = "measures; by hand, in a release build, the load beside the numbers"]
fn measure_what_a_step_costs() {
    let w = Place::new("measure");
    let mut p = Project::for_new();
    let m: Vec<Id> = (0..5000)
        .map(|i| {
            let v = VideoStream { codec: "h264".into(), rate: R, duration: R.from_frame(100_000), width: 3840, height: 2160, frames: 100_000, par: 1.0, ..Default::default() };
            let info = MediaInfo { container: "mp4".into(), duration: R.from_frame(100_000), video: vec![v], ..Default::default() };
            p.add_media(MediaItem { name: format!("C{i:04}.MP4"), path: format!("/no/such/disk/C{i:04}.MP4"), info, offline: true, ..Default::default() })
        })
        .collect();
    for t in 0..100usize {
        let n = if t == 99 { 1000 } else { 24 };
        let shots = |p: &mut Project, title: bool| -> Vec<ClipRef> {
            (0..n).map(|i| {
                let mut c = Clip { id: p.new_id(), kind: if title { ClipKind::Title } else { ClipKind::Media }, media: if title { 0 } else { m[(t * 37 + i as usize) % m.len()] }, name: format!("c{i}"), start: R.from_frame(50 * i), dur: R.from_frame(50), src_in: R.from_frame(if title { 0 } else { 1000 }), ..Default::default() };
                if title { c.gen_params.set_text("text", "x") }
                Arc::new(c)
            }).collect()
        };
        let (a, b) = (shots(&mut p, false), shots(&mut p, true));
        let video = vec![Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: a, ..Default::default() }), Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: b, ..Default::default() })];
        p.active_sequence = p.add_sequence(Sequence { name: format!("Reel {t}"), rate: R, width: 1920, height: 1080, video, ..Default::default() });
    }
    let f = w.dir.join("film/Large.pounce");
    pn_model::Document::new(p).save(Some(&f)).unwrap();
    let load = || String::from_utf8_lossy(&std::process::Command::new("/usr/bin/uptime").output().unwrap().stdout).trim().to_string();
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1e3;
    let mid = |v: &mut Vec<f64>| { v.sort_by(f64::total_cmp); v[v.len() / 2] };
    println!("{}", load());
    let (mut first, mut each, mut back, mut held) = ([vec![], vec![]], [vec![], vec![]], [vec![], vec![]], [vec![], vec![]]);
    for _ in 0..3 {
        for now in [true, false] {
            let a = app(&f);
            let doc = &a.engine.doc;
            let (mut s, mut z) = (Steps::default(), before::Steps::default());
            let mut write = |doc: &pn_model::Document| { let t = std::time::Instant::now(); if now { s.write(doc).unwrap() } else { z.write(doc).unwrap() } ms(t) };
            let i = now as usize;
            let b0 = sys::resident_memory();
            for n in 0..12 {
                call(&a, "person", "marker", json!({"op": "add", "at": format!("{n}f"), "name": "m"})).unwrap();
                let t = write(doc);
                if n == 0 { first[i].push(t) } else { each[i].push(t) }
            }
            held[i].push((sys::resident_memory() as f64 - b0 as f64) / 1e6);
            println!("{}: {} of 99 timelines not read after twelve steps", if now { "now" } else { "0.18.0" }, doc.snapshot().sequences.unread());
            doc.save(None).unwrap();
            write(doc);
            let b = app(&f);
            let t = std::time::Instant::now();
            let n = if now { Steps::default().bring_back(&b.engine.doc).unwrap() } else { before::Steps::default().bring_back(&b.engine.doc).unwrap() };
            back[i].push(ms(t));
            assert!(n >= 12, "{n}");
            println!("{}: {} of 99 timelines not read once {n} steps came back", if now { "now" } else { "0.18.0" }, b.engine.doc.snapshot().sequences.unread());
            let _ = std::fs::remove_file(file_of(&doc.snapshot()));
        }
    }
    for (i, n) in [(1, "now"), (0, "0.18.0")] {
        println!("{n:<7} first write {:>7.1} ms, each step {:>7.2} ms, brought back in {:>7.1} ms, resident memory after twelve steps +{:.0} MB (medians)", mid(&mut first[i]), mid(&mut each[i]), mid(&mut back[i]), mid(&mut held[i]));
    }
    println!("{}", load());
}
