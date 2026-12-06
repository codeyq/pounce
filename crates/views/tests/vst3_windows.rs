//! VST3 plug-ins in the window of Pounce: the same slots and the same plug-in window as Audio Units. What their windows say is a gesture of this
//! window; the insert menu offers what the scans found, effects by maker and instruments apart, and the scan itself; a blocked one says so in
//! its slot. (What a helper says is put in its place: no helper and no window is opened here.)
use pn_audio::au::control::{Said, Say};
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_ui::widgets::menu::Menu;
use pn_views::{Page, Shell};
use serde_json::json;
use std::sync::Arc;

const FX: Id = 900;
const KIND: &str = "vst3:50A0C001111122223333444400000002";
struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
/// What scans and looks found before: a bundle with an effect and an instrument; the effect was looked at.
fn book(bundle: &std::path::Path, blocked: bool) -> serde_json::Value {
    let class = |cid: &str, name: &str, sub: &str| json!({"cid": cid, "name": name, "vendor": "Pounce tests", "version": "1.0.0", "sub": sub, "bundle": bundle});
    let param = |id: u32, name: &str, min: f32, max: f32, choices: &[&str]| json!({"id": id, "name": name, "unit": "", "min": min, "max": max, "def": 0.0, "value": 0.0, "choices": choices, "toggle": false, "writable": true});
    json!({
        "bundles": {bundle.to_string_lossy(): {"stamp": [1, 1], "classes": [class(&KIND[5..], "Hand", "Fx"), class("50A0C001111122223333444400000006", "Notes", "Instrument|Synth")], "problem": ""}},
        "known": {&KIND[5..]: {"stamp": [1, 1], "known": {"component": {"id": &KIND[5..], "name": "Hand", "maker": "Pounce tests", "version": 0, "v3": false, "sandbox_safe": false},
            "problem": if blocked { "the plug-in crashed (op=look again=true lets it in again)" } else { "" },
            "params": [param(0, "Gain", -60.0, 12.0, &[]), param(1, "Mode", 0.0, 2.0, &["Clean", "Invert", "Left off"])], "bundle": bundle, "keyed": true, "asked": 1}}}
    })
}
/// The folder that stands for those of this Mac.
fn folder() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("pn-vst3-none-{}", std::process::id()))
}
impl Rig {
    fn new(blocked: bool) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        // no folder is looked at: what was found is what the book says
        static NOWHERE: std::sync::Once = std::sync::Once::new();
        // SAFETY: set once, before anything reads it
        NOWHERE.call_once(|| unsafe {
            std::env::set_var("POUNCE_VST3_PATH", folder())
        });
        // (plug-ins are used where the person put them: there)
        let bundle = folder().join("Hand.vst3");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(support_dir().join("vst3-plugins.json"), book(&bundle, blocked).to_string()).unwrap();
        pn_audio::vst3::forget();
        pn_audio::vst3::load_known();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let e = Effect::new(FX, KIND);
        let t = Track { id: 20, kind: TrackKind::Audio, afx: vec![e], ..Default::default() };
        let q = Sequence {
            name: "T".into(),
            width: 1920,
            height: 1080,
            rate: FrameRate::new(25, 1),
            audio: vec![Arc::new(t)],
            ..Default::default()
        };
        p.active_sequence = p.add_sequence(q);
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut r = Rig { sh: Shell::new(App::new(e)), h: Headless::new(1600.0, 1000.0, 1.0), _home };
        r.sh.s.page = Page::Audio;
        r.step();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        sh.s.begin_frame();
        h.step(0.05, &mut |ui: &mut Ui| pn_views::audio::units::frame(&mut sh.s, ui));
    }
    fn say(&mut self, v: &[Say]) {
        self.sh.s.audio.units.inject = v.iter().map(|s| Said { effect: FX, kind: KIND.into(), say: s.clone() }).collect();
        self.step();
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn p(&self, id: &str) -> f32 {
        self.seq().audio[0].afx[0].params.float(schemas::audio_fx(KIND).unwrap(), id, Time::ZERO)
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
}
/// The plug-ins of the tests run one after another: what was found is of the process.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn ids(m: &Menu, out: &mut Vec<(String, String)>) {
    for i in &m.items {
        if let Some(s) = &i.sub {
            ids(s, out)
        } else if !i.id.is_empty() {
            out.push((i.id.clone(), i.text.clone()))
        }
    }
}
#[test]
fn what_is_turned_in_its_window_is_one_step_a_gesture() {
    let _g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    use Say::*;
    let mut r = Rig::new(false);
    r.say(&[Shown(true)]);
    let n = r.steps();
    r.say(&[Begin(0), Value(0, -1.0)]);
    r.say(&[Value(0, -2.0), Value(0, -4.0)]);
    assert_eq!((r.p("p0"), r.steps()), (-4.0, n + 1), "heard while the hand moves");
    r.say(&[Value(0, -6.0), End(0)]);
    r.say(&[Begin(1), Value(1, 2.0), End(1)]);
    assert_eq!((r.p("p0"), r.p("p1"), r.steps()), (-6.0, 2.0, n + 2));
    r.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "history", json!({"op": "undo"})).unwrap();
    assert_eq!(r.p("p1"), 0.0);
    // what is no parameter comes back as the plug-in's settings, one step
    r.say(&[Closed(Some(b"PNV3state".to_vec()))]);
    assert_eq!(r.seq().audio[0].afx[0].params.text("state"), pn_base::base64_encode(b"PNV3state"));
}
#[test]
fn the_insert_menu_offers_what_the_scans_found_and_a_blocked_one_says_so() {
    let _g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let r = Rig::new(false);
    // (a helper is named: plug-ins can be hosted)
    pn_audio::vst3::set_helper("/nonexistent/pounce-vst3-host".into(), &[]);
    let mut v = vec![];
    ids(&pn_views::audio::strip::insert_menu(&[]), &mut v);
    let at = |id: &str| v.iter().position(|x| x.0 == id).unwrap_or_else(|| panic!("{id}: {v:?}"));
    assert!(
        at(&format!("fx:{KIND}")) < at("fx:vst3:50A0C001111122223333444400000006")
            && at("fx:vst3:50A0C001111122223333444400000006") < at("vst3:scan"),
        "{v:?}"
    );
    assert_eq!(v[at(&format!("fx:{KIND}"))].1, "Hand");
    assert_eq!(pn_views::audio::strip::fx_name(&r.seq().audio[0].afx[0]), "Hand");
    drop(r);
    let r = Rig::new(true);
    assert_eq!(pn_views::audio::strip::fx_name(&r.seq().audio[0].afx[0]), "Blocked: it crashed or failed");
}

