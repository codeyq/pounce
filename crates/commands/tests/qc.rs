//! out-qc: one scan of a timeline or a file. A programme with seeded faults: every one is found where it is (recall 100 %) and nothing else; programmes
//! without faults are left alone (false positives at most 2 %: none here).
mod films;
use films::*;
use pn_base::{FrameRate, Id, Time};
use pn_commands::scan::{self, Fault, Heard, Limits, Look, RULES};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

// ------------------------------------------------------------------ rules, with numbers
fn pic(mean: f32) -> Look {
    Look { mean, top: mean + 0.3, change: 0.01, illegal: 0.0, grid: [(mean * 65535.0) as u16; 144], lacks: None }
}
fn dark() -> Look {
    Look { mean: 0.0, top: 0.01, change: 0.02, illegal: 0.0, grid: [0; 144], lacks: None }
}
fn seen(v: &[Look]) -> Vec<(&'static str, i64, i64)> {
    scan::seen(v, 100, 25.0, &Limits::default(), &|_| false).into_iter().map(|f| (f.rule, f.from, f.to)).collect()
}
#[test]
fn rules_of_pictures() {
    let p = |n: usize| vec![pic(0.4); n];
    let with = |a: usize, mid: Vec<Look>, b: usize| [p(a), mid, p(b)].concat();
    assert!(seen(&p(50)).is_empty());
    // black between cuts, one frame and many, at the beginning and at the end
    for n in [1usize, 2, 10] {
        assert_eq!(seen(&with(10, vec![dark(); n], 10)), [("black", 110, 110 + n as i64)], "{n}");
    }
    assert_eq!(seen(&with(0, vec![dark()], 20)), [("black", 100, 101)]);
    assert_eq!(seen(&with(20, vec![dark(); 2], 0)), [("black", 120, 122)]);
    assert_eq!(seen(&vec![dark(); 30])[0].0, "black");
    // a fade out and in again is meant, unless it is long
    let ramp = |up: bool| -> Vec<Look> { (1..=24).map(|i| { let k = if up { i as f32 } else { 25.0 - i as f32 } / 25.0; Look { mean: 0.4 * k, top: 0.7 * k, ..pic(0.4 * k) } }).collect() };
    let dip = |n: usize| [p(10), ramp(false), vec![dark(); n], ramp(true), p(10)].concat();
    assert!(seen(&dip(10)).is_empty(), "{:?}", seen(&dip(10)));
    assert_eq!(seen(&dip(90)).iter().map(|x| x.0).collect::<Vec<_>>(), ["black"]);
    // a flash: one to three frames unlike both sides
    for n in 1..=3usize {
        assert_eq!(seen(&with(10, vec![pic(0.9); n], 10)), [("flash", 110, 110 + n as i64)], "{n}");
    }
    assert!(seen(&with(10, vec![pic(0.9); 4], 10)).is_empty(), "four are a shot");
    // a cut to another shot is none, nor a light that is switched on
    assert!(seen(&[p(10), vec![pic(0.8); 10]].concat()).is_empty());
    assert!(seen(&with(10, vec![pic(0.45)], 10)).is_empty(), "a little brighter is no flash");
    assert!(seen(&[p(10), vec![pic(0.9); 2], vec![pic(0.05); 10]].concat()).is_empty(), "what is behind it is another shot");
    // it stands still: half a second and longer, from the picture that is repeated
    let still = |n: usize| with(10, vec![Look { change: 0.0, ..pic(0.4) }; n], 10);
    assert!(seen(&still(11)).is_empty());
    assert_eq!(seen(&still(12)), [("frozen", 109, 122)]);
    let s = still(40);
    assert!(scan::seen(&s, 0, 25.0, &Limits::default(), &|f| (9..50).contains(&f)).is_empty(), "where it may stand still");
    // a key frame in it is the same picture once more; another picture is not
    let mut s = still(40);
    s[25].change = 0.0025;
    assert_eq!(seen(&s), [("frozen", 109, 150)]);
    s[25].grid = [50000; 144];
    assert_eq!(seen(&s).iter().filter(|x| x.0 == "frozen").count(), 2, "{:?}", seen(&s));
    assert!(seen(&vec![Look { change: 0.0, ..dark() }; 60]).iter().all(|f| f.0 == "black"), "black stands still and is black");
    // levels: more than one per cent
    let wild = |k: f32| with(10, vec![Look { illegal: k, ..pic(0.4) }; 5], 10);
    assert!(seen(&wild(0.9)).is_empty());
    assert_eq!(seen(&wild(1.5)), [("levels", 110, 115)]);
    assert_eq!(seen(&with(10, vec![Look { lacks: Some("gone".into()), ..dark() }; 3], 10)).iter().map(|x| x.0).collect::<Vec<_>>(), ["offline"]);
}
/// A picture that is shown again while everything moves; not where nothing moves, where it is the rule, at a cut, in the black.
#[test]
fn pictures_that_come_again() {
    let moving = |n: usize| vec![Look { change: 0.02, ..pic(0.4) }; n];
    let again = Look { change: 0.0012, ..pic(0.4) };
    let told = |v: &[Look]| scan::repeated(v, 100, &Limits::default()).iter().map(|f| (f.from, f.to)).collect::<Vec<_>>();
    let at = |list: &[usize], l: &Look| -> Vec<Look> { let mut v = moving(100); list.iter().for_each(|i| v[*i] = l.clone()); v };
    assert!(told(&moving(100)).is_empty());
    assert_eq!(told(&at(&[50], &again)), [(150, 151)]);
    assert_eq!(told(&at(&[20, 50, 51, 52], &again)), [(120, 121), (150, 153)]);
    assert!(told(&at(&[50], &Look { change: 0.004, ..pic(0.4) })).is_empty(), "a little less is another picture");
    // one in five is a rate, one in twenty-five is not
    assert!(told(&at(&(5..100).step_by(5).collect::<Vec<_>>(), &again)).is_empty());
    assert_eq!(told(&at(&(10..100).step_by(25).collect::<Vec<_>>(), &again)).len(), 4);
    // where nothing moves, and at a cut between two such shots
    let mut v = vec![Look { change: 0.0012, ..pic(0.4) }; 100];
    v[50].change = 0.3;
    assert!(told(&v).is_empty());
    // grain alone is no movement: a picture of it that comes again is seen by nobody
    let mut v = [moving(100), vec![Look { change: 0.001, ..pic(0.4) }; 100]].concat();
    v[150].change = 0.0;
    assert!(told(&v).is_empty());
    // two cuts near each other, with one that stands between them
    let mut v = moving(100);
    (44..56).for_each(|i| v[i].change = 0.0003);
    (v[46].change, v[52].change) = (0.3, 0.3);
    assert!(told(&v).is_empty(), "{:?}", told(&v));
    assert!(told(&at(&[50], &Look { change: 0.0, ..dark() })).is_empty());
}
fn at(level: f32, corr: f32) -> Heard {
    let e = 10f32.powf(level / 10.0);
    Heard { peak: e.sqrt(), l: e, r: e, lr: e * corr, full: 0 }
}
fn listened(v: &[Heard], expected: bool) -> Vec<(&'static str, i64, i64)> {
    scan::listened(v, 0, 25.0, &Limits::default(), expected).into_iter().map(|f| (f.rule, f.from, f.to)).collect()
}
#[test]
fn rules_of_sound() {
    let ok = at(-20.0, 0.8);
    let with = |a: usize, x: Heard, n: usize, b: usize| [vec![ok; a], vec![x; n], vec![ok; b]].concat();
    assert!(listened(&vec![ok; 1000], true).is_empty());
    // silence between sounds, two seconds of it; before and behind them there may be as much as there is
    assert!(listened(&with(300, at(-90.0, 0.0), 199, 300), true).is_empty());
    assert_eq!(listened(&with(300, at(-90.0, 0.0), 200, 300), true), [("silence", 75, 125)]);
    assert!(listened(&with(0, at(-90.0, 0.0), 500, 300), true).is_empty() && listened(&with(300, at(-90.0, 0.0), 500, 0), true).is_empty());
    assert!(listened(&with(300, at(-58.0, 0.0), 500, 300), true).is_empty(), "quiet is not silent");
    // nothing at all is a fault where something should sound
    assert_eq!(listened(&vec![at(-100.0, 0.0); 400], true), [("silence", 0, 100)]);
    assert!(listened(&vec![at(-100.0, 0.0); 400], false).is_empty());
    // against each other for a second
    assert!(listened(&with(300, at(-20.0, -0.9), 60, 300), true).is_empty());
    let p = listened(&with(300, at(-20.0, -0.9), 200, 300), true);
    assert!(p.len() == 1 && p[0].0 == "phase" && (70..=80).contains(&p[0].1) && (120..=130).contains(&p[0].2), "{p:?}");
    assert!(listened(&with(300, at(-20.0, 0.0), 200, 300), true).is_empty(), "wide is not against");
    assert!(listened(&with(300, at(-58.0, -0.9), 200, 300), true).is_empty(), "not where there is next to nothing");
    // full scale; parts near each other are one passage
    let full = Heard { full: 3, peak: 1.0, ..at(-6.0, 0.8) };
    assert_eq!(listened(&with(300, full, 2, 300), true), [("clipping", 75, 76)]);
    assert_eq!(listened(&[vec![ok; 300], vec![full], vec![ok; 10], vec![full], vec![ok; 100], vec![full], vec![ok; 100]].concat(), true).len(), 2);
    // what is counted: runs of three, or above
    let count = |x: &[f32]| { let mut r = [0; 2]; scan::block(&x.iter().flat_map(|v| [*v, 0.1]).collect::<Vec<_>>(), &mut r).full };
    assert_eq!((count(&[0.5, 1.0, 1.0, 0.5]), count(&[0.5, 1.0, 1.0, 1.0, 0.5]), count(&[0.0, 1.01, 0.0]), count(&[-1.0, -1.0, -1.0, -1.0])), (0, 1, 1, 2));
    // over the border of blocks
    let mut r = [0; 2];
    assert_eq!(scan::block(&[1.0, 0.0, 1.0, 0.0], &mut r).full + scan::block(&[1.0, 0.0, 0.0, 0.0], &mut r).full, 1);
}
/// What says the same thing twice says it once.
#[test]
fn a_fault_is_told_once() {
    let f = |rule, a, b| Fault::new(rule, a, b, 0.0, 0.0, String::new());
    let names = |v: Vec<Fault>| scan::settled(v).iter().map(|f| f.rule).collect::<Vec<_>>();
    assert_eq!(names(vec![f("black", 10, 20), f("gap", 10, 20)]), ["gap"]);
    assert_eq!(names(vec![f("black", 9, 20), f("gap", 10, 20)]), ["black", "gap"]);
    assert_eq!(names(vec![f("flash", 10, 12), f("short", 10, 12).of(&[4])]), ["short"], "a clip that is too short is what it is");
    assert_eq!(names(vec![f("black", 10, 12), f("short", 10, 12)]), ["black"]);
    assert_eq!(names(vec![f("frozen", 0, 50), f("offline", 0, 50).of(&[3]), f("offline", 0, 50)]), ["offline"]);
    assert_eq!(names(vec![f("silence", 5, 9), f("levels", 5, 6), f("black", 5, 9)]), ["black", "silence", "levels"], "by place, then by rule");
}

