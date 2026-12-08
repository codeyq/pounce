//! Deliver and Audio against the rules of ui-spec: unique output names, one target, automatic values, GT-3 for jobs and the main output, one
//! bar per dock, room that is used.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, ParamSource, Ui};
use pn_views::inspector::What;
use pn_views::params::Params;
use pn_views::{Kind, Obj, Page, Shell, audio};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
impl Rig {
    /// A title above `n` audio tracks, every one with a clip.
    fn new(n: usize, w: f32, h: f32, page: Page) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let inner = p.add_sequence(Sequence { id: 900, name: "In".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), ..Default::default() });
        let audio = (0..n)
            .map(|i| {
                let c = Clip { id: 100 + i as Id, kind: ClipKind::Compound, sequence: inner, dur: Time::SECOND * 10, ..Default::default() };
                Arc::new(Track { id: 10 + i as Id, kind: TrackKind::Audio, name: format!("Dialogue {}", i + 1), clips: vec![Arc::new(c)], ..Default::default() })
            })
            .collect();
        let v = Track { id: 5, clips: vec![Arc::new(Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 10, ..Default::default() })], ..Default::default() };
        let q = Sequence { name: "Trip".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], audio, ..Default::default() };
        p.active_sequence = p.add_sequence(q);
        let sh = Shell::new(App::new(Engine::with(Document::new(p))));
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, _home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle();
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn q(&self) -> SequenceRef {
        self.p().active().unwrap().clone()
    }
    #[track_caller]
    fn rect(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path} in\n{}", self.h.dump())).rect
    }
    /// Place in the history.
    fn at(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn steps(&self) -> Vec<String> {
        self.sh.s.app.engine.doc.history().into_iter().map(|e| e.label).collect()
    }
}
fn folder(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pn-rules-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Interaction 9: output names are unique by themselves, against files and jobs, and the cards say what happened.
#[test]
fn two_jobs_never_share_a_file() {
    let dir = folder("unique");
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    call(&r.sh.s.app, "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"location": dir}}));
    r.run("command job.add\ncommand job.add");
    std::fs::write(dir.join("Trip 3.mp4"), b"x").unwrap();
    r.run("command job.add");
    let name = |r: &Rig, i: usize| {
        let p = r.p();
        file_name(&pn_engine::job::output_path(&p.queue[i], &p, &r.q()).to_string_lossy()).to_string()
    };
    assert_eq!([name(&r, 0), name(&r, 1), name(&r, 2)], ["Trip.mp4", "Trip 2.mp4", "Trip 4.mp4"]);
    let t = r.h.dump();
    assert!(t.matches("Renamed · Trip.mp4 exists").count() >= 2, "{t}");
    // the draft says it before
    assert!(t.contains("Trip 5.mp4"), "{t}");
    // a name that is typed over another job's is said on both cards
    let id = r.p().queue[1].id;
    call(&r.sh.s.app, "param_set", json!({"target": format!("job:{id}"), "values": {"file_name": "Trip"}}));
    r.settle();
    let t = r.h.dump();
    assert!(t.matches("writes the same file").count() >= 2, "{t}");
    // what an agent asks for is an answer or an error, never another file
    let e = r.sh.s.app.call(&Ctx::none(), "render", json!({"op": "add", "start": false, "path": dir.join("Trip 3.mp4"), "preset": "h264_1080"})).err().unwrap();
    assert!(format!("{e:#}").contains("exists"), "{e:#}");
    std::fs::remove_dir_all(&dir).unwrap();
}
/// V-6, run 10, U1: the marks are looked at when a job is added, and never again; a copy of a job has its range.
#[test]
fn a_job_keeps_the_range_it_was_added_with() {
    let dir = folder("range");
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    call(&r.sh.s.app, "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"location": dir}}));
    let mark = |r: &mut Rig, a: i64, b: i64| {
        call(&r.sh.s.app, "timeline", json!({"op": "set_range", "in": format!("{a}f"), "out": format!("{b}f")}));
        r.settle();
    };
    let frames = |r: &Rig| -> Vec<(i64, i64)> {
        let p = r.p();
        p.queue.iter().map(|j| pn_engine::job::range(j, pn_engine::job::sequence(&p, j).unwrap()).unwrap()).collect()
    };
    let all = r.q().frame_count();
    r.run("command job.add");
    mark(&mut r, 10, 40);
    r.run("command job.add");
    mark(&mut r, 20, 30);
    assert_eq!(frames(&r), [(0, all), (10, 40)]);
    // copied, pasted, duplicated; settings that are pasted onto it are not its range
    let id = r.p().queue[1].id;
    let select = |r: &mut Rig, id: Id| {
        let c = r.rect(&format!("deliver/queue/scroll/job.{id}"));
        r.run(&format!("down {} {}\nup {} {}", c.x + 30.0, c.y + 12.0, c.x + 30.0, c.y + 12.0));
        assert_eq!(What::of(&r.sh.s), What::Objects(Kind::Job, vec![Obj::Job(id)]));
    };
    select(&mut r, id);
    r.run("command object.copy\ncommand object.paste");
    assert_eq!(frames(&r), [(0, all), (10, 40), (10, 40)]);
    let first = r.p().queue[0].id;
    select(&mut r, first);
    r.run("command object.pasteOnto\ncommand object.duplicate");
    assert_eq!(frames(&r), [(0, all), (0, all), (10, 40), (10, 40)]);
    call(&r.sh.s.app, "timeline", json!({"op": "clear_range"}));
    r.settle();
    assert_eq!(frames(&r), [(0, all), (0, all), (10, 40), (10, 40)]);
    // a timeline that is shorter or longer now is said on the card
    let said = |r: &Rig, t: &str| r.h.dump().contains(t);
    assert!(!said(&r, "Its timeline is"));
    call(&r.sh.s.app, "edit", json!({"op": "lift", "from": "8s", "to": "10s"}));
    r.settle();
    assert!(r.q().frame_count() < all && said(&r, "Its timeline is shorter now"), "{}", r.h.dump());
    call(&r.sh.s.app, "edit", json!({"op": "lift", "from": "5f", "to": "8s"}));
    r.settle();
    assert!(said(&r, "Its range lies behind the end of its timeline"), "{}", r.h.dump());
    r.sh.s.app.engine.doc.undo();
    r.sh.s.app.engine.doc.undo();
    call(&r.sh.s.app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 1}, "mode": "overwrite", "at": format!("{all}f"), "track": "V1"}));
    r.settle();
    assert!(r.q().frame_count() > all && said(&r, "Its timeline is longer now"), "{}", r.h.dump());
    std::fs::remove_dir_all(&dir).unwrap();
}
/// A job that an agent queued with settings of its own has no preset: R takes them back all the same, and they can be had for the next job.
#[test]
fn a_job_without_a_preset_is_one_like_the_others() {
    let dir = folder("own");
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    r.sh.s.app.engine.exporter.close();
    call(&r.sh.s.app, "render", json!({"op": "add", "start": false, "path": dir.join("own.wav"), "settings": {"kind": "audio_only", "audio": "pcm16"}}));
    r.settle();
    let id = r.p().queue[0].id;
    assert_eq!(r.p().queue[0].preset, "");
    let kind = |j: &RenderJob| pn_engine::export::ExportSettings::from_params(&j.params).unwrap().kind;
    let steps = r.steps().len();
    // for the next job: the draft is as it is, with the place of its own
    call(&r.sh.s.app, "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080"}));
    r.run(&format!("rclick deliver/queue/scroll/job.{id}\nwait 0.3\nclick draft\nwait 0.2"));
    let d = pn_engine::job::draft(&r.p());
    assert!(d.preset.is_empty() && kind(&d) == pn_engine::export::Kind::AudioOnly, "{:?} {:?}; {:?}", d.preset, kind(&d), r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    // R
    r.sh.s.sel.replace(Obj::Job(id));
    r.sh.s.held = true;
    r.settle();
    r.run("command object.reset");
    let j = r.p().queue[0].clone();
    assert!(j.preset.is_empty() && kind(&j) == pn_engine::export::Kind::Movie, "{:?}; {:?}", kind(&j), r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    assert!(j.params.text("file_name") == "own" && r.steps().len() > steps, "its name and place stay");
    // an agent names a preset, or none
    let e = r.sh.s.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "render", json!({"op": "set", "job": format!("job:{id}"), "preset": ""})).err().unwrap();
    assert!(format!("{e:#}").contains("'preset' is empty"), "{e:#}");
    std::fs::remove_dir_all(&dir).unwrap();
}
/// Interaction 14, G-05: the target is the same everywhere; no job is one by itself.
#[test]
fn deliver_has_no_target_of_its_own() {
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    r.sh.s.sel.clear();
    r.settle();
    assert_eq!(What::of(&r.sh.s), What::Objects(Kind::Clip, vec![Obj::Clip(51)]));
    for c in ["job.render", "job.check"] {
        assert!(r.h.ui.cmds.reason(c).is_some(), "{c} needs a job");
    }
    // the draft is a job like the others: selected, it is the target
    let c = r.rect("deliver/queue/scroll/job.0");
    r.run(&format!("down {} {}\nup {} {}", c.x + 30.0, c.y + 12.0, c.x + 30.0, c.y + 12.0));
    assert_eq!(What::of(&r.sh.s), What::Objects(Kind::Job, vec![Obj::Job(0)]));
    assert!(r.h.ui.cmds.reason("job.check").is_none());
    // to add it needs no selection
    r.sh.s.sel.clear();
    r.settle();
    assert!(r.h.ui.cmds.reason("job.add").is_none());
}
/// Interaction 35, G-89: an automatic value shows what it comes to.
#[test]
fn automatic_values_show_their_result() {
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    r.sh.s.begin_frame();
    let text = |r: &Rig, id: &str| {
        let p = Params::of(&r.sh.s, &[Obj::Job(0)], false, |_| true).unwrap();
        let i = p.index(id).unwrap();
        (p.desc(i).text_of(&p.value(i)), p.value(i).source == pn_ui::prelude::Source::Auto, p.desc(i).is_modified(&p.value(i)))
    };
    assert_eq!(text(&r, "peak_nits"), ("Auto 100 nits".into(), true, false));
    for (id, v) in [("tag_primaries", "Auto · BT.709"), ("tag_transfer", "Auto · BT.709"), ("tag_matrix", "Auto · BT.709")] {
        assert_eq!(text(&r, id), (v.into(), true, false), "{id}");
    }
    // without marks the range is everything
    assert!(text(&r, "range").1 && !text(&r, "range").2, "{:?}", text(&r, "range"));
    let all = text(&r, "range").0;
    call(&r.sh.s.app, "param_set", json!({"target": "job:0", "values": {"color_space": "pq", "tag_matrix": 1}}));
    call(&r.sh.s.app, "timeline", json!({"op": "set_range", "in": 1, "out": 3}));
    r.sh.s.begin_frame();
    assert_eq!(text(&r, "peak_nits").0, "Auto 1000 nits");
    assert_eq!((text(&r, "tag_transfer").0, text(&r, "tag_matrix")), ("Auto · PQ".into(), ("BT.709".into(), false, true)));
    assert_ne!(text(&r, "range").0, all);
    // a choice stores the number, R returns to automatic
    let j = r.p().draft.clone();
    assert_eq!(j.params.float(schemas::job(), "tag_matrix", Time::ZERO), 1.0);
    call(&r.sh.s.app, "param_set", json!({"target": "job:0", "values": {"tag_matrix": null}}));
    r.sh.s.begin_frame();
    assert_eq!(text(&r, "tag_matrix").0, "Auto · BT.2020");
}
/// GT-3, row Job.
#[test]
fn a_job_answers_every_key() {
    let dir = folder("keys");
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    call(&r.sh.s.app, "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"location": dir, "bitrate_mbps": 33}}));
    r.run("command job.add");
    let id = r.p().queue[0].id;
    let rate = |r: &Rig, i: usize| r.p().queue[i].params.float(schemas::job(), "bitrate_mbps", Time::ZERO);
    // D: on hold and back, named after what was done to what
    r.run("command object.enable");
    assert!(r.p().queue[0].held);
    assert!(r.steps().last().unwrap().starts_with("Disable · "), "{:?}", r.steps());
    assert!(r.h.dump().contains("Disabled"));
    r.run("command object.enable");
    // copy and paste: a job behind the others, with its settings and a name of its own
    r.run("command object.copy\ncommand object.paste");
    assert_eq!((r.p().queue.len(), rate(&r, 1)), (2, 33.0));
    assert_eq!(r.sh.s.ids(Kind::Job), [r.p().queue[1].id], "what was pasted is selected");
    assert_ne!(r.p().queue[0].params.text("file_name"), r.p().queue[1].params.text("file_name"));
    // paste onto: settings, not the name
    call(&r.sh.s.app, "param_set", json!({"target": format!("job:{id}"), "values": {"bitrate_mbps": 7, "file_name": "Mine"}}));
    r.sh.s.sel.replace(Obj::Job(id));
    r.sh.s.held = true;
    r.run("command object.pasteOnto");
    assert_eq!((rate(&r, 0), r.p().queue[0].params.text("file_name")), (33.0, "Mine"));
    // ] and [ : place in the order of rendering
    r.run("command object.nudgeForward");
    assert_eq!(r.p().queue[1].id, id);
    r.run("command object.nudgeBackStepped");
    assert_eq!(r.p().queue[0].id, id);
    // duplicate, reset to the preset, remove: one step each
    let n = r.steps().len();
    r.run("command object.duplicate\ncommand object.reset\ncommand object.remove");
    assert_eq!(r.steps().len(), n + 3, "{:?}", r.steps());
    r.run("command edit.undo\ncommand edit.undo");
    assert_eq!(rate(&r, 0), 33.0);
    std::fs::remove_dir_all(&dir).unwrap();
}
/// GT-3, row Bus: the main output.
#[test]
fn the_main_output_answers_every_key() {
    let mut r = Rig::new(2, 1728.0, 1117.0, Page::Audio);
    call(&r.sh.s.app, "param_set", json!({"target": "master", "values": {"volume": -3, "eq_on": true}}));
    r.sh.s.sel.replace(Obj::Bus(0));
    r.sh.s.held = true;
    r.settle();
    let vol = |r: &Rig| r.q().master.float(schemas::track_audio(), "volume", Time::ZERO);
    r.run("command object.enable");
    assert!(r.q().master_muted, "{:?}", r.steps());
    r.run("command object.enable");
    assert!(!r.q().master_muted);
    // copied onto itself after a reset, and onto a track
    r.run("command object.copy");
    call(&r.sh.s.app, "param_set", json!({"target": "master", "values": {"volume": -9, "eq_on": false}}));
    r.run("command object.pasteOnto");
    assert_eq!(vol(&r), -3.0);
    assert!(r.q().master.float(schemas::track_audio(), "eq_on", Time::ZERO) > 0.5);
    // Enter types the volume
    r.run("command object.edit\nwait 0.1\ntype -5\nkey enter");
    assert_eq!(vol(&r), -5.0);
    // there is one: nothing changes (the hint line says why)
    r.sh.s.sub.clear();
    r.sh.s.sel.replace(Obj::Bus(0));
    r.h.ui.set_subject("master");
    r.settle();
    let n = r.steps().len();
    r.run("command object.duplicate\ncommand object.remove");
    assert_eq!(r.steps().len(), n);
}
/// Interaction 30: touching an equaliser that is off switches it on, in one step.
#[test]
fn an_equaliser_wakes_when_it_is_touched() {
    let mut r = Rig::new(1, 1728.0, 1700.0, Page::Audio);
    r.sh.s.sel.replace(Obj::Track(10));
    r.sh.s.held = true;
    r.settle();
    let on = |r: &Rig| r.q().audio[0].audio.float(schemas::track_audio(), "eq_on", Time::ZERO) > 0.5;
    assert!(!on(&r));
    let n = r.steps().len();
    r.run("drag band.3 12 -20");
    assert!(on(&r), "{}", r.h.dump());
    let gain = r.q().audio[0].audio.float(schemas::track_audio(), "eq3_gain", Time::ZERO);
    assert!(gain > 1.0, "{gain}");
    assert_eq!(r.steps().len(), n + 1, "{:?}", r.steps());
}
/// Interaction 3, P8: an edit of something that is off switches it on, wherever it is made: rows, graph handles, strips, effects. One step takes
/// both back, one message says what.
#[test]
fn an_edit_switches_on_what_is_off() {
    let sc = schemas::track_audio;
    let mut r = Rig::new(2, 5200.0, 5000.0, Page::Audio);
    let app = r.sh.s.app.clone();
    for (target, kind) in [("track:A1", "de_esser"), ("track:A1", "eq"), ("master", "reverb")] {
        let f = call(&app, "fx", json!({"op": "add", "target": target, "type": kind}))["fx"][0].as_str().map(str::to_string);
        let f = f.unwrap_or_else(|| format!("fx:{}", r.q().audio[0].afx.iter().chain(&r.q().master_fx).last().unwrap().id));
        call(&app, "fx", json!({"op": "disable", "fx": f}));
    }
    let q = r.q();
    let id = |kind: &str| q.audio[0].afx.iter().chain(&q.master_fx).find(|f| f.kind == kind).unwrap().id;
    let (sibilant, eq, reverb) = (id("de_esser"), id("eq"), id("reverb"));
    // a band that is off in an equaliser that is on
    call(&app, "param_set", json!({"target": "track:A2", "values": {"eq_on": true, "eq3_type": "off"}}));
    let node = |r: &Rig, addr: &str, part: &str| -> String {
        let t = r.h.tree();
        t.nodes.iter().find(|n| n.addr == addr && n.path.contains(part) && !n.visible.is_empty()).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {addr} {part} in\n{}", r.h.dump()))
    };
    let target = |r: &mut Rig, o: Obj| {
        r.sh.s.sel.replace(o);
        r.sh.s.sub.clear();
        r.sh.s.held = true;
        r.h.ui.set_subject("");
        r.settle();
    };
    let strip_on = |q: &SequenceRef, i: usize, k: &str| q.audio[i].audio.float(sc(), k, Time::ZERO) > 0.5;
    let fx_on = |q: &SequenceRef, f: Id| q.audio[0].afx.iter().chain(&q.master_fx).find(|x| x.id == f).unwrap().enabled;
    // (strip, address of what is edited, part of its path, what is done, whether it is on)
    type Look<'a> = Box<dyn Fn(&SequenceRef) -> bool + 'a>;
    let row = "/value";
    let cases: Vec<(Obj, String, &str, &str, Look)> = vec![
        (Obj::Track(10), "track:A1.comp_threshold".into(), row, "set {} -30", Box::new(|q| strip_on(q, 0, "comp_on"))),
        (Obj::Track(10), "track:A1.comp_threshold".into(), "dynamics", "drag {} -20 0", Box::new(|q| strip_on(q, 0, "comp_on"))),
        (Obj::Track(10), "track:A1.gate_threshold".into(), row, "set {} -50", Box::new(|q| strip_on(q, 0, "gate_on"))),
        (Obj::Track(10), "track:A1.gate_threshold".into(), "dynamics", "drag {} 15 0", Box::new(|q| strip_on(q, 0, "gate_on"))),
        (Obj::Track(10), "track:A1.lim_ceiling".into(), row, "set {} -3", Box::new(|q| strip_on(q, 0, "lim_on"))),
        (Obj::Track(10), "track:A1.lim_ceiling".into(), "dynamics", "drag {} -10 0", Box::new(|q| strip_on(q, 0, "lim_on"))),
        (Obj::Track(10), "track:A1.duck_amount".into(), row, "set {} 9", Box::new(|q| strip_on(q, 0, "duck_on"))),
        (Obj::Track(10), "track:A1.eq1_freq".into(), row, "set {} 90", Box::new(|q| strip_on(q, 0, "eq_on"))),
        (Obj::Bus(0), "master.comp_ratio".into(), row, "set {} 4", Box::new(|q| q.master.float(sc(), "comp_on", Time::ZERO) > 0.5)),
        (Obj::Bus(0), "master.lim_ceiling".into(), "strip.main", "set {} -4", Box::new(|q| q.master.float(sc(), "lim_on", Time::ZERO) > 0.5)),
        (Obj::Track(10), format!("fx:{sibilant}.threshold"), row, "set {} -40", Box::new(move |q| fx_on(q, sibilant))),
        (Obj::Track(10), format!("fx:{eq}.eq1_freq"), row, "set {} 90", Box::new(move |q| fx_on(q, eq))),
        (Obj::Bus(0), format!("fx:{reverb}.decay"), row, "set {} 3", Box::new(move |q| fx_on(q, reverb))),
    ];
    for (o, addr, part, what, on) in &cases {
        target(&mut r, o.clone());
        assert!(!on(&r.q()), "{addr}");
        let (n, said) = (r.at(), r.sh.s.notices.len());
        let path = node(&r, addr, part);
        r.run(&what.replace("{}", &path));
        assert!(on(&r.q()), "{addr} {part}: {:?}", r.steps());
        assert_eq!(r.at(), n + 1, "{addr}: {:?}", r.steps());
        let new: Vec<String> = r.sh.s.notices[said..].iter().map(|x| x.text.clone()).collect();
        assert!(new.len() == 1 && new[0].ends_with(" is on now, so that you can hear the change"), "{addr} {part} {path}: {new:?} {:?}", r.steps());
        // both or neither
        r.run("command edit.undo");
        assert!(!on(&r.q()), "{addr}");
        // a second edit of what is on says nothing
        r.run("command edit.redo");
        let said = r.sh.s.notices.len();
        target(&mut r, o.clone());
        let path = node(&r, addr, part);
        r.run(&what.replace("{}", &path));
        assert_eq!(r.sh.s.notices.len(), said, "{addr}");
        while on(&r.q()) {
            r.run("command edit.undo");
        }
    }
    // the band comes back with its frequency; muted is not off
    call(&app, "track", json!({"op": "set", "track": "track:A2", "values": {"muted": true}}));
    target(&mut r, Obj::Track(11));
    r.sh.s.sub.replace(Obj::Point("track:A2.eq".into(), 2));
    r.settle();
    let path = node(&r, "track:A2.eq3_freq", row);
    r.run(&format!("set {path} 800"));
    let v = r.q();
    assert!(v.audio[1].audio.float(sc(), "eq3_type", Time::ZERO) > 0.5 && v.audio[1].muted);
    assert!(r.sh.s.notices.last().unwrap().text.contains("Band 3"), "{:?}", r.sh.s.notices.last().map(|n| n.text.clone()));
    // what is in a clip that is off has no place: refused with the reason, nothing changes
    call(&app, "fx", json!({"op": "add", "target": "clip:101", "type": "reverb"}));
    let f = r.q().audio[1].clips[0].afx[0].id;
    call(&app, "fx", json!({"op": "disable", "fx": format!("fx:{f}")}));
    call(&app, "edit", json!({"op": "rename", "clips": ["clip:101"], "name": "Take 7"}));
    call(&app, "edit", json!({"op": "disable", "clips": ["clip:101"]}));
    target(&mut r, Obj::Clip(101));
    let n = r.at();
    let path = node(&r, &format!("fx:{f}.decay"), row);
    r.run(&format!("set {path} 4"));
    assert_eq!(r.at(), n, "{:?}", r.steps());
    assert_eq!(r.sh.s.notices.last().unwrap().text, "Take 7 is off: switch it on first");
    // a value typed in the palette is an edit like the others
    r.sh.s.sel.replace(Obj::Track(10));
    r.settle();
    let Rig { sh, h, .. } = &mut r;
    h.step(0.02, &mut |ui: &mut Ui| {
        sh.s.begin_frame();
        sh.s.try_run(ui, "param_set", json!({"target": "track:A1", "values": {"gate_threshold": -44}})).map(drop).unwrap();
        sh.ui(ui);
    });
    r.settle();
    assert!(strip_on(&r.q(), 0, "gate_on") && r.sh.s.notices.last().unwrap().text.contains("Gate"), "{:?}", r.sh.s.notices.last().map(|n| n.text.clone()));
    // agents switch nothing on
    let n = r.q().audio[0].audio.float(sc(), "comp_on", Time::ZERO);
    call(&app, "param_set", json!({"target": "track:A1", "values": {"comp_threshold": -10}}));
    assert_eq!(r.q().audio[0].audio.float(sc(), "comp_on", Time::ZERO), n);
}
/// Interaction 44, 4.8: the page opens with the sound of the target; volume needs no scrolling.
#[test]
fn audio_opens_with_the_sound() {
    for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0)] {
        let mut r = Rig::new(2, w, h, Page::Audio);
        r.sh.s.sel.replace(Obj::Clip(100));
        r.sh.s.held = true;
        r.settle();
        let dock = r.rect("audio/inspector/panel");
        let v = r.h.tree().nodes.iter().find(|n| n.addr == "clip:100.volume").map(|n| n.rect).unwrap_or_else(|| panic!("{}", r.h.dump()));
        assert!(v.y >= dock.y && v.b() <= dock.b(), "{w}: volume at {v:?} in {dock:?}");
        // other pages keep their own
        r.run("command page.edit");
        assert!(r.h.ui.persist.get("inspector/tab").is_none());
    }
}
/// C-04: one bar per dock.
#[test]
fn a_dock_has_one_bar() {
    // (with fewer tracks Loudness stands beside the mixer: loudness_dock.rs)
    let r = Rig::new(16, 1728.0, 1117.0, Page::Audio);
    let strip = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/loudness") && n.role == pn_ui::prelude::Role::Tab).map(|n| n.rect).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let tabs = r.rect("audio/inspector/tabs");
    assert!((tabs.cy() - strip.cy()).abs() < 2.0 && tabs.x >= strip.r(), "{tabs:?} beside {strip:?}");
    let body = r.rect("audio/inspector/panel");
    assert!((body.y - strip.b()).abs() < 1.5, "{body:?} under {strip:?}");
}
/// C-37: strips are wide when all fit; numbers once; a low Deliver timeline shows as many tracks as it can.
#[test]
fn room_is_used() {
    let r = Rig::new(5, 1728.0, 1117.0, Page::Audio);
    let w = |r: &Rig| r.rect("audio/mixer/scroll/A1").w;
    assert_eq!(w(&r), audio::strip::Width::Wide.pt());
    let r = Rig::new(16, 1728.0, 1117.0, Page::Audio);
    assert_eq!(w(&r), audio::strip::Width::Normal.pt());
    let mut r = Rig::new(10, 1280.0, 800.0, Page::Deliver);
    let heads = |r: &Rig| {
        let d = r.rect("deliver/timeline/panel");
        r.h.tree().nodes.iter().filter(|n| n.path.ends_with("/header") && n.addr.starts_with("track:") && n.rect.y >= d.y - 1.0 && n.rect.b() <= d.b() + 1.0).map(|n| n.addr.clone()).collect::<std::collections::BTreeSet<_>>().len()
    };
    assert!(heads(&r) >= 4, "{} tracks\n{}", heads(&r), r.h.dump());
    // nothing of it is kept: on Edit the tracks are as they were
    r.run("command page.edit");
    let q = r.q();
    assert!(q.audio.iter().all(|t| t.height == 0.0));
}
/// Damage that turns up while a job is shown is said in the header and listed where it moves nothing (I-10); later it comes first.
#[test]
fn damage_that_turns_up_moves_nothing() {
    use pn_engine::export::JobStatus;
    let dir = folder("turns-up");
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    call(&r.sh.s.app, "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"location": dir}}));
    call(&r.sh.s.app, "render", json!({"op": "add", "start": false}));
    r.settle();
    let id = r.p().queue[0].id;
    let show = |r: &mut Rig, o: Obj| {
        r.sh.s.sel.replace(o);
        r.sh.s.held = true;
        r.settle();
    };
    let places = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("/job/") && !n.path.contains("damage")).map(|n| (n.path.clone(), n.rect.y as i32)).collect::<Vec<_>>();
    show(&mut r, Obj::Job(id));
    let before = places(&r);
    assert!(before.len() > 10, "{}", r.h.dump());
    let place = pn_engine::damage::Concealed { clip: 51, media: 7, name: "C0012.MP4".into(), from: 50, to: 53, tc: "00:00:02:00".into(), tc_end: "00:00:02:03".into(), ..Default::default() };
    r.sh.s.jobs.inject.insert(id, JobStatus { id, state: JobState::Running, damage: vec![place], ..Default::default() });
    r.settle();
    let why = r.h.tree().nodes.iter().find(|n| n.path.ends_with("header/target")).unwrap().value.clone();
    assert_eq!(why, "Damage");
    assert_eq!(places(&r), before);
    // seen again it is the first thing
    show(&mut r, Obj::Job(0));
    show(&mut r, Obj::Job(id));
    assert!(r.h.tree().find("damage.0").is_some(), "{}", r.h.dump());
}
/// Appearance 3, S1 at the preset: what the pointer passes is not chosen, what is clicked or entered is, in one step.
#[test]
fn a_preset_is_chosen_by_click_and_by_keys() {
    use pn_engine::export::PRESETS;
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    let id = |r: &Rig| pn_engine::job::draft(&r.p()).preset;
    let list = "deliver/queue/scroll/draft/preset/value";
    for p in [&PRESETS[3], &PRESETS[1], &PRESETS[5]] {
        let n = r.steps().len();
        r.run(&format!("click {list}\nwait 0.2"));
        let rows: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.role == pn_ui::prelude::Role::MenuItem && PRESETS.iter().any(|p| n.label == p.en)).map(|n| n.rect).collect();
        assert!(rows.len() > 5, "{}", r.h.dump());
        // over half of them, then back to the one
        for b in rows.iter().take(rows.len() / 2) {
            r.run(&format!("mouse {} {}\nwait 0.05", b.cx(), b.cy()));
        }
        let b = r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::MenuItem && n.label == p.en).unwrap().rect;
        r.run(&format!("mouse {0} {1}\nwait 0.2\ndown {0} {1}\nup {0} {1}\nwait 0.1", b.cx(), b.cy()));
        assert_eq!(id(&r), p.id, "{:?}", r.steps());
        assert_eq!(r.steps().len(), n + 1, "{:?}", r.steps());
    }
    // passing over the list and leaving it chooses nothing
    let (n, was) = (r.steps().len(), id(&r));
    r.run(&format!("click {list}\nwait 0.2"));
    let b = r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::MenuItem && n.label == PRESETS[0].en).unwrap().rect;
    r.run(&format!("mouse {} {}\nwait 0.2\nkey escape\nwait 0.1", b.cx(), b.cy()));
    assert_eq!((r.steps().len(), id(&r)), (n, was), "{:?}", r.steps());
    // keys: open, down, Return
    let at = PRESETS.iter().position(|p| p.id == id(&r)).unwrap();
    r.run(&format!("click {list}\nwait 0.2\nkey down\nwait 0.1\nkey enter\nwait 0.1"));
    assert_eq!(id(&r), PRESETS[at + 1].id, "{:?}", r.steps());
}
/// C-47, appearance N6: the row of a sequence that is rendered shows its picture and the frame of how many; a cancelled one says what is
/// there, not what it might have become.
#[test]
fn a_row_says_what_there_is() {
    let dir = folder("row");
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    call(&r.sh.s.app, "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"location": dir, "kind": "image_sequence", "image_format": "png8", "size": [960, 540]}}));
    r.run("command job.add");
    let id = r.p().queue[0].id;
    let file = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.contains(&format!("job.{id}/")) && n.path.ends_with("/file")).map(|n| n.value.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    assert!(file(&r).starts_with("≈ ") && (file(&r).ends_with("MB") || file(&r).ends_with("KB")), "what it may become: {}", file(&r));
    call(&r.sh.s.app, "render", json!({"op": "start", "job": format!("job:{id}")}));
    let ex = r.sh.s.app.engine.exporter.clone();
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while ex.status(id).is_none_or(|s| s.frames_done < 2) {
        assert!(std::time::Instant::now() < end, "{:?}", ex.status(id));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(ex.pause(id, true), "{:?}", ex.status(id));
    std::thread::sleep(Duration::from_millis(200));
    r.settle();
    let st = ex.status(id).unwrap();
    let t = r.h.dump();
    assert!(t.contains(&format!("Frame {} of {}", st.frames_done, st.frames_total)), "{t}");
    let p = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/picture")).unwrap_or_else(|| panic!("{t}"));
    assert_eq!((p.rect.w, p.rect.h, p.value.as_str()), (64.0, 36.0, "on"));
    // nothing else is written by Render all
    assert!(pn_views::queue::to_render(&r.sh.s).is_empty());
    assert!(ex.cancel(id));
    let st = ex.wait(id, Duration::from_secs(20)).unwrap();
    assert_eq!(st.state, JobState::Cancelled);
    r.settle();
    assert_eq!(file(&r), format!("{} of {} frames written", st.frames_done, st.frames_total));
    assert!(r.h.tree().find("picture").is_none());
    assert_eq!(pn_views::queue::to_render(&r.sh.s), [id]);
    // a movie that was cancelled left nothing
    call(&r.sh.s.app, "param_set", json!({"target": format!("job:{id}"), "values": {"kind": "movie"}}));
    r.settle();
    assert_eq!(file(&r), "");
    // disabled: Render all leaves it
    call(&r.sh.s.app, "render", json!({"op": "set", "job": format!("job:{id}"), "enabled": false}));
    r.settle();
    assert!(pn_views::queue::to_render(&r.sh.s).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}
/// Damaged media: the failed card says how many frames where and offers to deliver; delivered, the card is no plain success and every place
/// is listed and can be gone to.
#[test]
fn damage_is_counted_offered_and_listed() {
    use pn_engine::export::{Cause, JobStatus};
    let dir = folder("damage");
    let mut r = Rig::new(1, 1728.0, 1117.0, Page::Deliver);
    call(&r.sh.s.app, "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"location": dir, "kind": "image_sequence", "image_format": "jpeg", "size": [64, 36]}}));
    r.run("command job.add");
    let id = r.p().queue[0].id;
    let place = |from: i64, to: i64, tc: &str, sound: bool| pn_engine::damage::Concealed { clip: 51, media: 7, name: "C0012.MP4".into(), from, to, tc: tc.into(), tc_end: tc.into(), sound, ..Default::default() };
    let failed = JobStatus {
        id,
        state: JobState::Failed,
        error: "frame 50 is damaged".into(),
        cause: Cause::Media { media: vec![7], frame: 50 },
        can_conceal: true,
        damage_partial: true,
        damage: vec![place(50, 53, "00:00:02:00", false), place(100, 101, "00:00:04:00", false)],
        ..Default::default()
    };
    r.sh.s.jobs.inject.insert(id, failed.clone());
    r.settle();
    let t = r.h.dump();
    assert!(t.contains("At least 4 damaged frames in 2 places, the first at 00:00:02:00: C0012.MP4"), "{t}");
    // the same in the Inspector, where a place can be gone to (first when the job is looked at again)
    r.sh.s.sel.replace(Obj::Job(0));
    r.settle();
    r.sh.s.sel.replace(Obj::Job(id));
    r.sh.s.held = true;
    r.settle();
    r.run("click damage.1");
    assert_eq!(r.sh.s.f.t, Time::SECOND * 4);
    // deliver anyway: one gesture, one step, the job renders (its pictures are whole here)
    let n = r.steps().len();
    r.sh.s.jobs.inject.clear();
    r.sh.s.jobs.inject.insert(id, failed);
    r.settle();
    r.run("click anyway");
    assert_eq!(r.steps().len(), n + 1, "{:?}", r.steps());
    assert!(r.steps().last().unwrap().starts_with("Deliver anyway · "));
    let p = r.p();
    let set = pn_engine::export::ExportSettings::from_params(&p.queue[0].params).unwrap();
    assert_eq!(set.damaged, pn_engine::damage::Damaged::Conceal);
    let st = r.sh.s.app.engine.exporter.wait(id, Duration::from_secs(20)).unwrap();
    assert_eq!(st.state, JobState::Done, "{}", st.error);
    // a job that can not be read offers nothing of the kind
    r.sh.s.jobs.inject.insert(id, JobStatus { id, state: JobState::Failed, cause: Cause::Media { media: vec![7], frame: 50 }, ..Default::default() });
    r.settle();
    assert!(r.h.tree().find("anyway").is_none());
    // done with damage
    r.sh.s.jobs.inject.insert(id, JobStatus { id, state: JobState::Done, path: st.path.clone(), damage: vec![place(50, 53, "00:00:02:00", false), place(75, 90, "00:00:03:00", true)], warnings: vec!["x".into()], ..Default::default() });
    r.settle();
    let t = r.h.dump();
    assert!(t.contains("Done with damage") && t.contains("3 frames concealed in 1 places, the first at 00:00:02:00"), "{t}");
    std::fs::remove_dir_all(&dir).unwrap();
}
/// One word for a job that D has disabled (Render all skips it): that of D, as of a parameter (G-47); `held` is what a job waits for (playing, recording).
#[test]
fn one_word_for_held() {
    let held = pn_views::queue::STRINGS.iter().find(|e| e.0 == "queue.held").unwrap();
    assert_eq!((held.1, held.2), ("Disabled", "停用"));
    assert!(pn_views::queue::STRINGS.iter().all(|e| !e.2.contains("已保留") && e.2 != "保留"));
}
/// Which subtitles are burnt in, by hand (sub-deliver): all that show or one track of the timeline that is rendered, behind whether there are any; without
/// them it says why it does nothing. Another preset leaves it as it is.
#[test]
fn subtitles_to_burn_in_by_hand() {
    use pn_ui::prelude::Role;
    let mut r = Rig::new(2, 1728.0, 3600.0, Page::Deliver);
    for (n, l) in [("", "zh-Hans"), ("Notes", "en")] {
        call(&r.sh.s.app, "track", json!({"op": "add", "kind": "subtitle", "name": n}));
        let last = pn_commands_label(&r);
        call(&r.sh.s.app, "subtitle", json!({"op": "language", "track": last, "language": l}));
    }
    r.sh.s.sel.replace(Obj::Job(0));
    r.sh.s.held = true;
    r.settle();
    let node = |r: &Rig, id: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("{id}/value")) && !n.visible.is_empty()).cloned().unwrap_or_else(|| panic!("{id}\n{}", r.h.dump()));
    let choose = |r: &mut Rig, want: &str| -> Vec<String> {
        let c = node(r, "burn_track").rect.center();
        r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\nwait 0.2", c.x, c.y));
        let rows: Vec<(String, Vec2)> = r.h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem && !n.visible.is_empty()).map(|n| (n.label.clone(), n.rect.center())).collect();
        let p = rows.iter().find(|x| x.0 == want).unwrap_or_else(|| panic!("{want} in {rows:?}")).1;
        r.run(&format!("mouse {0} {1}\nwait 0.2\ndown {0} {1}\nup {0} {1}\nwait 0.1", p.x, p.y));
        rows.into_iter().map(|x| x.0).collect()
    };
    let is = |r: &Rig| pn_engine::job::draft(&r.p()).params.text("burn_track").to_string();
    let y = |r: &Rig, id: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("burn/{id}")) || n.path.contains(&format!("{id}/"))).map(|n| n.rect.y).unwrap_or_else(|| panic!("{id}"));
    assert!(y(&r, "burn_subtitles") < y(&r, "burn_track") && y(&r, "burn_track") < y(&r, "burn_timecode"));
    let subs: Vec<(String, Id)> = r.p().active().unwrap().subs.iter().map(|t| (t.name.clone(), t.id)).collect();
    let n = subs.len();
    let all = choose(&mut r, &format!("S{n} Notes"));
    assert_eq!(all[0], "All that show");
    assert_eq!(&all[n - 1..], [format!("S{} zh-Hans", n - 1), format!("S{n} Notes")]);
    assert_eq!(is(&r), format!("track:{}", subs[n - 1].1));
    call(&r.sh.s.app, "render_preset", json!({"op": "apply", "id": "master_prores"}));
    r.settle();
    assert_eq!(is(&r), format!("track:{}", subs[n - 1].1), "another preset is another file of the same");
    call(&r.sh.s.app, "param_set", json!({"target": "job:0", "values": {"burn_subtitles": false}}));
    r.settle();
    assert!(node(&r, "burn_track").reason.contains("not burnt in"), "{:?}", node(&r, "burn_track").reason);
    call(&r.sh.s.app, "param_set", json!({"target": "job:0", "values": {"burn_subtitles": true}}));
    call(&r.sh.s.app, "track", json!({"op": "remove", "track": format!("S{n}")}));
    r.settle();
    assert_eq!(node(&r, "burn_track").value, "The track is gone");
    choose(&mut r, "All that show");
    assert_eq!(is(&r), "");
    // tracks in the file: as what, behind whether there are any
    assert!(y(&r, "embed_subtitles") < y(&r, "embed_as"));
    assert!(node(&r, "embed_as").reason.contains("no subtitle tracks"), "{:?}", node(&r, "embed_as").reason);
    call(&r.sh.s.app, "param_set", json!({"target": "job:0", "values": {"embed_subtitles": true, "embed_as": "webvtt"}}));
    r.settle();
    assert_eq!((node(&r, "embed_as").reason.as_str(), node(&r, "embed_as").value.as_str()), ("", "WebVTT"));
}
fn pn_commands_label(r: &Rig) -> String {
    format!("S{}", r.p().active().unwrap().subs.len())
}
/// Files with sound alone by hand (out-audio-only): another kind of file is chosen together with a codec that it holds, in one step; whose sound it
/// is is chosen from the tracks and buses of the timeline that is rendered; for a movie both say why they do nothing.
#[test]
fn sound_files_by_hand() {
    use pn_ui::prelude::Role;
    let mut r = Rig::new(2, 1728.0, 3000.0, Page::Deliver);
    r.sh.s.app.engine.doc.edit("bus", "", |p| { let s = p.active_sequence; p.seq_mut(s)?.buses.push(Arc::new(Bus { id: 60, name: "Band".into(), ..Default::default() })); Ok(()) }).unwrap();
    call(&r.sh.s.app, "param_set", json!({"target": "job:0", "values": {"kind": "audio_only", "audio": "pcm32f"}}));
    r.sh.s.sel.replace(Obj::Job(0));
    r.sh.s.held = true;
    r.settle();
    let node = |r: &Rig, id: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("{id}/value")) && !n.visible.is_empty()).cloned().unwrap_or_else(|| panic!("{id}\n{}", r.h.dump()));
    let choose = |r: &mut Rig, id: &str, want: &str| -> Vec<String> {
        let c = node(r, id).rect.center();
        r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\nwait 0.2", c.x, c.y));
        let rows: Vec<(String, Vec2)> = r.h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem && !n.visible.is_empty()).map(|n| (n.label.clone(), n.rect.center())).collect();
        let p = rows.iter().find(|x| x.0 == want).unwrap_or_else(|| panic!("{want} in {rows:?}")).1;
        r.run(&format!("mouse {0} {1}\nwait 0.2\ndown {0} {1}\nup {0} {1}\nwait 0.1", p.x, p.y));
        rows.into_iter().map(|x| x.0).collect()
    };
    let is = |r: &Rig| {
        let d = pn_engine::job::draft(&r.p());
        (pn_engine::job::extension(&d.params).to_string(), format!("{:?}", pn_engine::export::ExportSettings::from_params(&d.params).unwrap().audio), d.params.text("audio_of").to_string())
    };
    assert_eq!(is(&r), ("wav".into(), "Pcm32f".into(), "".into()));
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.contains("job/params/") && n.path.contains('~')), "every group of parameters is there once");
    let steps = r.sh.s.app.engine.doc.position().0;
    // FLAC holds no float: 24 bit comes with it, and goes with it
    let all = choose(&mut r, "audio_file", "FLAC");
    assert_eq!(all, ["WAV", "AIFF", "M4A (AAC, Apple Lossless)", "FLAC", "MP3"]);
    assert_eq!(is(&r), ("flac".into(), "Pcm24".into(), "".into()));
    assert_eq!(r.sh.s.app.engine.doc.position().0, steps + 1, "one step");
    r.run("command edit.undo");
    assert_eq!(is(&r), ("wav".into(), "Pcm32f".into(), "".into()));
    // what it holds stays
    choose(&mut r, "audio_file", "AIFF");
    assert_eq!(is(&r), ("aiff".into(), "Pcm32f".into(), "".into()));
    let all = choose(&mut r, "audio_of", "B1 Band");
    assert_eq!(all, ["Main", "A1 Dialogue 1", "A2 Dialogue 2", "B1 Band"]);
    assert_eq!(is(&r).2, "bus:60");
    choose(&mut r, "audio_of", "A2 Dialogue 2");
    assert_eq!((is(&r).2, node(&r, "audio_of").value), ("track:11".into(), "A2 Dialogue 2".into()));
    call(&r.sh.s.app, "track", json!({"op": "remove", "track": "A2"}));
    r.settle();
    assert_eq!(node(&r, "audio_of").value, "The track is gone");
    choose(&mut r, "audio_of", "Main");
    call(&r.sh.s.app, "param_set", json!({"target": "job:0", "values": {"kind": "movie", "audio": "aac"}}));
    r.settle();
    for id in ["audio_file", "audio_of"] {
        assert!(node(&r, id).reason.contains("Only for audio only"), "{id}: {:?}", node(&r, id).reason);
    }
    // sound alone instead of a movie: the codec of the movie is none of a WAV file; one step, and back
    call(&r.sh.s.app, "param_set", json!({"target": "job:0", "values": {"audio_file": "wav"}}));
    r.settle();
    let steps = r.sh.s.app.engine.doc.position().0;
    choose(&mut r, "group.video/kind", "Audio only");
    assert_eq!(is(&r), ("wav".into(), "Pcm24".into(), "".into()));
    assert_eq!(r.sh.s.app.engine.doc.position().0, steps + 1, "one step");
    r.run("command edit.undo");
    let kind = pn_engine::export::ExportSettings::from_params(&pn_engine::job::draft(&r.p()).params).unwrap().kind;
    assert_eq!((is(&r).1, kind), ("Aac".into(), pn_engine::export::Kind::Movie));
}
/// `out-encoder-advanced`, the window's part: the row of the rate control says what a constant rate is in MP4 and MOV, and the check of a job that has one
/// says it with its rate; one of a variable rate says nothing.
#[test]
fn the_row_of_a_constant_rate_says_what_a_file_holds() {
    let mut r = Rig::new(1, 1728.0, 3200.0, Page::Deliver);
    let app = r.sh.s.app.clone();
    call(&app, "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"bitrate_mbps": 12}}));
    r.settle();
    r.run("click scroll/job.0");
    let finding = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("job/finding.constant_rate")).map(|n| n.label.clone());
    assert_eq!(finding(&r), None);
    call(&app, "param_set", json!({"target": "job:0", "values": {"rate_control": "constant"}}));
    for _ in 0..60 {
        r.settle();
        if finding(&r).is_some() {
            break;
        }
    }
    let t = finding(&r).expect("the check says it");
    assert!(t.contains("12 Mb/s") && t.contains("flat passages take less") && t.contains("none is to take more"), "{t}");
    r.run("scroll inspector/body/scroll 0 -4000");
    let said: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.contains("/rate_control")).map(|n| n.desc.clone()).collect();
    assert!(said.iter().any(|d| d.contains("MP4 and MOV hold no stuffing") && d.contains("flat passages take less")), "{said:?}");
}
/// `edit-chapters`, the window's part: Deliver says that the file will not have the chapters of the timeline, the switch makes it have them, and for
/// what cannot hold them it says why.
#[test]
fn chapters_are_switched_on_where_a_file_is_made() {
    let mut r = Rig::new(1, 1728.0, 3200.0, Page::Deliver);
    let app = r.sh.s.app.clone();
    for (at, n) in [("0s", "One"), ("4s", "Two"), ("7s", "Three")] {
        call(&app, "marker", json!({"op": "add", "at": at, "name": n, "role": "chapter"}));
    }
    r.settle();
    r.run("click scroll/job.0");
    let node = |r: &Rig, end: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| (n.label.clone(), n.value.clone()));
    let says = |r: &Rig| node(r, "job/finding.chapters").map(|n| n.0);
    assert_eq!(says(&r).as_deref(), Some("The timeline has 3 chapters, the file will not have them: turn Chapters on"));
    assert_eq!(node(&r, "group.advanced/chapters").unwrap().1, "off");
    let n = r.at();
    r.run("scroll inspector/body/scroll 0 -4000\nclick group.advanced/chapters/value");
    assert_eq!((node(&r, "group.advanced/chapters").unwrap().1, r.at()), ("on".to_string(), n + 1), "one step");
    for _ in 0..40 {
        if says(&r).is_none_or(|s| !s.contains("turn Chapters on")) {
            break;
        }
        r.settle();
    }
    assert!(says(&r).is_none_or(|s| !s.contains("turn Chapters on")), "{:?}", says(&r));
    let on = call(&app, "param_get", json!({"target": "job:0", "params": ["chapters"]})).to_string();
    assert!(on.contains("true"), "{on}");
    // chapters of less than 10 s are said, with their names
    assert!(says(&r).is_some_and(|s| s.contains("shorter than 10 s") && s.contains("One")), "{:?}", says(&r));
    // stills cannot hold them
    call(&app, "param_set", json!({"target": "job:0", "values": {"kind": "still"}}));
    r.settle();
    let line = r.h.dump().lines().find(|l| l.contains("group.advanced/chapters")).unwrap_or_default().to_string();
    assert!(line.contains("Only for movies and M4A"), "{line}");
}