/// A plug-in with a second input has a row for the track that it hears, as Pounce's own compressor has one; where it cannot hear one that says why.
#[test]
fn a_sidechain_is_chosen_for_a_plug_in() {
    use pn_ui::prelude::ParamSource;
    use pn_views::Obj;
    use pn_views::params::{Params, Table};
    let _g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let r = Rig::new(false);
    r.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "track", json!({"op": "add", "kind": "audio", "name": "Voice"})).unwrap();
    let mut s = r;
    s.step();
    let row = |s: &Rig| {
        let p = Params::table(&s.sh.s, &[Obj::Fx(0, FX)], Table::Main, |_| true).unwrap();
        let i = (0..ParamSource::count(&p)).find(|i| p.def(*i).id == "sidechain").expect("a row for the sidechain");
        let (d, v) = (ParamSource::desc(&p, i), ParamSource::value(&p, i));
        (d.choices.iter().map(|c| (c.key.to_string(), c.text.to_string())).collect::<Vec<_>>(), v.v[0] as usize, v.reason.map(str::to_string))
    };
    let (list, at, why) = row(&s);
    assert!(list.len() >= 2 && list[0].1 == "Own sound" && list.iter().any(|c| c.1 == "A2 Voice") && (at, why) == (0, None), "{list:?}");
    let voice = list.iter().find(|c| c.1 == "A2 Voice").unwrap().0.clone();
    s.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", json!({"target": format!("fx:{FX}"), "values": {"sidechain": voice}})).unwrap();
    s.step();
    let (list, at, _) = row(&s);
    assert_eq!(list[at].1, "A2 Voice");
    // on the main output it has its own sound alone
    s.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", json!({"target": format!("fx:{FX}"), "values": {"sidechain": ""}})).unwrap();
    s.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "fx", json!({"op": "move", "fx": format!("fx:{FX}"), "target": "master"})).unwrap();
    s.step();
    let (_, _, why) = row(&s);
    assert!(why.as_deref().is_some_and(|w| w.contains("tracks and buses")), "{why:?}");
}
