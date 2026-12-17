//! The Inspector and the keyframe editor, driven like a person would: every parameter is there once, can be dragged, typed, reset, keyed and
//! taken back without a trace.
use pn_base::{FrameRate, Id, Time, vec2};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Flags, Headless, Role, Scale, Subject, Ui, rect};
use pn_views::inspector::{self, Inspector, Width};
use pn_views::keyframes::Keyframes;
use pn_views::params::{Params, Table};
use pn_views::{Edge, Obj, Session};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

const R25: FrameRate = FrameRate::new(25, 1);
fn project() -> Project {
    let mut p = Project { next_id: 5000, ..Default::default() };
    let mut m = MediaItem { id: 7, name: "A001".into(), path: "/no/A001.mov".into(), ..Default::default() };
    m.info.video.push(VideoStream { codec: "hevc".into(), width: 3840, height: 2160, bit_depth: 10, chroma: 420, rate: FrameRate::new(25, 1), frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
    m.info.audio.push(AudioStream { codec: "pcm24".into(), sample_rate: 48000, channels: 2, bit_depth: 24, ..Default::default() });
    m.info.duration = Time::SECOND * 40;
    m.info.color_space = "nlog".into();
    m.info.color_reason = "N-Log tag".into();
    m.info.color_confidence = 0.98;
    m.info.meta.insert("camera.model".into(), "NIKON Z f".into());
    p.add_media(m);
    let clip = |id: Id, at: i64, kind: ClipKind| Clip { id, kind, media: if kind == ClipKind::Media { 7 } else { 0 }, name: format!("C{id:03}"), start: Time::SECOND * at, dur: Time::SECOND * 4, ..Default::default() };
    let mut a = clip(11, 1, ClipKind::Media);
    a.link = 5;
    a.fx = schemas::VIDEO_FX.iter().enumerate().map(|(i, s)| Effect::new(100 + i as Id, s.id)).collect();
    let node = |id: Id, kind: NodeType, input: Id| Node { id, kind, inputs: vec![input], ..Default::default() };
    let mut n1 = node(401, NodeType::Corrector, 0);
    n1.windows = vec![Window { id: 450, ..Default::default() }];
    let g = Grade { nodes: vec![n1, node(402, NodeType::Corrector, 401), node(403, NodeType::Transform, 402)], ..Default::default() };
    a.grade = Some(Arc::new(g));
    a.head = Some(Transition { kind: "dip_to_color".into(), ..Default::default() });
    let mut b = clip(12, 5, ClipKind::Media);
    b.fx = vec![Effect::new(333, "gaussian_blur")];
    let mut t = clip(13, 2, ClipKind::Title);
    t.gen_params.set_text("text", "Hello");
    let gens: Vec<Clip> = schemas::GENERATORS.iter().enumerate().map(|(i, s)| Clip { generator: s.id.into(), ..clip(600 + i as Id, 100 + 5 * i as i64, ClipKind::Generator) }).collect();
    let mut s = clip(21, 1, ClipKind::Media);
    s.link = 5;
    s.afx = schemas::AUDIO_FX.iter().enumerate().map(|(i, s)| Effect::new(200 + i as Id, s.id)).collect();
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let mut v2 = vec![t];
    v2.extend(gens);
    let q = Sequence {
        id: 900,
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: FrameRate::new(25, 1),
        video: vec![track(1, TrackKind::Video, vec![a, b]), track(2, TrackKind::Video, v2)],
        audio: vec![track(3, TrackKind::Audio, vec![s])],
        markers: vec![Marker { id: 70, t: Time::SECOND * 2, name: "Look".into(), ..Default::default() }],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    p
}
/// The LUT folders are searched in the background and what is found shows as a row: it would come under the pointer at some moment of a
/// test, if not for `what_is_found_later_moves_nothing` (Q-041).
fn know_luts(s: &Session) {
    s.app.engine.looks.library_now(&s.app.engine.doc.snapshot());
}
struct Rig {
    s: Session,
    h: Headless,
    panel: Inspector,
    keys: Keyframes,
    lanes: bool,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn frame(s: &mut Session, ui: &mut Ui, panel: &mut Inspector, keys: &mut Keyframes, lanes: bool) {
    if ui.cmds.get("clip.stabilize").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    s.sync_subject(ui);
    pn_views::verbs::update(s, ui);
    let r = ui.screen();
    if lanes {
        keys.ui(ui, s, r);
    } else {
        panel.ui(ui, s, r, Width::Narrow);
    }
    for c in ui.drain::<Subject>() {
        s.choose(&c.0);
    }
    inspector::requests(ui, s);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new(w: f32, h: f32) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
        let _home = pn_base::Home::new();
        let s = Session::new(App::new(Engine::with(Document::new(project()))));
        know_luts(&s);
        let mut r = Rig { s, h: Headless::new(w, h, 1.0), panel: Inspector::default(), keys: Keyframes::default(), lanes: false, _home };
        r.s.begin_frame();
        r.s.place_playhead(Time::SECOND * 3, false);
        r.step();
        r
    }
    fn step(&mut self) {
        let Rig { s, h, panel, keys, lanes, .. } = self;
        h.step(1.0 / 60.0, &mut |ui| frame(s, ui, panel, keys, *lanes));
    }
    fn run(&mut self, script: &str) {
        let Rig { s, h, panel, keys, lanes, .. } = self;
        if let Err(e) = h.run(script, &mut |ui| frame(s, ui, panel, keys, *lanes)) {
            panic!("{script}: {e:#}\n{}", h.dump().lines().take(60).collect::<Vec<_>>().join("\n"));
        }
        self.step();
    }
    fn select(&mut self, v: &[Obj]) {
        self.s.sel.set(v.to_vec());
        self.s.sel.lead = v.first().cloned();
        self.s.sub.clear();
        self.s.hold();
        self.step();
    }
    /// Every section open.
    fn open(&mut self) {
        for _ in 0..6 {
            self.step();
            let keys = inspector::grid::known(&mut self.h.ui);
            for k in keys {
                self.h.ui.persist.set_bool(&format!("section/{k}"), true);
            }
        }
        // what is looked for on disk (LUT folders) changes the height of sections once
        for _ in 0..40 {
            let at = |r: &Rig| r.h.tree().nodes.iter().map(|n| n.rect.y).sum::<f32>();
            let was = at(self);
            std::thread::sleep(std::time::Duration::from_millis(40));
            self.step();
            self.step();
            if at(self) == was {
                break;
            }
        }
    }
    /// Addresses of the parameter rows on screen.
    fn rows(&self) -> HashMap<String, usize> {
        let mut m = HashMap::new();
        for n in self.h.tree().nodes.iter().filter(|n| n.reset && n.role == Role::Group && !n.addr.is_empty()) {
            *m.entry(n.addr.clone()).or_default() += 1;
        }
        m
    }
    /// Path of the row of a parameter.
    fn path(&self, addr: &str) -> String {
        let n = self.h.tree().nodes.iter().find(|n| n.reset && n.role == Role::Group && n.addr == addr);
        n.unwrap_or_else(|| panic!("no row {addr}")).path.clone()
    }
    /// A click on the name of a parameter.
    fn name(&mut self, addr: &str) {
        let p = self.path(addr);
        let r = self.h.tree().find(&p).unwrap().rect;
        let (x, y) = (r.x + 40.0, r.y + 12.0);
        self.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    }
    fn bytes(&self) -> String {
        serde_json::to_string(&*self.s.app.engine.doc.snapshot()).unwrap()
    }
    fn clip(&self, i: Id) -> ClipRef {
        self.s.app.engine.doc.snapshot().active().unwrap().clip(i).unwrap().clone()
    }
    fn expect(&mut self, o: &Obj, tables: &[Table]) -> usize {
        self.s.begin_frame();
        let mut n = 0;
        let rows = self.rows();
        for t in tables {
            let Some(p) = Params::table(&self.s, std::slice::from_ref(o), *t, |_| true) else { panic!("{o:?} {t:?}") };
            for i in 0..pn_ui::prelude::ParamSource::count(&p) {
                // the switch of a section is its power control, except in effects, whose groups are not sections
                let switch = !matches!(o, Obj::Fx(..)) && pn_views::params::is_group_switch(p.def(i));
                let got = rows.get(p.addr(i)).copied().unwrap_or(0);
                // (numbers for the renderer are told in a line: how many stamps, how many pixels, how far it is followed, how many places of a photo)
                let told = matches!(o, Obj::Fx(..)) && p.def(i).ty == pn_model::ParamType::Str && ["stamps", "map", "track", "spots"].contains(&p.def(i).id);
                assert_eq!(got, if switch || told { 0 } else { 1 }, "{}: {} rows", p.addr(i), got);
                n += 1;
            }
        }
        n
    }
}
const A: Obj = Obj::Clip(11);

#[test]
fn every_parameter_is_listed_once() {
    let mut r = Rig::new(360.0, 60000.0);
    r.select(&[A]);
    r.open();
    let mut n = r.expect(&A, &[Table::Main]);
    n += r.expect(&Obj::Clip(21), &[Table::Audio]);
    n += r.expect(&Obj::Transition(11, Edge::Head), &[Table::Main, Table::Own]);
    for node in [401, 402, 403] {
        n += r.expect(&Obj::Node(11, node), &[Table::Main]);
    }
    n += r.expect(&Obj::Window(11, 401, 450), &[Table::Main]);
    for i in 0..schemas::VIDEO_FX.len() {
        n += r.expect(&Obj::Fx(11, 100 + i as Id), &[Table::Main]);
    }
    for (i, f) in schemas::AUDIO_FX.iter().enumerate().filter(|f| f.1.id != "eq") {
        let _ = f;
        n += r.expect(&Obj::Fx(21, 200 + i as Id), &[Table::Main]);
    }
    assert!(n > 500, "{n}");
    // titles and every generator
    r.select(&[Obj::Clip(13)]);
    r.open();
    r.expect(&Obj::Clip(13), &[Table::Content, Table::Main]);
    for i in 0..schemas::GENERATORS.len() {
        let o = Obj::Clip(600 + i as Id);
        r.select(std::slice::from_ref(&o));
        r.open();
        r.expect(&o, &[Table::Content]);
    }
    // everything else
    for (o, t) in [
        (Obj::Timeline(900), vec![Table::Own]),
        (Obj::Project, vec![Table::Own]),
        (Obj::Track(1), vec![Table::Own]),
        (Obj::Track(3), vec![Table::Own]),
        (Obj::Marker(70), vec![Table::Own]),
        (Obj::Media(7), vec![Table::Own]),
        (Obj::Transition(11, Edge::Head), vec![Table::Own, Table::Main]),
    ] {
        r.select(std::slice::from_ref(&o));
        r.open();
        r.expect(&o, &t);
    }
}
#[test]
fn every_kind_of_object_has_a_header_and_no_kind_is_empty() {
    let mut r = Rig::new(311.0, 2000.0);
    for o in [A, Obj::Clip(13), Obj::Clip(21), Obj::Timeline(900), Obj::Project, Obj::App, Obj::Track(1), Obj::Track(3), Obj::Bus(0), Obj::Media(7), Obj::Marker(70), Obj::Transition(11, Edge::Head), Obj::Cut(12, Edge::Head), Obj::Job(0), Obj::Preset("fx:glow".into()), Obj::Lut("/x/a.cube".into())] {
        r.select(std::slice::from_ref(&o));
        r.step();
        let t = r.h.tree();
        let head = t.nodes.iter().find(|n| n.path.ends_with("header/target")).unwrap_or_else(|| panic!("{o:?}"));
        assert!(!head.label.is_empty() && !head.value.is_empty(), "{o:?} {head:?}");
        assert!(!t.nodes.iter().any(|n| n.label == "No matches"), "{o:?} has nothing to show");
    }
    // nothing selected, nothing under the playhead
    r.s.sel.clear();
    r.s.sub.clear();
    r.s.held = false;
    r.s.place_playhead(Time::SECOND * 90, false);
    r.step();
    r.step();
    assert!(r.h.dump().contains("No clip under the playhead") || r.h.dump().contains("播放头下没有片段"));
}
#[test]
fn rows_are_typed_dragged_reset_and_taken_back() {
    let mut r = Rig::new(360.0, 60000.0);
    r.select(&[A]);
    r.open();
    r.s.begin_frame();
    let p = Params::table(&r.s, &[A], Table::Main, |_| true).unwrap();
    let list: Vec<(String, f32, f32, f32, pn_ui::prelude::ParamKind, String)> = (0..pn_ui::prelude::ParamSource::count(&p))
        .map(|i| {
            let d = pn_ui::prelude::ParamSource::desc(&p, i);
            (p.addr(i).to_string(), d.smin, d.smax, d.def[0], d.kind, d.comp_names[0].to_string())
        })
        .collect();
    for (addr, lo, hi, def, kind, comp) in list.into_iter().filter(|x| x.4.numeric()) {
        let before = r.bytes();
        let path = r.path(&addr);
        let field = if kind.comps() > 1 { format!("{path}/{comp}") } else { format!("{path}/value") };
        let v = (lo + (hi - lo) * 0.75).round();
        let v = if v == def { (lo + (hi - lo) * 0.25).round() } else { v };
        r.run(&format!("click {field}\nkey cmd+a\ntype {v}\nkey enter"));
        assert_ne!(r.bytes(), before, "{addr} typed");
        // what was typed is what is there
        let shown = r.h.tree().find(&field).unwrap_or_else(|| panic!("{field}")).value.clone();
        let number: String = shown.replace('−', "-").chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect();
        assert!(number.parse::<f32>().is_ok_and(|n| (n - v).abs() < 1e-3), "{addr}: {v} was typed, {shown} is there");
        let o = r.s.app.engine.doc.undo_label().unwrap_or_default();
        assert!(o.contains("C011"), "{addr}: the step is called '{o}'");
        assert!(r.s.app.engine.doc.undo());
        r.step();
        assert_eq!(r.bytes(), before, "{addr}: undo is byte-identical");
        // dragging the number is one step
        let n = r.s.app.engine.doc.history().len();
        let dx = if def >= hi { -24 } else { 24 };
        r.run(&format!("drag {field} {dx} 0 4"));
        assert_ne!(r.bytes(), before, "{addr} dragged");
        assert_eq!(r.s.app.engine.doc.history().len(), n.max(2), "{addr}");
        // the subject's verb resets it
        r.run("command object.reset");
        r.step();
        assert_eq!(r.bytes(), before, "{addr} reset");
        while r.s.app.engine.doc.undo() {}
        r.step();
    }
}
/// (ui-input) A hand that moves by so many points sets that value and no other: numbers go over their range in so many points, whole numbers by one in eight;
/// with Shift a tenth of it; with Command the value lands on the marks of its scale, never between them. (What the threshold takes is none of it.)
#[test]
fn scrubs_are_exact() {
    use pn_ui::core::grammar::{self, DRAG_THRESHOLD, FINE, SCRUB_RANGE};
    use pn_ui::prelude::{ParamKind, ParamSource};
    // (G-39, G-42)
    assert_eq!((DRAG_THRESHOLD, FINE, SCRUB_RANGE), (3.0, 0.1, 400.0));
    let mut r = Rig::new(360.0, 60000.0);
    struct Of {
        addr: String,
        kind: ParamKind,
        scale: Scale,
        range: [f32; 4],
        decimals: u8,
        comp: String,
        steps: grammar::Steps,
        /// A row may show hundredths, or the whole of what is half: what is shown is what is stored by so much.
        k: f32,
    }
    let list_of = |r: &mut Rig, o: &Obj| -> Vec<Of> {
        // (nodes, windows and effects stand under their clip)
        let part = matches!(o, Obj::Node(..) | Obj::Window(..) | Obj::Fx(..));
        r.select(&[if part { A } else { o.clone() }]);
        r.open();
        r.s.begin_frame();
        let Some(p) = Params::table(&r.s, std::slice::from_ref(o), Table::Main, |_| true) else { return vec![] };
        (0..ParamSource::count(&p))
            .map(|i| {
                let d = ParamSource::desc(&p, i);
                Of { addr: p.addr(i).to_string(), kind: d.kind, scale: d.scale, range: [d.smin, d.smax, d.min, d.max], decimals: d.fmt().decimals.max(3), comp: d.comp_names[0].to_string(), steps: d.targets(), k: [100.0, 200.0].into_iter().find(|k| (d.smax / p.def(i).smax - k).abs() < 1e-3).unwrap_or(1.0) }
            })
            .filter(|x| x.kind.numeric() && (x.kind == ParamKind::Int || !matches!(o, Obj::Fx(..))))
            .collect()
    };
    // (None: it has no such value)
    let read = |r: &Rig, addr: &str| -> Option<f32> {
        let (head, id) = addr.rsplit_once('.').unwrap();
        let v = r.s.app.call(&Ctx::none(), "param_get", json!({"target": head, "params": [id]})).ok()?.json;
        let x = v["params"].as_array()?.iter().find(|x| x["id"] == id)?.clone();
        x["value"].as_f64().or_else(|| x["value"][0].as_f64()).map(|x| x as f32)
    };
    let mut bad = vec![];
    let (mut n, mut whole, mut sliders, mut marks) = (0, 0, 0, 0);
    // … and the effects that have whole numbers
    let mut of = vec![A, Obj::Clip(13), Obj::Track(3), Obj::Marker(70), Obj::Timeline(900), Obj::Node(11, 401), Obj::Window(11, 401, 450)];
    of.extend(schemas::VIDEO_FX.iter().enumerate().filter(|f| f.1.defs.iter().any(|d| d.ty == ParamType::Int)).map(|(i, _)| Obj::Fx(11, 100 + i as Id)).take(8));
    for o in of {
        for x in list_of(&mut r, &o) {
            if !r.rows().contains_key(&x.addr) {
                continue;
            }
            let path = r.path(&x.addr);
            let field = if x.kind.comps() > 1 { format!("{path}/{}", x.comp) } else { format!("{path}/value") };
            let [smin, smax, min, max] = x.range;
            let int = x.kind == ParamKind::Int;
            let Some(was) = read(&r, &x.addr).map(|v| v * x.k) else { continue };
            let free = |r: &Rig| r.h.tree().find(&field).is_some_and(|n| n.role == Role::Number && !n.flags.has(Flags::UNAVAILABLE) && !n.flags.has(Flags::READONLY));
            if !free(&r) {
                continue;
            }
            for (mods, dx, speed) in [("", 43.0f32, 1.0), ("", -83.0, 1.0), ("shift", 203.0, FINE), ("shift", -103.0, FINE)] {
                let Some(_) = r.h.tree().find(&field) else { continue };
                let label = r.s.app.engine.doc.position().0;
                r.run(&format!("mods {mods}\ndrag {field} {dx} 0 5\nmods"));
                let got = read(&r, &x.addr).unwrap() * x.k;
                // the hand, in the units of the row
                let pts = (dx.abs() - DRAG_THRESHOLD) * dx.signum() * speed;
                let per = if int { 1.0 / (8.0 * (smax - smin).max(1.0)) } else { 1.0 / SCRUB_RANGE };
                let u = x.scale.to_unit(was, smin, smax) + pts * per;
                let u = if x.scale == Scale::Linear { u.clamp(x.scale.to_unit(min.max(-1e9), smin, smax), x.scale.to_unit(max.min(1e9), smin, smax)) } else { u.clamp(0.0, 1.0) };
                let want = x.scale.from_unit(u, smin, smax).clamp(min, max);
                let digits = 10f64.powi(x.decimals as i32 + 1);
                let want = if int { want.round() } else { ((want as f64 * digits).round() / digits) as f32 };
                // (what is stored is a number of 32 bits, of which the last digits are the machine's)
                let near = (got - want).abs() <= 2.0 * (1.0 / digits as f32) + 2e-5 * (smax - smin).abs().max(want.abs());
                n += 1;
                whole += int as usize;
                if !near {
                    let at = r.h.tree().find(&field).map(|n| format!("{} {:?} {:?} '{}' {}", n.path, n.rect, n.visible, n.value, n.reason));
                    bad.push(format!("{} {mods} {dx}: {was} became {got}, not {want} {at:?}", x.addr));
                }
                while r.s.app.engine.doc.position().0 > label && r.s.app.engine.doc.undo() {}
                r.step();
            }
            // the track of a slider: the whole range is its length
            let track = r.h.tree().nodes.iter().find(|n| n.role == Role::Slider && n.path.starts_with(&format!("{path}/")) && !n.flags.has(Flags::UNAVAILABLE)).map(|n| (n.path.clone(), n.rect.w));
            if let Some((slider, w)) = track {
                let label = r.s.app.engine.doc.position().0;
                for dx in [43.0f32, -43.0] {
                    r.run(&format!("drag {slider} {dx} 0 5"));
                    let got = read(&r, &x.addr).unwrap() * x.k;
                    let u = x.scale.to_unit(was, smin, smax).clamp(0.0, 1.0) + (dx.abs() - DRAG_THRESHOLD) * dx.signum() / (w - 6.0);
                    let want = x.scale.from_unit(u.clamp(0.0, 1.0), smin, smax).clamp(smin, smax);
                    let want = if int { want.round() } else { want };
                    sliders += 1;
                    if (got - want).abs() > 1e-3 + 2e-5 * (smax - smin).abs() {
                        bad.push(format!("{} on its track {dx} of {w}: {was} became {got}, not {want}", x.addr));
                    }
                    while r.s.app.engine.doc.position().0 > label && r.s.app.engine.doc.undo() {}
                    r.step();
                }
            }
            // with Command it lands on the marks
            if x.scale == Scale::Linear && !int {
                let label = r.s.app.engine.doc.position().0;
                r.run(&format!("mods cmd\ndrag {field} 83 0 5\nmods"));
                let got = read(&r, &x.addr).unwrap() * x.k;
                let on = x.steps.land(got);
                let end = (got - max).abs() < 1e-3 || (got - min).abs() < 1e-3;
                if !end && (got - on).abs() > 1e-3 * on.abs().max(1.0) {
                    bad.push(format!("{} with Command: {got} is on no mark ({on})", x.addr));
                }
                marks += 1;
                while r.s.app.engine.doc.position().0 > label && r.s.app.engine.doc.undo() {}
                r.step();
            }
        }
    }
    assert!(n > 100 && whole > 10 && sliders > 20 && marks > 20, "{n} {whole} {sliders} {marks}");
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}
#[test]
fn keys_on_the_subject() {
    let mut r = Rig::new(360.0, 3000.0);
    r.select(&[A]);
    r.name("clip:11.opacity");
    assert_eq!(r.s.sub.to_vec(), [Obj::Param("clip:11.opacity".into())]);
    r.run("key a");
    assert!(r.clip(11).video.animated("opacity"));
    r.run("key d");
    assert!(r.clip(11).video.is_off("opacity"));
    r.run("key d");
    r.run("key backspace");
    assert!(!r.clip(11).video.animated("opacity"));
    // up to the clip, then to nothing
    r.run("key escape");
    assert!(r.s.sub.is_empty() && !r.s.sel.is_empty());
    while r.s.app.engine.doc.undo() {}
    r.step();
    // pinning makes a second control, and Remove there takes only the pin
    r.name("clip:11.opacity");
    r.run("command object.duplicate");
    r.step();
    assert_eq!(r.rows().get("clip:11.opacity"), Some(&2));
}
#[test]
fn several_clips_change_together() {
    let mut r = Rig::new(360.0, 3000.0);
    r.select(&[Obj::Clip(12), A]);
    let before = r.bytes();
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": "clip:12", "values": {"opacity": 40}})).unwrap();
    r.step();
    let row = r.path("clip:12.opacity");
    assert!(r.h.tree().find(&row).unwrap().flags.has(Flags::MIXED));
    r.run(&format!("click {row}/value\nkey cmd+a\ntype 70\nkey enter"));
    let v = |r: &Rig, i: Id| r.clip(i).video.float(schemas::clip_video(), "opacity", Time::ZERO);
    assert_eq!((v(&r, 11), v(&r, 12)), (70.0, 70.0));
    r.s.app.engine.doc.undo();
    r.step();
    // dragging keeps the difference
    r.run(&format!("drag {row}/value -10 0 5"));
    assert!((v(&r, 11) - v(&r, 12) - 60.0).abs() < 1e-3 && v(&r, 11) < 100.0, "{} {}", v(&r, 11), v(&r, 12));
    while r.s.app.engine.doc.undo() {}
    assert_eq!(r.bytes(), before);
}
#[test]
fn search_modified_and_tabs() {
    let mut r = Rig::new(360.0, 4000.0);
    r.select(&[A]);
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": "clip:11", "values": {"rotation": 12}})).unwrap();
    r.step();
    r.run("click tools/inspector.find");
    r.step();
    r.run("type opac");
    r.step();
    let rows = r.rows();
    assert!(rows.contains_key("clip:11.opacity") && !rows.contains_key("clip:11.position"), "{rows:?}");
    r.run("click tools/inspector.find");
    r.run("click tools/inspector.modified");
    r.step();
    let rows = r.rows();
    assert!(rows.contains_key("clip:11.rotation") && !rows.contains_key("clip:11.opacity"), "{rows:?}");
    r.run("click tools/inspector.modified");
    for (tab, has, not) in [("audio", "clip:21.volume", "clip:11.opacity"), ("video", "clip:11.opacity", "clip:21.volume"), ("metadata", "clip:11.name", "clip:11.opacity")] {
        r.h.ui.persist.set("inspector/tab", tab);
        r.open();
        let rows = r.rows();
        assert!(rows.contains_key(has) && !rows.contains_key(not), "{tab}: {has} {}", rows.contains_key(has));
    }
}
#[test]
fn both_languages_have_every_name() {
    let mut r = Rig::new(360.0, 60000.0);
    for l in [pn_ui::i18n::Lang::Zh, pn_ui::i18n::Lang::En] {
        pn_ui::i18n::set_thread_lang(Some(l));
        for o in [A, Obj::Clip(13), Obj::Media(7), Obj::Timeline(900), Obj::Project] {
            r.select(&[o]);
            r.open();
            for n in &r.h.tree().nodes {
                let key = ["inspector.", "item.", "fx.", "nodes.", "title.", "why.", "param."].iter().any(|k| n.label.starts_with(k));
                assert!(!key, "{l:?}: {}", n.label);
            }
        }
    }
}
/// Settings say what the network sees: nothing by itself, and every host that a button can open (what the buttons open: `browser.rs`).
#[test]
fn the_hosts_that_can_be_opened_are_in_the_settings() {
    let mut r = Rig::new(360.0, 4000.0);
    for l in [pn_ui::i18n::Lang::Zh, pn_ui::i18n::Lang::En] {
        pn_ui::i18n::set_thread_lang(Some(l));
        r.select(&[Obj::App]);
        r.step();
        let text = |r: &Rig, k: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(k)).map(|n| n.label.clone());
        let says = text(&r, "privacy/prefs.no_network").expect("the sentence");
        assert!(says == pn_ui::i18n::tr("prefs.no_network").text && says.contains(if l == pn_ui::i18n::Lang::Zh { "不连接任何网络" } else { "no connection" }), "{says}");
        // what it does not decide: other makers' programs
        let units = text(&r, "privacy/prefs.units").expect("plug-ins");
        assert!(units.contains(if l == pn_ui::i18n::Lang::Zh { "可能自行联网" } else { "may open connections itself" }), "{units}");
        assert!(pn_ui::i18n::tr("audio.units_say").text.contains(if l == pn_ui::i18n::Lang::Zh { "可能自行联网" } else { "may connect" }));
        for h in pn_engine::looks::hosts() {
            assert_eq!(text(&r, &format!("privacy/{}", h.host)).as_deref(), Some(h.host), "{}", r.h.dump());
        }
    }
}
/// No other way leads out: the interface opens addresses in one function, files it made itself, panes of the system's settings, and the page of a
/// release of Pounce.
#[test]
fn nothing_else_opens_a_page() {
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
        }
    }
    let mut files = vec![];
    for c in ["views", "pounce", "commands", "engine", "mcp", "ui"] {
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(c).join("src"), &mut files);
    }
    assert!(files.len() > 100);
    let (mut openers, mut pages) = (vec![], vec![]);
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        for (i, l) in std::fs::read_to_string(f).unwrap().lines().enumerate() {
            let l = l.trim();
            let code = l.split("//").next().unwrap_or("");
            if l.contains(".open_url(") {
                openers.push(format!("{name}: {l}"));
                // (and the page of a release of Pounce, when the person presses Release page: Settings says that it opens github.com, prefs.releases)
                let release = name == "updates.rs" && l.contains("open_url(&r.map_or_else(|| updates::page_of_all().to_string(), |r| r.page()))");
                // (of the assistant: where the program that it talks to is had, one page; the program's own sign-in, a file; a link, after the person has seen its
                // address whole and pressed Open, `judge46a`, `b_chat`. None of them by an agent's hand)
                let get = f.ends_with("chat/mod.rs")
                    && ["Some(\"get\") => ui.plat.open_url(GET),", "Ok(f) => ui.plat.open_url(&file_address(&f)),", "then: Box::new(move |_, ui| ui.plat.open_url(&to)),"].contains(&l);
                let known = get || l.contains("open_url(p.url())") || l.contains("open_url(&format!(\"file://") || l.contains("open_url(&crate::chat::file_address(std::path::Path::new(&") || l.contains("open_url(\"x-apple.systempreferences:") || l.contains("open_url(&format!(\"x-apple.systempreferences:{}\"") || release;
                assert!(known, "{}:{}: {l}", f.display(), i + 1);
            }
            if l.contains("openURL(") && !code.contains("fn ") {
                pages.push(name.clone());
            }
        }
    }
    assert_eq!(openers.iter().filter(|x| x.contains("p.url()")).count(), 1, "{openers:#?}");
    pages.dedup();
    assert_eq!(pages, ["plat.rs"], "one function of the window asks the system");
}
#[test]
fn why_and_header() {
    let mut r = Rig::new(360.0, 1200.0);
    r.select(&[Obj::Media(7)]);
    r.open();
    r.name("media:7.color_space");
    r.run("command object.why");
    r.step();
    r.step();
    assert!(r.h.dump().contains("N-Log"), "{}", r.h.dump());
    r.run("key escape");
    // an off-screen target says so and leads back; the rows below stay where they are, also when it leaves during a drag (G-94)
    r.select(&[A]);
    r.s.place_playhead(Time::SECOND * 2, false);
    r.open();
    r.step();
    let first = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.addr == "clip:11.opacity").map(|n| n.rect).expect("a row");
    let (here, top) = (first(&r), r.h.dump());
    assert!(!top.contains("off_screen"), "{top}");
    r.s.place_playhead(Time::SECOND * 60, false);
    r.step();
    r.step();
    assert_eq!(first(&r), here);
    let thumb = r.h.tree().find("header/off_screen/strip").expect("its picture").rect;
    assert_eq!((thumb.w, thumb.h), (64.0, 36.0));
    r.run("click header/off_screen/inspector.go_to");
    assert!(r.s.f.t >= Time::SECOND && r.s.f.t < Time::SECOND * 5, "{:?}", r.s.f.t);
}
#[test]
fn keyframes_are_objects() {
    let mut r = Rig::new(800.0, 400.0);
    r.select(&[A]);
    for (t, v) in [("2.0", 0.0), ("3.0", 100.0), ("4.0", 50.0)] {
        r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": "opacity", "at": t, "v": v})).unwrap();
    }
    let before = r.bytes();
    r.lanes = true;
    r.step();
    r.step();
    let keys = |r: &Rig| r.clip(11).video.keys("opacity").unwrap().iter().map(|k| (k.t.secs(), k.v[0])).collect::<Vec<_>>();
    assert_eq!(keys(&r), [(1.0, 0.0), (2.0, 100.0), (3.0, 50.0)]);
    let lanes: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains("clip:11.opacity@")).map(|n| n.path.clone()).collect();
    assert_eq!(lanes.len(), 3, "{}", r.h.dump());
    // a click selects it and brings the playhead
    r.run(&format!("click {}", lanes[1]));
    assert_eq!((r.s.sub.to_vec(), r.s.f.t), (vec![Obj::Key("clip:11.opacity".into(), Time::SECOND * 2)], Time::SECOND * 3));
    // a drag moves it as one step and it stays selected
    let n = r.s.app.engine.doc.history().len();
    r.run(&format!("drag {} 20 0 4", lanes[1]));
    let k = keys(&r);
    assert!(k.len() == 3 && k[1].0 > 2.0 && k[1].1 == 100.0, "{k:?}");
    assert_eq!(r.s.app.engine.doc.history().len(), n + 1);
    assert!(matches!(r.s.sub.lead, Some(Obj::Key(_, t)) if (t.secs() - k[1].0).abs() < 1e-6));
    // interpolation, off, remove
    r.run("command keyframe.hold");
    assert_eq!(r.clip(11).video.keys("opacity").unwrap()[1].interp, Interp::Hold);
    r.run("command keyframe.easeBoth");
    assert_eq!(r.clip(11).video.keys("opacity").unwrap()[1].interp, Interp::Bezier);
    r.run("key d");
    assert!(r.clip(11).video.keys("opacity").unwrap()[1].off);
    r.run("key backspace");
    assert_eq!(keys(&r).len(), 2);
    while r.s.app.engine.doc.history().iter().position(|h| h.current).unwrap_or(0) + 1 > n && r.s.app.engine.doc.undo() {}
    r.step();
    assert_eq!(r.bytes(), before);
    // copies go to the playhead with their distances
    r.run(&format!("click {}", lanes[0]));
    r.run("key cmd+c");
    r.s.place_playhead(Time::SECOND * 23 / 5, false);
    r.run("key cmd+v");
    assert_eq!(keys(&r).last().copied(), Some((3.6, 0.0)));
}
/// key-ease-presets by hand: the courses of their own, at the other end and at both by pressing again; what the parameter does outside of its keyframes; what the
/// graph shows there is what it is.
#[test]
fn keyframes_have_courses_and_repeat() {
    let mut r = Rig::new(800.0, 400.0);
    r.select(&[A]);
    for (t, v) in [("2.0", 0.0), ("2.4", 100.0)] {
        r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": "opacity", "at": t, "v": v})).unwrap();
    }
    r.lanes = true;
    r.step();
    r.step();
    let lanes: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains("clip:11.opacity@")).map(|n| n.path.clone()).collect();
    r.run(&format!("click {}", lanes[0]));
    let first = |r: &Rig| r.clip(11).video.keys("opacity").unwrap()[0];
    let n = |r: &Rig| r.s.app.engine.doc.position().0;
    for kind in ["back", "bounce", "elastic", "spring"] {
        for side in ["out", "in", "in_out", "out"] {
            let before = n(&r);
            r.run(&format!("command keyframe.{kind}"));
            let k = first(&r);
            assert_eq!((k.interp, k.ease, n(&r)), { let p = pn_model::curves::preset(&format!("{kind}_{side}")).unwrap(); (p.0, p.1, before + 1) }, "{kind} {side}");
        }
    }
    // the curve of a spring that arrives goes over 100 %: the graph shows it, the picture stops there
    let around = |r: &Rig| r.clip(11).video.around("opacity");
    for (id, how) in [("loop", pn_model::Again::Loop), ("pingPong", pn_model::Again::PingPong), ("relative", pn_model::Again::Relative)] {
        let (id, before) = (format!("keyframe.{id}"), n(&r));
        assert!(!r.h.ui.cmds.is_on(&id));
        r.run(&format!("command {id}"));
        r.step();
        assert!(around(&r) == pn_model::Around { before: how, after: how } && r.h.ui.cmds.is_on(&id) && n(&r) == before + 1, "{id}");
        assert_eq!(r.h.ui.cmds.is_on("keyframe.loop"), how == pn_model::Again::Loop);
    }
    r.run("command keyframe.relative");
    r.step();
    assert!(around(&r).stays() && !r.h.ui.cmds.is_on("keyframe.relative"), "once more: it stays where it is");
    // with the parameter in hand instead of a keyframe
    r.run("command keyframe.linear\ncommand keyframe.loop");
    r.s.sub.set(vec![Obj::Param("clip:11.opacity".into())]);
    r.s.sub.lead = Some(Obj::Param("clip:11.opacity".into()));
    r.step();
    r.step();
    assert!(r.h.ui.cmds.is_on("keyframe.loop"));
    // ⌥-click on the lane outside of them: a keyframe of the value that is there. They are at frames 25 and 35 of the clip, 50 and 60 of the timeline.
    let x = |r: &Rig, i: usize| r.h.tree().find(&lanes[i]).unwrap().rect;
    let (a, b) = (x(&r, 0), x(&r, 1));
    let per = (b.cx() - a.cx()) / 10.0;
    let at = vec2(b.cx() + per * 14.0, b.cy());
    r.run(&format!("mods alt\nmouse {0} {1}\ndown {0} {1}\nup {0} {1}\nmods", at.x, at.y));
    let k = r.clip(11).video.keys("opacity").unwrap().to_vec();
    assert!(k.len() == 3 && (k[2].v[0] - 40.0).abs() < 1.5, "{k:?}");
}
/// key-editor: several keyframes are scaled by the brackets at their ends, as the command does; the panel shows one parameter, typed or chosen, or all.
#[test]
fn keyframes_are_scaled_and_filtered_in_the_panel() {
    let mut r = Rig::new(800.0, 400.0);
    r.select(&[A]);
    for (param, t, v) in [("opacity", "1.4", json!(0)), ("opacity", "2.0", json!(100)), ("opacity", "4.0", json!(50)), ("rotation", "2.0", json!(5)), ("rotation", "3.0", json!(15))] {
        r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": param, "at": t, "value": v})).unwrap();
    }
    let before = r.bytes();
    r.lanes = true;
    r.step();
    r.step();
    let lane = |r: &Rig, p: &str| -> Vec<String> { r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains(&format!("clip:11.{p}@"))).map(|n| n.path.clone()).collect() };
    // frames of the timeline
    let keys = |r: &Rig, p: &str| r.clip(11).video.keys(p).unwrap().iter().map(|k| ((k.t.secs() + 1.0) * 25.0).round() as i64).collect::<Vec<_>>();
    assert_eq!((keys(&r, "opacity"), keys(&r, "rotation")), (vec![35, 50, 100], vec![50, 75]));
    r.s.sub.set(["opacity", "rotation"].iter().flat_map(|p| r.clip(11).video.keys(p).unwrap().iter().map(|k| Obj::Key(format!("clip:11.{p}").as_str().into(), k.t)).collect::<Vec<_>>()).collect::<Vec<_>>());
    r.step();
    r.step();
    let n = r.s.app.engine.doc.position().0;
    // points per frame, by two keyframes of a lane
    let x = |r: &Rig, p: &str, i: usize| r.h.tree().find(&lane(r, p)[i]).unwrap().rect.cx();
    let per = (x(&r, "opacity", 2) - x(&r, "opacity", 0)) / 65.0;
    let b = r.h.tree().nodes.iter().find(|n| n.path.ends_with("stretchRight")).unwrap_or_else(|| panic!("{}", r.h.dump())).rect.center();
    let pull = |r: &mut Rig, b: pn_base::Vec2, frames: f32| r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nmouse {} {y}\nup {} {y}", b.x + frames * per * 0.5, b.x + frames * per, b.x + frames * per, x = b.x, y = b.y));
    r.s.toggles.snap = false;
    pull(&mut r, b, -13.0);
    assert_eq!((keys(&r, "opacity"), keys(&r, "rotation")), (vec![35, 47, 87], vec![47, 67]), "four fifths, from the first");
    assert_eq!(r.s.app.engine.doc.position().0, n + 1);
    let by_hand = r.bytes();
    assert!(r.s.app.engine.doc.undo());
    let edits: Vec<serde_json::Value> = [("opacity", 35), ("opacity", 50), ("opacity", 100), ("rotation", 50), ("rotation", 75)].iter().map(|(p, f)| json!({"target": "clip:11", "param": p, "at": format!("{f}f")})).collect();
    r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "scale", "edits": edits, "factor": 0.8})).unwrap();
    assert_eq!(r.bytes(), by_hand, "the drag is the command");
    assert!(r.s.app.engine.doc.undo());
    assert_eq!(r.bytes(), before);
    r.step();
    r.step();
    // so close that two of one parameter would be one: nothing is lost
    r.s.sub.set(r.clip(11).video.keys("opacity").unwrap().iter().map(|k| Obj::Key("clip:11.opacity".into(), k.t)).collect::<Vec<_>>());
    r.step();
    r.step();
    let b = r.h.tree().nodes.iter().find(|n| n.path.ends_with("stretchRight")).unwrap().rect.center();
    pull(&mut r, b, -64.0);
    assert_eq!(keys(&r, "opacity").len(), 3, "{:?}", keys(&r, "opacity"));
    while r.bytes() != before && r.s.app.engine.doc.undo() {}
    r.step();
    // one parameter: chosen in the list, which is searched by typing
    assert!(!lane(&r, "opacity").is_empty() && !lane(&r, "rotation").is_empty());
    let list = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/group") && n.role == Role::Dropdown).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {list}\nwait 0.2\ntype rotat\nkey enter\nwait 0.2"));
    assert!(lane(&r, "opacity").is_empty() && lane(&r, "rotation").len() == 2, "{}", r.h.dump());
    assert_eq!(r.s.keys_only.as_deref(), Some("rotation"));
    // the same by the command, from the keyframe that is chosen; and all again
    r.run("command keyframe.only");
    assert!(!lane(&r, "opacity").is_empty() && r.s.keys_only.is_none());
    let first = lane(&r, "opacity")[0].clone();
    r.run(&format!("click {first}\ncommand keyframe.only"));
    assert!(lane(&r, "rotation").is_empty() && lane(&r, "opacity").len() == 3 && r.h.ui.cmds.is_on("keyframe.only"));
    r.run(&format!("click {list}\nwait 0.2\ntype all\nkey enter\nwait 0.2"));
    assert!(lane(&r, "rotation").len() == 2 && lane(&r, "opacity").len() == 3 && r.s.keys_only.is_none());
    assert_eq!(r.bytes(), before, "what is shown is no edit");
}
/// key-basic: a number, a place and a colour get keys from their rows, and their keys are gone through one after the other, to the ends and no further;
/// without a chosen parameter those of all of them.
#[test]
fn keys_are_made_and_gone_through() {
    let mut r = Rig::new(360.0, 4000.0);
    let at = |r: &Rig| R25.to_frame_round(r.s.f.t);
    let go = |r: &mut Rig, n: i64| {
        r.s.place_playhead(R25.from_frame(n), false);
        r.step();
    };
    let list = [(A, "clip:11.opacity", [60, 80, 110]), (A, "clip:11.position", [40, 81, 112]), (Obj::Clip(13), "title:13.color", [61, 90, 120])];
    for (o, addr, frames) in &list {
        r.select(std::slice::from_ref(o));
        r.open();
        r.name(addr);
        assert_eq!(r.s.sub.to_vec(), [Obj::Param((*addr).into())]);
        for n in [1, 0, 2] {
            go(&mut r, frames[n]);
            r.run("key a");
        }
        let c = r.clip(if *addr == "title:13.color" { 13 } else { 11 });
        let id = addr.split('.').nth(1).unwrap();
        let k = if c.id == 13 { c.gen_params.keys(id) } else { c.video.keys(id) };
        let k: Vec<i64> = k.expect("keys").iter().map(|k| R25.to_frame_round(c.start + (k.t - c.key_origin))).collect();
        assert_eq!(k, frames, "{addr}");
        // inside of its clip: what is chosen goes with the playhead
        go(&mut r, if c.id == 13 { 52 } else { 30 });
        let mut seen = vec![];
        for _ in 0..4 {
            r.run("key shift+a");
            seen.push(at(&r));
        }
        assert_eq!(seen, [frames[0], frames[1], frames[2], frames[2]], "{addr}");
        // between two of them: the nearer ends
        go(&mut r, frames[1] + 1);
        r.run("key shift+a");
        assert_eq!(at(&r), frames[2], "{addr}");
        let mut seen = vec![];
        for _ in 0..3 {
            r.run("key alt+a");
            seen.push(at(&r));
        }
        assert_eq!(seen, [frames[1], frames[0], frames[0]], "{addr}");
    }
    r.select(&[A]);
    r.s.sub.clear();
    go(&mut r, 30);
    let mut seen = vec![];
    for _ in 0..7 {
        r.run("command keyframe.next");
        seen.push(at(&r));
    }
    assert_eq!(seen, [40, 60, 80, 81, 110, 112, 112]);
}
/// key-interp: shapes for one key and for many, from the panel; a thousand samples of each segment lie on the curve of CSS, the others are as they were.
#[test]
fn many_keys_get_their_shape_at_once() {
    let mut r = Rig::new(800.0, 400.0);
    r.select(&[A]);
    let frames = [30, 45, 60, 80, 100];
    for (i, n) in frames.into_iter().enumerate() {
        for (id, v) in [("opacity", json!(20 + (i * 37) % 80)), ("position", json!([i * 300 % 700, 40 * i]))] {
            r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": id, "at": R25.from_frame(n).secs(), "value": v})).unwrap();
        }
    }
    r.lanes = true;
    r.step();
    r.step();
    let marks = |r: &Rig, id: &str| -> Vec<String> {
        r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains(&format!("clip:11.{id}@"))).map(|n| n.path.clone()).collect()
    };
    let (o, p) = (marks(&r, "opacity"), marks(&r, "position"));
    assert_eq!((o.len(), p.len()), (5, 5), "{}", r.h.dump());
    let cubic = |a: f64, b: f64, t: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let shape = |r: &Rig, id: &str, i: usize, e: Option<[f64; 4]>| {
        let c = r.clip(11);
        let k = c.video.keys(id).unwrap().clone();
        let s = schemas::clip_video();
        for n in 0..1000 {
            let t = n as f64 / 1000.0;
            let (x, y) = e.map_or((t, t), |e| (cubic(e[0], e[2], t), cubic(e[1], e[3], t)));
            let got = c.video.value(s, id, Time(k[i].t.0 + ((k[i + 1].t - k[i].t).0 as f64 * x).round() as i64));
            for q in 0..s.def(id).unwrap().ty.comps() {
                let want = k[i].v[q] as f64 + (k[i + 1].v[q] - k[i].v[q]) as f64 * y;
                assert!((got[q] as f64 - want).abs() < 2e-3, "{id} {i} at {x}: {got:?}, not {want}");
            }
        }
    };
    for i in 0..4 {
        shape(&r, "opacity", i, None);
        shape(&r, "position", i, None);
    }
    let before = r.bytes();
    let n = r.s.app.engine.doc.history().len();
    for (cmd, e) in [("easeIn", [0.42, 0.0, 1.0, 1.0]), ("easeOut", [0.0, 0.0, 0.58, 1.0]), ("easeBoth", [0.42, 0.0, 0.58, 1.0])] {
        // one
        r.run(&format!("click {}\ncommand keyframe.{cmd}", o[1]));
        for i in 0..4 {
            shape(&r, "opacity", i, (i == 1).then_some(e));
            shape(&r, "position", i, None);
        }
        // many, of two parameters
        r.run(&format!("click {}\nmods cmd\nclick {}\nclick {}\nclick {}\nmods", o[0], o[3], p[0], p[2]));
        assert_eq!(r.s.sub.to_vec().len(), 4);
        r.run(&format!("command keyframe.{cmd}"));
        for i in 0..4 {
            shape(&r, "opacity", i, (i != 2).then_some(e));
            shape(&r, "position", i, (i == 0 || i == 2).then_some(e));
        }
        assert_eq!(r.s.app.engine.doc.history().len(), n + 2, "each is one step");
        assert!(r.s.app.engine.doc.undo() && r.s.app.engine.doc.undo());
        r.step();
        assert_eq!(r.bytes(), before);
    }
    r.run(&format!("click {}\nmods cmd\nclick {}\nmods\ncommand keyframe.hold", o[0], p[3]));
    let c = r.clip(11);
    let s = schemas::clip_video();
    for (id, i) in [("opacity", 0), ("position", 3)] {
        let k = c.video.keys(id).unwrap();
        for n in 0..1000 {
            assert_eq!(c.video.value(s, id, Time(k[i].t.0 + (k[i + 1].t - k[i].t).0 * n / 1000)), k[i].v, "{id}");
        }
    }
    shape(&r, "opacity", 1, None);
}
/// key-interp: the handles of a segment are drawn in its graph and pulled there: one drag is one step, Escape takes it back, and what is between the keys
/// is the curve of these handles.
#[test]
fn handles_of_an_ease_are_pulled_in_the_graph() {
    let mut r = Rig::new(800.0, 500.0);
    r.select(&[A]);
    for (n, v) in [(30, 10), (60, 90), (100, 40)] {
        r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": "opacity", "at": R25.from_frame(n).secs(), "value": v})).unwrap();
    }
    r.lanes = true;
    r.step();
    r.step();
    let mark = r.h.tree().nodes.iter().find(|n| n.role == Role::Key && n.path.contains("clip:11.opacity@")).unwrap().path.clone();
    r.run(&format!("click {mark}\ncommand keyframe.easeBoth\nclick rows/graph.clip:11.opacity\nwait 0.1"));
    r.step();
    let keys = |r: &Rig| r.clip(11).video.keys("opacity").unwrap().to_vec();
    assert_eq!((keys(&r)[0].interp, keys(&r)[0].ease), (Interp::Bezier, [0.42, 0.0, 0.58, 1.0]));
    let handle = |r: &Rig, n: usize| r.h.tree().nodes.iter().find(|x| x.path.contains(&format!("ease{n}"))).unwrap_or_else(|| panic!("no handle {n}\n{}", r.h.dump())).clone();
    let steps = |r: &Rig| r.s.app.engine.doc.history().len();
    let (n, before) = (steps(&r), r.bytes());
    // pulled, and let go of with Escape
    let h = handle(&r, 0);
    let (x, y) = (h.rect.cx(), h.rect.cy());
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nmouse {} {y}\nkey escape\nup {} {y}", x + 10.0, x + 40.0, x + 40.0));
    assert!(r.bytes() == before && steps(&r) == n, "{:?}", keys(&r)[0]);
    // to the right: more of the time, the same value
    r.run(&format!("drag {} 30 0 4", handle(&r, 0).path));
    let one = keys(&r)[0].ease;
    assert!(one[0] > 0.45 && one[1].abs() < 1e-3 && one[2..] == [0.58, 1.0] && steps(&r) == n + 1, "{one:?}");
    // the other one, down: it comes at the value earlier or later
    r.run(&format!("drag {} -20 16 4", handle(&r, 1).path));
    let two = keys(&r)[0].ease;
    assert!(two[..2] == one[..2] && two[2] < 0.56 && (two[3] - 1.0).abs() > 0.05 && steps(&r) == n + 2, "{two:?}");
    assert_eq!((keys(&r)[1].interp, keys(&r)[1].v, keys(&r)[0].v), (Interp::Linear, [90.0, 0.0, 0.0, 0.0], [10.0, 0.0, 0.0, 0.0]));
    let cubic = |a: f64, b: f64, t: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (c, k, e) = (r.clip(11), keys(&r), two.map(f64::from));
    for i in 0..1000 {
        let t = i as f64 / 1000.0;
        let at = Time(k[0].t.0 + ((k[1].t - k[0].t).0 as f64 * cubic(e[0], e[2], t)).round() as i64);
        let (got, want) = (c.video.float(schemas::clip_video(), "opacity", at) as f64, 10.0 + 80.0 * cubic(e[1], e[3], t));
        assert!((got - want.clamp(0.0, 100.0)).abs() < 1e-3, "{t}: {got}, not {want}");
    }
    assert!(r.s.app.engine.doc.undo() && r.s.app.engine.doc.undo());
    assert!(r.bytes() == before);
}
/// What the panel draws between keys is what plays.
#[test]
fn the_graph_draws_what_plays() {
    use pn_ui::prelude::{KeyInterp, KeyMark, lane_value};
    let (a, b) = (R25.from_frame(10), R25.from_frame(93));
    for (kind, interp, ease, h) in [
        (KeyInterp::Linear, Interp::Linear, EASE_DEFAULT, [0.0, 0.0]),
        (KeyInterp::Hold, Interp::Hold, EASE_DEFAULT, [0.0, 0.0]),
        (KeyInterp::Bezier, Interp::Bezier, [0.42, 0.0, 1.0, 1.0], [0.0, 0.0]),
        (KeyInterp::Bezier, Interp::Bezier, [0.0, 0.0, 0.58, 1.0], [0.0, 0.0]),
        (KeyInterp::Bezier, Interp::Bezier, [0.68, -0.6, 0.32, 1.6], [0.0, 0.0]),
        (KeyInterp::Free, Interp::Spline, [0.3, 0.0, 0.5, 0.0], [70.0, -30.0]),
    ] {
        let k = [Keyframe { interp, ease, h: [[h[0], 0.0, 0.0, 0.0], [h[1], 0.0, 0.0, 0.0]], ..Keyframe::new(a, -20.0) }, Keyframe::new(b, 80.0)];
        let m = [KeyMark { ease, h, ..KeyMark::new(10.0, -20.0, kind) }, KeyMark::new(93.0, 80.0, KeyInterp::Linear)];
        for i in 0..1000 {
            let n = 10.0 + 83.0 * i as f64 / 1000.0;
            let t = Time(a.0 + ((b - a).0 as f64 * i as f64 / 1000.0).round() as i64);
            let (drawn, played) = (lane_value(&m, n), eval_keys(&k, t, false)[0]);
            assert!((drawn - played).abs() < 2e-3, "{kind:?} at {n}: drawn {drawn}, played {played}");
        }
    }
}
/// title-basic: the words of a title are typed in its row of the Inspector too: what is typed is its text, as one step.
#[test]
fn the_words_of_a_title_are_typed_in_its_row() {
    let mut r = Rig::new(360.0, 4000.0);
    r.s.place_playhead(Time::SECOND * 3, false);
    r.select(&[Obj::Clip(13)]);
    r.open();
    let text = |r: &Rig| r.clip(13).gen_params.text("text").to_string();
    assert_eq!(text(&r), "Hello");
    let row = r.path("title:13.text");
    let field = r.h.tree().nodes.iter().find(|n| n.path.starts_with(&row) && n.role == Role::TextArea).unwrap_or_else(|| panic!("no field in {row}\n{}", r.h.dump())).path.clone();
    let n = r.s.app.engine.doc.history().len();
    r.run(&format!("click {field}\nwait 0.1\nkey cmd+a\ntype Night 02\nkey cmd+enter\nwait 0.1"));
    assert_eq!(text(&r), "Night 02");
    assert!(r.s.app.engine.doc.history().len() > n && r.s.app.engine.doc.undo());
    assert_eq!(text(&r), "Hello", "one step");
}
/// title-solid: the colour picker of a solid. Its field, strips, numbers, code and labels give the colour that they show at that place, one step each; what
/// is picked is what is rendered, all over the frame whatever its shape; its opacity lets see what is below, to nothing.
#[test]
fn the_picker_of_a_solid() {
    let mut r = Rig::new(360.0, 2000.0);
    let i = schemas::GENERATORS.iter().position(|g| g.id == "solid").unwrap() as Id;
    let id = 600 + i;
    let addr = format!("generator:{id}.color");
    r.s.place_playhead(r.clip(id).start + Time::SECOND, false);
    r.select(&[Obj::Clip(id)]);
    r.open();
    let of = |r: &Rig| r.clip(id).gen_params.value(schemas::generator("solid").unwrap(), "color", Time::ZERO);
    let steps = |r: &Rig| r.s.app.engine.doc.history().len();
    let swatch = format!("{}/swatch", r.path(&addr));
    r.run(&format!("dblclick {swatch}\nwait 0.3"));
    let node = |r: &Rig, name: &str| -> pn_ui::prelude::Rect {
        let n = r.h.tree().nodes.iter().rev().find(|n| n.path.contains("picker") && n.path.ends_with(name));
        n.unwrap_or_else(|| panic!("no {name}\n{}", r.h.dump())).rect
    };
    let path = |r: &Rig, name: &str| r.h.tree().nodes.iter().rev().find(|n| n.path.contains("picker") && n.path.ends_with(name)).unwrap().path.clone();
    let near = |a: [f32; 4], b: [f32; 4], what: &str| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.006), "{what}: {a:?}, not {b:?}");
    // by its code
    let n = steps(&r);
    let hex = path(&r, "/hex");
    r.run(&format!("dblclick {hex}\nkey cmd+a\ntype #3366cc\nkey enter\nwait 0.1"));
    near(of(&r), [0.2, 0.4, 0.8, 1.0], "code");
    assert_eq!(steps(&r), n + 1);
    // the field: at a share of its width and height are saturation and brightness of that hue (220°)
    let press = |r: &mut Rig, name: &str, u: f32, v: f32| {
        let q = node(r, name);
        let (x, y) = (q.x + q.w * u, q.y + q.h * v);
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}\nwait 0.1"));
    };
    let hsv = |h: f32, s: f32, v: f32| -> [f32; 3] {
        let k = |n: f32| {
            let k = (n + h / 60.0) % 6.0;
            v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
        };
        [k(5.0), k(3.0), k(1.0)]
    };
    press(&mut r, "/field", 0.5, 0.25);
    let c = hsv(220.0, 0.5, 0.75);
    near(of(&r), [c[0], c[1], c[2], 1.0], "field");
    assert_eq!(steps(&r), n + 2, "a press is one step");
    // the strip beside it: a third of the way is 120°
    press(&mut r, "/hue", 0.5, 1.0 / 3.0);
    let c = hsv(120.0, 0.5, 0.75);
    near(of(&r), [c[0], c[1], c[2], 1.0], "hue");
    // the strip below: opacity
    press(&mut r, "/alpha", 0.25, 0.5);
    near(of(&r), [c[0], c[1], c[2], 0.25], "opacity");
    // a drag is one step, and Escape takes it back
    let (before, m) = (r.bytes(), steps(&r));
    let q = node(&r, "/field");
    let (x, y) = (q.x + 20.0, q.y + 20.0);
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nmouse {} {}\nkey escape\nup {} {}", x + 30.0, x + 60.0, y + 40.0, x + 60.0, y + 40.0));
    assert!(r.bytes() == before && steps(&r) == m, "{:?}", of(&r));
    // numbers
    if r.h.tree().nodes.iter().all(|n| !n.path.contains("picker")) {
        r.run(&format!("dblclick {swatch}\nwait 0.3"));
    }
    // from the screen: its opacity stays
    r.h.platform().color_answers.push_back(pn_ui::prelude::Color::parse_hex("#123456"));
    let p = path(&r, "/eyedropper");
    r.run(&format!("click {p}\nwait 0.1"));
    near(of(&r), [18.0 / 255.0, 52.0 / 255.0, 86.0 / 255.0, 0.25], "from the screen");
    for (k, v, want) in [("R", "255", 0), ("G", "128", 1), ("B", "0", 2), ("A", "100", 3)] {
        let p = path(&r, &format!("/{k}"));
        r.run(&format!("click {p}\nkey cmd+a\ntype {v}\nkey enter\nwait 0.1"));
        let max = if want == 3 { 100.0 } else { 255.0 };
        assert!((of(&r)[want] - v.parse::<f32>().unwrap() / max).abs() < 0.003, "{k}: {:?}", of(&r));
    }
    near(of(&r), [1.0, 128.0 / 255.0, 0.0, 1.0], "numbers");
    // what was picked is what is rendered: managed, in every corner, in a wide and a tall timeline; nothing of it when it is transparent
    let srgb = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    for size in [(1920, 1080), (1080, 1920), (1000, 1000)] {
        let mut p = Project::clone(&r.s.app.engine.doc.snapshot());
        let sid = p.active_sequence;
        {
            let q = p.seq_mut(sid).unwrap();
            (q.width, q.height) = size;
        }
        let mut render = |colour: [f32; 4]| {
            let k = p.clip_mut(sid, id).unwrap();
            k.gen_params.set(schemas::generator("solid").unwrap(), "color", colour, None).unwrap();
            r.s.app.engine.doc.reset(p.clone());
            let q = r.s.app.engine.doc.snapshot().active().cloned().unwrap();
            let (w, h) = (size.0 / 10, size.1 / 10);
            r.s.app.engine.render_frame(&q, r.clip(id).start + Time::SECOND, &pn_render::RenderOpts::new(w, h)).unwrap()
        };
        let img = render([1.0, 128.0 / 255.0, 0.2, 1.0]);
        let want = [1.0, 128.0 / 255.0, 0.2].map(|v| srgb(v).powf(1.0 / 2.4));
        let off = |i: &pn_media::Image, want: [f64; 3]| i.px.iter().map(|p| (0..3).map(|c| (p[c] as f64 - want[c]).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
        println!("{size:?}: {:.5} {:?} {want:?}", off(&img, want), img.px[0]);
        assert!(off(&img, want) < 0.002, "{size:?}: {:?}, not {want:?}", img.px[0]);
        // faults: unmanaged, another colour, letting see through
        assert!(off(&img, [1.0, 128.0 / 255.0, 0.2]) > 0.01 && off(&render([1.0, 120.0 / 255.0, 0.2, 1.0]), want) > 0.01 && off(&render([1.0, 128.0 / 255.0, 0.2, 0.95]), want) > 0.01);
        let nothing = render([1.0, 128.0 / 255.0, 0.2, 0.0]);
        assert!(off(&nothing, [0.0; 3]) == 0.0, "{size:?}: {:?}", nothing.px[0]);
    }
}
#[test]
fn cost() {
    // every effect there is, three nodes, sound: the clip with most rows
    let run = |objs: &[Obj], lanes: bool| {
        let mut r = Rig::new(311.0, 565.0);
        for t in ["2.0", "3.0", "4.0"] {
            r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": "opacity", "at": t, "v": 50})).unwrap();
        }
        r.select(objs);
        r.lanes = lanes;
        r.h.ui.set_recording(false);
        for _ in 0..5 {
            r.step();
        }
        let mut v: Vec<f64> = vec![];
        for _ in 0..80 {
            let Rig { s, panel, keys, h, .. } = &mut r;
            let mut ms = 0.0;
            h.step(1.0 / 60.0, &mut |ui| {
                s.begin_frame();
                s.sync_subject(ui);
                let t = std::time::Instant::now();
                let a = rect(0.0, 0.0, 311.0, 565.0);
                if lanes { keys.ui(ui, s, a) } else { panel.ui(ui, s, a, Width::Narrow) }
                ms = t.elapsed().as_secs_f64() * 1e3;
                s.end_frame();
            });
            v.push(ms);
        }
        v.sort_by(f64::total_cmp);
        v[v.len() / 4]
    };
    for (name, objs, lanes) in [("one clip", vec![A], false), ("two clips", vec![A, Obj::Clip(12)], false), ("media item", vec![Obj::Media(7)], false), ("timeline", vec![Obj::Timeline(900)], false), ("keyframes", vec![A], true)] {
        let ms = run(&objs, lanes);
        println!("{name}: {ms:.3} ms");
        assert!(ms < if cfg!(debug_assertions) { 2.5 } else { 0.5 }, "{name}: {ms:.3} ms");
    }
}
#[test]
fn effects_are_reordered_by_their_headers() {
    let mut r = Rig::new(360.0, 4000.0);
    r.s.app.call(&Ctx::none(), "fx", json!({"op": "add", "clips": ["clip:12"], "type": "glow"})).unwrap();
    r.select(&[Obj::Clip(12)]);
    let kinds = |r: &Rig| r.clip(12).fx.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
    assert_eq!(kinds(&r), ["gaussian_blur", "glow"]);
    let at = |r: &Rig, i: usize| {
        let a = format!("fx:{}", r.clip(12).fx[i].id);
        r.h.tree().nodes.iter().find(|n| n.role == Role::Group && n.addr == a && !n.reset).unwrap_or_else(|| panic!("{}", r.h.dump())).rect
    };
    // dropped on the lower half of the last one, or on the row below the list, it is the last one
    let move_to = |r: &mut Rig, from: usize, y1: f32| {
        let a = at(r, from);
        let (x, y) = (a.x + 120.0, a.y + 13.0);
        let mut s = format!("mouse {x} {y}\ndown {x} {y}\n");
        for i in 1..=8 {
            s += &format!("mouse {x} {}\n", y + (y1 - y) * i as f32 / 8.0);
        }
        s += &format!("up {x} {y1}\nwait 0.1");
        r.run(&s);
    };
    let last = at(&r, 1);
    let low = r.h.tree().nodes.iter().filter(|n| n.addr == format!("fx:{}", r.clip(12).fx[1].id)).map(|n| n.rect).find(|x| x.h < 40.0).unwrap_or(last);
    move_to(&mut r, 0, low.y + low.h - 3.0);
    assert_eq!(kinds(&r), ["glow", "gaussian_blur"], "on the last one");
    let row = r.h.tree().nodes.iter().find(|n| n.path.ends_with("add_fx")).unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
    move_to(&mut r, 0, row.cy());
    assert_eq!(kinds(&r), ["gaussian_blur", "glow"], "below the list");
    let (a, b) = (at(&r, 0), at(&r, 1));
    let (x, y0, y1) = (a.x + 120.0, b.y + 13.0, a.y + 4.0);
    let mut s = format!("mouse {x} {y0}\ndown {x} {y0}\n");
    for i in 1..=8 {
        s += &format!("mouse {x} {}\n", y0 + (y1 - y0) * i as f32 / 8.0);
    }
    s += &format!("up {x} {y1}\nwait 0.1");
    let n = r.s.app.engine.doc.history().len();
    r.run(&s);
    assert_eq!(kinds(&r), ["glow", "gaussian_blur"]);
    assert_eq!(r.s.app.engine.doc.history().len(), n + 1);
    // the power control and the dot of a section
    let id = r.clip(12).fx[0].id;
    let head = r.h.tree().nodes.iter().find(|n| n.role == Role::Group && n.addr == format!("fx:{id}")).unwrap().path.clone();
    r.run(&format!("click {head}/enable"));
    assert!(!r.clip(12).fx[0].enabled);
    // Remove on the subject removes the effect
    r.run("key backspace");
    assert_eq!(kinds(&r), ["gaussian_blur"]);
}
#[test]
fn values_in_graphs_and_the_speed_ramp() {
    let mut r = Rig::new(800.0, 900.0);
    r.select(&[A]);
    for (t, v) in [("2.0", [0.0, 0.0]), ("4.0", [100.0, 50.0])] {
        r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": "position", "at": t, "vec": v})).unwrap();
    }
    r.lanes = true;
    r.step();
    r.run("click rows/graph.clip:11.position\nwait 0.1");
    r.step();
    let keys = |r: &Rig| r.clip(11).video.keys("position").unwrap().iter().map(|k| (k.t.secs(), k.v[0], k.v[1])).collect::<Vec<_>>();
    let before = r.bytes();
    // the last key of X in its graph: straight down changes only X
    let lane = r.h.tree().nodes.iter().find(|n| n.role == Role::Key && n.path.contains("position[0]@")).unwrap_or_else(|| panic!("{}", r.h.dump())).clone();
    let last = r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains("position[0]@")).next_back().unwrap().clone();
    assert!(last.rect.x > lane.rect.x);
    let (x, y) = (last.rect.cx(), last.rect.b() + 24.0);
    // find the point in the graph by its value: it is the upper one
    let mut hit = None;
    for dy in (0..90).step_by(4) {
        let y = y + dy as f32 - 10.0;
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
        if matches!(r.s.sub.lead, Some(Obj::Key(ref a, t)) if &**a == "clip:11.position[0]" && t == Time::SECOND * 3) {
            hit = Some(y);
            break;
        }
    }
    let y = hit.expect("the key in the graph");
    let mut s = format!("mouse {x} {y}\ndown {x} {y}\n");
    for i in 1..=6 {
        s += &format!("mouse {x} {}\n", y + 5.0 * i as f32);
    }
    r.run(&format!("{s}up {x} {}", y + 30.0));
    let k = keys(&r);
    assert!(k[1].1 < 90.0 && k[1].2 == 50.0 && k[0] == (1.0, 0.0, 0.0), "{k:?}");
    assert!(r.s.app.engine.doc.undo());
    r.step();
    assert_eq!(r.bytes(), before);
    // the ramp of the clip is a lane like the others
    pn_views::keyframes::open_ramp(&mut r.h.ui, &mut r.s, 11);
    r.step();
    r.step();
    assert!(r.clip(11).remap.len() >= 2);
    let p = r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains("remap@")).map(|n| n.path.clone()).collect::<Vec<_>>();
    assert_eq!(p.len(), r.clip(11).remap.len(), "{}", r.h.dump());
    let n = r.clip(11).remap.len();
    r.run(&format!("click {}\ncommand keyframe.easeBoth", p[0]));
    assert_eq!(r.clip(11).remap[0].interp, Interp::Bezier);
    r.s.place_playhead(Time::SECOND * 22 / 5, false);
    r.run("key a");
    assert_eq!(r.clip(11).remap.len(), n + 1);
    r.run("key backspace");
    assert_eq!(r.clip(11).remap.len(), n);
    if n > 2 {
        let t = r.clip(11).remap[1].t;
        r.run(&format!("drag {} 30 0 4", p[1]));
        assert!(r.clip(11).remap[1].t > t);
        r.run("key backspace");
        assert_eq!(r.clip(11).remap.len(), n - 1);
    }
}
impl Rig {
    /// Values of a parameter of a clip.
    fn v(&self, i: Id, id: &str) -> [f32; 4] {
        let c = self.clip(i);
        let s = schemas::clip_video();
        c.video.get(s, s.find(id).unwrap(), Time::ZERO)
    }
    fn undo_all(&mut self) {
        while self.s.app.engine.doc.undo() {}
        self.step();
    }
    fn right_edges(&self, name: &str) -> Vec<(String, f32)> {
        self.h.tree().nodes.iter().filter(|n| n.rect.w > 0.0 && n.path.ends_with(name)).map(|n| (n.path.clone(), n.rect.r())).collect()
    }
}
#[test]
fn nudges_keep_the_ratio_and_stand_alone() {
    let mut r = Rig::new(360.0, 3000.0);
    r.select(&[A]);
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": "clip:11", "values": {"zoom": [1.2, 1.0]}})).unwrap();
    r.step();
    r.name("clip:11.zoom");
    r.run("key ]");
    let z = r.v(11, "zoom");
    assert!((z[0] - 1.21).abs() < 2e-3 && (z[1] / z[0] - 1.0 / 1.2).abs() < 1e-3, "{z:?}");
    r.undo_all();
    // the link is off: one component
    r.h.ui.persist.set_bool("param/ratio", false);
    r.name("clip:11.zoom");
    r.run("key ]");
    assert_eq!(r.v(11, "zoom")[1], 1.0);
    r.undo_all();
    r.h.ui.persist.remove("param/ratio");
    // a typed value is a step of its own, the keys after it are another
    let row = r.path("clip:11.opacity");
    r.run(&format!("click {row}/value\nkey cmd+a\ntype 50\nkey enter\nclick {row}/slider\nkey ]\nkey ]"));
    assert_eq!(r.v(11, "opacity")[0], 52.0);
    while r.v(11, "opacity")[0] > 50.0 {
        assert!(r.s.app.engine.doc.undo());
    }
    assert_eq!(r.v(11, "opacity")[0], 50.0);
}
#[test]
fn tab_goes_through_the_parameters() {
    let mut r = Rig::new(360.0, 3000.0);
    r.select(&[A]);
    let order: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.reset && n.role == Role::Group && n.addr.starts_with("clip:11.")).map(|n| n.addr.clone()).collect();
    r.run("key tab");
    r.step();
    let at = order.iter().position(|a| *a == r.h.ui.subject()).unwrap_or_else(|| panic!("'{}' {order:?}", r.h.ui.subject()));
    r.run("key tab");
    r.step();
    assert_eq!(r.h.ui.subject(), order[at + 1]);
    r.run("key shift+tab");
    r.step();
    assert_eq!(r.h.ui.subject(), order[at]);
    // while typing: the value is kept, the next parameter opens, and subject and caret are one
    let row = r.path("clip:11.opacity");
    r.run(&format!("click {row}/value\nkey cmd+a\ntype 33\nkey tab"));
    r.step();
    r.step();
    assert_eq!(r.v(11, "opacity")[0], 33.0);
    let k = order.iter().position(|a| a == "clip:11.opacity").unwrap();
    assert_eq!(r.h.ui.subject(), order[k + 1], "{order:?}");
    // through the components of a vector, then on
    let row = r.path("clip:11.position");
    r.run(&format!("click {row}/X\nkey cmd+a\ntype 40\nkey tab"));
    r.step();
    r.run("key cmd+a\ntype 30\nkey tab");
    r.step();
    r.step();
    let p = r.v(11, "position");
    assert_eq!((p[0], p[1]), (40.0, 30.0));
    let k = order.iter().position(|a| a == "clip:11.position").unwrap();
    assert_eq!(r.h.ui.subject(), order[k + 1]);
    // typing goes on in the numbers of the next parameter
    r.run("key escape\nkey escape");
}
#[test]
fn columns_belong_to_the_panel() {
    for w in [311.0, 280.0, 360.0] {
        let mut r = Rig::new(w, 60000.0);
        r.select(&[A]);
        r.open();
        let edges = |v: Vec<(String, f32)>| {
            let mut x: Vec<i32> = v.iter().map(|e| (e.1 * 2.0).round() as i32).collect();
            x.sort_unstable();
            x.dedup();
            x
        };
        let (num, key) = (r.right_edges("/value"), r.right_edges("/key"));
        assert!(num.len() > 60 && key.len() > 60, "{} {}", num.len(), key.len());
        assert_eq!(edges(num.clone()).len(), 1, "{w}: {:?}", num.iter().map(|e| e.1).collect::<Vec<_>>());
        assert_eq!(edges(key.clone()).len(), 1, "{w}: {:?}", key.iter().map(|e| e.1).collect::<Vec<_>>());
    }
}
#[test]
fn automatic_values_say_so() {
    let mut r = Rig::new(360.0, 4000.0);
    r.select(&[Obj::Job(0)]);
    r.open();
    let auto = ["Auto", "自动"];
    for (addr, zero) in [("peak_nits", "0"), ("tag_primaries", "0"), ("tag_transfer", "0"), ("tag_matrix", "0")] {
        let n = r.h.tree().nodes.iter().find(|n| n.reset && n.addr.ends_with(&format!(".{addr}"))).unwrap_or_else(|| panic!("{addr}\n{}", r.h.dump())).clone();
        assert!(auto.iter().any(|a| n.value.contains(a)) && n.value != zero, "{addr}: '{}' {} {}", n.value, n.addr, n.path);
    }
    r.select(&[Obj::Track(1)]);
    r.open();
    let n = r.h.tree().nodes.iter().find(|n| n.reset && n.addr.ends_with(".height")).unwrap().clone();
    assert!(auto.iter().any(|a| n.value.contains(a)), "{}", n.value);
    // rating is stars
    r.select(&[Obj::Media(7)]);
    r.open();
    let row = r.path("media:7.rating");
    let stars = r.h.tree().nodes.iter().filter(|n| n.path.starts_with(&row) && n.role == Role::Toggle).count();
    assert!(stars >= 3, "{stars}");
    r.run(&format!("click {row}/3"));
    assert_eq!(r.s.app.engine.doc.snapshot().media[&7].rating, 3);
}
#[test]
fn the_size_of_a_window_is_its_whole_size() {
    let mut r = Rig::new(360.0, 60000.0);
    r.select(&[A]);
    r.open();
    let row = r.path("window:450.size");
    let w = r.clip(11).grade.as_ref().unwrap().nodes[0].windows[0].clone();
    let half = w.params.get(schemas::window(), schemas::window().find("size").unwrap(), Time::ZERO)[0];
    let shown: f32 = r.h.tree().find(&format!("{row}/W")).unwrap().value.trim_end_matches(['%', ' ']).parse().unwrap();
    assert!((shown - half * 200.0).abs() < 0.01, "{shown} {half}");
    r.run(&format!("click {row}/W\nkey cmd+a\ntype 50\nkey enter"));
    let w = r.clip(11).grade.as_ref().unwrap().nodes[0].windows[0].clone();
    let got = w.params.get(schemas::window(), schemas::window().find("size").unwrap(), Time::ZERO);
    assert!((got[0] - 0.25).abs() < 1e-5, "{got:?} {shown} {half}");
}
#[test]
fn a_bypassed_equaliser_wakes_up_when_touched() {
    let mut r = Rig::new(360.0, 3000.0);
    r.select(&[Obj::Track(3)]);
    r.s.begin_frame();
    let s = schemas::track_audio();
    let Some(d) = s.defs.iter().find(|d| d.group == "eq" && d.ty == ParamType::Float) else { panic!("no equaliser") };
    let mut p = Params::table(&r.s, &[Obj::Track(3)], Table::Audio, |_| true).unwrap();
    let on = |r: &Rig| r.s.app.engine.doc.snapshot().active().unwrap().track(3).unwrap().audio.get(s, s.find("eq_on").unwrap(), Time::ZERO)[0] > 0.5;
    assert!(!on(&r));
    p.push(d.id, pn_ui::prelude::ParamAct::Set { v: [d.smax * 0.5, 0.0, 0.0, 0.0], comps: 1, delta: None, phase: pn_ui::prelude::EditPhase::Once });
    let n = r.s.app.engine.doc.history().len();
    let Rig { s: ses, h, .. } = &mut r;
    h.step(1.0 / 60.0, &mut |ui| p.clone().apply(ui, ses));
    assert!(on(&r));
    assert!(r.s.app.engine.doc.history().len() <= n.max(1) + 1);
}
#[test]
fn several_targets_are_counted() {
    let mut r = Rig::new(311.0, 1200.0);
    r.select(&[A, Obj::Clip(12)]);
    let name = r.h.tree().nodes.iter().find(|n| n.path.ends_with("header/target")).unwrap().label.clone();
    assert!(name.contains('2'), "{name}");
    assert_eq!(pn_views::inspector::header::title(&r.s, &[A, Obj::Clip(12)]), name);
}
#[test]
fn nothing_jumps_when_the_target_leaves_the_picture() {
    let mut r = Rig::new(311.0, 1200.0);
    r.select(&[A]);
    let y = |r: &Rig| r.h.tree().find(&r.path("clip:11.opacity")).unwrap().rect.y;
    let a = y(&r);
    r.s.place_playhead(Time::SECOND * 60, false);
    r.step();
    r.step();
    assert!(r.s.off_screen());
    assert_eq!(y(&r), a);
}
#[test]
fn a_locked_track_is_unlocked_from_the_inspector() {
    let mut r = Rig::new(311.0, 1200.0);
    r.select(&[A]);
    r.s.app.call(&Ctx::none(), "track", json!({"op": "set", "track": "V1", "values": {"locked": true}})).unwrap();
    r.step();
    r.step();
    r.run("click locked/inspector.unlock");
    assert!(!r.s.app.engine.doc.snapshot().active().unwrap().track(1).unwrap().locked);
}
#[test]
fn transitions_have_all_verbs() {
    let mut r = Rig::new(360.0, 2000.0);
    let t = Obj::Transition(11, Edge::Head);
    r.select(std::slice::from_ref(&t));
    r.run("key d");
    assert!(r.clip(11).head.as_ref().unwrap().off);
    let n = r.h.tree().nodes.iter().any(|n| n.label.contains("transition.enabled"));
    assert!(!n);
    r.run("key d");
    assert!(!r.clip(11).head.as_ref().unwrap().off);
    // copied and pasted onto another cut
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": "transition:11.head", "values": {"duration": 0.4}})).unwrap();
    r.step();
    r.run("key cmd+c");
    r.select(&[Obj::Cut(12, Edge::Head)]);
    r.run("key cmd+v");
    let h = r.clip(12).head.clone().expect("pasted");
    assert_eq!((h.kind.as_str(), h.dur), ("dip_to_color", Time::from_secs(0.4)));
    // `↑` `↓` go from one to the next
    assert_eq!(r.s.sel.to_vec(), [Obj::Transition(12, Edge::Head)]);
    r.run("key up");
    assert_eq!(r.s.sel.to_vec(), std::slice::from_ref(&t));
    r.run("key down");
    assert_eq!(r.s.sel.to_vec(), [Obj::Transition(12, Edge::Head)]);
    // the switch in the Inspector is the same
    r.select(&[t]);
    let head = r.h.tree().nodes.iter().find(|n| n.addr == "transition:11.head" && n.path.ends_with("head") && !n.path.contains("header")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {head}/enable"));
    assert!(r.clip(11).head.as_ref().unwrap().off);
}
#[test]
fn keyframes_have_all_verbs() {
    let mut r = Rig::new(360.0, 3000.0);
    r.select(&[A]);
    for (t, v) in [("2.0", 0.0), ("3.0", 100.0), ("4.0", 50.0)] {
        r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": "opacity", "at": t, "v": v})).unwrap();
    }
    r.step();
    let key = |s: i64| Obj::Key("clip:11.opacity".into(), Time::SECOND * s);
    let pick = |r: &mut Rig, k: Obj| {
        r.s.set_sub(k);
        r.step();
    };
    let keys = |r: &Rig| r.clip(11).video.keys("opacity").unwrap().iter().map(|k| (k.t.secs(), k.v[0], k.interp)).collect::<Vec<_>>();
    // Enter: its value for typing
    pick(&mut r, key(2));
    r.run("key enter");
    r.step();
    r.step();
    assert_eq!(r.s.f.t, Time::SECOND * 3);
    r.run("key cmd+a\ntype 80\nkey enter");
    assert_eq!(keys(&r)[1].1, 80.0, "{:?}", keys(&r));
    // ⌘D on itself: the next free frame
    pick(&mut r, key(2));
    r.run("command object.duplicate");
    let k = keys(&r);
    assert_eq!((k.len(), k[2].0, k[2].1), (4, 2.04, 80.0), "{k:?}");
    r.run("key backspace");
    // ⌥⌘V: value and easing
    r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "ease", "target": "clip:11", "param": "opacity", "at": "2.0", "interp": "hold"})).unwrap();
    pick(&mut r, key(1));
    r.run("key cmd+c");
    pick(&mut r, key(3));
    r.run("command object.pasteOnto");
    let k = keys(&r);
    assert_eq!((k[2].0, k[2].1, k[2].2), (3.0, 0.0, Interp::Hold), "{k:?}");
    // a parameter without keyframes says why nothing is removed
    let row = r.path("clip:11.rotation");
    r.run(&format!("click {row}/slider"));
    let before = r.bytes();
    r.run("key backspace");
    assert_eq!(r.bytes(), before);
    assert!(!r.h.ui.hint().is_empty());
    // ⌥⌘V on a parameter is the value
    r.run(&format!("click {row}/value\nkey cmd+a\ntype 12\nkey enter\nclick {row}/slider\nkey cmd+c"));
    let pan = r.path("clip:11.opacity");
    r.s.place_playhead(Time::SECOND * 9 / 2, false);
    r.step();
    r.run(&format!("click {pan}/slider\ncommand object.pasteOnto"));
    assert!(keys(&r).iter().any(|k| k.1 == 12.0), "{:?}", keys(&r));
}
/// Nothing jumps (ui-spec, I-10): while the LUT folders are searched the panel has the height it has afterwards.
#[test]
fn what_is_found_later_moves_nothing() {
    use pn_views::browser::colour::{Subject, height};
    pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
    let _home = pn_base::Home::new();
    let mut s = Session::new(App::new(Engine::with(Document::new(project()))));
    s.begin_frame();
    let lib = s.app.engine.looks.library_now(&s.app.engine.doc.snapshot());
    for w in [280.0, 360.0] {
        let at = |l| height(&s, &Subject::Items(vec![7]), l, w);
        assert_eq!(at(None), at(Some(&lib)), "{w}");
    }
    // the row says where the search is, for spaces with an official LUT only
    use pn_views::browser::colour::{LutStatus, lut_status};
    assert!(matches!(lut_status(None, "nlog"), Some(LutStatus::Searching)));
    assert!(lut_status(None, "rec709").is_none() && lut_status(Some(&lib), "rec709").is_none());
    let mut lib = (*lib).clone();
    lib.files.retain(|f| f.input != "nlog");
    assert!(matches!(lut_status(Some(&lib), "nlog"), Some(LutStatus::Missing(_))));
    let known = pn_engine::looks::LutFile { path: "/x/N-Log.cube".into(), name: "N-Log".into(), folder: "".into(), root: 0, size: 33, one_d: false, title: String::new(), input: "nlog", vendor: "Nikon", origin: pn_engine::looks::Origin::Content, known: None };
    lib.files.push(known);
    assert!(matches!(lut_status(Some(&lib), "nlog"), Some(LutStatus::There("Nikon", f)) if &*f.name == "N-Log"));
}
/// Alignment of a title: what the model says is the choice that is on, and a press on each writes that one; a transition's alignment is a
/// part of one and stays in percent.
#[test]
fn title_alignment_is_shown_and_written() {
    let mut r = Rig::new(360.0, 4000.0);
    r.select(&[Obj::Clip(13)]);
    r.open();
    let t = schemas::title();
    for id in ["align", "valign"] {
        let get = |r: &Rig| r.clip(13).gen_params.get(t, t.find(id).unwrap(), Time::ZERO)[0] as usize;
        let row = r.path(&format!("title:13.{id}"));
        let on = |r: &Rig| -> Vec<usize> { r.h.tree().nodes.iter().filter(|n| n.role == Role::Radio && n.path.starts_with(&row)).enumerate().filter(|(_, n)| n.flags.has(Flags::CHECKED)).map(|(i, _)| i).collect() };
        let paths: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Radio && n.path.starts_with(&row)).map(|n| n.path.clone()).collect();
        if id == "align" {
            // four of them (justified text) are a list
            assert_eq!((paths.len(), get(&r)), (0, 1), "{id}");
            for (i, name) in [(3, "justify"), (2, "right"), (0, "left"), (1, "center")] {
                r.run(&format!("click {row}/value\nclick {name}"));
                assert_eq!(get(&r), i, "{id} {name}");
            }
            continue;
        }
        assert_eq!(paths.len(), 3, "{id}");
        assert_eq!((on(&r), get(&r)), (vec![1], 1), "{id} is in the centre");
        for i in [2, 0, 1] {
            r.run(&format!("click {}", paths[i]));
            assert_eq!((get(&r), on(&r)), (i, vec![i]), "{id}");
        }
    }
    r.undo_all();
    r.select(&[Obj::Transition(11, Edge::Head)]);
    r.open();
    let row = r.path("transition:11.head.align");
    assert!(r.h.tree().find(&format!("{row}/value")).unwrap().value.starts_with("50"));
    r.run(&format!("click {row}/value\nkey cmd+a\ntype 25\nkey enter"));
    assert_eq!(r.clip(11).head.as_ref().unwrap().align, 0.25);
}
/// An automatic value is the word and the number with its unit, no slider and nobody's change; typing takes over, `R` gives it back.
#[test]
fn automatic_numbers_have_no_slider() {
    let mut r = Rig::new(360.0, 4000.0);
    for (o, addr) in [(Obj::Job(0), "job:0.peak_nits"), (Obj::App, "app.memory_gb")] {
        r.select(&[o]);
        r.open();
        let row = r.path(addr);
        let slider = |r: &Rig| r.h.tree().find(&format!("{row}/slider")).is_some();
        let dot = |r: &Rig| r.h.tree().nodes.iter().any(|n| n.path.starts_with(&row) && n.command == "object.reset" && n.rect.w > 0.0);
        assert!(!slider(&r) && !dot(&r), "{addr}\n{}", r.h.dump());
        if addr.starts_with("job") {
            r.run(&format!("click {row}/value\nkey cmd+a\ntype 600\nkey enter"));
            assert!(slider(&r) && dot(&r));
            r.run("command object.reset");
            assert!(!slider(&r));
        }
    }
}
/// The link of zoom leaves room for the unit of both components at the width of the Edit page.
#[test]
fn zoom_has_its_unit() {
    let mut r = Rig::new(311.0, 4000.0);
    r.select(&[A]);
    let row = r.path("clip:11.zoom");
    let at = |r: &Rig, k: &str| r.h.tree().find(&format!("{row}/{k}")).unwrap().rect;
    let (x, y, link) = (at(&r, "X"), at(&r, "Y"), at(&r, "ratio"));
    assert!(link.x >= x.r() - 0.5 && link.r() <= y.x + 0.5 && (x.w - y.w).abs() < 1.0, "{x:?} {link:?} {y:?}");
    assert!(x.w >= 57.0, "{x:?}");
    r.run(&format!("click {row}/ratio"));
    assert_eq!(r.h.ui.persist.bool("param/ratio"), Some(false));
}
/// Nothing jumps (I-10) when a file is missed, its colour is detected or a measurement is found to be missing.
#[test]
fn what_turns_up_moves_nothing() {
    let mut r = Rig::new(360.0, 60000.0);
    let places = |r: &Rig, skip: &str| -> Vec<(String, i32)> {
        r.h.tree().nodes.iter().filter(|n| n.path.contains("/body/scroll/") && (skip.is_empty() || !n.path.contains(skip))).map(|n| (n.path.clone(), n.rect.y as i32)).collect()
    };
    let change = |r: &mut Rig, f: &dyn Fn(&mut MediaItem)| {
        r.s.app.engine.doc.edit("x", "", |p| { f(p.media_mut(7).unwrap()); Ok(()) }).unwrap();
        r.step();
        r.step();
    };
    // a media item: file gone, colour detected, quality judged
    r.select(&[Obj::Media(7)]);
    r.open();
    change(&mut r, &|m| (m.info.color_reason, m.info.color_confidence) = (String::new(), 0.0));
    let before = places(&r, "");
    change(&mut r, &|m| m.offline = true);
    assert_eq!(places(&r, ""), before);
    let head = r.h.tree().nodes.iter().find(|n| n.path.ends_with("header/target")).unwrap().value.clone();
    assert!(head == "The media file is missing" || head == "媒体文件缺失", "{head}");
    change(&mut r, &|m| (m.info.color_reason, m.info.color_confidence) = ("N-Log tag".into(), 0.98));
    assert_eq!(places(&r, ""), before);
    change(&mut r, &|m| drop(m.info.meta.insert("quality.score".into(), "0.8".into())));
    assert_eq!(places(&r, "quality"), before);
    // known when the item is chosen it comes before the facts
    r.select(&[A]);
    r.select(&[Obj::Media(7)]);
    r.open();
    let y = |r: &Rig, k: &str| r.h.tree().nodes.iter().find(|n| n.path.contains(k)).unwrap_or_else(|| panic!("{k}")).rect.y;
    assert!(y(&r, "media∕quality") < y(&r, "media∕picture"));
    // the loudness of a clip
    r.select(&[Obj::Clip(21)]);
    r.open();
    assert!(r.h.tree().nodes.iter().any(|n| n.path.ends_with("/measure")));
}
#[test]
fn several_names_are_no_name() {
    let mut r = Rig::new(360.0, 60000.0);
    r.select(&[A, Obj::Clip(12)]);
    r.open();
    let row = r.path("clip:11.name");
    let n: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.starts_with(&row)).map(|n| n.value.clone()).collect();
    assert!(!n.iter().any(|v| v.contains("C011")), "{n:?}");
    r.run(&format!("dblclick {row}/value\ntype Same\nkey enter"));
    assert_eq!((r.clip(11).name.as_str(), r.clip(12).name.as_str()), ("Same", "Same"));
    // the first is at its limit, the other goes on
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": "clip:12", "values": {"opacity": 40}})).unwrap();
    r.step();
    let row = r.path("clip:11.opacity");
    r.run(&format!("drag {row}/value 40 0 5"));
    assert_eq!(r.v(11, "opacity")[0], 100.0);
    assert!(r.v(12, "opacity")[0] > 41.0, "{}", r.v(12, "opacity")[0]);
}
#[test]
fn the_automatic_place_of_a_title_says_why_and_yields() {
    let mut r = Rig::new(360.0, 4000.0);
    let mut v: serde_json::Value = serde_json::from_str(schemas::TITLE_PRESETS.iter().find(|x| x.id == "lower_third").unwrap().json).unwrap();
    v["text"] = json!("The name of somebody who has much to say\nand what she does");
    r.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "title", json!({"op": "set", "clips": ["clip:13"], "values": v})).unwrap();
    r.s.app.call(&Ctx::none(), "subtitle", json!({"op": "add", "at": 2, "dur": 3, "text": "A line of dialogue that is long enough to lie under the title"})).unwrap();
    r.s.place_playhead(Time::SECOND * 3, false);
    r.select(&[Obj::Clip(13)]);
    r.open();
    let t = schemas::title();
    let stored = |r: &Rig| r.clip(13).gen_params.get(t, t.find("position").unwrap(), Time::ZERO);
    let a = stored(&r);
    let row = r.path("title:13.position");
    let shown = |r: &Rig, c: &str| -> f32 { r.h.tree().find(&format!("{row}/{c}")).unwrap().value.replace(['%', ' '], "").replace("自动", "").replace("Auto", "").replace('−', "-").parse().unwrap() };
    let note = r.h.tree().nodes.iter().find(|n| n.path.ends_with("note.position")).unwrap_or_else(|| panic!("{}", r.h.dump())).label.clone();
    assert!(note.contains("避让字幕") || note.contains("subtitles"), "{note}");
    assert!(shown(&r, "Y") < a[1] * 100.0 - 0.5, "{} {}", shown(&r, "Y"), a[1]);
    // touching one component takes over the place it has: nothing jumps
    let y = shown(&r, "Y");
    r.run(&format!("click {row}/X\nkey cmd+a\ntype 30\nkey enter"));
    let b = stored(&r);
    assert!((b[0] - 0.3).abs() < 1e-4 && (b[1] * 100.0 - y).abs() < 0.2, "{b:?} {y}");
    r.step();
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.ends_with("note.position")));
    r.undo_all();
}
/// The whole window.
struct Whole {
    sh: pn_views::shell::Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Whole {
    fn new(w: f32, h: f32, page: pn_views::session::Page) -> Whole {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
        let _home = pn_base::Home::new();
        let sh = pn_views::shell::Shell::new(App::new(Engine::with(Document::new(project()))));
        know_luts(&sh.s);
        let mut r = Whole { sh, h: Headless::new(w, h, 1.0), _home };
        r.sh.s.page = page;
        r.sh.s.begin_frame();
        r.sh.s.place_playhead(Time::SECOND * 3, false);
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Whole { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }
    fn run(&mut self, script: &str) {
        let Whole { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle();
    }
    fn select(&mut self, v: &[Obj]) {
        self.sh.s.sel.set(v.to_vec());
        self.sh.s.sel.lead = v.first().cloned();
        self.sh.s.sub.clear();
        self.sh.s.hold();
        self.settle();
    }
}
#[test]
fn the_hint_line_and_the_header_say_the_same() {
    let mut r = Whole::new(1728.0, 1117.0, pn_views::session::Page::Edit);
    for v in [vec![A], vec![A, Obj::Clip(12)], vec![Obj::Track(1), Obj::Track(2)], vec![Obj::Media(7)]] {
        r.select(&v);
        let t = r.h.tree();
        let head = t.nodes.iter().find(|n| n.path.ends_with("header/target")).unwrap().label.clone();
        let hint = t.nodes.iter().find(|n| n.path.ends_with("hint")).unwrap().label.clone();
        assert!(hint == head || hint.ends_with(&format!(" · {head}")), "'{hint}' and '{head}'");
        assert_eq!(v.len() > 1, head.starts_with(&v.len().to_string()), "{head}");
    }
}
#[test]
fn keyframe_tools_stay_off_the_tabs_of_their_dock() {
    for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
        let mut r = Whole::new(w, h, pn_views::session::Page::Edit);
        for (p, id) in [("opacity", "2.0"), ("rotation", "2.5"), ("crop", "3.0")] {
            r.sh.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": p, "at": id})).unwrap();
        }
        r.select(&[A]);
        r.run("command panel.keyframes");
        let t = r.h.tree();
        let body = t.nodes.iter().find(|n| n.path.ends_with("keyframes")).unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
        let tabs: Vec<_> = t.nodes.iter().filter(|n| n.role == Role::Tab && n.rect.r() > body.x && n.rect.x < body.r() && (n.rect.b() - body.y).abs() < 2.0).collect();
        let tools: Vec<_> = t.nodes.iter().filter(|n| n.path.contains("keyframes/tools/")).collect();
        assert!(tools.len() >= 4, "{w}: {}", tools.len());
        for a in &tools {
            for b in &tabs {
                assert!(a.rect.r() <= b.rect.x + 0.5 || b.rect.r() <= a.rect.x + 0.5, "{w}: {} over {}", a.path, b.path);
            }
        }
    }
}
#[test]
fn points_are_copied_and_take_each_others_height() {
    let mut r = Whole::new(1728.0, 1117.0, pn_views::session::Page::Color);
    r.sh.s.app.call(&Ctx::none(), "grade", json!({"op": "set_curve", "targets": ["node:11/401"], "curve": "y", "points": [[0.0, 0.0], [0.3, 0.2], [0.7, 0.8], [1.0, 1.0]]})).unwrap();
    r.select(&[A]);
    let pts = |r: &Whole| r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(11).unwrap().grade.as_ref().unwrap().nodes[0].curves.get(CurveKind::Y).clone();
    r.sh.s.set_sub(Obj::Node(11, 401));
    r.settle();
    let pick = |r: &mut Whole, i: u32| r.run(&format!("click secondary/curves/curves/y.{i}"));
    assert_eq!(pts(&r).len(), 4);
    pick(&mut r, 1);
    r.run("key cmd+c");
    pick(&mut r, 1);
    r.run("key cmd+v");
    assert_eq!(pts(&r).len(), 5, "{:?}", pts(&r));
    r.sh.s.app.engine.doc.undo();
    r.settle();
    pick(&mut r, 2);
    r.run("key alt+cmd+v");
    let p = pts(&r);
    assert!((p[2][1] - 0.2).abs() < 1e-3, "{p:?}");
}
/// The characters section: the part that was selected in the picture, else the whole text; every change is one step, reset takes looks away.
#[test]
fn characters_have_looks_of_their_own() {
    let mut r = Rig::new(360.0, 6000.0);
    r.select(&[Obj::Clip(13)]);
    r.open();
    r.s.viewer.chars = Some(pn_views::viewer::text::Chars { clip: 13, from: 1, to: 3 });
    r.step();
    r.step();
    let row = r.path("title:13.chars[1-3].size");
    r.run(&format!("click {row}/value\nkey cmd+a\ntype 150\nkey enter"));
    let runs = r.clip(13).runs.clone();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!((runs[0].from, runs[0].to, runs[0].size), (1, 3, Some(1.5)));
    let row = r.path("title:13.chars[1-3].underline");
    r.run(&format!("click {row}/value"));
    assert_eq!(r.clip(13).runs[0].underline, Some(true));
    r.undo_all();
    assert!(r.clip(13).runs.is_empty());
    // without a selection it is the whole text
    r.s.viewer.chars = None;
    r.step();
    r.step();
    assert!(r.h.tree().nodes.iter().any(|n| n.addr == "title:13.chars[0-5].color"), "{}", r.h.dump());
}
/// What a title is not as it was meant is said in its section.
#[test]
fn a_missing_font_is_said() {
    let mut r = Rig::new(360.0, 4000.0);
    r.s.app.call(&Ctx::none(), "title", json!({"op": "set", "clips": ["clip:13"], "values": {"font": "No Such Font"}})).unwrap();
    r.select(&[Obj::Clip(13)]);
    r.open();
    assert!(r.h.tree().nodes.iter().any(|n| n.path.contains("notice.missing_font") && n.label.contains("No Such Font")), "{}", r.h.dump());
    r.s.app.call(&Ctx::none(), "title", json!({"op": "set", "clips": ["clip:13"], "values": {"font": "Songti SC", "text": "a\u{10FFFD}"}})).unwrap();
    r.step();
    r.step();
    assert!(r.h.tree().nodes.iter().any(|n| n.path.contains("notice.missing_glyph")), "{}", r.h.dump());
}

/// What a typed number means, by the unit that stands in the row: per cent of a fraction are hundredths, frames are frames of the timeline (25 in a
/// second here), a window's size is stored as half of what is shown (per cent of the frame's height), everything else is stored as it stands.
fn meant(addr: &str, shown: &str, stored: &str, v: f32) -> f32 {
    match (shown, stored) {
        _ if addr.starts_with("window:") && addr.ends_with(".size") => v / 200.0,
        ("%", u) if u != "%" => v / 100.0,
        ("f", "s") => v / 25.0,
        _ => v,
    }
}
/// The switch of the part that a parameter belongs to: an edit of something that is off switches it on (P8 b).
fn switch_of(id: &str) -> Option<String> {
    let part = id.split('_').next().unwrap();
    match part {
        _ if matches!(id, "line_spacing" | "line_breaking" | "line_balance") => None,
        "shadow" | "box" | "line" | "d3" => Some(part.to_string()),
        // the lines under the first one belong to the accent line
        "second" => Some("line".into()),
        p if p.starts_with("eq") && p.len() > 2 => Some("eq_on".into()),
        "field" if matches!(id, "field_azimuth" | "field_elevation" | "field_spread") => Some("field_on".into()),
        "qual" | "gate" | "comp" | "lim" | "duck" => Some(format!("{part}_on")),
        _ => None,
    }
}
/// "Edits equal commands" (ui-inspector): a value that is typed in a row leaves the project exactly as the command with that value does, for every
/// parameter with a number, in every kind of section; and the row shows what the command has set.
#[test]
fn typed_values_equal_commands() {
    use pn_ui::prelude::{ParamKind, ParamSource};
    let mut r = Rig::new(360.0, 60000.0);
    let (mut n, mut kinds) = (0, std::collections::BTreeSet::new());
    let mut wrong: Vec<String> = vec![];
    let mut sections: Vec<(Vec<Obj>, Obj, Vec<Table>)> = vec![
        (vec![A], A, vec![Table::Main]),
        (vec![A], Obj::Clip(21), vec![Table::Audio]),
        (vec![A], Obj::Transition(11, Edge::Head), vec![Table::Main, Table::Own]),
        (vec![A], Obj::Node(11, 401), vec![Table::Main]),
        (vec![A], Obj::Window(11, 401, 450), vec![Table::Main]),
        (vec![Obj::Clip(13)], Obj::Clip(13), vec![Table::Content]),
        (vec![Obj::Clip(600)], Obj::Clip(600), vec![Table::Content]),
        (vec![Obj::Track(3)], Obj::Track(3), vec![Table::Main]),
    ];
    for i in [0usize, 3, 9, 17] {
        sections.push((vec![A], Obj::Fx(11, 100 + i as Id), vec![Table::Main]));
        sections.push((vec![A], Obj::Fx(21, 200 + i.min(schemas::AUDIO_FX.len() - 1) as Id), vec![Table::Main]));
    }
    struct One {
        addr: String,
        lo: f32,
        hi: f32,
        def: f32,
        reason: bool,
        kind: ParamKind,
        comps: Vec<String>,
        shown: String,
        stored: &'static str,
        ratio: bool,
        discrete: bool,
    }
    for (sel, o, tables) in sections {
        r.select(&sel);
        r.open();
        r.s.begin_frame();
        for t in tables {
            let Some(p) = Params::table(&r.s, std::slice::from_ref(&o), t, |_| true) else { continue };
            let list: Vec<One> = (0..ParamSource::count(&p))
                .filter(|i| !pn_views::params::is_group_switch(p.def(*i)))
                .map(|i| {
                    let d = ParamSource::desc(&p, i);
                    One {
                        addr: p.addr(i).to_string(),
                        lo: d.smin,
                        hi: d.smax,
                        def: d.def[usize::from(d.kind.comps() > 1)],
                        reason: ParamSource::value(&p, i).reason.is_some(),
                        kind: d.kind,
                        comps: d.comp_names.iter().map(|c| c.to_string()).collect(),
                        shown: d.unit.to_string(),
                        stored: p.def(i).unit,
                        ratio: d.ratio,
                        discrete: p.def(i).ty == pn_model::ParamType::Int,
                    }
                })
                .collect();
            for x in list.into_iter().filter(|x| x.kind.numeric()) {
                let addr = &x.addr;
                let Some(path) = r.h.tree().nodes.iter().find(|n| n.reset && n.role == Role::Group && n.addr == *addr).map(|n| n.path.clone()) else { continue };
                let many = x.kind.comps() > 1;
                // of several numbers the second one is typed: the others stay as they are
                let c = usize::from(many);
                let field = if many { format!("{path}/{}", x.comps[c]) } else { format!("{path}/value") };
                if r.h.tree().find(&field).is_none() {
                    continue;
                }
                let fine = if x.hi - x.lo < 10.0 && !x.discrete { 100.0 } else { 1.0 };
                let v = [0.75f32, 0.25].map(|k| ((x.lo + (x.hi - x.lo) * k) * fine).round() / fine).into_iter().find(|v| *v != x.def).unwrap();
                let before = r.bytes();
                let steps = r.s.app.engine.doc.position().0;
                r.run(&format!("click {field}\nkey cmd+a\ntype {v}\nkey enter"));
                let typed = r.bytes();
                // (the first band of an equaliser is a cut, which has no gain; the handles of a curve count while it is one's own)
                if x.reason || addr.ends_with(".eq1_gain") || addr.starts_with("transition:") && (addr.ends_with(".ease_from") || addr.ends_with(".ease_to")) {
                    // a row that says why it is of no use now takes nothing
                    if typed != before {
                        wrong.push(format!("{addr}: not available, and it took {v}"));
                        while r.s.app.engine.doc.undo() {}
                        r.step();
                    }
                    continue;
                }
                if typed == before {
                    wrong.push(format!("{addr}: typing {v} changes nothing"));
                    continue;
                }
                if r.s.app.engine.doc.position().0 != steps + 1 {
                    wrong.push(format!("{addr}: typing {v} is {} steps", r.s.app.engine.doc.position().0 - steps));
                }
                while r.s.app.engine.doc.undo() {}
                r.step();
                assert_eq!(r.bytes(), before, "{addr}");
                let m = meant(addr, &x.shown, x.stored, v);
                let value = match (many, x.ratio) {
                    (false, _) => json!(m),
                    // (a locked pair moves as one)
                    (true, true) => json!([m, m]),
                    (true, false) => json!((0..x.kind.comps()).map(|k| if k == c { json!(m) } else { serde_json::Value::Null }).collect::<Vec<_>>()),
                };
                let (head, id) = addr.rsplit_once('.').unwrap();
                if let Err(e) = r.s.app.call(&Ctx::none(), "param_set", json!({"target": head, "values": {id: value.clone()}})) {
                    wrong.push(format!("{addr} = {v} {}: the row takes it, the command says: {e:#}", x.shown));
                    continue;
                }
                r.step();
                // (what was off is on now)
                if let Some(on) = switch_of(id).filter(|on| Params::table(&r.s, std::slice::from_ref(&o), t, |_| true).is_some_and(|p| p.index(on).is_some())) {
                    while r.s.app.engine.doc.undo() {}
                    r.s.app.call(&Ctx::none(), "param_set", json!({"target": head, "values": {id: value, on: true}})).unwrap_or_else(|e| panic!("{addr}: {e:#}"));
                    r.step();
                }
                let a = r.bytes();
                if a != typed {
                    let at = a.bytes().zip(typed.bytes()).position(|(x, y)| x != y).unwrap_or(0);
                    let cut = |s: &str| s[at.saturating_sub(30)..(at + 30).min(s.len())].to_string();
                    wrong.push(format!("{addr} = {v} {}: the command gives ..{}.. and the row ..{}..", x.shown, cut(&a), cut(&typed)));
                }
                // and the row shows it
                let shown = r.h.tree().find(&field).unwrap().value.replace('\u{2212}', "-");
                let number: String = shown.chars().skip_while(|c| !c.is_ascii_digit() && *c != '-').take_while(|c| c.is_ascii_digit() || "-.".contains(*c)).collect();
                if !number.parse::<f32>().is_ok_and(|y| (y - v).abs() < 0.51 / fine) {
                    wrong.push(format!("{addr}: the row shows '{shown}' for {v}"));
                }
                while r.s.app.engine.doc.undo() {}
                r.step();
                n += 1;
                kinds.insert(addr.split(':').next().unwrap().to_string());
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {n} wrong:\n{}", wrong.len(), wrong.join("\n"));
    assert!(n > 120, "{n} parameters were typed");
    assert!(["clip", "node", "fx", "transition", "window", "track"].iter().all(|k| kinds.contains(*k)), "{kinds:?}");
}
/// What a person would type there.
fn text_for(addr: &str) -> &'static str {
    match addr.rsplit('.').next().unwrap() {
        "start_timecode" => "10:00:00:00",
        "conform_rate" => "24",
        "channel_order" => "2 1",
        _ => "Qa",
    }
}
/// "Edits equal commands" (ui-inspector) for what is no number: a switch, an entry of a list, a colour and a text that are set by hand in their row leave
/// the project exactly as the command with that value does, in every kind of section.
#[test]
fn chosen_values_equal_commands() {
    use pn_ui::prelude::{ParamKind, ParamSource};
    let mut r = Rig::new(360.0, 60000.0);
    let mut done: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    let mut wrong: Vec<String> = vec![];
    let mut sections: Vec<(Vec<Obj>, Obj, Vec<Table>)> = vec![
        (vec![A], A, vec![Table::Main]),
        (vec![A], Obj::Clip(21), vec![Table::Audio]),
        (vec![A], Obj::Transition(11, Edge::Head), vec![Table::Main, Table::Own]),
        (vec![A], Obj::Node(11, 401), vec![Table::Main]),
        (vec![A], Obj::Window(11, 401, 450), vec![Table::Main]),
        (vec![Obj::Clip(13)], Obj::Clip(13), vec![Table::Content]),
        (vec![Obj::Clip(600)], Obj::Clip(600), vec![Table::Content]),
        (vec![Obj::Track(3)], Obj::Track(3), vec![Table::Main, Table::Audio]),
        (vec![Obj::Media(7)], Obj::Media(7), vec![Table::Own]),
        (vec![Obj::Timeline(900)], Obj::Timeline(900), vec![Table::Own]),
    ];
    for i in 0..schemas::VIDEO_FX.len() {
        sections.push((vec![A], Obj::Fx(11, 100 + i as Id), vec![Table::Main]));
    }
    for (sel, o, tables) in sections {
        r.select(&sel);
        r.open();
        r.s.begin_frame();
        for t in tables {
            let Some(p) = Params::table(&r.s, std::slice::from_ref(&o), t, |_| true) else { continue };
            let list: Vec<(String, ParamKind)> = (0..ParamSource::count(&p))
                .filter(|i| !pn_views::params::is_group_switch(p.def(*i)) && ParamSource::value(&p, *i).reason.is_none())
                .map(|i| (p.addr(i).to_string(), ParamSource::desc(&p, i).kind))
                .filter(|x| !x.1.numeric())
                .collect();
            for (addr, kind) in list {
                let Some(path) = r.h.tree().nodes.iter().find(|n| n.reset && n.role == Role::Group && n.addr == *addr).map(|n| n.path.clone()) else { continue };
                // (there is no other track to hear, 25 frames have no drop frame, and the path is asked for by a panel of the system)
                let last = addr.rsplit('.').next().unwrap();
                let none = ["duck_source", "gate_key", "comp_key", "drop_frame", "path"].contains(&last);
                // (nor a deliverable, nor a configuration of colours)
                let ocio = matches!(&o, Obj::Fx(_, id) if schemas::VIDEO_FX.get((*id - 100) as usize).is_some_and(|s| s.id == "ocio"));
                // (and a timeline that is not twice as wide as high is no 360 picture, one that is not as wide as high no VR180, nor gapless while its V1
                // has gaps)
                let none = none || (["sphere", "vr180", "mode"].contains(&last) && matches!(o, Obj::Timeline(_))) || (last == "target" && matches!(o, Obj::Timeline(_))) || ocio && ["from", "to", "display", "view", "looks"].contains(&last);
                let off = r.h.tree().nodes.iter().any(|n| (n.path == path || n.path.starts_with(&format!("{path}/"))) && !n.reason.is_empty());
                if none || off {
                    continue;
                }
                let find = |r: &Rig, end: &str| r.h.tree().find(&format!("{path}/{end}")).map(|n| n.path.clone());
                let before = r.bytes();
                let steps = r.s.app.engine.doc.position().0;
                let mut lit = None::<(String, String)>;
                match kind {
                    ParamKind::Bool => {
                        r.name(&addr);
                        r.run("key enter");
                    }
                    ParamKind::Choice => {
                        r.name(&addr);
                        r.run("key enter");
                        // (the fonts of this Mac are read when they are asked for)
                        let t = std::time::Instant::now();
                        while r.h.tree().nodes.iter().any(|n| n.label.contains("Reading the fonts")) && t.elapsed().as_secs() < 60 {
                            std::thread::sleep(std::time::Duration::from_millis(50));
                            r.step();
                        }
                        r.run("key down");
                        // the entry that the key stands on
                        lit = r.h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.flags.has(Flags::SELECTED)).map(|n| (n.path.rsplit('/').next().unwrap().to_string(), n.label.clone()));
                        r.run("key enter");
                    }
                    ParamKind::Color => match find(&r, "hex") {
                        Some(f) => r.run(&format!("click {f}\nkey cmd+a\ntype 3366CC\nkey enter")),
                        None => continue,
                    },
                    _ => match find(&r, "value") {
                        Some(f) => r.run(&format!("click {f}\nkey cmd+a\ntype {}\nkey enter", text_for(&addr))),
                        None => continue,
                    },
                }
                let by_hand = r.bytes();
                if by_hand == before {
                    wrong.push(format!("{addr} {kind:?}: the hand changes nothing"));
                    continue;
                }
                if r.s.app.engine.doc.position().0 != steps + 1 {
                    wrong.push(format!("{addr} {kind:?}: {} steps", r.s.app.engine.doc.position().0 - steps));
                }
                let (head, id) = addr.rsplit_once('.').unwrap();
                let read = |r: &Rig| {
                    let got = r.s.app.call(&Ctx::none(), "param_get", json!({"target": head, "params": [id]})).unwrap_or_else(|e| panic!("{addr}: {e:#}")).json;
                    got["params"].as_array().and_then(|v| v.iter().find(|x| x["id"] == id)).unwrap_or_else(|| panic!("{addr}: {got}")).clone()
                };
                let value = read(&r)["value"].clone();
                while r.s.app.engine.doc.undo() {}
                r.step();
                assert_eq!(r.bytes(), before, "{addr}");
                // it is what the hand meant: the other way of a switch, another entry of the list, the colour and the words that were typed
                let was = read(&r);
                let blue = |v: &serde_json::Value| v.as_array().is_some_and(|l| [0x33, 0x66, 0xcc].iter().zip(l).all(|(x, y)| y.as_f64().is_some_and(|y| (y - *x as f64 / 255.0).abs() < 0.01)));
                let meant = match kind {
                    ParamKind::Bool => value == json!(was["value"] != json!(true)),
                    ParamKind::Choice => {
                        let said = value.as_str().map_or_else(|| value.to_string(), String::from);
                        value != was["value"] && lit.as_ref().is_some_and(|l| l.0 == said)
                    }
                    ParamKind::Color => blue(&value) || value.as_str().is_some_and(|x| x.to_lowercase().contains("3366cc")),
                    // (the key that ends a text of one line begins a line in one of several; a file has the folder that it lies in)
                    _ => value.as_str().map(|v| v.trim_end_matches('\n')).is_some_and(|v| v == text_for(&addr) || id == "proxy" && v.ends_with(&format!("/{}", text_for(&addr)))),
                };
                if !meant {
                    wrong.push(format!("{addr} {kind:?}: {} became {value} {lit:?}", was["value"]));
                }
                // (an edit of something that is off switches it on)
                let mut values = json!({id: value.clone()});
                if let Some(on) = switch_of(id).filter(|on| on != id && Params::table(&r.s, std::slice::from_ref(&o), t, |_| true).is_some_and(|p| p.index(on).is_some())) {
                    values[on] = json!(true);
                }
                if let Err(e) = r.s.app.call(&Ctx::none(), "param_set", json!({"target": head, "values": values})) {
                    wrong.push(format!("{addr} = {value}: the row takes it, the command says: {e:#}"));
                    continue;
                }
                r.step();
                let a = r.bytes();
                if a != by_hand {
                    let at = a.bytes().zip(by_hand.bytes()).position(|(x, y)| x != y).unwrap_or(0);
                    let cut = |s: &str| String::from_utf8_lossy(&s.as_bytes()[at.saturating_sub(30).min(s.len())..(at + 130).min(s.len())]).into_owned();
                    wrong.push(format!("{addr} = {value}: the command gives ..{}.. and the row ..{}..", cut(&a), cut(&by_hand)));
                }
                while r.s.app.engine.doc.undo() {}
                r.step();
                done.entry(format!("{kind:?}")).or_default().push(addr);
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong of {:?}:\n{}", wrong.len(), done.iter().map(|(k, v)| (k, v.len())).collect::<Vec<_>>(), wrong.join("\n"));
    let n = |k: &str| done.get(k).map_or(0, Vec::len);
    assert!(n("Bool") > 20 && n("Choice") > 20 && n("Color") > 5 && n("Text") > 3, "{:?}", done.iter().map(|(k, v)| (k, v.len())).collect::<Vec<_>>());
}
/// clip-speed-curve by hand: a ramp of even speeds has a second lane in percent; a key pulled up or down changes the speed there, a corner is smoothed by the
/// free curve, the curve of a stretch has handles of its own.
#[test]
fn the_speed_of_a_ramp_is_a_curve_by_hand() {
    let mut r = Rig::new(800.0, 900.0);
    r.select(&[A]);
    r.lanes = true;
    let c = r.clip(11);
    let (t0, t1) = (c.key_origin.secs(), (c.key_origin + c.dur).secs());
    let mid = (t0 + t1) / 2.0;
    r.s.app.call(&Ctx::none(), "speed", json!({"op": "curve", "clip": "clip:11", "ripple": false, "keys": [{"t": t0, "percent": 50}, {"t": mid, "percent": 50}, {"t": mid, "percent": 25}, {"t": t1, "percent": 25}]})).unwrap();
    r.step();
    pn_views::keyframes::open_ramp(&mut r.h.ui, &mut r.s, 11);
    r.step();
    r.step();
    let lane = |r: &Rig, of: &str| r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains(&format!("{of}@"))).cloned().collect::<Vec<_>>();
    assert_eq!((lane(&r, "remap").len(), lane(&r, "pace").len()), (3, 3), "{}", r.h.dump());
    // pulled up in its graph: that stretch is faster, the other keeps its speed, what follows stays
    r.run("click rows/graph.clip:11.pace\nwait 0.1");
    r.step();
    let before = r.clip(11);
    let key = lane(&r, "pace")[0].clone();
    let (x, y) = (key.rect.cx(), key.rect.b() + 24.0);
    let mut hit = None;
    for dy in (0..120).step_by(3) {
        let y = y + dy as f32 - 14.0;
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
        if matches!(r.s.sub.lead, Some(Obj::Key(ref a, t)) if &**a == "clip:11.pace" && t == before.remap[0].t) {
            hit = Some(y);
            break;
        }
    }
    let y = hit.expect("the key in the graph of speeds");
    let mut s = format!("mouse {x} {y}\ndown {x} {y}\n");
    for i in 1..=6 {
        s += &format!("mouse {x} {}\n", y - 3.0 * i as f32);
    }
    r.run(&format!("{s}up {x} {}", y - 18.0));
    let v = pn_model::edit::ramps::speeds(&r.clip(11).remap).unwrap();
    assert!(v[0].behind > 0.52 && (v[0].behind - v[1].before).abs() < 1e-6 && (v[1].behind - 0.25).abs() < 1e-6, "{v:?}");
    assert_eq!(r.clip(11).dur, before.dur, "what follows stays");
    assert!(r.s.app.engine.doc.undo());
    r.step();
    assert_eq!(r.clip(11).remap, before.remap, "one step");
    // the curve of a stretch: eases by the menu are four points, and a free curve has no corner
    let frames = lane(&r, "remap");
    r.run(&format!("click {}\ncommand keyframe.easeIn", frames[0].path));
    let p = r.clip(11).remap[0];
    assert_eq!((p.interp, p.ease), (Interp::Bezier, [0.42, 0.0, 1.0, 1.0]));
    assert_eq!(lane(&r, "pace").len(), 0, "it is no curve of even speeds any more");
    assert!(r.s.app.engine.doc.undo());
    r.step();
    r.run(&format!("click {}\ncommand keyframe.spline", frames[1].path));
    let c = r.clip(11);
    let (f, b) = pn_model::edit::ramps::speeds_at(&c.remap, 1);
    assert!((f.unwrap() - b.unwrap()).abs() < 1e-3, "{f:?} {b:?}");
    assert!(c.remap.iter().zip(&before.remap).all(|(a, b)| (a.t, a.src) == (b.t, b.src)), "the points stay");
}
/// The lane of speeds of a clip whose head was trimmed into its ramp: a key that is pulled, one that is added and one that goes leave its first frame where it is.
#[test]
fn the_speeds_of_a_trimmed_ramp_by_hand() {
    let mut r = Rig::new(800.0, 900.0);
    r.select(&[A]);
    r.lanes = true;
    let c = r.clip(11);
    let (t0, t1) = (c.key_origin.secs(), (c.key_origin + c.dur).secs());
    let mid = (t0 + t1) / 2.0;
    r.s.app.call(&Ctx::none(), "speed", json!({"op": "curve", "clip": "clip:11", "ripple": false, "keys": [{"t": t0, "percent": 150}, {"t": mid, "percent": 60}, {"t": t1, "percent": 25}]})).unwrap();
    let frame = r.s.seq().unwrap().rate.frame_dur();
    let part = (c.dur.0 / frame.0) / 4;
    r.s.app.call(&Ctx::none(), "trim", json!({"op": "resize", "clip": "clip:11", "edge": "head", "delta": format!("{part}f"), "linked": false})).unwrap();
    r.step();
    let before = r.clip(11);
    assert!(before.remap[0].t < before.key_origin, "the first key lies before the head");
    pn_views::keyframes::open_ramp(&mut r.h.ui, &mut r.s, 11);
    r.step();
    r.step();
    let lane = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains("pace@")).cloned().collect::<Vec<_>>();
    r.run("click rows/graph.clip:11.pace\nwait 0.1");
    r.step();
    let key = lane(&r).iter().find(|n| n.path.contains("pace@")).expect("a key in the lane of speeds").clone();
    let first = before.source_time(before.start);
    let stays = |r: &Rig, what: &str| {
        let c = r.clip(11);
        assert!(c.remap != before.remap, "{what}: something else is shown");
        assert!((c.source_time(c.start) - first).abs() <= Time(2000), "{what}: {} for {}", c.source_time(c.start).secs(), first.secs());
        assert_eq!((c.start, c.dur), (before.start, before.dur), "{what}");
    };
    // pulled in its graph
    let (x, y) = (key.rect.cx(), key.rect.b() + 24.0);
    let mut hit = None;
    for dy in (0..160).step_by(3) {
        let y = y + dy as f32 - 30.0;
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
        if matches!(r.s.sub.lead, Some(Obj::Key(ref a, _)) if &**a == "clip:11.pace") {
            hit = Some(y);
            break;
        }
    }
    let y = hit.expect("a key in the graph of speeds");
    let mut s = format!("mouse {x} {y}\ndown {x} {y}\n");
    for i in 1..=6 {
        s += &format!("mouse {x} {}\n", y + 3.0 * i as f32);
    }
    r.run(&format!("{s}up {x} {}", y + 18.0));
    stays(&r, "pulled");
    assert!(r.s.app.engine.doc.undo());
    r.step();
    // removed
    let keys = lane(&r);
    r.run(&format!("click {}\nkey backspace", keys[1.min(keys.len() - 1)].path));
    let c = r.clip(11);
    if c.remap != before.remap {
        stays(&r, "removed");
        assert!(r.s.app.engine.doc.undo());
    }
}
/// How motion is estimated is asked for where the frames between frames are made by optical flow, nowhere else.
#[test]
fn choices_of_optical_flow_are_shown_with_it() {
    let mut r = Rig::new(360.0, 3000.0);
    r.select(&[A]);
    let shown = |r: &Rig, p: &str| r.h.tree().nodes.iter().any(|n| n.addr == format!("clip:11.{p}"));
    assert!(shown(&r, "retime") && !shown(&r, "flow_range") && !shown(&r, "flow_quality"), "{}", r.h.dump());
    r.s.app.call(&Ctx::none(), "speed", json!({"op": "quality", "clips": ["clip:11"], "mode": "optical_flow", "flow_range": "large"})).unwrap();
    r.step();
    r.step();
    assert!(shown(&r, "flow_range") && shown(&r, "flow_quality"), "{}", r.h.dump());
    assert_eq!((r.clip(11).flow.range, r.clip(11).flow.quality), (FlowRange::Large, FlowQuality::Better));
}
/// clip-inspector-presets by hand: the menu of a section keeps it, and puts it into another clip.
#[test]
fn a_section_is_kept_and_applied_from_its_menu() {
    let _home = pn_base::Home::new();
    let mut r = Rig::new(360.0, 3000.0);
    r.select(&[A]);
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": "clip:11", "values": {"zoom": [1.4, 1.4], "opacity": 60}})).unwrap();
    r.step();
    r.step();
    let head = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("clip/transform") || n.addr.ends_with("clip:11/transform") || n.addr == "clip:11.transform").unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    let h = head(&r);
    r.run(&format!("rclick {h}\nwait 0.1\nclick section.save"));
    let own = || pn_engine::library::shelf().own.iter().filter(|o| o.kind == "section").map(|o| (o.base.clone(), o.key())).collect::<Vec<_>>();
    let kept = own();
    assert_eq!(kept.iter().map(|k| k.0.as_str()).collect::<Vec<_>>(), ["picture.transform"], "{}", r.h.dump());
    r.select(&[Obj::Clip(12)]);
    let h = r.h.tree().nodes.iter().find(|n| n.path == h).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let name = pn_engine::library::shelf().own.iter().find(|o| o.key() == kept[0].1).unwrap().name.clone();
    // what is lit is seen before it is chosen, and not written
    r.run(&format!("rclick {h}\nwait 0.1\nclick sub.presets\nwait 0.1\nhover section.{}\nwait 0.3", kept[0].1));
    let shown = r.s.playback().program().unwrap();
    let z = |p: &Project| p.active().unwrap().clip(12).unwrap().video.get(schemas::clip_video(), schemas::cv::ZOOM, Time::ZERO)[0];
    assert!(z(&shown.project) == 1.4 && r.v(12, "zoom")[0] == 1.0, "{}", z(&shown.project));
    r.run(&format!("click section.{}", kept[0].1));
    let z = r.v(12, "zoom");
    assert_eq!((z[0], r.v(12, "opacity")[0]), (1.4, 100.0), "{name}: what is of the section and nothing else");
}

/// key-curves: in the Keyframes panel every axis of a separated vector is a lane with a graph of its own; its handles are pulled, and for a thousand times the value is
/// the curve that is shown, on that axis alone.
#[test]
fn every_axis_has_its_graph_and_its_handles() {
    let mut r = Rig::new(800.0, 700.0);
    r.select(&[A]);
    for (n, v) in [(30, [0, 100]), (60, [200, -80]), (100, [40, 10])] {
        r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": "position", "at": R25.from_frame(n).secs(), "value": v})).unwrap();
    }
    r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "separate", "target": "clip:11", "param": "position"})).unwrap();
    r.lanes = true;
    r.step();
    r.step();
    let marks = |r: &Rig, a: &str| r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains(&format!("clip:11.{a}@"))).map(|n| n.path.clone()).collect::<Vec<_>>();
    assert_eq!((marks(&r, "position").len(), marks(&r, "position_x").len(), marks(&r, "position_y").len()), (3, 3, 3), "{}", r.h.dump());
    let y0 = marks(&r, "position_y")[0].clone();
    r.run(&format!("click {y0}\ncommand keyframe.easeBoth\nclick rows/graph.clip:11.position_y\nwait 0.1"));
    r.step();
    let axes = |r: &Rig| r.clip(11).video.axes("position").unwrap().to_vec();
    assert_eq!((axes(&r)[0][0].interp, axes(&r)[1][0].interp, axes(&r)[1][0].ease), (Interp::Linear, Interp::Bezier, [0.42, 0.0, 0.58, 1.0]));
    let x = axes(&r)[0].clone();
    let handle = |r: &Rig, n: usize| r.h.tree().nodes.iter().find(|x| x.path.contains(&format!("ease{n}"))).unwrap_or_else(|| panic!("no handle {n}\n{}", r.h.dump())).clone();
    // it is drawn as it goes: y falls from 100 to -80 (x rises there)
    let (out, into) = (handle(&r, 0).rect, handle(&r, 1).rect);
    assert!(into.cy() - out.cy() > 30.0, "{out:?} {into:?}");
    let n = r.s.app.engine.doc.history().len();
    r.run(&format!("drag {} 30 0 4", handle(&r, 0).path));
    r.run(&format!("drag {} -20 16 4", handle(&r, 1).path));
    let e = axes(&r)[1][0].ease;
    assert!(e[0] > 0.45 && e[2] < 0.56 && r.s.app.engine.doc.history().len() == n + 2 && axes(&r)[0] == x, "{e:?}");
    let cubic = |a: f64, b: f64, t: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (c, k, e) = (r.clip(11), axes(&r)[1].clone(), e.map(f64::from));
    for i in 0..1000 {
        let t = i as f64 / 1000.0;
        let at = Time(k[0].t.0 + ((k[1].t - k[0].t).0 as f64 * cubic(e[0], e[2], t)).round() as i64);
        let v = c.video.value(schemas::clip_video(), "position", at);
        let want = 100.0 - 180.0 * cubic(e[1], e[3], t);
        assert!((v[1] as f64 - want).abs() < 2e-2, "{t}: {}, not {want}", v[1]);
        let share = (at - k[0].t).0 as f64 / (k[1].t - k[0].t).0 as f64;
        assert!((v[0] as f64 - 200.0 * share).abs() < 2e-2, "{t}: x goes its own way: {}", v[0]);
    }
    // keyframes that one axis alone has: what is pressed on the other one is its own third, not the third of both
    r.run("click rows/graph.clip:11.position_y");
    r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": "position_y", "at": R25.from_frame(80).secs(), "value": 0})).unwrap();
    r.step();
    r.step();
    assert_eq!((marks(&r, "position_x").len(), marks(&r, "position_y").len()), (3, 4), "{:?}", marks(&r, "position_y"));
    let (y, x2) = (axes(&r)[1].clone(), marks(&r, "position_x")[2].clone());
    r.run(&format!("click {x2}\ncommand keyframe.hold"));
    assert_eq!((axes(&r)[0][2].interp, axes(&r)[0].len(), axes(&r)[1] == y), (Interp::Hold, 3, true));
}