// ------------------------------------------------------------------ programmes
struct Kit {
    app: Arc<App>,
    d: Dir,
    _home: pn_base::Home,
}
impl Kit {
    fn new(name: &str) -> Kit {
        let _home = pn_base::Home::new();
        let d = Dir::new(name);
        let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 1000, ..Default::default() }));
        e.sound.set_silent();
        Kit { app: App::new(e), d, _home }
    }
    fn call(&self, v: Value) -> Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "qc", v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, v: Value) -> Value {
        self.call(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"))
    }
    fn run_undo(&self) {
        self.app.engine.doc.undo();
    }
    fn path(&self, n: &str) -> PathBuf {
        self.d.0.join(n)
    }
    fn media(&self, n: &str) -> Id {
        let m = pn_engine::import::item(&self.path(n)).unwrap();
        self.app.engine.doc.edit("add", "", |p| Ok(p.add_media(m))).unwrap()
    }
    /// A timeline of 25 fps with these tracks, shown.
    fn timeline(&self, video: Vec<Vec<Clip>>, audio: Vec<Vec<Clip>>) -> Id {
        let mk = |kind, v: Vec<Vec<Clip>>, p: &mut Project| -> Vec<TrackRef> {
            v.into_iter().map(|clips| Arc::new(Track { id: p.new_id(), kind, clips: clips.into_iter().map(|mut c| { c.fx.iter_mut().for_each(|e| e.id = p.new_id()); Arc::new(Clip { id: p.new_id(), ..c }) }).collect(), ..Default::default() })).collect()
        };
        self.app.engine.doc.edit("timeline", "", |p| {
            let (video, audio) = (mk(TrackKind::Video, video, p), mk(TrackKind::Audio, audio, p));
            let id = p.add_sequence(Sequence { name: "Q".into(), rate: FrameRate::new(FPS as i32, 1), width: W as u32, height: H as u32, video, audio, ..Default::default() });
            p.active_sequence = id;
            Ok(id)
        }).unwrap()
    }
}
fn f(n: i64) -> Time {
    FrameRate::new(FPS as i32, 1).from_frame(n)
}
/// Frames [at, at + n) show `media` from its frame `from`.
fn shot(media: Id, at: i64, n: i64, from: i64) -> Clip {
    Clip { media, start: f(at), dur: f(n), src_in: f(from), ..Default::default() }
}
fn solid(at: i64, n: i64, rgb: [f32; 3]) -> Clip {
    let mut c = Clip { kind: ClipKind::Generator, generator: "solid".into(), start: f(at), dur: f(n), ..Default::default() };
    let s = schemas::generator("solid").unwrap();
    c.gen_params.set_json(s, "color", &json!([rgb[0], rgb[1], rgb[2], 1.0]), None).unwrap();
    c
}
/// Rule and place of every fault.
fn told(o: &Value) -> Vec<(String, i64, i64)> {
    o["faults"].as_array().unwrap_or_else(|| panic!("{o}")).iter().map(|f| (f["rule"].as_str().unwrap().to_string(), f["frame"].as_i64().unwrap(), f["frames"].as_i64().unwrap())).collect()
}
/// Every seeded fault is found, within `slack` frames of where it is; nothing else is told.
#[track_caller]
fn exactly(o: &Value, want: &[(&str, i64, i64)], slack: i64) {
    let mut got = told(o);
    for (rule, at, n) in want {
        let i = got.iter().position(|g| g.0 == *rule && (g.1 - at).abs() <= slack && (g.1 + g.2 - at - n).abs() <= slack).unwrap_or_else(|| panic!("{rule} at {at} + {n} is not found: {got:?}\n{o:#}"));
        got.remove(i);
    }
    assert!(got.is_empty(), "found beside: {got:?}\n{o:#}");
    assert_eq!(o["pass"], json!(want.is_empty()));
}
#[test]
fn seeded_faults_of_a_timeline() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("timeline");
    // a recording with faults of its own: a white flash, a freeze, a black hole, levels beyond what is legal
    let mut a = scene(1, 500);
    a[60] = flat(235);
    for i in 150..175 {
        a[i] = a[150].clone();
    }
    for x in &mut a[240..244] {
        *x = flat(16);
    }
    for x in &mut a[320..330] {
        x[..W * H / 4].fill(254);
    }
    let mut s = music(1, 20.0);
    // clipped, silent, against each other
    for v in &mut s[SR * 2 * 2..SR * 2 * 2 + 4800] {
        *v = (*v * 30.0).clamp(-1.0, 1.0);
    }
    s[SR * 2 * 6..SR * 2 * 9].fill(0.0);
    for x in s[SR * 2 * 12..SR * 2 * 15].chunks_mut(2) {
        x[1] = -x[0];
    }
    write(&k.path("a.mov"), &a, Some(&s), &[]);
    write(&k.path("b.mov"), &scene(2, 300), None, &[]);
    write(&k.path("gone.mov"), &scene(3, 100), None, &[]);
    let (ma, mb, mg) = (k.media("a.mov"), k.media("b.mov"), k.media("gone.mov"));
    std::fs::remove_file(k.path("gone.mov")).unwrap();
    // a.mov whole ; a gap of 10 ; b 0..100 ; two frames of b ; b 150..250 ; gone 40 ; b again, 20 frames in (a duplicate of 60 of them) ; black for 6
    let v = vec![
        shot(ma, 0, 500, 0),
        shot(mb, 510, 100, 0),
        shot(ma, 610, 2, 400),
        shot(mb, 612, 100, 150),
        shot(mg, 712, 40, 0),
        shot(mb, 752, 60, 20),
        solid(812, 6, [0.0; 3]),
        shot(mb, 818, 30, 260),
    ];
    let t = k.timeline(vec![v], vec![vec![shot(ma, 0, 500, 0)]]);
    // subtitles: one is too fast to read
    k.app.call(&Ctx::none(), "subtitle", json!({"op": "add_many", "items": [{"text": "All is well here.", "start": 1.0, "end": 4.0}, {"text": "This is far too much to be read in the time that it is there for anybody at all", "start": 5.0, "end": 5.8}]})).unwrap();
    let o = k.run(json!({"op": "scan"}));
    // (too fast, and too long for a line)
    let caps: Vec<_> = told(&o).into_iter().filter(|x| x.0 == "captions").collect();
    assert!(!caps.is_empty() && caps.iter().all(|c| c.1 == 125), "{caps:?}");
    let mut o = o;
    o["faults"].as_array_mut().unwrap().retain(|f| f["rule"] != "captions");
    exactly(
        &o,
        &[
            ("flash", 60, 1),
            ("frozen", 150, 25),
            ("black", 240, 4),
            ("levels", 320, 10),
            ("gap", 500, 10),
            ("short", 610, 2),
            ("offline", 712, 40),
            ("duplicate", 752, 60),
            ("black", 812, 6),
            ("clipping", 50, 3),
            ("silence", 150, 75),
            ("phase", 300, 75),
        ],
        6,
    );
    // clips are named where they are known, and everything says where it is
    let one = |r: &str| o["faults"].as_array().unwrap().iter().find(|x| x["rule"] == r).unwrap().clone();
    assert_eq!((one("short")["clips"].as_array().unwrap().len(), one("duplicate")["clips"].as_array().unwrap().len()), (1, 2));
    assert!(one("offline")["text"].as_str().unwrap().contains("gone.mov") && one("gap")["at"].as_str().unwrap().contains("00:00:20:00"), "{o:#}");
    assert_eq!((&o["timeline"], &o["looked_at"]["frames"]), (&json!(format!("timeline:{t}")), &json!(848)));
    assert!(RULES.iter().all(|r| o["rules"].as_array().unwrap().contains(&json!(r.0))));
    // rules that are asked for, and a part
    let o = k.run(json!({"op": "scan", "rules": ["gap", "short"]}));
    exactly(&o, &[("gap", 500, 10), ("short", 610, 2)], 0);
    let o = k.run(json!({"op": "scan", "from": "2s", "to": "8s", "rules": ["black", "flash", "frozen", "clipping", "silence"]}));
    exactly(&o, &[("flash", 60, 1), ("frozen", 150, 25), ("clipping", 50, 3), ("silence", 150, 50)].iter().filter(|x| x.0 != "silence").copied().collect::<Vec<_>>(), 6);
    // nothing before the first clip, nothing behind the last one while sound goes on: gaps as well, and no black beside
    k.timeline(vec![vec![shot(mb, 50, 100, 0)]], vec![vec![shot(ma, 0, 1, 0)].into_iter().map(|c| Clip { dur: f(200), src_in: f(80), ..c }).collect()]);
    exactly(&k.run(json!({"op": "scan", "rules": ["gap", "black"]})), &[("gap", 0, 50), ("gap", 150, 50)], 0);
    k.run_undo();
    // limits
    let o = k.run(json!({"op": "scan", "rules": ["short", "frozen"], "limits": {"short": 2, "frozen_s": 1.5}}));
    exactly(&o, &[], 0);
    let o = k.run(json!({"op": "scan", "rules": ["short"], "limits": {"short": 41}}));
    assert_eq!(told(&o).len(), 4, "{o}");
    let before = k.app.project();
    for (v, why) in [
        (json!({"rules": ["sharp"]}), "there is no rule 'sharp'"),
        (json!({"limits": {"cast": 1}}), "there is no 'cast'"),
        (json!({"path": "/nowhere/x.mov"}), "is not there"),
        (json!({"media": "media:77"}), "no media:77"),
        (json!({"path": "/x.mov", "media": "media:7"}), "one of them"),
        (json!({"from": "3s", "to": "3s"}), "empty"),
        (json!({"images": false}), "images"),
    ] {
        let mut v = v;
        v["op"] = json!("scan");
        let e = k.call(v.clone()).err().unwrap_or_else(|| panic!("{v} went through"));
        assert!(e.contains(why), "{v}: {e}");
    }
    assert!(k.app.project() == before);
}
/// Programmes without faults, with much in them that looks like one and is meant.
#[test]
fn what_is_meant_is_no_fault() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("clean");
    // a recording with a fade out, a black and a fade in of its own, and a light that goes on
    let (mut a, b) = (scene(11, 400), scene(12, 400));
    let black = flat(16);
    for i in 0..40 {
        let x = i as f32 / 40.0;
        a[100 + i] = mixed(&a[100 + i], &black, x);
        a[160 + i] = mixed(&black, &a[160 + i], x);
    }
    for x in &mut a[140..160] {
        *x = black.clone();
    }
    for x in &mut a[300..] {
        x[..W * H].iter_mut().for_each(|v| *v = (*v as u32 + 25).min(232) as u8);
    }
    let mut s = music(4, 16.0);
    // a quiet passage, a pause of a second and a half, a wide one, loud but not full
    s[SR * 2 * 2..SR * 2 * 4].iter_mut().for_each(|v| *v *= 0.02);
    s[SR * 2 * 6..SR * 2 * 7 + SR].fill(0.0);
    let m = s.iter().fold(0f32, |m, v| m.max(v.abs()));
    s.iter_mut().for_each(|v| *v *= 0.95 / m);
    write(&k.path("a.mov"), &a, Some(&s), &[]);
    write(&k.path("b.mov"), &b, None, &[]);
    let (ma, mb) = (k.media("a.mov"), k.media("b.mov"));
    let fade = |mut c: Clip| { (c.fade_in, c.fade_out) = (f(20), f(20)); c };
    let frozen = Clip { freeze: true, ..shot(mb, 560, 60, 350) };
    let mut title = Clip { kind: ClipKind::Title, start: f(640), dur: f(60), name: "The End".into(), ..Default::default() };
    title.gen_params.set_json(schemas::title(), "text", &json!("The End"), None).unwrap();
    // cuts, a dip to black between two fades, a freeze that was made, a still colour, a title, a clip over another one, sound that begins late and ends early
    let v1 = vec![shot(ma, 0, 400, 0), fade(shot(mb, 400, 80, 0)), fade(shot(mb, 480, 80, 100)), frozen, solid(620, 20, [0.5, 0.2, 0.1]), title, shot(mb, 700, 50, 200)];
    let v2 = vec![shot(mb, 710, 20, 300)];
    k.timeline(vec![v1, v2], vec![vec![Clip { start: f(50), dur: f(340), ..shot(ma, 0, 1, 0) }]]);
    k.app.call(&Ctx::none(), "subtitle", json!({"op": "add_many", "items": [{"text": "All is well here.", "start": 1.0, "end": 4.0}, {"text": "And here.", "start": 6.0, "end": 8.0}]})).unwrap();
    let o = k.run(json!({"op": "scan"}));
    exactly(&o, &[], 0);
    // files: a movie, a sound, a still
    for (n, v) in [("a.mov", json!({"path": k.path("a.mov")})), ("b.mov", json!({"media": format!("media:{mb}")}))] {
        let mut v = v;
        v["op"] = json!("scan");
        let o = k.run(v);
        assert!(o["pass"] == true, "{n}: {o:#}");
    }
    // a timeline of sound alone
    k.timeline(vec![], vec![vec![Clip { dur: f(390), ..shot(ma, 0, 1, 0) }]]);
    exactly(&k.run(json!({"op": "scan"})), &[], 0);
    // a movie of one picture that never moves is meant to be that
    write(&k.path("card.mov"), &vec![scene(13, 1).remove(0); 100], None, &[]);
    exactly(&k.run(json!({"op": "scan", "path": k.path("card.mov")})), &[], 0);
    pn_audio::offline::write_wav(&k.path("s.wav"), SR as u32, 2, 24, &s).unwrap();
    let o = k.run(json!({"op": "scan", "path": k.path("s.wav")}));
    exactly(&o, &[], 0);
}
/// Shots that are too short, in a file: between two cuts to other shots. Not a flash, not a light, not a pan.
#[test]
fn shots_of_a_file() {
    let lum = |v: &[f32]| -> Vec<Look> { v.iter().map(|m| pic(*m)).collect() };
    let told = |v: &[Look]| scan::shots(v, 0, &Limits::default()).iter().map(|f| (f.from, f.to)).collect::<Vec<_>>();
    let run = |m: f32, n: usize| vec![m; n];
    assert_eq!(told(&lum(&[run(0.2, 20), run(0.5, 3), run(0.8, 20)].concat())), [(20, 23)]);
    assert_eq!(told(&lum(&[run(0.2, 20), run(0.5, 5), run(0.8, 20)].concat())), [(20, 25)]);
    assert!(told(&lum(&[run(0.2, 20), run(0.5, 6), run(0.8, 20)].concat())).is_empty());
    assert!(told(&lum(&[run(0.2, 20), run(0.8, 20)].concat())).is_empty());
    // a light that comes up over some frames, steps of a tenth of it
    let ramp: Vec<f32> = (0..20).map(|i| 0.1 + i as f32 * 0.04).collect();
    assert!(told(&lum(&[run(0.1, 10), ramp, run(0.9, 10)].concat())).is_empty());
    // two pictures of it in each of which much moves
    assert!(told(&lum(&(0..30).map(|i| if i % 2 == 0 { 0.3 } else { 0.5 }).collect::<Vec<_>>())).is_empty(), "everything flickers: no shots");
    let f = |rule, a, b| Fault::new(rule, a, b, 0.0, 0.0, String::new());
    assert_eq!(scan::settled(vec![f("short", 20, 22), f("flash", 20, 22)]).iter().map(|x| x.rule).collect::<Vec<_>>(), ["flash"]);
}
/// What lies in timelines inside a timeline is found at the frames where it shows, as far as it shows: media that are not there, a hole, a clip of two frames.
#[test]
fn faults_of_timelines_inside() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("inside");
    write(&k.path("b.mov"), &scene(41, 300), None, &[]);
    write(&k.path("gone.mov"), &scene(42, 60), None, &[]);
    let (mb, mg) = (k.media("b.mov"), k.media("gone.mov"));
    std::fs::remove_file(k.path("gone.mov")).unwrap();
    // inner: b 0..50 ; a hole of 10 ; b 60..100 ; two frames ; b 102..150 ; gone 150..180 ; b 180..240
    let inner = k.timeline(vec![vec![shot(mb, 0, 50, 0), shot(mb, 60, 40, 50), shot(mb, 100, 2, 250), shot(mb, 102, 48, 90), shot(mg, 150, 30, 0), shot(mb, 180, 60, 140)]], vec![]);
    let nest = |at: i64, n: i64, from: i64, seq: Id, speed: f64| Clip { kind: ClipKind::Compound, sequence: seq, start: f(at), dur: f(n), src_in: f(from), speed, ..Default::default() };
    k.timeline(vec![vec![nest(0, 240, 0, inner, 1.0)]], vec![]);
    let want = [("gap", 50, 10), ("short", 100, 2), ("offline", 150, 30)];
    let o = k.run(json!({"op": "scan"}));
    exactly(&o, &want, 0);
    assert!(o["faults"].as_array().unwrap().iter().all(|x| x["text"].as_str().unwrap().contains("inside 'Q'")), "{o:#}");
    // only a part of it shows, later, and twice as fast
    k.timeline(vec![vec![solid(0, 20, [0.4; 3]), nest(20, 60, 80, inner, 1.0)]], vec![]);
    exactly(&k.run(json!({"op": "scan"})), &[("short", 40, 2)], 0);
    k.timeline(vec![vec![nest(0, 120, 0, inner, 2.0)]], vec![]);
    let o = k.run(json!({"op": "scan", "rules": ["gap", "short", "offline"]}));
    exactly(&o, &[("gap", 25, 5), ("short", 50, 1), ("offline", 75, 15)], 1);
    // two deep
    let mid = k.timeline(vec![vec![solid(0, 10, [0.3; 3]), nest(10, 240, 0, inner, 1.0)]], vec![]);
    k.timeline(vec![vec![nest(0, 250, 0, mid, 1.0)]], vec![]);
    exactly(&k.run(json!({"op": "scan"})), &want.map(|(r, a, n)| (r, a + 10, n)), 0);
    // two deep, and only a part of the middle one shows: what lies behind it is not there
    k.timeline(vec![vec![nest(0, 100, 0, mid, 1.0), solid(100, 150, [0.4; 3])]], vec![]);
    exactly(&k.run(json!({"op": "scan"})), &[("gap", 60, 10)], 0);
    // what is off is not looked at
    k.timeline(vec![vec![Clip { enabled: false, ..nest(0, 240, 0, inner, 1.0) }, ], vec![solid(0, 240, [0.5; 3])]], vec![]);
    exactly(&k.run(json!({"op": "scan"})), &[], 0);
}
/// Subtitles inside a file are held against the rules of their language, like those of a timeline.
#[test]
fn subtitles_of_a_file() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("words");
    write(&k.path("a.mov"), &scene(51, 250), None, &[]);
    let make = |n: &str, srt: &str| -> Value {
        std::fs::write(k.path("a.srt"), srt).unwrap();
        let (a, s, o) = (k.path("a.mov").to_string_lossy().to_string(), k.path("a.srt").to_string_lossy().to_string(), k.path(n).to_string_lossy().to_string());
        assert!(ffmpeg(&["-i", &a, "-i", &s, "-map", "0:v", "-map", "1", "-c:v", "copy", "-c:s", "mov_text", "-metadata:s:s:0", "language=eng", &o]));
        k.run(json!({"op": "scan", "path": k.path(n)}))
    };
    let good = "1\n00:00:01,000 --> 00:00:03,500\nAll is well here.\n\n2\n00:00:05,000 --> 00:00:07,000\nAnd here.\n";
    exactly(&make("good.mp4", good), &[], 0);
    let bad = "1\n00:00:01,000 --> 00:00:03,500\nAll is well here.\n\n2\n00:00:05,000 --> 00:00:05,800\nThis is far too much to be read in the time that it is there for anybody at all\n";
    let o = make("bad.mp4", bad);
    let v = told(&o);
    assert!(!v.is_empty() && v.iter().all(|x| x.0 == "captions" && (x.1 - 125).abs() <= 1), "{v:?}");
    assert!(o["faults"][0]["text"].as_str().unwrap().starts_with("subtitles 1 en"), "{o:#}");
}
const BLACK: [&str; 1] = ["tone"];
/// Many programmes without a fault, with everything that the application can do to a picture: of the frames that are looked at at most two in a hundred are
/// told, and of the rules only those that are about what an effect is for.
#[test]
fn false_positives_are_counted() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("many");
    for s in 0..4 {
        write(&k.path(&format!("{s}.mov")), &scene(60 + s, 300), None, &[]);
    }
    let m: Vec<Id> = (0..4).map(|s| k.media(&format!("{s}.mov"))).collect();
    let (mut looked, mut flagged) = (0i64, vec![]);
    let mut scan = |what: &str| {
        let o = k.run(json!({"op": "scan"}));
        looked += o["looked_at"]["frames"].as_i64().unwrap();
        for f in told(&o) {
            println!("{what}: {f:?}");
            flagged.push((what.to_string(), f));
        }
    };
    // every transition, between two shots
    let cuts: Vec<Clip> = schemas::TRANSITIONS.iter().enumerate().map(|(i, t)| {
        let c = shot(m[i % 4], i as i64 * 30, 30, 30 * (i as i64 / 4));
        if i == 0 { c } else { Clip { head: Some(Transition { kind: t.id.into(), dur: f(10), ..Default::default() }), ..c } }
    }).collect();
    k.timeline(vec![cuts], vec![]);
    scan("transitions");
    // and as short as three frames: what one of them shows for a moment is what it is for
    let quick: Vec<Clip> = schemas::TRANSITIONS.iter().enumerate().map(|(i, t)| {
        let c = shot(m[i % 4], i as i64 * 30, 30, 30 * (i as i64 / 4));
        if i == 0 { c } else { Clip { head: Some(Transition { kind: t.id.into(), dur: f(3), ..Default::default() }), ..c } }
    }).collect();
    k.timeline(vec![quick], vec![]);
    let o = k.run(json!({"op": "scan", "rules": ["flash", "black"]}));
    exactly(&o, &[], 0);
    // every effect, on a shot
    // (an effect that leaves the edges of a picture without any leaves black)
    let fx: Vec<&ParamSchema> = schemas::VIDEO_FX.iter().filter(|e| e.id != "edge_detect").collect();
    for (n, part) in fx.chunks(15).enumerate() {
        let v = part.iter().enumerate().map(|(i, e)| Clip { fx: vec![Effect::new(5000 + i as Id, e.id)], ..shot(m[(i + n) % 4], i as i64 * 25, 25, 50 * (i as i64 / 4) + 10) }).collect();
        k.timeline(vec![v], vec![]);
        scan(&format!("effects {}", part.iter().map(|e| e.id).collect::<Vec<_>>().join(" ")));
    }
    // every generator, over a shot and alone
    // (one that draws on nothing is black by itself)
    let v = schemas::GENERATORS.iter().filter(|g| !BLACK.contains(&g.id)).enumerate().map(|(i, g)| Clip { kind: ClipKind::Generator, generator: g.id.into(), start: f(i as i64 * 20), dur: f(20), ..Default::default() }).collect();
    k.timeline(vec![v], vec![]);
    scan("generators");
    // speeds, backwards, sizes that move, opacity that moves, clips over others
    let mut v = vec![];
    for (i, (speed, reverse)) in [(0.25, false), (0.5, false), (2.0, false), (4.0, true), (1.0, true), (1.37, false)].iter().enumerate() {
        v.push(Clip { speed: *speed, reverse: *reverse, ..shot(m[i % 4], i as i64 * 40, 40, if i < 4 { 0 } else { 180 }) })
    }
    let st = schemas::clip_video();
    let mut moved = shot(m[2], 240, 60, 100);
    moved.video.set_keys(st, "opacity", vec![Keyframe::new(f(0), 0.0), Keyframe::new(f(30), 100.0)]).unwrap();
    v.push(moved);
    let over = (0..6).map(|i| Clip { head: Some(Transition { kind: "cross_dissolve".into(), dur: f(8), align: 0.0, ..Default::default() }), ..shot(m[(i + 1) % 4], i as i64 * 50 + 10, 25, 240 + 26 * (i as i64 / 4)) }).collect();
    k.timeline(vec![v, over], vec![]);
    scan("speeds and layers");
    // cuts as fast as they may be, and a long shot
    let v = (0..40).map(|i| shot(m[i % 3 + 1], i as i64 * 7, 7, i as i64 * 7)).chain([shot(m[0], 280, 250, 10)]).collect();
    k.timeline(vec![v], vec![]);
    scan("fast cuts");
    let bad: i64 = flagged.iter().map(|x| x.1.2).sum();
    println!("{bad} of {looked} frames: {:.2} %", bad as f64 * 100.0 / looked as f64);
    assert!(looked > 3000 && bad * 50 <= looked, "{bad} of {looked}: {flagged:?}");
}
/// A file has the same faults as the recording in a timeline has, found without a timeline.
#[test]
fn seeded_faults_of_a_file() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("file");
    let mut a = scene(21, 400);
    a[40] = flat(230);
    a[41] = flat(230);
    for i in 90..130 {
        a[i] = a[90].clone();
    }
    a[200] = flat(16);
    for x in &mut a[250..260] {
        x[..W * H / 8].fill(255);
    }
    for x in &mut a[395..] {
        *x = flat(16);
    }
    // one that comes again in place of one that is lost, a shot of three frames between two cuts
    a[310] = a[309].clone();
    let lit = |by: i32, v: Vec<Frame>| -> Vec<Frame> { v.into_iter().map(|mut x| { x[..W * H].iter_mut().for_each(|p| *p = (*p as i32 + by).clamp(30, 190) as u8); x }).collect() };
    let (other, third) = (lit(70, scene(23, 400)), lit(-60, scene(27, 400)));
    a[360..363].clone_from_slice(&other[360..363]);
    a[363..395].clone_from_slice(&third[363..395]);
    let mut s = music(5, 16.0);
    s[SR * 2 * 3..SR * 2 * 6].fill(0.0);
    for x in s[SR * 2 * 10..SR * 2 * 12].chunks_mut(2) {
        x[1] = -x[0];
    }
    s[SR * 2 * 14] = 1.2;
    write(&k.path("a.mov"), &a, Some(&s), &[]);
    let o = k.run(json!({"op": "scan", "path": k.path("a.mov")}));
    exactly(&o, &[("flash", 40, 2), ("frozen", 90, 40), ("black", 200, 1), ("levels", 250, 10), ("duplicate", 310, 1), ("short", 360, 3), ("black", 395, 5), ("silence", 75, 75), ("phase", 250, 50), ("clipping", 350, 1)], 6);
    assert!(o["path"].as_str().unwrap().ends_with("a.mov") && o.get("timeline").is_none());
    // more than a part of it can be
    k.timeline(vec![vec![solid(0, 10, [0.5; 3]), solid(25 * 3600 * 7, 10, [0.5; 3])]], vec![]);
    let e = k.call(json!({"op": "scan"})).unwrap_err();
    assert!(e.contains("7.0 hours are too much for one scan"), "{e}");
    exactly(&k.run(json!({"op": "scan", "to": "0.4s"})), &[], 0);
    // a part of it
    let o = k.run(json!({"op": "scan", "path": k.path("a.mov"), "from": "2s", "to": "6s"}));
    exactly(&o, &[("frozen", 90, 40)], 6);
    // a silent one
    write(&k.path("mute.mov"), &scene(22, 50), Some(&vec![0.0; SR * 2 * 2]), &[]);
    exactly(&k.run(json!({"op": "scan", "path": k.path("mute.mov")})), &[("silence", 0, 50)], 1);
    // what is no movie
    std::fs::write(k.path("words.mov"), "no film").unwrap();
    let e = k.call(json!({"op": "scan", "path": k.path("words.mov")})).unwrap_err();
    assert!(e.contains("words.mov"), "{e}");
}
