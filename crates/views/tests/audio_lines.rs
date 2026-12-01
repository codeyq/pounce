//! Lines of values in the sound editors by a naive hand (G-20, C-48, C-49): what is drawn as a line is pulled by the line and follows the hand, a
//! click on it is no edit, ⌥-click adds where points exist, Esc takes back, what cannot be pulled says why.
use pn_audio::dsp::eq::response_db;
use pn_audio::strip::eq_bands_at;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::audio::dynamics::{Unit, transfer};
use pn_views::audio::eq;
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_views::strings::register();
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let inner = p.add_sequence(Sequence { id: 900, name: "In".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), ..Default::default() });
        let audio = (0..2)
            .map(|i| {
                let c = Clip { id: 100 + i as Id, kind: ClipKind::Compound, sequence: inner, dur: Time::SECOND * 10, ..Default::default() };
                Arc::new(Track { id: 10 + i as Id, kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() })
            })
            .collect();
        let q = Sequence { name: "Trip".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), audio, ..Default::default() };
        p.active_sequence = p.add_sequence(q);
        let sh = Shell::new(App::new(Engine::with(Document::new(p))));
        let mut h = Headless::new(5200.0, 5000.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, _home };
        r.sh.s.page = Page::Audio;
        r.target(Obj::Track(10));
        r
    }
    /// A rig whose A1 has these values.
    fn with(values: Value) -> Rig {
        let mut r = Rig::new();
        r.call("param_set", json!({"target": "track:A1", "values": values}));
        r.settle();
        r
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    fn target(&mut self, o: Obj) {
        self.sh.s.sel.replace(o);
        self.sh.s.sub.clear();
        self.sh.s.held = true;
        self.h.ui.set_subject("");
        self.settle();
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..3 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    fn hover(&mut self, p: Vec2) {
        self.run(&format!("mouse {} {}\nwait 0.05\nmouse {} {}\nwait 0.1", p.x - 5.0, p.y + 5.0, p.x, p.y));
    }
    /// Press and pull, still held.
    fn carry(&mut self, p: Vec2, d: Vec2, mods: &str) {
        self.hover(p);
        self.run(&format!("mods {mods}\ndown {} {}", p.x, p.y));
        for k in [0.25, 0.5, 0.75, 1.0] {
            self.run(&format!("mouse {} {}", p.x + d.x * k, p.y + d.y * k));
        }
        self.settle();
    }
    fn drop(&mut self, p: Vec2, d: Vec2) {
        self.run(&format!("up {} {}\nmods", p.x + d.x, p.y + d.y));
        self.settle();
    }
    fn pull(&mut self, p: Vec2, d: Vec2, mods: &str) {
        self.carry(p, d, mods);
        self.drop(p, d);
    }
    fn click(&mut self, p: Vec2, mods: &str) {
        self.hover(p);
        self.run(&format!("mods {mods}\ndown {0} {1}\nup {0} {1}\nmods", p.x, p.y));
        self.settle();
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn at(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn steps(&self) -> Vec<String> {
        self.sh.s.app.engine.doc.history().into_iter().map(|e| e.label).collect()
    }
    fn undo(&mut self) {
        self.run("command edit.undo");
        self.settle();
    }
    #[track_caller]
    fn rect(&self, part: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.contains(part) && !n.visible.is_empty()).unwrap_or_else(|| panic!("no {part} in\n{}", self.h.dump())).rect
    }
    fn plate(&self) -> String {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("drag.words")).map(|n| n.label.clone()).unwrap_or_default()
    }
    fn hint(&self) -> String {
        self.h.ui.said().map(|s| s.0.to_string()).unwrap_or_else(|| self.h.ui.hint().to_string())
    }
    fn v(&self, id: &str) -> f32 {
        self.p().active().unwrap().audio[0].audio.float(schemas::track_audio(), id, Time::ZERO)
    }
    fn set_of(&self) -> ParamSet {
        self.p().active().unwrap().audio[0].audio.clone()
    }
    fn db(&self, f: f32) -> f32 {
        response_db(&eq_bands_at(&self.set_of(), Time::ZERO).0, f as f64, 48000.0) as f32
    }
    /// Place of the response at a frequency.
    fn on_eq(&self, f: f32) -> Vec2 {
        let r = self.rect("strip/eq/response");
        vec2(eq::x_of(r, f), eq::y_of(r, self.db(f)))
    }
    /// The gesture is one step, gives what `check` asks, is taken back by Esc while it lasts and by one undo after it.
    #[track_caller]
    fn gesture(&mut self, name: &str, p: Vec2, d: Vec2, mods: &str, check: impl Fn(&Rig)) {
        let (before, n) = (self.p(), self.at());
        self.carry(p, d, mods);
        assert!(*self.p() != *before, "{name}: nothing moved while held; {:?}", self.hint());
        check(self);
        self.run("key escape");
        self.drop(p, d);
        assert!(*self.p() == *before && self.at() == n, "{name}: Esc takes it back {:?}", self.steps());
        self.pull(p, d, mods);
        check(self);
        assert_eq!(self.at(), n + 1, "{name}: one step {:?}", self.steps());
        self.undo();
        assert!(*self.p() == *before, "{name}: undo takes it back");
    }
    /// Nothing happens, and the reason is said where the hand is.
    #[track_caller]
    fn refused(&mut self, name: &str, p: Vec2, d: Vec2, why: &str) {
        let (before, n) = (self.p(), self.at());
        self.hover(p);
        assert!(self.hint().contains(why), "{name}: hint {:?}", self.hint());
        self.carry(p, d, "");
        assert!(self.plate().contains(why), "{name}: plate {:?}", self.plate());
        self.drop(p, d);
        assert!(*self.p() == *before && self.at() == n, "{name}: nothing changes {:?}", self.steps());
    }
    #[track_caller]
    fn no_edit(&mut self, name: &str, p: Vec2, subject: &str) {
        let (before, n) = (self.p(), self.at());
        self.click(p, "");
        assert!(*self.p() == *before && self.at() == n, "{name}: a click is no edit {:?}", self.steps());
        assert_eq!(self.h.ui.subject(), subject, "{name}");
        assert!(self.sh.s.sel.contains(&Obj::Track(10)), "{name}: the track stays chosen");
    }
}
// ------------------------------------------------------------------ equaliser
/// The line between bands is pulled: the nearest band that does nothing comes out of it, at the frequency of the press, and the line is where the
/// hand is. The others stay.
#[test]
fn a_band_comes_out_of_the_line() {
    let mut r = Rig::with(json!({"eq_on": true}));
    let h = r.rect("strip/eq/response").h;
    let p = r.on_eq(900.0);
    r.gesture("up", p, vec2(0.0, -40.0), "", |r| {
        assert_eq!(r.v("eq3_type"), 3.0);
        assert!((r.v("eq3_freq") - 900.0).abs() < 8.0, "{}", r.v("eq3_freq"));
        let want = 40.0 / h * 36.0;
        assert!((r.v("eq3_gain") - want).abs() < 0.1, "{} {want}", r.v("eq3_gain"));
        assert!((r.db(900.0) - want).abs() < 0.15, "the line is where the hand is: {} {want}", r.db(900.0));
        for k in ["eq1_freq", "eq2_gain", "eq4_freq", "eq4_gain", "eq5_gain", "eq6_freq"] {
            assert!(r.set_of().is_default(k), "{k} is not touched");
        }
        assert!(r.sh.s.sub.contains(&Obj::Point("track:A1.eq".into(), 2)), "what is pulled is chosen");
    });
    // the plate says what
    r.carry(p, vec2(30.0, 24.0), "");
    assert!(r.plate().starts_with("Band 3") && r.plate().contains("dB"), "{}", r.plate());
    assert!(r.v("eq3_freq") > 1000.0 && r.v("eq3_gain") < -2.0, "it is carried on both axes");
    r.run("key escape");
    r.drop(p, vec2(30.0, 24.0));
    assert!(r.sh.s.sub.is_empty(), "Esc: what was chosen before");
    // steps: third octaves and 3 dB (⌘ after the press, as on every curve: before it, it is the rubber band that toggles)
    r.hover(p);
    r.run(&format!("down {0} {1}\nmods cmd\nmouse {2} {3}\nmouse {4} {5}", p.x, p.y, p.x + 2.0, p.y - 20.0, p.x + 4.0, p.y - 40.0));
    r.drop(p, vec2(4.0, -40.0));
    assert_eq!((r.v("eq3_freq"), r.v("eq3_gain") % 3.0), (1000.0, 0.0), "{} {}", r.v("eq3_freq"), r.v("eq3_gain"));
}
/// A point somebody made is not taken for the next one; with all six in use the nearest moves as if it had been grabbed, and says so before.
#[test]
fn bands_are_taken_in_turn_and_then_the_nearest_moves() {
    let mut r = Rig::with(json!({"eq_on": true, "eq1_type": "off", "eq6_type": "off"}));
    let h = r.rect("strip/eq/response").h;
    let mut places = vec![];
    for (k, f) in [(0, 200.0f32), (1, 600.0), (2, 1500.0), (3, 3500.0), (4, 60.0), (5, 12000.0)] {
        let p = r.on_eq(f);
        r.hover(p);
        assert!(r.hint().contains("to pull band"), "{k}: {}", r.hint());
        r.pull(p, vec2(0.0, if k % 2 == 0 { -14.0 } else { 14.0 }), "");
        places.push(f);
        let b = eq_bands_at(&r.set_of(), Time::ZERO).0;
        for f in &places {
            assert!(b.iter().any(|b| (b.freq / f).log2().abs() < 0.05 && b.gain.abs() > 1.0), "{k}: {f} stays: {b:?}");
        }
        assert_eq!(b.iter().filter(|b| b.gain.abs() > 0.5).count(), k + 1, "{b:?}");
    }
    let b = eq_bands_at(&r.set_of(), Time::ZERO).0;
    let near = b.iter().position(|b| (b.freq / 1500.0).log2().abs() < 0.05).unwrap();
    let p = r.on_eq(1900.0);
    r.hover(p);
    assert!(r.hint().contains(&format!("move band {}: all six are in use", near + 1)), "{}", r.hint());
    r.gesture("nearest", p, vec2(0.0, -20.0), "", |r| {
        let a = eq_bands_at(&r.set_of(), Time::ZERO).0;
        assert_eq!(a[near].freq, b[near].freq);
        assert!((a[near].gain - b[near].gain - 20.0 / h * 36.0).abs() < 0.1, "{a:?}");
        assert!((0..6).filter(|i| *i != near).all(|i| (a[i].freq, a[i].gain) == (b[i].freq, b[i].gain)));
    });
    // and no new one is made
    let (before, n) = (r.p(), r.at());
    r.click(r.on_eq(1900.0), "alt");
    assert!(*r.p() == *before && r.at() == n);
    assert_eq!(r.hint(), "All six bands are in use");
    let p = r.on_eq(1900.0);
    r.carry(p, vec2(0.0, -30.0), "alt");
    assert_eq!(r.plate(), "All six bands are in use");
    r.drop(p, vec2(0.0, -30.0));
    assert!(*r.p() == *before && r.at() == n, "⌥ makes a new one and moves none");
}
/// A click on the line is no edit and makes the equaliser the subject; ⌥-click sets a band: on the line without changing it, beside it so that the
/// line comes to the pointer.
#[test]
fn clicks_on_the_response() {
    let mut r = Rig::with(json!({"eq_on": true}));
    r.no_edit("line", r.on_eq(900.0), "track:A1.eq");
    // nothing where there is nothing
    let p = r.on_eq(900.0) + vec2(0.0, 40.0);
    let (before, n) = (r.p(), r.at());
    r.click(p, "");
    assert!(*r.p() == *before && r.at() == n && r.sh.s.sel.contains(&Obj::Track(10)));
    r.click(r.on_eq(900.0), "alt");
    assert_eq!(r.at(), n + 1, "{:?}", r.steps());
    assert!((r.v("eq3_freq") - 900.0).abs() < 8.0 && r.v("eq3_gain") == 0.0 && r.v("eq3_type") == 3.0);
    assert!(r.db(900.0).abs() < 0.05, "the line is where it was");
    // a second one takes another band, although the first does nothing yet
    let rr = r.rect("strip/eq/response");
    let at = vec2(eq::x_of(rr, 1400.0), eq::y_of(rr, 7.0));
    r.click(at, "alt");
    assert!((r.v("eq3_freq") - 900.0).abs() < 8.0, "the first stays: {}", r.v("eq3_freq"));
    assert!((r.v("eq4_freq") - 1400.0).abs() < 12.0 && (r.db(1400.0) - 7.0).abs() < 0.3, "{} {}", r.v("eq4_freq"), r.db(1400.0));
    assert!(r.sh.s.sub.contains(&Obj::Point("track:A1.eq".into(), 3)));
    // a rubber band from empty space chooses bands and edits nothing
    let (before, n) = (r.p(), r.at());
    let a = vec2(eq::x_of(rr, 700.0), eq::y_of(rr, 14.0));
    let b = vec2(eq::x_of(rr, 2000.0), eq::y_of(rr, -6.0));
    r.pull(a, b - a, "");
    assert!(*r.p() == *before && r.at() == n);
    assert_eq!(r.sh.s.sub.len(), 2, "{:?}", r.sh.s.sub.to_vec());
}
/// Switched off it is switched on by the pull, in the same step, with one message that names the equaliser and not the band.
#[test]
fn a_pull_wakes_what_is_off() {
    for (off, p) in [
        ("eq_on", (|r: &Rig| (r.on_eq(900.0), vec2(0.0, -30.0))) as fn(&Rig) -> (Vec2, Vec2)),
        ("comp_on", |r| (r.on_curve(Unit::Compressor, -6.0), vec2(0.0, 20.0))),
        ("gate_on", |r| (r.upright("gate", "gate_threshold"), vec2(-15.0, 0.0))),
        ("lim_on", |r| (r.on_curve(Unit::Limiter, -30.0).with_y(r, "limiter", "lim_ceiling"), vec2(0.0, 20.0))),
        ("duck_on", |r| (r.duck_line(), vec2(0.0, -15.0))),
    ] {
        let mut r = Rig::new();
        let (at, d) = p(&r);
        let before = r.p();
        let n = r.sh.s.notices.len();
        r.pull(at, d, "");
        assert!(r.v(off) > 0.5, "{off}: {:?}", r.steps());
        let said: Vec<String> = r.sh.s.notices[n..].iter().map(|x| x.text.clone()).collect();
        assert!(said.len() == 1 && said[0].ends_with(" is on now, so that you can hear the change") && !said[0].contains("Band"), "{off}: {said:?}");
        r.undo();
        assert!(*r.p() == *before, "{off}: one step takes both back");
    }
}
/// The equaliser of a clip on a locked track: the hint and the plate say why.
#[test]
fn a_locked_track_says_so() {
    let mut r = Rig::new();
    r.call("fx", json!({"op": "add", "target": "clip:100", "type": "eq"}));
    r.call("track", json!({"op": "set", "track": "track:A1", "values": {"locked": true}}));
    r.target(Obj::Clip(100));
    let q = r.rect("eq/response");
    r.refused("locked", vec2(eq::x_of(q, 900.0), eq::y_of(q, 0.0)), vec2(0.0, -30.0), "Track A1 is locked");
    let (before, n) = (r.p(), r.at());
    r.click(vec2(eq::x_of(q, 900.0), eq::y_of(q, 0.0)), "alt");
    assert!(*r.p() == *before && r.at() == n);
    assert!(r.hint().contains("Track A1 is locked"), "{}", r.hint());
    let p = vec2(eq::x_of(q, 900.0), eq::y_of(q, 0.0));
    r.click(p, "");
    let f = r.p().active().unwrap().audio[0].clips[0].afx[0].id;
    assert!(r.sh.s.sub.iter().any(|o| matches!(o, Obj::Fx(_, i) if *i == f)), "a click makes the effect the subject: {:?}", r.sh.s.sub.to_vec());
    // open it and it is pulled
    r.call("track", json!({"op": "set", "track": "track:A1", "values": {"locked": false}}));
    r.settle();
    let n = r.at();
    let q = r.rect("eq/response");
    r.pull(vec2(eq::x_of(q, 900.0), eq::y_of(q, 0.0)), vec2(0.0, -30.0), "");
    assert_eq!(r.at(), n + 1, "{:?}", r.steps());
}
// ------------------------------------------------------------------ dynamics
trait Onto {
    fn with_y(self, r: &Rig, group: &str, param: &str) -> Vec2;
}
impl Onto for Vec2 {
    /// The same place at the height of a level.
    fn with_y(self, r: &Rig, group: &str, param: &str) -> Vec2 {
        let g = r.graph(group);
        vec2(self.x, g.b() - (r.v(param) + 60.0) / 60.0 * g.h)
    }
}
impl Rig {
    fn graph(&self, group: &str) -> Rect {
        self.rect(&format!("dynamics.{group}/transfer"))
    }
    fn level(&self, u: Unit, x: f32) -> f32 {
        let s = self.set_of();
        transfer(u, x, &|k| s.float(schemas::track_audio(), k, Time::ZERO))
    }
    /// dB of the scale: what a gate leaves over lies far below.
    fn span(group: &str) -> f32 {
        if group == "gate" { 90.0 } else { 60.0 }
    }
    fn on_curve(&self, u: Unit, x: f32) -> Vec2 {
        let g = self.graph(u.group());
        let n = Rig::span(u.group());
        let k = |v: f32| (v.clamp(-n, 0.0) + n) / n;
        vec2(g.x + k(x) * g.w, g.b() - k(self.level(u, x)) * g.h)
    }
    /// On the dashed line of a threshold, a third from the top.
    fn upright(&self, group: &str, param: &str) -> Vec2 {
        let (g, n) = (self.graph(group), Rig::span(group));
        vec2(g.x + (self.v(param) + n) / n * g.w, g.y + g.h * 0.3)
    }
    fn duck_line(&self) -> Vec2 {
        let g = self.rect("strip/ducking");
        let top = self.v("duck_amount").max(12.0);
        vec2(g.x + g.w * 0.4, g.y + 4.0 + self.v("duck_amount") / top * (g.h - 8.0))
    }
}
/// Above the threshold the ratio, below it the make-up gain, at the bend and on the dashed line the threshold; the line follows the hand.
#[test]
fn the_curve_of_the_compressor() {
    let mut r = Rig::with(json!({"comp_on": true}));
    let g = r.graph("compressor");
    let per = 60.0 / g.h;
    let same = |r: &Rig, but: &str| {
        for k in ["comp_threshold", "comp_ratio", "comp_knee", "comp_makeup", "comp_mix"] {
            assert!(k == but || r.set_of().is_default(k), "{k}");
        }
    };
    let y = r.level(Unit::Compressor, -6.0);
    r.gesture("above, down", r.on_curve(Unit::Compressor, -6.0), vec2(0.0, 8.0), "", |r| {
        assert!((r.level(Unit::Compressor, -6.0) - (y - 8.0 * per)).abs() < 0.15, "{} {}", r.level(Unit::Compressor, -6.0), y - 8.0 * per);
        assert!(r.v("comp_ratio") > 3.5);
        same(r, "comp_ratio");
    });
    r.gesture("above, up", r.on_curve(Unit::Compressor, -6.0), vec2(10.0, -10.0), "", |r| {
        assert!((r.level(Unit::Compressor, -6.0) - (y + 10.0 * per)).abs() < 0.15);
        same(r, "comp_ratio");
    });
    // never past a straight line
    r.pull(r.on_curve(Unit::Compressor, -6.0), vec2(0.0, -120.0), "");
    assert_eq!(r.v("comp_ratio"), 1.0);
    r.undo();
    let y = r.level(Unit::Compressor, -45.0);
    r.gesture("below", r.on_curve(Unit::Compressor, -45.0), vec2(0.0, -16.0), "", |r| {
        assert!((r.level(Unit::Compressor, -45.0) - (y + 16.0 * per)).abs() < 0.1);
        same(r, "comp_makeup");
    });
    r.gesture("the dashed line", r.upright("compressor", "comp_threshold"), vec2(-30.0, 4.0), "", |r| {
        assert!((r.v("comp_threshold") - (-18.0 - 30.0 * 60.0 / g.w)).abs() < 0.1, "{}", r.v("comp_threshold"));
        same(r, "comp_threshold");
    });
    r.gesture("the bend", r.on_curve(Unit::Compressor, -18.0), vec2(-40.0 * g.w / g.h, 40.0), "", |r| {
        assert!((r.v("comp_threshold") - (-18.0 - 40.0 * per)).abs() < 0.3, "it lies where the hand is: {}", r.v("comp_threshold"));
        same(r, "comp_threshold");
    });
    r.no_edit("above", r.on_curve(Unit::Compressor, -6.0), "track:A1.comp_ratio");
    r.no_edit("below", r.on_curve(Unit::Compressor, -45.0), "track:A1.comp_makeup");
    r.no_edit("bend", r.on_curve(Unit::Compressor, -18.0), "track:A1.comp_threshold");
    // no points: ⌥-click sets none
    let (before, n) = (r.p(), r.at());
    r.click(r.on_curve(Unit::Compressor, -6.0), "alt");
    assert!(*r.p() == *before && r.at() == n);
    // careful is a tenth, steps are whole
    r.pull(r.on_curve(Unit::Compressor, -45.0), vec2(0.0, -20.0), "shift");
    let m = r.v("comp_makeup");
    assert!(m > 0.2 && m < 20.0 * per * 0.2, "{m}");
    r.undo();
    r.pull(r.on_curve(Unit::Compressor, -45.0), vec2(0.0, -20.0), "cmd");
    assert_eq!((r.v("comp_makeup") % 3.0, r.v("comp_makeup") > 0.0), (0.0, true));
    r.undo();
    r.call("param_set", json!({"target": "track:A1", "values": {"comp_mix": 0}}));
    r.settle();
    r.refused("no mix", r.on_curve(Unit::Compressor, -6.0), vec2(0.0, 20.0), "Mix is 0 %");
    // beside all lines nothing is there
    r.call("param_set", json!({"target": "track:A1", "values": {"comp_mix": 100}}));
    r.settle();
    let (before, n) = (r.p(), r.at());
    r.pull(vec2(g.x + g.w * 0.3, g.y + g.h * 0.2), vec2(0.0, 30.0), "");
    assert!(*r.p() == *before && r.at() == n && r.sh.s.sel.contains(&Obj::Track(10)));
}
/// The scale goes down to −90 dB: at its defaults the lower part is seen and follows the hand from the first point.
#[test]
fn the_curve_of_the_gate() {
    for (th, range, x) in [(-45.0, 24.0, -57.0), (-20.0, 24.0, -26.0), (-20.0, 60.0, -24.0)] {
        let mut r = Rig::with(json!({"gate_on": true, "gate_threshold": th, "gate_range": range}));
        let name = format!("{th} {range}");
        let g = r.graph("gate");
        let per = 90.0 / g.h;
        let y = r.level(Unit::Gate, x);
        for d in [-4.0f32, -20.0, 12.0] {
            if y - d * per < -90.0 {
                continue;
            }
            r.gesture(&format!("{name}: the lower part by {d}"), r.on_curve(Unit::Gate, x), vec2(0.0, d), "", |r| {
                assert!((r.level(Unit::Gate, x) - (y - d * per)).abs() < 0.1, "{name} {d}: {}", r.v("gate_range"));
                assert_eq!(r.v("gate_threshold"), th);
            });
        }
        let floor = vec2(g.x + g.w * 0.06, g.b() - (90.0 + th - range) / 90.0 * g.h);
        let want = range + 15.0 * per;
        r.gesture(&format!("{name}: the floor"), floor, vec2(0.0, 15.0), "", |r| assert!((r.v("gate_range") - want).abs() < 0.1, "{}", r.v("gate_range")));
        r.gesture(&format!("{name}: the step"), r.upright("gate", "gate_threshold"), vec2(25.0, 0.0), "", |r| {
            assert!((r.v("gate_threshold") - (th + 25.0 * 90.0 / g.w)).abs() < 0.1, "{}", r.v("gate_threshold"));
            assert_eq!(r.v("gate_range"), range);
        });
        r.refused("above", r.on_curve(Unit::Gate, -8.0), vec2(0.0, 25.0), "Above the threshold the gate changes nothing");
        r.no_edit("floor", floor, "track:A1.gate_range");
        // a threshold of −80 is a number, not silence
        if th == -45.0 {
            let p = r.upright("gate", "gate_threshold");
            r.carry(p, vec2(-35.0 / 90.0 * g.w, 0.0), "");
            assert!(r.plate().contains("−80") && !r.plate().contains('∞'), "{}", r.plate());
            r.run("key escape");
            r.drop(p, vec2(-35.0 / 90.0 * g.w, 0.0));
        }
        // the handles stand on the lines and move with the pointer
        let h = r.rect("dynamics.gate/gate_threshold").center();
        r.gesture(&format!("{name}: the handle"), h, vec2(-20.0, 0.0), "", |r| {
            // (what a slider's hand travels before it counts as a drag is no part of it)
            let pts = (th - r.v("gate_threshold")) / (90.0 / g.w);
            assert!((14.0..=20.1).contains(&pts), "{pts}");
        });
    }
}
#[test]
fn the_line_of_the_limiter() {
    let mut r = Rig::with(json!({"lim_on": true, "lim_ceiling": -12}));
    let g = r.graph("limiter");
    let per = 60.0 / g.h;
    for x in [-40.0f32, -5.0] {
        let p = r.on_curve(Unit::Limiter, x).with_y(&r, "limiter", "lim_ceiling");
        r.gesture("the ceiling", p, vec2(0.0, 12.0), "", |r| assert!((r.v("lim_ceiling") - (-12.0 - 12.0 * per)).abs() < 0.1, "{x}: {}", r.v("lim_ceiling")));
    }
    r.refused("below", r.on_curve(Unit::Limiter, -40.0), vec2(0.0, 25.0), "Below the ceiling the limiter changes nothing");
    r.no_edit("ceiling", r.on_curve(Unit::Limiter, -40.0).with_y(&r, "limiter", "lim_ceiling"), "track:A1.lim_ceiling");
    let _ = g;
}
/// The dashed line is the amount; the scale stays while it is pulled.
#[test]
fn the_line_of_ducking() {
    let mut r = Rig::with(json!({"duck_on": true}));
    let g = r.rect("strip/ducking");
    let per = 12.0 / (g.h - 8.0);
    r.gesture("up", r.duck_line(), vec2(0.0, -20.0), "", |r| assert!((r.v("duck_amount") - (12.0 - 20.0 * per)).abs() < 0.1, "{}", r.v("duck_amount")));
    r.gesture("down, out of the graph", r.duck_line(), vec2(0.0, 30.0), "", |r| assert!((r.v("duck_amount") - (12.0 + 30.0 * per)).abs() < 0.1, "{}", r.v("duck_amount")));
    r.no_edit("amount", r.duck_line(), "track:A1.duck_amount");
    // the history is what was measured
    let now = r.h.ui.time();
    let l = r.sh.s.audio.tracks.entry(10).or_default();
    l.ducks.clear();
    l.ducks.extend([(now - 4.0, 6.0), (now + 30.0, 6.0)]);
    r.refused("history", vec2(g.x + g.w * 0.7, g.y + 4.0 + 0.5 * (g.h - 8.0)), vec2(0.0, 14.0), "What ducking did in the last five seconds");
    r.sh.s.audio.tracks.get_mut(&10).unwrap().ducks.clear();
    // a name that only repeats the number of the track is left out
    r.call("track", json!({"op": "set", "track": "track:A2", "values": {"name": "A2"}}));
    r.call("param_set", json!({"target": "track:A1", "values": {"duck_source": "A2"}}));
    r.settle();
    let source = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("strip/ducking")).map(|n| n.value.clone()).unwrap_or_default();
    assert_eq!(source(&r), "A2");
    // a track that is gone is said, and what it was is kept until another is chosen
    r.call("track", json!({"op": "add", "kind": "audio", "index": 0}));
    r.settle();
    assert_eq!(source(&r), "A3 A2", "it is the same track, with its name");
    r.call("track", json!({"op": "remove", "track": "A3"}));
    r.settle();
    assert_eq!(source(&r), pn_ui::i18n::tr("sound.source_gone").text);
    let q = r.sh.s.seq().unwrap();
    assert!(!q.track(10).unwrap().audio.text("duck_source").is_empty());
    // and what else is there: nothing
    let (before, n) = (r.p(), r.at());
    r.pull(vec2(g.x + 30.0, g.cy()), vec2(0.0, 12.0), "");
    assert!(*r.p() == *before && r.at() == n);
}
// ------------------------------------------------------------------ bands
impl Rig {
    fn band(&self, i: usize) -> pn_audio::dsp::eq::Band {
        eq_bands_at(&self.set_of(), Time::ZERO).0[i]
    }
    fn node(&self, i: usize) -> Vec2 {
        self.rect(&format!("strip/eq/band.{}", i + 1)).center()
    }
    fn chosen(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.sh.s.sub.iter().filter_map(|o| if let Obj::Point(_, i) = o { Some(*i) } else { None }).collect();
        v.sort();
        v
    }
}
/// ⌥-drag carries a copy into a free band and leaves the original (G-20, GT-2).
#[test]
fn a_band_is_copied_by_option_drag() {
    use pn_audio::dsp::eq::BandKind;
    let same = |a: pn_audio::dsp::eq::Band, b: pn_audio::dsp::eq::Band| (a.kind as u8, a.freq, a.gain, a.q) == (b.kind as u8, b.freq, b.gain, b.q);
    let mut r = Rig::with(json!({"eq_on": true, "eq3_freq": 600, "eq3_gain": 6, "eq3_q": 2}));
    let h = r.rect("strip/eq/response").h;
    let was = r.band(2);
    r.gesture("copy", r.node(2), vec2(40.0, -16.0), "alt", |r| {
        assert!(same(r.band(2), was), "the original stays: {:?}", r.band(2));
        let c = r.band(3);
        assert!(c.kind == BandKind::Bell && c.q == 2.0 && c.freq > 700.0, "{c:?}");
        assert!((c.gain - (6.0 + 16.0 / h * 36.0)).abs() < 0.1, "{c:?}");
        assert_eq!(r.chosen(), [3], "the copy is what is carried");
        let bar = r.h.tree().nodes.iter().find(|n| n.path == "hint" || n.path.ends_with("/hint")).map(|n| n.label.clone()).unwrap_or_default();
        assert_eq!(bar, "Band 4 · A1", "and what is named");
        for k in ["eq1_freq", "eq2_freq", "eq2_type", "eq5_freq", "eq6_freq"] {
            assert!(r.set_of().is_default(k), "{k}");
        }
    });
    // ⌥ let go meanwhile: the original moves, no copy is left
    let p = r.node(2);
    r.carry(p, vec2(40.0, -16.0), "alt");
    r.run(&format!("mods\nmouse {} {}", p.x + 41.0, p.y - 16.0));
    assert!(r.band(2).freq > 700.0 && r.set_of().is_default("eq4_freq") && r.set_of().is_default("eq4_type"), "{:?} {:?}", r.band(2), r.band(3));
    assert_eq!(r.chosen(), [2]);
    let n = r.at();
    r.run("mods alt");
    r.run(&format!("mouse {} {}", p.x + 40.0, p.y - 16.0));
    r.drop(p, vec2(40.0, -16.0));
    assert!(same(r.band(2), was) && r.band(3).freq > 700.0, "and back: {:?}", r.band(3));
    assert!(r.at() <= n + 1);
    r.undo();
    assert!(same(r.band(2), was) && r.set_of().is_default("eq4_freq"), "one step");
    // a cut with its slope
    r.call("param_set", json!({"target": "track:A1", "values": {"eq1_freq": 90, "eq1_gain": 24}}));
    r.settle();
    let cut = r.band(0);
    r.gesture("a cut", r.node(0), vec2(30.0, 0.0), "alt", |r| {
        assert!(same(r.band(0), cut));
        let to = (1..6).find(|i| r.band(*i).kind == BandKind::LowCut).unwrap();
        assert!(r.band(to).freq > 100.0 && eq::slope(r.band(to).gain) == eq::slope(cut.gain), "{:?}", r.band(to));
    });
    // two bands, one free band each
    r.sh.s.sub.set([Obj::Point("track:A1.eq".into(), 0), Obj::Point("track:A1.eq".into(), 2)]);
    r.settle();
    r.gesture("two", r.node(2), vec2(30.0, -10.0), "alt", |r| {
        assert!(same(r.band(0), cut) && same(r.band(2), was));
        assert_eq!(r.chosen().len(), 2);
        assert!(r.chosen().iter().all(|i| ![0, 2].contains(i)), "{:?}", r.chosen());
    });
}
/// With no free band it says so and moves nothing; without ⌥ the original moves.
#[test]
fn no_free_band_no_copy() {
    let mut v = json!({"eq_on": true});
    for (i, f) in [(1, 60), (2, 200), (3, 600), (4, 1500), (5, 4000), (6, 12000)] {
        v[format!("eq{i}_type")] = json!("bell");
        v[format!("eq{i}_freq")] = json!(f);
        v[format!("eq{i}_gain")] = json!(if i % 2 == 0 { 5 } else { -5 });
    }
    let mut r = Rig::with(v);
    let (before, n, p) = (r.p(), r.at(), r.node(2));
    let d = vec2(30.0, -20.0);
    r.carry(p, d, "alt");
    assert_eq!(r.plate(), "All six bands are in use");
    assert!(*r.p() == *before);
    // ⌥ let go: it moves; pressed again: it goes back
    r.run(&format!("mods\nmouse {} {}", p.x + 31.0, p.y - 20.0));
    assert!(r.band(2).freq > 650.0, "{:?}", r.band(2));
    r.run("mods alt");
    r.run(&format!("mouse {} {}", p.x + 30.0, p.y - 20.0));
    assert!(*r.p() == *before, "{:?}", r.band(2));
    r.drop(p, d);
    assert!(*r.p() == *before && r.at() == n, "{:?}", r.steps());
    assert_eq!(r.chosen(), [2]);
}
/// One name per object: header, bottom bar, history, messages, the parameters of a band.
#[test]
fn a_band_has_one_name() {
    let mut r = Rig::with(json!({"eq_on": true}));
    r.run(&format!("down {0} {1}\nup {0} {1}", r.node(2).x, r.node(2).y));
    r.settle();
    assert_eq!(r.chosen(), [2]);
    let bar = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path == "hint" || n.path.ends_with("/hint")).map(|n| n.label.clone()).unwrap_or_default();
    assert_eq!(bar(&r), "Band 3 · A1");
    let crumb = r.h.tree().nodes.iter().any(|n| n.path.contains("header") && n.label == "Band 3" && !n.visible.is_empty());
    assert!(crumb, "{}", r.h.dump());
    assert_eq!(r.sh.s.name(&Obj::Point("track:A1.eq".into(), 2)), "Band 3");
    r.pull(r.node(2), vec2(10.0, -20.0), "");
    assert_eq!(r.steps().last().unwrap(), "Band 3 · A1");
    r.run("command object.enable");
    r.settle();
    assert_eq!(r.steps().last().unwrap(), "Disable · Band 3 · A1");
    r.undo();
    // pulled out of the line
    let p = r.on_eq(5000.0);
    r.pull(p, vec2(0.0, 20.0), "");
    assert!(r.steps().last().unwrap().starts_with("Band ") && r.steps().last().unwrap().ends_with(" · A1"), "{:?}", r.steps());
    // what a keyframe of a fader is called is the same in both places
    r.call("keyframe", json!({"op": "add", "target": "A1", "param": "volume", "at": 1.0, "v": -6}));
    r.sh.s.sub.replace(Obj::Key("track:A1.volume".into(), Time::SECOND));
    r.settle();
    let o = Obj::Key("track:A1.volume".into(), Time::SECOND);
    assert!(bar(&r).starts_with(&pn_views::inspector::header::element(&r.sh.s, &o)), "{}", bar(&r));
}
/// Sections, groups, switches and effects of sound have one name each, in both languages.
#[test]
fn sections_and_groups_have_one_name() {
    pn_views::strings::register();
    let sc = schemas::track_audio();
    for l in [Lang::En, Lang::Zh] {
        set_thread_lang(Some(l));
        for (group, section, switch) in [("eq", "audio.eq", "eq_on"), ("gate", "audio.gate", "gate_on"), ("compressor", "audio.compressor", "comp_on"), ("limiter", "audio.limiter", "lim_on"), ("duck", "audio.ducking", "duck_on")] {
            let name = pn_ui::i18n::tr(section).text;
            assert_eq!(pn_views::params::group_name(group), name);
            assert_eq!(pn_views::params::param_name(sc.def(switch).unwrap()), name, "{switch}");
        }
        assert_eq!(pn_views::params::title_of("track:A1.eq3_freq", None), if l == Lang::En { "Band 3 frequency" } else { "频段 3 频率" });
        assert_eq!(pn_views::objects::schema_name(schemas::audio_fx("eq").unwrap()), pn_ui::i18n::tr("audio.eq").text);
    }
    set_thread_lang(Some(Lang::Zh));
    assert_eq!(pn_views::params::group_name("de_esser"), pn_views::objects::schema_name(schemas::audio_fx("de_esser").unwrap()));
    set_thread_lang(Some(Lang::En));
}
/// The sidechain of gate and compressor by hand (aud-dynamics): its own sound or one of the other tracks, kept by its id; a track that is gone says
/// so; the main output has none. (That every entry of every list is what is set when it is chosen: dropdowns.rs.)
#[test]
fn a_sidechain_is_chosen_from_the_other_tracks() {
    let mut r = Rig::with(json!({"gate_on": true, "comp_on": true}));
    let of = |r: &Rig, k: &str| pn_model::duck::named(&r.sh.s.seq().unwrap().audio[0].audio, k);
    for (k, section) in [("gate_key", "gate"), ("comp_key", "compressor")] {
        let path = r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("{k}/value")) && n.path.contains(section) && !n.visible.is_empty()).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{k}\n{}", r.h.dump()));
        let value = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path == path).unwrap().value.clone();
        assert_eq!(value(&r), "Own sound");
        let c = r.h.tree().nodes.iter().find(|n| n.path == path).unwrap().rect.center();
        r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\nwait 0.2", c.x, c.y));
        let rows: Vec<(String, Vec2)> = r.h.tree().nodes.iter().filter(|n| n.role == pn_ui::prelude::Role::MenuItem && !n.visible.is_empty()).map(|n| (n.label.clone(), n.rect.center())).collect();
        assert_eq!(rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["Own sound", "A2"], "{k}: not its own track");
        let p = rows[1].1;
        r.run(&format!("mouse {0} {1}\nwait 0.2\ndown {0} {1}\nup {0} {1}\nwait 0.1", p.x, p.y));
        r.settle();
        assert_eq!((of(&r, k), value(&r)), (Some(11), "A2".to_string()), "{k}");
        // moved it is the same track, gone it says so
        r.call("track", json!({"op": "remove", "track": "A2"}));
        r.settle();
        assert_eq!((of(&r, k), value(&r)), (Some(11), "The track is gone".to_string()), "{k}");
        r.sh.s.app.engine.doc.undo();
        r.call("param_set", json!({"target": "track:A1", "values": {k: "own"}}));
        r.settle();
        assert_eq!((of(&r, k), value(&r)), (None, "Own sound".to_string()), "{k}");
    }
    r.target(Obj::Bus(0));
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.contains("gate_key") || n.path.contains("comp_key")), "the main output listens to itself");
}