/// Keyframes of axes are copied as they are: those of a parameter with the way of every axis and its free handles onto another clip, one of an axis to another time, one of
/// the whole with what every axis has there. Onto a clip whose axes are not separate a keyframe of the whole is one of the whole, and one of an axis says why not.
#[test]
fn keyframes_of_axes_are_copied_as_they_are() {
    let mut r = Rig::new(360.0, 3000.0);
    let call = |r: &mut Rig, a: serde_json::Value| drop(r.s.app.call(&Ctx::none(), "keyframe", a).unwrap());
    for (n, v) in [(30, [0, 100]), (60, [200, -80]), (100, [40, 10])] {
        call(&mut r, json!({"op": "add", "target": "clip:11", "param": "position", "at": R25.from_frame(n).secs(), "value": v}));
    }
    call(&mut r, json!({"op": "separate", "target": "clip:11", "param": "position"}));
    call(&mut r, json!({"op": "smooth", "target": "clip:11", "param": "position_y"}));
    call(&mut r, json!({"op": "ease", "target": "clip:11", "param": "position_x", "at": R25.from_frame(30).secs(), "preset": "elastic_in"}));
    call(&mut r, json!({"op": "move", "target": "clip:11", "param": "position_x", "at": R25.from_frame(60).secs(), "to": R25.from_frame(70).secs()}));
    let place = |r: &Rig, id: u64| {
        let c = r.clip(id);
        (0..200).map(|i| c.video.value(schemas::clip_video(), "position", c.key_origin + R25.from_frame(i) / 2)).collect::<Vec<_>>()
    };
    // the whole parameter, onto another clip and back onto itself after it was emptied
    r.select(&[A]);
    r.s.set_sub(Obj::Param("clip:11.position".into()));
    r.step();
    r.run("command object.copy");
    let want = place(&r, 11);
    r.select(&[Obj::Clip(12)]);
    r.s.set_sub(Obj::Param("clip:12.position".into()));
    r.step();
    r.run("command object.paste");
    assert!(r.clip(12).video.split("position"), "{:?}", r.clip(12).video.keys("position"));
    for (n, (a, b)) in want.iter().zip(place(&r, 12)).enumerate() {
        assert!((0..2).all(|c| (a[c] - b[c]).abs() < 0.02), "{n}: {a:?} {b:?}");
    }
    let of = |r: &Rig, c: usize| r.clip(11).video.axes("position").unwrap()[c].iter().map(|k| (rate_frame(r, k.t), k.interp)).collect::<Vec<_>>();
    fn rate_frame(r: &Rig, t: Time) -> i64 {
        let c = r.clip(11);
        R25.to_frame_round(c.start - c.key_origin + t)
    }
    // one of an axis, to another time
    r.select(&[A]);
    let key = |r: &Rig, a: &str, n: i64| { let c = r.clip(11); Obj::Key(format!("clip:11.{a}").as_str().into(), R25.from_frame(n) - (c.start - c.key_origin)) };
    let (x, y) = (of(&r, 0), of(&r, 1));
    let k = key(&r, "position_x", 30);
    r.s.set_sub(k);
    r.step();
    r.run("command object.copy");
    r.s.place_playhead(R25.from_frame(85), false);
    r.step();
    r.run("command object.paste");
    assert_eq!((of(&r, 0).len(), of(&r, 1)), (x.len() + 1, y.clone()), "{:?}", of(&r, 0));
    assert!(of(&r, 0).iter().any(|k| k.0 == 85));
    r.s.app.engine.doc.undo();
    r.step();
    // one of the whole: what every axis has there (the second is of y alone at 60)
    for (n, has) in [(30, [true, true]), (60, [false, true]), (70, [true, false])] {
        let k = key(&r, "position", n);
        r.s.set_sub(k);
        r.step();
        r.run("command object.copy");
        r.s.place_playhead(R25.from_frame(85), false);
        r.step();
        r.run("command object.paste");
        for c in 0..2 {
            assert_eq!(of(&r, c).iter().any(|k| k.0 == 85), has[c], "of {n}, axis {c}: {:?}", of(&r, c));
        }
        r.s.app.engine.doc.undo();
        r.step();
    }
}
