//! What a hand does to sound (aud-clip-gain, aud-fades, aud-mixer, aud-meters): every assertion fails when the claim is false
//! . Levels are measured in the mix, not read from the parameter that was set.
use pn_audio::{BusMeter, MeterFrame, TrackMeter};
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::f64::consts::{PI, SQRT_2};
use std::path::PathBuf;
use std::sync::Arc;

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
const RATE: f64 = 25.0;
fn rate() -> FrameRate {
    FrameRate::new(25, 1)
}
/// A file of 0.1 in both channels, 20 s.
fn constant(p: &std::path::Path) {
    let n = 48000 * 20u32;
    let mut b = [b"RIFF".as_slice(), &(36 + n * 8).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &3u16.to_le_bytes(), &2u16.to_le_bytes(), &48000u32.to_le_bytes(), &(48000 * 8u32).to_le_bytes(), &8u16.to_le_bytes(), &32u16.to_le_bytes(), b"data", &(n * 8).to_le_bytes()].concat();
    for _ in 0..n * 2 {
        b.extend(0.1f32.to_le_bytes());
    }
    std::fs::write(p, b).unwrap();
}
impl Rig {
    /// A1: clips 30, 31, 32 of four seconds each, ten frames apart; A2: clip 40.
    fn new(name: &str, page: Page, w: f32, h: f32) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-proofs-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("c.wav");
        constant(&f);
        let mut p = Project { next_id: 1000, ..Default::default() };
        let d = Time::SECOND * 20;
        let info = MediaInfo { duration: d, audio: vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48000, duration: d, ..Default::default() }], ..Default::default() };
        p.add_media(MediaItem { id: 7, name: "c.wav".into(), path: f.to_string_lossy().into(), info, ..Default::default() });
        let clip = |id: Id, at: i64| Arc::new(Clip { id, media: 7, name: format!("c{id}"), start: rate().from_frame(at), dur: rate().from_frame(100), src_in: Time::SECOND, ..Default::default() });
        let t = |id: Id, v: Vec<ClipRef>| Arc::new(Track { id, kind: TrackKind::Audio, clips: v, ..Default::default() });
        let a = vec![t(20, vec![clip(30, 0), clip(31, 110), clip(32, 220)]), t(21, vec![clip(40, 0)])];
        let q = Sequence { name: "T".into(), width: 1920, height: 1080, rate: rate(), audio: a, ..Default::default() };
        p.active_sequence = p.add_sequence(q);
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(App::new(e)), h, dir, _home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    fn call(&mut self, tool: &str, v: Value) -> Value {
        let x = self.sh.s.app.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        self.settle();
        x
    }
    fn pull(&mut self, p: Vec2, d: Vec2) {
        self.run(&format!("mouse {} {}\nwait 0.05\nmouse {} {}\nwait 0.1\ndown {} {}", p.x - 4.0, p.y - 4.0, p.x, p.y, p.x, p.y));
        for k in [0.25, 0.5, 0.75, 1.0] {
            self.run(&format!("mouse {} {}", p.x + d.x * k, p.y + d.y * k));
        }
        self.run(&format!("up {} {}", p.x + d.x, p.y + d.y));
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn vol(&self, id: Id) -> f32 {
        self.seq().clip(id).unwrap().audio.float(schemas::clip_audio(), "volume", Time::ZERO)
    }
    /// What is heard, both channels, at a frame of the timeline (a thousand samples on from it).
    fn heard(&self, frame: i64) -> [f64; 2] {
        let p = self.sh.s.app.engine.doc.snapshot();
        let mut m = pn_audio::OfflineMix::new(&p, &self.seq(), 48000, self.sh.s.app.engine.sound.assets.clone());
        let mut x = vec![0f32; 4096];
        m.render(rate().from_frame(frame).to_scale(48000), &mut x).unwrap();
        [x[2000] as f64, x[2001] as f64]
    }
    fn db(&self, frame: i64) -> f64 {
        20.0 * (self.heard(frame)[0] / 0.1).abs().max(1e-9).log10()
    }
    #[track_caller]
    fn rect(&self, part: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.contains(part) && !n.visible.is_empty()).unwrap_or_else(|| panic!("no {part} in\n{}", self.h.dump())).rect
    }
    fn value(&self, part: &str) -> String {
        self.h.tree().nodes.iter().find(|n| n.path.contains(part)).unwrap_or_else(|| panic!("no {part} in\n{}", self.h.dump())).value.clone()
    }
    fn choose(&mut self, v: &[Obj]) {
        self.sh.s.sel.set(v.to_vec());
        self.sh.s.sel.lead = v.last().cloned();
        self.sh.s.held = true;
        self.settle();
    }
}
const MIDS: [i64; 3] = [50, 160, 270];
/// What is typed is what is heard, for one clip and for three at once; a pull of several moves every one by the same decibels from where it was.
#[test]
fn gain_by_hand_is_what_is_heard() {
    let mut r = Rig::new("gain", Page::Edit, 1728.0, 1400.0);
    r.call("track", json!({"op": "set", "track": "track:A2", "values": {"muted": true}}));
    r.choose(&[Obj::Clip(30)]);
    for v in ["-7.5", "12", "30", "-60", "0.1"] {
        r.run(&format!("set volume/value {v}"));
        let want: f64 = v.parse().unwrap();
        assert!((r.db(MIDS[0]) - want).abs() < 0.05, "typed {v}: {} dB", r.db(MIDS[0]));
        assert!(r.db(MIDS[1]).abs() < 1e-3, "the others stay");
    }
    for (id, v) in [(30, -3.0), (31, 0.0), (32, 6.0)] {
        r.call("param_set", json!({"target": format!("clip:{id}"), "values": {"volume": v}}));
    }
    r.choose(&[Obj::Clip(30), Obj::Clip(31), Obj::Clip(32)]);
    let before: Vec<f64> = MIDS.iter().map(|f| r.db(*f)).collect();
    let steps = r.sh.s.app.engine.doc.position().0;
    let s = r.rect("volume/slider");
    r.pull(s.center(), vec2(-12.0, 0.0));
    let moved: Vec<f64> = MIDS.iter().zip(&before).map(|(f, b)| r.db(*f) - b).collect();
    assert!(moved[0] < -1.0, "{moved:?}");
    assert!(moved.iter().all(|m| (m - moved[0]).abs() < 0.05), "by the same: {moved:?}");
    assert_eq!(r.sh.s.app.engine.doc.position().0, steps + 1, "one step");
    // one value for all of them
    r.run("set volume/value -9");
    for f in MIDS {
        assert!((r.db(f) + 9.0).abs() < 0.05, "{f}: {}", r.db(f));
    }
}
/// The law of the line (6.8): +12 dB at the top, 0 dB a quarter below, silence at the bottom.
fn height(db: f64) -> f64 {
    const LAW: [(f64, f64); 12] = [(12.0, 1.0), (6.0, 0.875), (0.0, 0.75), (-5.0, 0.64), (-10.0, 0.53), (-15.0, 0.43), (-20.0, 0.34), (-30.0, 0.215), (-40.0, 0.13), (-50.0, 0.07), (-60.0, 0.03), (-70.0, 0.0)];
    let i = LAW.windows(2).position(|w| db <= w[0].0 && db >= w[1].0).unwrap();
    let (a, b) = (LAW[i], LAW[i + 1]);
    b.1 + (a.1 - b.1) * (db - b.0) / (a.0 - b.0)
}
/// The line of a clip stands at the height of its gain and is pulled there, and only there; pulled by so many points it is heard by so many decibels.
#[test]
fn the_gain_line_stands_at_its_level() {
    let mut r = Rig::new("line", Page::Edit, 1728.0, 1117.0);
    r.call("track", json!({"op": "set", "track": "track:A2", "values": {"muted": true}}));
    for v in [-30.0f64, -20.0, -12.0, -6.0, 0.0, 6.0, 10.0] {
        r.call("param_set", json!({"target": "clip:31", "values": {"volume": v}}));
        let c = r.rect("clip.31");
        // (a name strip of 15 points)
        let body = rect(c.x, c.y + 15.0, c.w, c.h - 15.0);
        let y = |db: f64| body.y + (1.0 - height(db)) as f32 * body.h;
        let steps = r.sh.s.app.engine.doc.position().0;
        // (beside the grips of slip and slide in the middle)
        let x = c.x + c.w * 0.3;
        // nine points beside it: something else, not the gain
        for off in [-9.0f32, 9.0] {
            let p = vec2(x, y(v) + off);
            if p.y > body.y + 2.0 && p.y < body.b() - 2.0 {
                r.pull(p, vec2(0.0, 5.0));
                assert_eq!(r.vol(31) as f64, v, "{v}: pulled {off} beside the line");
                while r.sh.s.app.engine.doc.position().0 > steps {
                    r.run("command edit.undo");
                }
            }
        }
        // on it: to the height of another level
        // (nearer than four points 0 dB takes it)
        let to = if v > 0.0 { -8.0 } else { 9.0 };
        r.pull(vec2(x, y(v)), vec2(0.0, y(to) - y(v)));
        assert!((r.db(MIDS[1]) - to).abs() < 0.6, "{v} to {to}: {} dB", r.db(MIDS[1]));
        r.run("command edit.undo");
        assert_eq!(r.vol(31) as f64, v);
    }
}
/// The handles of both fades, for several clips at once: the same length for all of them, and the sound has it.
#[test]
fn fades_are_pulled_at_both_ends() {
    let mut r = Rig::new("fades", Page::Edit, 1728.0, 1117.0);
    r.call("track", json!({"op": "set", "track": "track:A2", "values": {"muted": true}}));
    r.call("param_set", json!({"targets": ["clip:30", "clip:31", "clip:32"], "values": {"fade_in_curve": "linear", "fade_out_curve": "linear"}}));
    r.choose(&[Obj::Clip(30), Obj::Clip(31), Obj::Clip(32)]);
    let ppf = r.rect("clip.31").w / 100.0;
    let frames = |r: &Rig, out: bool| -> Vec<i64> { [30, 31, 32].iter().map(|i| { let q = r.seq(); let c = q.clip(*i).unwrap().clone(); rate().to_frame_round(if out { c.fade_out } else { c.fade_in }) }).collect() };
    for out in [false, true] {
        let c = r.rect("clip.31");
        r.run(&format!("mouse {} {}\nwait 0.1", c.cx(), c.cy()));
        // the ears stand at least ten points inside the edges
        let x = if out { c.r() - 14.0 } else { c.x + 14.0 };
        r.pull(vec2(x, c.y + 18.0), vec2(if out { -1.0 } else { 1.0 } * (25.0 * ppf), 0.0));
        let f = frames(&r, out);
        assert!(f[0] > 15 && f[0] < 40, "out {out}: {f:?}");
        assert!(f.iter().all(|x| *x == f[0]), "all of them: {f:?}");
        // half way through it a linear fade is at a half
        let (start, end) = (110, 210);
        let mid = if out { end - f[0] / 2 } else { start + f[0] / 2 };
        let (a, b) = (r.heard(mid - 1)[0] / 0.1, r.heard(mid)[0] / 0.1);
        let x = |fr: i64| if out { (end - fr) as f64 / f[0] as f64 } else { (fr - start) as f64 / f[0] as f64 } ;
        let late = 1000.0 / 48000.0 * RATE / f[0] as f64 * if out { -1.0 } else { 1.0 };
        assert!((b - (x(mid) + late)).abs() < 0.01 && (a - (x(mid - 1) + late)).abs() < 0.01, "out {out}: {a} {b} at {mid} of {f:?}");
        assert!((r.heard(if out { start + 50 } else { end - 50 })[0] / 0.1 - 1.0).abs() < 1e-5, "unity beside it");
    }
    r.run("command edit.undo");
    assert_eq!(frames(&r, true), [0, 0, 0], "one step");
    assert!(frames(&r, false)[0] > 15);
}
// ------------------------------------------------------------------ mixer
/// The pan knob and the main fader by hand are heard as what they say.
#[test]
fn pan_and_main_fader_by_hand_are_heard() {
    let mut r = Rig::new("mixer", Page::Audio, 2000.0, 1300.0);
    r.call("track", json!({"op": "set", "track": "track:A2", "values": {"muted": true}}));
    for d in [-40.0f32, 25.0, 60.0] {
        let k = r.rect("strip.A1/pan/slider");
        r.pull(k.center(), vec2(0.0, -d));
        let pan = r.seq().audio[0].audio.float(schemas::track_audio(), "pan", Time::ZERO) as f64;
        assert!(pan.abs() > 10.0 && pan.signum() == d.signum() as f64, "{d}: {pan}");
        let t = (pan / 100.0 + 1.0) * PI / 4.0;
        let h = r.heard(50);
        assert!((h[0] / 0.1 - SQRT_2 * t.cos()).abs() < 1e-3 && (h[1] / 0.1 - SQRT_2 * t.sin()).abs() < 1e-3, "{pan}: {h:?}");
        r.run("command edit.undo");
        assert!(r.seq().audio[0].audio.is_default("pan"));
    }
    let f = r.rect("strip.main/volume/slider");
    let before = r.db(50);
    // the cap, at 0 dB
    let y = f.y + 17.0f32.min(f.h * 0.2) + (f.h - 34.0f32.min(f.h * 0.4)) * 0.25;
    r.pull(vec2(f.x + 11.0, y), vec2(0.0, 30.0));
    let v = r.seq().master.float(schemas::track_audio(), "volume", Time::ZERO) as f64;
    assert!(v < -2.0 && v > -30.0, "{v}");
    assert!((r.db(50) - before - v).abs() < 0.05, "{} and {v}", r.db(50) - before);
}
/// Levels on the strips are those that were fed; an over stays on every strip that had it until a meter is clicked, which clears them all (C-39).
#[test]
fn meters_show_and_are_cleared_by_hand() {
    let mut r = Rig::new("meters", Page::Audio, 2000.0, 1300.0);
    let bus = |db: f32| {
        let a = 10f32.powf(db / 20.0);
        BusMeter { peak: [a, a * 0.5], rms: [a * 0.5, a * 0.25], ..Default::default() }
    };
    let feed = |r: &mut Rig, a1: f32, a2: f32, main: f32| {
        r.sh.s.audio.inject = Some(MeterFrame {
            master: bus(main),
            true_peak: [10f32.powf(main / 20.0); 2],
            tracks: vec![TrackMeter { track: 20, bus: bus(a1) }, TrackMeter { track: 21, bus: bus(a2) }],
            ..Default::default()
        });
        r.run("wait 0.1");
    };
    let meter = |r: &Rig, strip: &str| r.value(&format!("strip.{strip}/meter"));
    feed(&mut r, -6.0, -20.0, -3.0);
    for (s, want) in [("A1", "−6.0 −12.0"), ("A2", "−20.0 −26.0"), ("main", "−3.0 −9.0")] {
        assert_eq!(meter(&r, s), format!("{want} dBFS"), "{s}");
    }
    // both tracks and the main output go over
    feed(&mut r, 0.5, 1.0, 2.0);
    feed(&mut r, -50.0, -50.0, -50.0);
    for s in ["A1", "A2", "main"] {
        assert!(meter(&r, s).ends_with("over"), "{s}: {}", meter(&r, s));
    }
    r.run("wait 2");
    let click = |r: &mut Rig, strip: &str| {
        let c = r.rect(&format!("strip.{strip}/meter")).center();
        r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", c.x, c.y));
    };
    let over = |r: &Rig| ["A1", "A2", "main"].map(|s| meter(r, s).ends_with("over"));
    r.run("wait 5");
    assert_eq!(over(&r), [true; 3], "the latch does not wear off");
    for strip in ["A1", "main"] {
        feed(&mut r, 0.5, 1.0, 2.0);
        feed(&mut r, -50.0, -50.0, -50.0);
        assert_eq!(over(&r), [true; 3]);
        click(&mut r, strip);
        assert_eq!(over(&r), [false; 3], "a click on {strip} clears all");
    }
    feed(&mut r, -50.0, 0.2, -50.0);
    assert_eq!(over(&r), [false, true, false], "and comes back with the next one");
}
/// The same of buses: the levels of a strip are those of its bus by its id, an over stays on it, a click on it clears all and one elsewhere clears it.
#[test]
fn meters_of_buses_show_and_are_cleared_by_hand() {
    let mut r = Rig::new("bus-meters", Page::Audio, 2000.0, 1300.0);
    for (name, v) in [("Voices", json!(["A1"])), ("Music", json!(["A2"]))] {
        r.call("audio_bus", json!({"op": "add", "name": name, "sources": v}));
    }
    let ids: Vec<Id> = r.seq().buses.iter().map(|b| b.id).collect();
    let bus = |db: f32| {
        let a = 10f32.powf(db / 20.0);
        BusMeter { peak: [a, a * 0.5], rms: [a * 0.5, a * 0.25], ..Default::default() }
    };
    let feed = |r: &mut Rig, b1: f32, b2: f32, main: f32| {
        r.sh.s.audio.inject = Some(MeterFrame {
            master: bus(main),
            true_peak: [10f32.powf(main / 20.0); 2],
            tracks: vec![TrackMeter { track: 20, bus: bus(-40.0) }, TrackMeter { track: 21, bus: bus(-40.0) }],
            // (the last one first: it goes by the id)
            buses: vec![TrackMeter { track: ids[1], bus: bus(b2) }, TrackMeter { track: ids[0], bus: bus(b1) }],
            ..Default::default()
        });
        r.run("wait 0.1");
    };
    let meter = |r: &Rig, strip: &str| r.value(&format!("strip.{strip}/meter"));
    feed(&mut r, -6.0, -20.0, -3.0);
    for (s, want) in [("B1", "−6.0 −12.0"), ("B2", "−20.0 −26.0"), ("A1", "−40.0 −46.0"), ("main", "−3.0 −9.0")] {
        assert_eq!(meter(&r, s), format!("{want} dBFS"), "{s}");
    }
    let over = |r: &Rig| ["B1", "B2", "A1", "main"].map(|s| meter(r, s).ends_with("over"));
    let click = |r: &mut Rig, strip: &str| {
        let c = r.rect(&format!("strip.{strip}/meter")).center();
        r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", c.x, c.y));
    };
    feed(&mut r, 0.5, -20.0, -3.0);
    feed(&mut r, -50.0, -20.0, -3.0);
    assert_eq!(over(&r), [true, false, false, false]);
    r.run("wait 5");
    assert_eq!(over(&r), [true, false, false, false], "the latch does not wear off");
    for strip in ["B1", "B2", "A1", "main"] {
        feed(&mut r, 0.5, 1.0, 2.0);
        feed(&mut r, -50.0, -50.0, -50.0);
        assert_eq!(over(&r), [true, true, false, true]);
        click(&mut r, strip);
        assert_eq!(over(&r), [false; 4], "a click on {strip} clears all");
    }
    feed(&mut r, -50.0, 0.2, -50.0);
    assert_eq!(over(&r), [false, true, false, false], "and comes back with the next one");
}
/// Value of a curve between two keyframes whose handles are at [x1, y1, x2, y2] of the way from the one to the other, after `x` of the time.
fn curve(e: [f64; 4], x: f64) -> f64 {
    cubic(e[1], e[3], along(e[0], e[2], x))
}
fn cubic(a: f64, b: f64, t: f64) -> f64 {
    3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t
}
/// How far along a curve is, at `x` of its time.
fn along(a: f64, b: f64, x: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let m = 0.5 * (lo + hi);
        *if cubic(a, b, m) < x { &mut lo } else { &mut hi } = m;
    }
    lo
}
/// aud-keyframes: volume and pan, of a clip and of a track: the handles of a curve between two keyframes are pulled by hand in the graph of the Keyframes
/// panel, and what is heard between them is the curve of these handles, at every place, within 0.05 dB.
#[test]
fn handles_of_volume_and_pan_are_pulled_and_heard() {
    for (n, (obj, target, param)) in [(Obj::Clip(30), "clip:30", "volume"), (Obj::Clip(30), "clip:30", "pan"), (Obj::Track(20), "track:20", "volume"), (Obj::Track(20), "track:20", "pan")].into_iter().enumerate() {
        let what = format!("{target} {param}");
        let mut r = Rig::new(&format!("handles{n}"), Page::Audio, 2000.0, 1300.0);
        r.call("track", json!({"op": "set", "track": "track:A2", "values": {"muted": true}}));
        let (v0, v1) = if param == "volume" { (-30.0, 0.0) } else { (-80.0, 60.0) };
        for (f, v) in [(10, v0), (90, v1)] {
            r.call("keyframe", json!({"op": "add", "target": target, "param": param, "at": rate().from_frame(f).secs(), "value": v}));
        }
        r.choose(&[obj]);
        r.run("command panel.keyframes\nwait 0.3");
        let mark = |r: &Rig, f: i64| r.h.tree().nodes.iter().find(|x| x.path.contains("keys/rows/") && x.path.ends_with(&format!("{param}@{f}"))).unwrap_or_else(|| panic!("{what}: no key\n{}", r.h.dump())).path.clone();
        let graph = r.h.tree().nodes.iter().find(|x| x.path.contains("rows/graph.")).unwrap().path.clone();
        r.run(&format!("click {}\ncommand keyframe.easeBoth\nclick {graph}\nwait 0.3", mark(&r, 10)));
        let keys = |r: &Rig| -> Vec<Keyframe> {
            let q = r.seq();
            if target.starts_with("clip") { q.clip(30).unwrap().audio.keys(param).unwrap().to_vec() } else { q.audio[0].audio.keys(param).unwrap().to_vec() }
        };
        let handle = |r: &Rig, k: usize| r.h.tree().nodes.iter().find(|x| x.path.ends_with(&format!("@10.ease{k}"))).unwrap_or_else(|| panic!("{what}: no handle {k}\n{}", r.h.dump())).rect.center();
        let steps = |r: &Rig| r.sh.s.app.engine.doc.history().len();
        // what is heard, as the parameter says it
        let heard = |r: &Rig, f: i64| {
            if param == "volume" { r.db(f) } else { let h = r.heard(f); ((h[1] / h[0]).atan() * 4.0 / PI - 1.0) * 100.0 }
        };
        let check = |r: &Rig, e: [f64; 4]| {
            for f in (0..100).step_by(3) {
                let x = ((f as f64 / RATE + 1000.0 / 48000.0) * RATE - 10.0) / 80.0;
                let want = if x <= 0.0 { v0 } else if x >= 1.0 { v1 } else { v0 + (v1 - v0) * curve(e, x) };
                let want = if param == "volume" { want } else { want.clamp(-100.0, 100.0) };
                let got = heard(r, f);
                assert!((got - want).abs() < 0.05 * if param == "volume" { 1.0 } else { 4.0 }, "{what} {e:?} at {f}: {got}, not {want}");
            }
        };
        assert_eq!((keys(&r)[0].interp, keys(&r)[0].ease), (Interp::Bezier, [0.42, 0.0, 0.58, 1.0]), "{what}");
        check(&r, [0.42, 0.0, 0.58, 1.0]);
        // the first to the right and up, the second to the left
        let n = steps(&r);
        let h = handle(&r, 0);
        r.pull(h, vec2(40.0, -8.0));
        assert_eq!(steps(&r), n + 1, "{what}: one step");
        let one = keys(&r)[0].ease;
        assert!(one[0] > 0.45 && one[1] > 0.02 && one[2..] == [0.58, 1.0], "{what}: {one:?}");
        check(&r, one.map(f64::from));
        let h = handle(&r, 1);
        r.pull(h, vec2(-25.0, 0.0));
        let two = keys(&r)[0].ease;
        assert!(two[..2] == one[..2] && two[2] < 0.57 && two[3] == 1.0 && steps(&r) == n + 2, "{what}: {two:?}");
        check(&r, two.map(f64::from));
        assert_eq!((keys(&r)[0].v[0] as f64, keys(&r)[1].v[0] as f64), (v0, v1), "{what}: the keyframes stay");
        // taken back, it sounds as before
        r.run("command edit.undo\ncommand edit.undo");
        check(&r, [0.42, 0.0, 0.58, 1.0]);
        // free handles, which have values of their own: the second one is pulled far above the keyframe it belongs to
        r.run("command keyframe.spline\nwait 0.1");
        assert_eq!(keys(&r)[0].interp, Interp::Spline, "{what}");
        let free = |r: &Rig, k: usize| r.h.tree().nodes.iter().find(|x| x.path.ends_with(&format!("@10.handle{k}"))).unwrap_or_else(|| panic!("{what}: no handle {k}\n{}", r.h.dump())).rect.center();
        let n = steps(&r);
        let h = free(&r, 1);
        r.pull(h, vec2(-12.0, -30.0));
        let h = free(&r, 0);
        r.pull(h, vec2(10.0, 12.0));
        let k = keys(&r);
        let (h, e) = ([k[0].h[0][0] as f64, k[0].h[1][0] as f64], k[0].ease.map(f64::from));
        assert!(h[0] < -0.5 && h[1] > 1.0 && steps(&r) == n + 2, "{what}: {h:?}");
        for f in (0..100).step_by(3) {
            let x = ((f as f64 / RATE + 1000.0 / 48000.0) * RATE - 10.0) / 80.0;
            // (the values stand on the ends of the arms: in the unit of the parameter, so that it may go beyond both keyframes)
            let want = match x {
                x if x <= 0.0 => v0,
                x if x >= 1.0 => v1,
                x => {
                    let t = along(e[0], e[2], x);
                    let u = 1.0 - t;
                    u * u * u * v0 + 3.0 * u * u * t * (v0 + h[0]) + 3.0 * u * t * t * (v1 + h[1]) + t * t * t * v1
                }
            };
            let want = if param == "volume" { want.max(-100.0) } else { want.clamp(-100.0, 100.0) };
            let got = heard(&r, f);
            assert!((got - want).abs() < 0.05 * if param == "volume" { 1.0 } else { 4.0 }, "{what}, free, {h:?} {e:?} at {f}: {got}, not {want}");
        }
    }
}
