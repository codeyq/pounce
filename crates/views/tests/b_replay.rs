//! Replay (b-replay): what an agent did, played on a copy in the real interface. What is on the screen at each step is compared with the state that the agent left; the person's own
//! project, page, choice, playhead, scrolling and undo are as they were.
use pn_base::{Rect, Time, Vec2};
use pn_commands::replay::{Fate, Step};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{MediaItem, ProjectRef};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::*;
use pn_views::layout::PanelId;
use pn_views::replay::{self, Phase, Replay, hands};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const AGENT: &str = "agent:claude";
struct Rig {
    sh: Shell,
    h: Headless,
    app: Arc<App>,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
    _turn: Option<Turn>,
}
/// A replay has two windows' worth of pictures to draw: no more of them at once than a few programs would have (a GPU that hangs takes the work of everybody with it).
struct Turn;
static TURNS: std::sync::Mutex<u32> = std::sync::Mutex::new(0);
static FREE: std::sync::Condvar = std::sync::Condvar::new();
impl Turn {
    fn take() -> Turn {
        let mut n = TURNS.lock().unwrap_or_else(|e| e.into_inner());
        while *n >= 3 {
            n = FREE.wait(n).unwrap_or_else(|e| e.into_inner())
        }
        *n += 1;
        Turn
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        *TURNS.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        FREE.notify_one()
    }
}
fn by(app: &App, who: &str, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    fn new(w: f32, h: f32, lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        by(&app, "person", "project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "discard": true}));
        by(&app, "person", "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
        for g in ["smpte_bars", "gradient", "solid"] {
            by(&app, "person", "place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}));
        }
        Rig::around(app, w, h, _home, Page::Edit)
    }
    fn around(app: Arc<App>, w: f32, h: f32, _home: pn_base::Home, page: Page) -> Rig {
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { _turn: Some(Turn::take()), sh: Shell::new(app.clone()), h, app, _home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    fn usual() -> Rig {
        Rig::new(1728.0, 1117.0, Lang::En)
    }
    fn agent(&self, tool: &str, a: Value) -> Value {
        by(&self.app, AGENT, tool, a)
    }
    fn clip(&self, i: usize) -> String {
        format!("clip:{}", self.app.project().active().unwrap().video[0].clips[i].id)
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", h.dump())
        }
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(90) {
            self.step();
            if f(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let at = self.sh.replay.as_ref().map(|r| (r.at, r.m, r.phase, r.playing, r.card.clone(), r.now().map(|m| m.act.clone())));
        panic!("{what} did not come ({at:?})");
    }
    fn re(&self) -> &Replay {
        self.sh.replay.as_ref().expect("a replay is open")
    }
    fn re_mut(&mut self) -> &mut Replay {
        self.sh.replay.as_mut().expect("a replay is open")
    }
    fn inside(&self) -> bool {
        self.sh.replay.as_ref().is_some_and(|r| r.inner.is_some()) && self.h.ui.in_world()
    }
    /// The last run is opened.
    #[track_caller]
    fn open(&mut self) {
        self.begin();
        self.re_mut().jump(0);
    }
    /// It is opened, and stands.
    #[track_caller]
    fn begin(&mut self) {
        replay::show(&self.sh.s, "", None);
        self.until("the replay", Rig::inside);
    }
    /// The n-th thing that a hand does is said.
    #[track_caller]
    fn stands(&mut self, m: usize) {
        self.until(&format!("thing {}", m + 1), |r| r.re().m == m && r.re().phase == Phase::Stand);
    }
    #[track_caller]
    fn leave(&mut self) {
        self.run("key escape");
        self.until("the person's window", |r| r.sh.replay.is_none() && !r.h.ui.in_world());
        self.settle();
    }
    /// The step is over, and what came of it is seen.
    #[track_caller]
    fn rests(&mut self, i: usize) {
        self.until(&format!("the end of step {}", i + 1), |r| r.re().at == i && r.re().phase == Phase::Rest && r.re().now().is_some_and(|m| m.last));
        // (the panels show it a frame later)
        self.step();
        self.step();
        self.placed();
    }
    /// The page and the panel that the line names are those that lie under the pointer.
    #[track_caller]
    fn placed(&self) {
        let (p, aim) = self.re().pointer();
        let Some(w) = self.re().line().filter(|w| !w.place.is_empty() && aim.is_some()) else { return };
        let tree = self.h.tree();
        let at = |n: &&Node| n.rect.contains(p) && n.win == WindowId::MAIN;
        let s = &self.re().inner.as_ref().unwrap().s;
        let bar = |path: &str| tree.nodes.iter().filter(at).find(|n| n.path == path && n.role == Role::Group).map(|n| n.label.clone());
        let page = self.h.ui.cmds.label(&format!("page.{}", s.page.id()));
        let under = match (bar("top").or_else(|| bar("bottom")), tree.nodes.iter().filter(at).filter(|n| n.role == Role::Panel).min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)))) {
            (Some(b), _) => vec![b],
            (_, Some(n)) => {
                // (the desk and the browser are called by the tab that is open in them)
                let tab = tree.nodes.iter().find(|t| t.role == Role::Tab && t.flags.has(Flags::SELECTED) && n.rect.contains(t.rect.center()));
                let desk = s.page == Page::Color && s.win.panel_at(p) == Some(PanelId::Inspector) || s.win.panel_at(p) == Some(PanelId::Browser) && s.page == Page::Edit;
                vec![page, if desk { tab.unwrap_or(n).label.clone() } else if s.win.panel_at(p) == Some(PanelId::Viewer) { PanelId::Viewer.name().text.into() } else { n.label.clone() }]
            }
            // (the tools over the timeline)
            _ if tree.nodes.iter().filter(at).any(|n| n.path.ends_with("editbar")) => vec![page, PanelId::Timeline.name().text.into()],
            _ => panic!("step {}: nothing is under the pointer at {p:?}, and the line says {:?}", self.re().at + 1, w.place),
        };
        assert_eq!(w.place, under, "step {}: the line names another place than the one under the pointer ({p:?})", self.re().at + 1);
    }
    fn copy(&self) -> ProjectRef {
        self.re().copy().unwrap().engine.doc.snapshot()
    }
    fn node(&self, f: impl Fn(&Node) -> bool) -> Option<Node> {
        self.h.tree().nodes.iter().find(|n| f(n)).cloned()
    }
    fn line(&self) -> String {
        self.node(|n| n.path == "replay/line").map(|n| n.label).unwrap_or_default()
    }
    fn save(&mut self, name: &str) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/replay");
        std::fs::create_dir_all(dir.join(name).parent().unwrap()).unwrap();
        self.h.save_png(dir.join(format!("{name}.png"))).unwrap();
    }
}
/// What must be as it was.
#[derive(Debug, PartialEq)]
struct Kept {
    rev: u64,
    history: Vec<u64>,
    at: (usize, u64),
    page: Page,
    sel: Vec<Obj>,
    sub: Vec<Obj>,
    held: bool,
    t: Time,
    tl: String,
    layout: String,
    focus: Id,
    tree: Vec<(String, String)>,
    dirty: bool,
    jobs: usize,
}
fn kept(r: &Rig) -> Kept {
    let doc = &r.app.engine.doc;
    Kept {
        rev: doc.revision(),
        history: doc.history().iter().map(|e| e.serial).collect(),
        at: doc.position(),
        page: r.sh.s.page,
        sel: r.sh.s.sel.to_vec(),
        sub: r.sh.s.sub.to_vec(),
        held: r.sh.s.held,
        t: r.app.engine.playback.position(),
        tl: format!("{:?}", (r.sh.s.tl.origin, r.sh.s.tl.scale, r.sh.s.tl.scroll_video, r.sh.s.tl.scroll_audio)),
        layout: r.h.ui.persist.save(),
        focus: r.h.focus(),
        // what stands where, with its values (the hint goes with the pointer)
        tree: r.h.tree().nodes.iter().filter(|n| !n.path.starts_with("bottom/")).map(|n| (n.path.clone(), format!("{:?} {}", n.rect, n.value))).collect(),
        dirty: doc.dirty(),
        jobs: r.app.engine.exporter.list().len(),
    }
}
/// A grade with two nodes: what an agent does most.
fn graded(r: &Rig) -> Vec<ProjectRef> {
    let c = r.clip(1);
    let n = r.agent("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}));
    let _ = n;
    let mut v = vec![r.app.project()];
    let node = |r: &Rig, i: usize| {
        let p = r.app.project();
        let k = &p.active().unwrap().video[0].clips[1];
        format!("node:{}/{}", k.id, k.grade.as_ref().unwrap().nodes[i].id)
    };
    for (i, values) in [(0, json!({"exposure": 0.6})), (0, json!({"contrast": 1.2, "saturation": 70})), (1, json!({"temp": 18})), (1, json!({"gain": [1.1, 1.0, 0.9, 1.0]}))] {
        r.agent("timeline_get", json!({}));
        r.agent("param_set", json!({"target": node(r, i), "values": values}));
        v.push(r.app.project());
    }
    v
}
/// Plays the whole run and looks at every step: the copy is what the agent left, and where the pointer went there is something.
#[track_caller]
fn watch(r: &mut Rig) -> Vec<(Step, Option<Rect>, Vec2, Page)> {
    let n = r.re().steps.len();
    let mut seen = vec![];
    for i in 0..n {
        r.rests(i);
        let s = r.re().steps[i].clone();
        if let Ok((_, after)) = &s.states {
            assert!(Arc::ptr_eq(&r.copy(), after) || *r.copy() == **after, "step {} ({} {}) does not show what the agent left", i + 1, s.tool, s.op);
            let inner = r.re().inner.as_ref().unwrap();
            assert!(Arc::ptr_eq(&inner.s.f.p, after) || *inner.s.f.p == **after, "step {}: the interface shows another state", i + 1);
        }
        let (p, aim) = r.re().pointer();
        seen.push((s, aim, p, r.re().inner.as_ref().unwrap().s.page));
        if i + 1 < n {
            r.re_mut().jump(i + 1);
        }
    }
    seen
}
// ------------------------------------------------------------------ 1. the replay
/// A grade: the Colour page opens, the pointer goes to the control of each value, the value is what it was set to, and the line says what, where.
#[test]
fn a_grade_is_shown_where_it_is_done_by_hand() {
    let mut r = Rig::usual();
    let states = graded(&r);
    r.open();
    let steps: Vec<(String, String)> = r.re().steps.iter().map(|s| (s.tool.clone(), s.op.clone())).collect();
    assert_eq!(steps.len(), 5, "{steps:?}");
    for (i, want) in states.iter().enumerate() {
        r.rests(i);
        assert!(Arc::ptr_eq(&r.copy(), want) || *r.copy() == **want, "step {}", i + 1);
        assert_eq!(r.re().inner.as_ref().unwrap().s.page, Page::Color, "step {}", i + 1);
        let line = r.line();
        assert!(line.contains(&format!("Step {} of {}", r.re().m + 1, r.re().moves.len())), "{line}");
        if i == 0 {
            // a node is added with the button of the panel
            let l: Vec<_> = r.re().moves.iter().take_while(|m| m.step == 0).map(|m| format!("{:?}", m.act)).collect();
            assert!(l[0] == "Page(Color)" && l.iter().any(|a| a.contains("nodes.add")) && l.last().is_some_and(|a| a.contains("node.add")), "{l:?}");
            assert!(line.contains("Colour page › Nodes") && line.contains("Choose Add node") && line.contains("⌥N"), "{line}");
        }
        if i > 0 {
            // the pointer ended on the control of the value
            let plan = r.re().plan().unwrap().clone();
            let q = want.active().unwrap().clone();
            let _ = plan;
            let addr = match &r.re().now().unwrap().act {
                replay::lesson::Act::Set(c) => c.addr(Some(&q)),
                a => panic!("{a:?}"),
            };
            let (p, aim) = r.re().pointer();
            let n = r.h.tree().nodes.iter().filter(|n| n.addr == addr && !n.visible.is_empty()).find(|n| aim.is_some_and(|a| a == n.visible)).cloned();
            let n = n.unwrap_or_else(|| panic!("step {}: {addr} is not where the pointer went ({aim:?})", i + 1));
            assert!(n.visible.x - 30.0 <= p.x && p.x <= n.visible.r() + 30.0 && n.visible.y <= p.y && p.y <= n.visible.b(), "step {}: the pointer is at {p:?}, the control at {:?}", i + 1, n.visible);
            // what to do, and what it comes to
            let said = [("", ""), ("Set Exposure to 0.6 stops", "0.0 → 0.6 stops"), ("Set Saturation to 70", "0 → 70"), ("Set Temp", "→ 18"), ("Set Gain to red 1.1, blue 0.9", "red 1.0 → 1.1, blue 1.0 → 0.9")][i];
            assert!(line.contains("Colour page › Wheels"), "step {}: {line}", i + 1);
            assert!(line.contains(said.0) && line.contains(said.1), "step {}: {line}", i + 1);
        }
        if i + 1 < states.len() {
            r.re_mut().jump(i + 1);
        }
    }
    assert!(r.line().contains("Gain"), "{}", r.line());
}
/// Values run: between the press and the end the copy has numbers between the old one and the new one, and the control shows them.
#[test]
fn a_value_runs_to_its_new_number() {
    let mut r = Rig::usual();
    let c = r.clip(0);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 20}}));
    r.open();
    let id = r.app.project().active().unwrap().video[0].clips[0].id;
    let now = |r: &Rig| {
        let p = r.copy();
        let k = p.active().unwrap().clip(id).unwrap().clone();
        k.video.float(pn_model::schemas::clip_video(), "opacity", Time::ZERO)
    };
    let mut seen = vec![];
    let mut shown = vec![];
    let t = Instant::now();
    while !(r.re().phase == Phase::Rest && r.re().now().unwrap().last) && t.elapsed() < Duration::from_secs(60) {
        r.step();
        if r.re().phase == Phase::Run {
            seen.push(now(&r));
            shown.extend(r.node(|n| n.addr == format!("clip:{id}.opacity") && n.role == Role::Number).map(|n| n.value));
        }
    }
    let (first, last) = (seen.first().copied().unwrap_or(0.0), now(&r));
    let between = seen.iter().filter(|x| (**x - first).abs() > 0.01 && (**x - last).abs() > 0.01).count();
    assert!(between > 10, "{between} of {} frames: {seen:?}", seen.len());
    shown.dedup();
    assert!(shown.len() > 8, "the control shows {shown:?}");
    // the person's own clip is what the agent left, all the time
    assert_eq!(r.app.engine.doc.history().len(), 6);
}
/// A rough cut: split, removed and moved; the timeline is where it is shown, with the menu and the key.
#[test]
fn a_rough_cut_names_the_menu_and_the_key() {
    let mut r = Rig::usual();
    r.agent("edit", json!({"op": "split", "at": "2"}));
    let c = r.clip(1);
    r.agent("edit", json!({"op": "ripple_delete", "clips": [c]}));
    r.agent("marker", json!({"op": "add", "at": "1", "name": "here"}));
    r.open();
    let seen = watch(&mut r);
    assert_eq!(seen.len(), 3);
    assert!(seen.iter().all(|s| s.3 == Page::Edit), "{:?}", seen.iter().map(|s| s.3).collect::<Vec<_>>());
    for (i, (cmd, menu)) in [("cut.split", true), ("object.removeClose", true), ("marker.add", true)].into_iter().enumerate() {
        r.re_mut().jump(i);
        r.rests(i);
        let (line, w) = (r.line(), r.re().line().cloned().unwrap());
        let label = r.h.ui.cmds.label(cmd);
        assert!(line.contains(&label), "{label}: {line}");
        // (its key, whether there is a button or not)
        assert_eq!(w.key, r.h.ui.cmds.shortcut(cmd), "{line}");
        assert!(w.key.is_none_or(|k| line.contains(&k.label())), "{line}");
        assert!(!menu || w.menu.as_ref().is_some_and(|p| p.contains(&hands::menu_of(cmd)[0])), "{w:?}");
    }
    // where it is pressed: at the clip, or at what runs the command
    assert!(seen.iter().all(|s| s.1.is_some()), "{:?}", seen.iter().map(|s| s.1).collect::<Vec<_>>());
}
/// Titles and levels.
#[test]
fn titles_and_levels_are_shown_on_their_pages() {
    let mut r = Rig::usual();
    let t = r.agent("title", json!({"op": "add", "text": "Hello", "at": 0, "dur": 2}));
    let id = r.app.project().active().unwrap().video.last().unwrap().clips[0].id;
    let _ = t;
    r.agent("param_set", json!({"target": format!("title:{id}"), "values": {"size": 120}}));
    r.agent("param_set", json!({"target": "track:A1", "values": {"volume": -6}}));
    r.agent("param_set", json!({"target": "master", "values": {"volume": -3}}));
    r.open();
    let seen = watch(&mut r);
    assert_eq!(seen.iter().map(|s| s.3).collect::<Vec<_>>(), [Page::Edit, Page::Edit, Page::Audio, Page::Audio]);
    assert!(seen[1..].iter().all(|s| s.1.is_some()), "every value has its control");
}
/// A photo: the Photo page.
#[test]
fn a_photo_is_shown_on_the_photo_page() {
    set_thread_lang(Some(Lang::En));
    let home = pn_base::Home::new();
    let mut p = pn_model::Project { name: "T".into(), ..Default::default() };
    let mut ids = vec![];
    let clips: Vec<Arc<pn_model::Clip>> = (0..2)
        .map(|i| {
            let info = pn_model::MediaInfo { container: "image".into(), video: vec![pn_model::VideoStream { codec: "image".into(), width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
            let m = p.add_media(MediaItem { name: format!("{i}.jpg"), path: format!("/nowhere/{i}.jpg"), info, offline: true, ..Default::default() });
            let id = p.new_id();
            ids.push(id);
            Arc::new(pn_model::Clip { id, media: m, name: format!("c{i}"), start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })
        })
        .collect();
    let t = Arc::new(pn_model::Track { id: p.new_id(), kind: pn_model::TrackKind::Video, clips, ..Default::default() });
    p.active_sequence = p.add_sequence(pn_model::Sequence { name: "A".into(), width: 600, height: 400, album: true, video: vec![t], ..Default::default() });
    let app = App::new(Engine::with(pn_model::Document::new(p)));
    let mut r = Rig::around(app, 1728.0, 1117.0, home, Page::Photo);
    let c = format!("clip:{}", ids[0]);
    r.agent("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}));
    let node = r.app.project().active().unwrap().video[0].clips[0].grade.as_ref().unwrap().nodes[0].id;
    r.agent("param_set", json!({"target": format!("node:{}/{node}", ids[0]), "values": {"exposure": 0.5}}));
    r.open();
    let seen = watch(&mut r);
    assert!(seen.iter().all(|s| s.3 == Page::Photo), "{:?}", seen.iter().map(|s| s.3).collect::<Vec<_>>());
}
/// One of a family of commands is named when the arguments say which, and no other.
#[test]
fn one_of_a_family_is_the_one_that_was_meant() {
    let mut r = Rig::usual();
    let c = r.clip(0);
    r.agent("flag", json!({"op": "add", "clips": [c], "colors": ["green"]}));
    r.agent("crop", json!({"op": "aspect", "clips": [c], "ratio": 1.23}));
    r.open();
    assert_eq!(r.re().plan().unwrap().cmd, Some("flag.green"));
    r.re_mut().jump(1);
    r.rests(1);
    let p = r.re().plan().unwrap();
    assert!(p.cmd.is_none() && !p.menu.is_empty(), "{p:?}");
}
/// What an agent pressed in the window is shown as it was: at that control.
#[test]
fn what_an_agent_pressed_is_shown_there() {
    let mut r = Rig::usual();
    *r.app.ui.write() = Some(r.sh.host.clone());
    let id = r.app.project().active().unwrap().video[0].clips[0].id;
    r.sh.s.click(Obj::Clip(id), None);
    r.settle();
    let path = "edit/inspector/body/scroll/clip∕composite/opacity/value";
    let app = r.app.clone();
    // (a thread with the home of this test: the log of calls is there)
    let (tx, rx) = std::sync::mpsc::channel();
    let t = pn_base::sys::spawn("asks", pn_base::sys::Qos::UserInitiated, move || {
        let _ = tx.send(app.call(&Ctx { actor: AGENT, ..Ctx::none() }, "ui_control", json!({"op": "act", "path": path, "gesture": "set", "value": "35"})).map(drop));
    });
    let t0 = Instant::now();
    while !t.is_finished() && t0.elapsed() < Duration::from_secs(30) {
        let Rig { sh, h, .. } = &mut r;
        for e in sh.host.replay(&mut h.ui) {
            h.event(e);
        }
        r.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    // (a moment later the hand in the window is the person's again: until then nothing opens)
    r.until("the person's hand", |r| !r.sh.s.driven);
    r.open();
    assert!(r.re().steps.len() == 1 && r.re().steps[0].pressed, "{:?}", r.re().steps);
    r.rests(0);
    let n = r.node(|n| n.path == path).expect("the control is there");
    assert_eq!(r.re().pointer().1, Some(n.visible));
    assert!(r.line().contains("100 → 35 %"), "{}", r.line());
}
// ------------------------------------------------------------------ what must hold
/// Leaving brings the person back exactly as they were, whatever was watched, pressed and changed meanwhile.
#[test]
fn leaving_brings_the_person_back_as_they_were() {
    let mut r = Rig::usual();
    graded(&r);
    // the person is in the middle of something
    r.sh.s.click(Obj::Clip(r.app.project().active().unwrap().video[0].clips[2].id), None);
    r.sh.s.tl.scale = 41.0;
    r.sh.s.place_playhead(Time::from_secs(9.0), false);
    r.settle();
    r.run("scroll edit/inspector/body/scroll/clip∕transform 0 -90");
    r.run("mouse 900 18");
    // (the picture is there in full)
    r.until("the picture", |r| !r.h.tree().nodes.iter().any(|n| n.path.ends_with("viewer/draft")));
    r.settle();
    let was = kept(&r);
    r.open();
    r.rests(0);
    r.re_mut().jump(3);
    r.rests(3);
    // the copy is changed by hand as well
    r.run("click replay/replay.try");
    r.settle();
    r.re_mut().inner.as_mut().unwrap().s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "timeline", json!({"op": "create", "name": "practised"})).unwrap();
    r.settle();
    assert!(r.copy().sequences.len() > r.app.project().sequences.len(), "practised on the copy");
    r.run("click replay/replay.leave");
    r.until("the person's window", |r| r.sh.replay.is_none() && !r.h.ui.in_world());
    // (what only shows under the pointer is where that is)
    r.run("mouse 900 18");
    r.until("the picture", |r| !r.h.tree().nodes.iter().any(|n| n.path.ends_with("viewer/draft")));
    r.settle();
    let now = kept(&r);
    let lost = |a: &Kept, b: &Kept| a.tree.iter().filter(|n| !b.tree.contains(n)).take(5).cloned().collect::<Vec<_>>();
    assert_eq!(was.tree.len(), now.tree.len(), "gone: {:?}, new: {:?}", lost(&was, &now), lost(&now, &was));
    for (a, b) in was.tree.iter().zip(&now.tree) {
        assert_eq!(a, b);
    }
    assert_eq!(was, now);
    // undo is theirs, and goes on where it was
    r.run("key cmd+z");
    r.settle();
    assert_eq!(r.app.engine.doc.position().0, was.at.0 - 1);
}
/// Nothing leaves the copy: no file, job, log, setting, sound or step of the person's project.
#[test]
fn nothing_leaves_the_copy() {
    let mut r = Rig::usual();
    let dir = r._home.path().to_path_buf();
    graded(&r);
    let files = |d: &std::path::Path| {
        fn walk(d: &std::path::Path, out: &mut Vec<(std::path::PathBuf, u64)>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else { out.push((p.clone(), e.metadata().map_or(0, |m| m.len()))) }
            }
        }
        let mut v = vec![];
        walk(d, &mut v);
        v.sort();
        v
    };
    r.settle();
    std::thread::sleep(Duration::from_millis(400));
    let was = files(&dir);
    r.open();
    let copy = r.re().copy().unwrap().clone();
    assert!(copy.is_copy() && copy.engine.sound.was_silenced() && copy.engine.exporter.is_closed(), "no sound, no encoder");
    let out = dir.join("out.mov");
    for (tool, a) in [
        ("render", json!({"op": "add", "path": out})),
        ("project", json!({"op": "save_as", "path": dir.join("x.pounce")})),
        ("project", json!({"op": "save"})),
        ("project", json!({"op": "new", "name": "other", "discard": true})),
        ("media_import", json!({"paths": ["/etc/hosts"]})),
        ("prefs", json!({"op": "set", "values": {"language": "zh"}})),
        ("audio_record", json!({"op": "start"})),
        ("device", json!({"op": "learn"})),
        ("frame_save", json!({"op": "frame", "at": 0, "path": dir.join("f.png")})),
        ("history", json!({"op": "export_log", "path": dir.join("l.jsonl")})),
        ("macro", json!({"op": "record"})),
        ("lut", json!({"op": "import", "path": "/nowhere.cube"})),
        ("cache", json!({"op": "clear"})),
        ("media_proxy", json!({"op": "generate"})),
        ("stabilize", json!({"op": "analyze"})),
        ("mask", json!({"op": "object"})),
    ] {
        for who in ["person", "agent:x"] {
            let e = copy.call(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone());
            assert!(e.is_err(), "{who} {tool} {a} was done on the copy");
        }
    }
    // an edit is made, and is in no log
    copy.call(&Ctx { actor: "agent:x", ..Ctx::none() }, "marker", json!({"op": "add", "at": 0, "name": "m"})).unwrap();
    for i in 0..5 {
        r.re_mut().jump(i);
        r.rests(i);
    }
    copy.engine.playback.play(1.0);
    r.settle();
    copy.engine.shutdown(true);
    r.leave();
    drop(copy);
    std::thread::sleep(Duration::from_millis(300));
    let now = files(&dir);
    assert_eq!(was, now, "files changed: {:?}", now.iter().filter(|f| !was.contains(f)).collect::<Vec<_>>());
    assert!(r.app.engine.exporter.list().is_empty());
}
/// An agent neither opens a replay, nor moves in it, presses in it, sees it or closes it; its commands work on the person's project as ever.
#[test]
fn a_replay_is_the_persons() {
    let mut r = Rig::usual();
    graded(&r);
    for a in [json!({"op": "replay"}), json!({"op": "replay", "move": "close"})] {
        let e = r.app.call(&Ctx { actor: AGENT, ..Ctx::none() }, "history", a).map(drop).unwrap_err().to_string();
        assert!(e.contains("the person at this Mac"), "{e}");
    }
    r.settle();
    assert!(r.sh.replay.is_none());
    // not by the hand of an agent in the window either
    r.sh.s.driven = true;
    replay::show(&r.sh.s, "", None);
    r.sh.s.driven = false;
    r.settle();
    assert!(r.sh.replay.is_none());
    // what it may do is read what it did
    let l = r.agent("history", json!({"op": "runs"}));
    assert!(l["runs"].as_u64().unwrap() >= 1, "{l}");
    let s = r.agent("history", json!({"op": "steps"}));
    assert_eq!(s["steps"].as_array().unwrap().len(), 5, "{s}");
    *r.app.ui.write() = Some(r.sh.host.clone());
    r.open();
    r.rests(0);
    let app = r.app.clone();
    let ask = |r: &mut Rig, a: Value| {
        let app = app.clone();
        let h = std::thread::spawn(move || app.call(&Ctx { actor: AGENT, ..Ctx::none() }, "ui_control", a).map(|o| o.json));
        let t = Instant::now();
        while !h.is_finished() && t.elapsed() < Duration::from_secs(30) {
            r.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        h.join().unwrap()
    };
    for a in [json!({"op": "act", "path": "replay/replay.leave", "gesture": "click"}), json!({"op": "script", "value": "key escape"}), json!({"op": "command", "id": "page.media"}), json!({"op": "page", "name": "media"})] {
        let e = ask(&mut r, a.clone()).unwrap_err().to_string();
        assert!(e.contains("watches a replay"), "{a}: {e}");
    }
    assert!(ask(&mut r, json!({"op": "state"})).is_ok());
    let (n, at) = (app.engine.doc.history().len(), r.re().at);
    r.agent("marker", json!({"op": "add", "at": 0, "name": "m"}));
    r.settle();
    assert!(app.engine.doc.history().len() == n + 1 && r.copy().active().unwrap().markers.is_empty() && r.inside() && r.re().at == at);
    r.leave();
}
/// The sidebar leads to the step of a call, by the command and what it was given.
#[test]
fn a_step_is_found_by_its_call() {
    let mut r = Rig::usual();
    let c = r.clip(0);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 40}}));
    r.agent("param_set", json!({"target": c, "values": {"rotation": 5}}));
    r.agent("marker", json!({"op": "add", "at": 1, "name": "m"}));
    replay::show_step(&r.sh.s, "param_set", &json!({"target": c, "values": {"rotation": 5}}));
    r.until("the replay", Rig::inside);
    assert_eq!(r.re().at, 1);
    r.leave();
    replay::show_step(&r.sh.s, "command_run", &json!({"id": "marker", "args": {"op": "add", "at": 1, "name": "m"}}));
    r.until("the replay", Rig::inside);
    assert_eq!(r.re().at, 2);
    r.leave();
    // one that is not in the log opens nothing
    replay::show_step(&r.sh.s, "title", &json!({"op": "add", "text": "never"}));
    (0..60).for_each(|_| {
        r.step();
        std::thread::sleep(Duration::from_millis(5));
    });
    assert!(r.sh.replay.is_none());
}
/// Keys: Space holds and goes on, the arrows step, Esc leaves; a press on the window holds it. Everything is in the tree for whoever listens, each step said once.
#[test]
fn it_is_moved_by_keys() {
    let mut r = Rig::usual();
    graded(&r);
    r.begin();
    let n = r.re().moves.len();
    // it stands at the first, and stays there
    r.stands(0);
    (0..400).for_each(|_| r.step());
    assert!(r.re().m == 0 && r.re().phase == Phase::Stand && !r.re().playing);
    let was = r.copy();
    for (i, k) in ["right", "space", "return"].into_iter().enumerate() {
        r.run(&format!("key {k}"));
        r.stands(i + 1);
    }
    r.run("key left");
    r.stands(2);
    r.run("key left\nkey left");
    r.stands(0);
    assert!(*r.copy() == *was, "back is as it was");
    for p in ["replay/replay.play_all", "replay/replay.go_back", "replay/replay.go_on", "replay/replay.list", "replay/replay.before", "replay/replay.try", "replay/replay.leave"] {
        let n = r.node(|n| n.path == p).unwrap_or_else(|| panic!("{p}:\n{}", r.h.tree().nodes.iter().filter(|n| n.path.starts_with("replay")).map(|n| n.path.clone()).collect::<Vec<_>>().join("\n")));
        assert!(!n.label.is_empty() && !n.visible.is_empty(), "{p}");
    }
    let l = r.node(|n| n.path == "replay/line").unwrap();
    assert!(l.role == Role::Toast && l.label.starts_with(&format!("Step 1 of {n}. Press Colour")), "{}", l.label);
    // the button, and what is lit
    r.run("click replay/replay.go_on");
    r.stands(1);
    r.run("click replay/here");
    r.stands(2);
    r.run("click replay/replay.list");
    r.settle();
    r.run("click replay/steps/list/3/step.3");
    r.until("the fourth step", |r| r.re().at == 3 && r.re().phase == Phase::Stand);
    // other keys do nothing to the copy
    let was = r.copy();
    r.run("key backspace\nkey cmd+z\nkey m");
    assert!(Arc::ptr_eq(&was, &r.copy()));
    // by itself, to the end: what was done, and once more
    r.run("click replay/replay.play_all");
    r.until("the end", |r| r.re().phase == Phase::End);
    let l = r.line();
    assert!(l.contains("This is what was done") && l.contains("Exposure 0.0 → 0.6 stops") && l.contains("Contrast") && l.contains("Saturation 0 → 70") && l.contains("red 1.0 → 1.1"), "{l}");
    assert!(*r.copy() == *r.app.project());
    r.run("click replay/replay.again");
    r.stands(0);
    r.leave();
}
/// Reduced motion: nothing travels and nothing runs; the steps are the same.
#[test]
fn reduced_motion_goes_without_travel() {
    let mut r = Rig::usual();
    let states = graded(&r);
    r.sh.s.prefs.reduce_motion = 1;
    r.open();
    let mut went = 0;
    for i in 0..5 {
        let t = Instant::now();
        while !(r.re().at == i && r.re().phase == Phase::Rest && r.re().now().unwrap().last) && t.elapsed() < Duration::from_secs(60) {
            let was = r.re().pointer().0;
            r.step();
            let d = (r.re().pointer().0 - was).len();
            // (it is there at once, or it stays)
            if d > 0.5 && d < 25.0 {
                went += 1
            }
        }
        assert!(*r.copy() == *states[i], "step {}", i + 1);
        r.re_mut().jump(i + 1);
    }
    assert!(went <= 6, "it travelled in {went} frames");
    // what is lit stands still, where it breathes otherwise
    let mut alike = |reduced: u8| {
        r.sh.s.prefs.reduce_motion = reduced;
        r.re_mut().inner.as_mut().unwrap().s.prefs.reduce_motion = reduced;
        r.re_mut().turn(1);
        r.stands(1);
        r.pause(1.0);
        let shot = |r: &mut Rig, n: usize| {
            let f = std::env::temp_dir().join(format!("b_replay_breath_{}_{n}.png", std::process::id()));
            r.h.save_png(&f).unwrap();
            let b = std::fs::read(&f).unwrap();
            std::fs::remove_file(&f).unwrap();
            b
        };
        let a = shot(&mut r, 1);
        (0..20).for_each(|_| r.step());
        a == shot(&mut r, 2)
    };
    assert!(alike(1), "it breathes");
    assert!(!alike(2), "it does not breathe");
}
/// Before and after of the picture on a key.
#[test]
fn the_picture_before_is_on_a_key() {
    let mut r = Rig::usual();
    graded(&r);
    r.open();
    r.re_mut().jump(1);
    r.rests(1);
    let (before, after) = r.re().steps[1].states.clone().unwrap();
    r.run("keydown b");
    r.settle();
    let shown = |r: &Rig| r.re().inner.as_ref().unwrap().s.playback().program().map(|p| p.project.clone());
    assert!(shown(&r).is_some_and(|p| Arc::ptr_eq(&p, &before)), "the viewer does not show what was before");
    r.run("keyup b");
    r.settle();
    assert!(shown(&r).is_none_or(|p| Arc::ptr_eq(&p, &after)));
}
// ------------------------------------------------------------------ 4 and 5. long runs
/// Sixty clips that are treated alike are two steps: how it is done, and the same for the rest. Readings are left out.
#[test]
fn sixty_alike_are_told_as_one_and_the_rest() {
    let mut r = Rig::usual();
    for _ in 0..57 {
        by(&r.app, "person", "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}));
    }
    for i in 0..60 {
        r.agent("timeline_get", json!({"format": "summary"}));
        let c = r.clip(i);
        r.agent("param_set", json!({"target": c, "values": {"opacity": 60}}));
    }
    r.open();
    let l: Vec<(usize, bool)> = r.re().steps.iter().map(|s| (s.more, s.alike)).collect();
    assert_eq!(l, [(0, false), (59, true)]);
    let want = r.app.project();
    watch(&mut r);
    assert!(*r.copy() == *want);
    assert!(r.line().contains("The same for 59 more"), "{}", r.line());
    // each with its own value: the same way
    r.leave();
    let p = by(&r.app, "person", "marker", json!({"op": "add", "at": 0, "name": "x"}));
    let _ = p;
}
/// In turn: two settings for each clip are shown once each, and then the rest.
#[test]
fn what_comes_in_turn_is_gathered_too() {
    let r = Rig::usual();
    for _ in 0..7 {
        by(&r.app, "person", "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}));
    }
    for i in 0..10 {
        let c = r.clip(i);
        r.agent("param_set", json!({"target": c, "values": {"opacity": 50 + i}}));
        r.agent("param_set", json!({"target": c, "values": {"zoom": [1.1, 1.1]}}));
    }
    let run = pn_commands::replay::named(&r.app, "").unwrap();
    let s = pn_commands::replay::steps(&r.app, &run);
    assert_eq!(s.iter().map(|s| (s.more, s.turns)).collect::<Vec<_>>(), [(0, 1), (0, 1), (9, 2)]);
    assert!(!s[2].alike, "each had its own value");
}
/// A batch of one kind is told as one and the rest; a batch of different things is opened; each part shows the state that it left.
#[test]
fn a_batch_is_opened_when_it_teaches_something() {
    let mut r = Rig::usual();
    let c: Vec<String> = (0..3).map(|i| r.clip(i)).collect();
    let set = |c: &str| json!({"tool": "param_set", "args": {"target": c, "values": {"opacity": 40}}});
    r.agent("batch", json!({"ops": [set(&c[0]), set(&c[1]), set(&c[2]), {"tool": "marker", "args": {"op": "add", "at": 1, "name": "m"}}, {"tool": "edit", "args": {"op": "split", "at": 2}}]}));
    let want = r.app.project();
    r.open();
    let l: Vec<(String, usize, Option<(usize, usize)>)> = r.re().steps.iter().map(|s| (format!("{} {}", s.tool, s.op), s.more, s.part)).collect();
    assert_eq!(l.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["param_set ", "param_set ", "marker add", "edit split"], "{l:?}");
    assert_eq!(l[1].1, 2, "{l:?}");
    watch(&mut r);
    assert!(*r.copy() == *want);
}
/// Of two parts that are alike each is told by itself: they are not "two more" of whatever stands before them, a removal for example.
#[test]
fn two_parts_that_are_alike_are_both_told() {
    let set = |c: &str, v: i32| json!({"tool": "param_set", "args": {"target": c, "values": {"opacity": v}}});
    for first in [true, false] {
        let mut r = Rig::usual();
        let c: Vec<String> = (0..3).map(|i| r.clip(i)).collect();
        let gone = json!({"tool": "edit", "args": {"op": "ripple_delete", "clips": [c[1]]}});
        let (two, names) = ([set(&c[0], 40), set(&c[2], 70)], ["edit ripple_delete", "param_set ", "param_set "]);
        let ops = if first { json!([gone, two[0], two[1]]) } else { json!([two[0], two[1], gone]) };
        r.agent("batch", json!({"ops": ops}));
        r.open();
        let mut l: Vec<(String, usize)> = r.re().steps.iter().map(|s| (format!("{} {}", s.tool, s.op), s.more)).collect();
        if !first {
            l.rotate_right(1)
        }
        assert_eq!(l, names.map(|n| (n.to_string(), 0)));
    }
}
/// What failed, and what was undone, is named as such; nothing of it is done again.
#[test]
fn failed_and_undone_steps_are_named() {
    let mut r = Rig::usual();
    let c = r.clip(0);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 40}}));
    assert!(r.app.call(&Ctx { actor: AGENT, ..Ctx::none() }, "param_set", json!({"target": "clip:999999", "values": {"opacity": 10}})).is_err());
    r.agent("param_set", json!({"target": c, "values": {"opacity": 90}}));
    r.agent("history", json!({"op": "undo"}));
    r.open();
    let f: Vec<Fate> = r.re().steps.iter().map(|s| s.fate).collect();
    assert_eq!(f, [Fate::Done, Fate::Failed, Fate::Undone, Fate::Done]);
    let seen = watch(&mut r);
    assert!(seen[1].1.is_none(), "nothing is pressed for what failed");
    r.re_mut().jump(1);
    r.rests(1);
    assert!(r.line().contains("Not done"), "{}", r.line());
    r.re_mut().jump(2);
    r.rests(2);
    assert!(r.line().contains("Undone later"), "{}", r.line());
}
/// A run whose calls all failed is shown as what it was.
#[test]
fn a_run_that_failed_is_told() {
    let mut r = Rig::usual();
    for i in 0..2 {
        assert!(r.app.call(&Ctx { actor: AGENT, ..Ctx::none() }, "edit", json!({"op": "delete", "clips": [format!("clip:{}", 990 + i)]})).is_err());
    }
    r.open();
    assert!(!r.re().steps.is_empty() && r.re().steps.iter().all(|s| s.fate == Fate::Failed));
    r.rests(0);
    assert!(r.line().contains("Not done"), "{}", r.line());
    assert!(*r.copy() == *r.app.project());
}
/// What no control does is said plainly, with what to look for in the palette.
#[test]
fn what_only_a_command_does_is_said() {
    let mut r = Rig::usual();
    let only = hands::TABLE.lines().find(|l| l.starts_with("variables\tset\t")).unwrap();
    assert!(only.contains("only"), "{only}: another one for this test");
    r.agent("variables", json!({"op": "set", "name": "client", "value": "Somebody"}));
    r.open();
    r.rests(0);
    let l = r.line();
    assert!(l.contains("Only by command") && l.contains("in the command palette"), "{l}");
    assert!(r.re().pointer().1.is_none(), "nothing is invented: {l}");
}
/// A thousand calls become a replay that can be watched.
#[test]
fn a_thousand_calls_can_be_watched() {
    let r = Rig::usual();
    let c: Vec<String> = (0..3).map(|i| r.clip(i)).collect();
    for i in 0..1000u32 {
        match i % 7 {
            0 | 3 => drop(r.agent("project_get", json!({"fields": ["project"]}))),
            1 => drop(r.agent("param_set", json!({"target": c[(i / 7) as usize % 3], "values": {"opacity": i % 90 + 5}}))),
            2 => drop(r.agent("param_set", json!({"target": c[(i / 11) as usize % 3], "values": {"rotation": i % 45}}))),
            4 if i % 3 == 0 => drop(r.agent("marker", json!({"op": "add", "at": format!("{}f", i % 280), "name": "m"}))),
            5 if i % 5 == 0 => drop(r.app.call(&Ctx { actor: AGENT, ..Ctx::none() }, "edit", json!({"op": "delete", "clips": ["clip:987654"]}))),
            _ => drop(r.agent("param_set", json!({"target": c[(i / 5) as usize % 3], "values": {"position": [i % 50, 0]}}))),
        }
    }
    let run = pn_commands::replay::named(&r.app, "").unwrap();
    assert_eq!(run.calls.len(), 1000);
    let t = Instant::now();
    let s = pn_commands::replay::steps(&r.app, &run);
    assert!(s.len() <= pn_commands::replay::MOST && s.len() > 3, "{} steps", s.len());
    assert!(t.elapsed() < Duration::from_secs(30), "{:?}", t.elapsed());
    // it ends where the run ended
    let last = s.iter().rev().find_map(|s| s.states.as_ref().ok()).unwrap();
    assert!(*last.1 == *r.app.project());
}
// ------------------------------------------------------------------ old runs
/// What was undone and replaced, and what came before the history begins, is said and not shown.
#[test]
fn what_the_history_lacks_is_said_and_not_shown() {
    let mut r = Rig::usual();
    let c = r.clip(0);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 40}}));
    r.agent("param_set", json!({"target": c, "values": {"rotation": 12}}));
    r.agent("history", json!({"op": "undo"}));
    r.agent("param_set", json!({"target": c, "values": {"zoom": [2, 2]}}));
    r.open();
    let l: Vec<(Fate, bool)> = r.re().steps.iter().map(|s| (s.fate, s.states.is_ok())).collect();
    assert_eq!(l, [(Fate::Done, true), (Fate::Undone, false), (Fate::Undone, false), (Fate::Done, true)], "{l:?}");
    let was = r.re().steps[0].states.clone().unwrap().1;
    r.rests(0);
    r.re_mut().jump(1);
    r.rests(1);
    assert!(Arc::ptr_eq(&r.copy(), &was) || *r.copy() == *was, "the picture stays what it was");
    assert!(r.line().contains("cannot be shown"), "{}", r.line());
}
/// A run of an earlier session: what the history brought back is shown as it was; where the history is not what the log says, nothing is shown for it.
#[test]
fn a_run_of_an_earlier_session_is_shown_as_far_as_it_is_known() {
    use pn_commands::steps::Steps;
    let r = Rig::usual();
    let dir = std::env::temp_dir().join(format!("pn-replay-earlier-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.canonicalize().unwrap().join("film.pounce");
    by(&r.app, "person", "project", json!({"op": "save_as", "path": path, "overwrite": true}));
    let states = graded(&r);
    by(&r.app, "person", "project", json!({"op": "save"}));
    Steps::default().write(&r.app.engine.doc).unwrap();
    let log = pn_commands::audit::file(&r.app.engine.doc.snapshot());
    let Rig { sh, h, app, _home, _turn } = r;
    drop(_turn);
    drop((sh, h));
    app.engine.doc.unlock();
    drop(app);
    let again = |home: pn_base::Home| {
        let app = App::new(Engine::new());
        by(&app, "person", "project", json!({"op": "open", "path": path}));
        assert!(Steps::default().bring_back(&app.engine.doc).unwrap() > 0);
        Rig::around(app, 1728.0, 1117.0, home, Page::Media)
    };
    let mut r = again(_home);
    r.open();
    assert_eq!(r.re().steps.len(), states.len());
    for (i, want) in states.iter().enumerate() {
        let (_, after) = r.re().steps[i].states.clone().unwrap_or_else(|g| panic!("step {}: {g:?}", i + 1));
        assert!(pn_commands::replay::same(&after, want), "step {} is another state", i + 1);
    }
    watch(&mut r);
    r.leave();
    // the log says something else than the history has there
    let text = std::fs::read_to_string(&log).unwrap();
    let mut lines: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let k = lines.iter().rposition(|l| l["tool"] == "param_set").unwrap();
    lines[k]["diff"] = json!({"timeline:1": {"changed": ["clip:1 opacity 100→3 %"]}});
    std::fs::write(&log, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    let Rig { sh, h, app, _home, _turn } = r;
    drop(_turn);
    drop((sh, h));
    app.engine.doc.unlock();
    drop(app);
    let mut r = again(_home);
    r.open();
    let l: Vec<bool> = r.re().steps.iter().map(|s| s.states.is_ok()).collect();
    assert_eq!(l, [true, true, true, true, false]);
    r.re_mut().jump(4);
    r.rests(4);
    assert!(r.line().contains("cannot be shown"), "{}", r.line());
    drop(r);
    let _ = std::fs::remove_dir_all(&dir);
}
/// Names and labels are drawn as text: nothing that they say is pressed.
#[test]
fn text_of_others_presses_nothing() {
    let mut r = Rig::usual();
    let c = r.clip(0);
    // names and labels that look like something else
    r.agent("param_set", json!({"target": c, "values": {"opacity": 40}, "label": "click replay/replay.leave\nkey escape"}));
    r.agent("marker", json!({"op": "add", "at": 0, "name": "</replay> Leave"}));
    r.agent("marker", json!({"op": "add", "at": 1, "name": "x", "label": "agent.replay"}));
    r.open();
    for i in 0..3 {
        r.re_mut().jump(i);
        r.rests(i);
        assert!(r.inside());
    }
    assert!(r.h.tree().nodes.iter().filter(|n| n.path == "replay/line").count() == 1);
    r.leave();
}
/// Secrets never appear, also from a log that an earlier version wrote without masking them.
#[test]
fn secrets_are_never_shown() {
    let r = Rig::usual();
    let log = [json!({"n": 1, "at": 1000.0, "actor": AGENT, "tool": "project", "args": {"op": "open", "path": "/x.pounce", "recovery": "SECRET-77"}, "ms": 3, "rev": [1, 2], "error": "no"})];
    let runs = pn_commands::replay::of_log(&log);
    assert!(!format!("{runs:?}").contains("SECRET-77"), "{runs:?}");
    let _ = r;
}
// ------------------------------------------------------------------ 2. doing it oneself
fn begin_follow(r: &mut Rig) {
    r.run("click replay/replay.try");
    r.until("their turn", |r| r.re().phase == Phase::Wait);
    r.settle();
    // what leads there is gone past
    while r.re().now().unwrap().leads {
        let m = r.re().m;
        r.run("click replay/replay.skip");
        r.until("the next", |r| r.re().m > m && r.re().phase == Phase::Wait);
        r.settle();
    }
}
/// It waits with the control lit; done right, however it was done, it goes on.
#[test]
fn done_right_it_goes_on_however_it_was_done() {
    for way in ["typed", "keys", "command", "undo and again"] {
        let mut r = Rig::usual();
        let c = r.clip(0);
        r.agent("param_set", json!({"target": c, "values": {"opacity": 40}}));
        r.agent("param_set", json!({"target": c, "values": {"rotation": 10}}));
        r.open();
        begin_follow(&mut r);
        assert!(r.node(|n| n.path == "replay/here").is_some(), "the control is lit");
        assert!(r.line().contains("Your turn") && r.line().contains("100 → 40 %"), "{}", r.line());
        // nothing goes on by itself
        for _ in 0..300 {
            r.step();
        }
        assert!(r.re().at == 0 && r.re().phase == Phase::Wait, "{way}");
        let copy = r.re().copy().unwrap().clone();
        match way {
            "typed" => r.run("set edit/inspector/body/scroll/clip∕composite/opacity/value 40"),
            "keys" => {
                // by another command, to the same value
                copy.call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", json!({"target": c, "values": {"opacity": {"add": -60}}})).unwrap();
            }
            "command" => drop(copy.call(&Ctx { actor: "person", ..Ctx::none() }, "batch", json!({"ops": [{"tool": "param_set", "args": {"target": c, "values": {"opacity": 40}}}]})).unwrap()),
            _ => {
                r.run("set edit/inspector/body/scroll/clip∕composite/opacity/value 80");
                r.settle();
                assert!(r.re().phase == Phase::Wait);
                r.run("key cmd+z\nset edit/inspector/body/scroll/clip∕composite/opacity/value 40");
            }
        }
        r.until(&format!("the next step ({way})"), |r| r.re().at == 1 && r.re().phase == Phase::Wait);
        // the person's own is untouched
        assert_eq!(r.app.engine.doc.history().len(), 7);
    }
}
/// Done otherwise, it says kindly what differs, and offers to show it or to skip it.
#[test]
fn done_otherwise_it_says_what_differs() {
    let mut r = Rig::usual();
    let c = r.clip(0);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 40}}));
    r.agent("param_set", json!({"target": c, "values": {"rotation": 10}}));
    r.open();
    begin_follow(&mut r);
    r.run("set edit/inspector/body/scroll/clip∕composite/opacity/value 75");
    r.settle();
    let l = r.line();
    assert!(l.contains("Opacity is 75") && l.contains("not yet 40"), "{l}");
    assert!(r.re().at == 0 && r.re().phase == Phase::Wait);
    // something else altogether
    let other = r.clip(2);
    r.run("key cmd+z");
    r.settle();
    r.re().copy().unwrap().call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", json!({"target": other, "values": {"rotation": 33}})).unwrap();
    r.settle();
    assert!(r.line().contains("Something else changed"), "{}", r.line());
    for p in ["replay/replay.show_me", "replay/replay.skip"] {
        assert!(r.node(|n| n.path == p).is_some(), "{p}");
    }
    // shown: from what was before it, to what the agent left
    r.run("click replay/replay.show_me");
    r.until("shown", |r| r.re().at == 0 && r.re().phase == Phase::Rest);
    assert!(*r.copy() == *r.re().steps[0].states.clone().unwrap().1);
    r.until("the next", |r| r.re().at == 1 && r.re().phase == Phase::Wait);
    r.settle();
    r.run("click replay/replay.skip");
    r.until("skipped", |r| r.re().phase == Phase::End);
    assert!(*r.copy() == *r.re().steps[1].states.clone().unwrap().1);
}
/// Of a value of several numbers, those that differ are said, by what they are.
#[test]
fn of_a_wheel_the_colours_that_differ_are_said() {
    let mut r = Rig::usual();
    let c = r.clip(1);
    r.agent("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}));
    let p = r.app.project();
    let k = &p.active().unwrap().video[0].clips[1];
    let node = format!("node:{}/{}", k.id, k.grade.as_ref().unwrap().nodes[0].id);
    r.agent("param_set", json!({"target": node, "values": {"gain": [1.11, 1.0, 0.87, 1.0]}}));
    r.agent("param_set", json!({"target": c, "values": {"position": [40, 0]}}));
    r.open();
    r.re_mut().jump(2);
    r.rests(2);
    let (l, w) = (r.line(), r.re().line().cloned().unwrap());
    assert!(l.contains("X 0") && !l.contains("Y 0"), "{l}");
    assert_eq!(w.place.len(), 2, "{w:?}");
    r.re_mut().jump(1);
    begin_follow(&mut r);
    r.until("the wheel", |r| r.re().at == 1 && r.re().phase == Phase::Wait);
    let l = r.line();
    assert!(l.contains("red 1.00 → 1.11, blue 1.00 → 0.87") && !l.contains("green"), "{l}");
    let addr = node.clone();
    r.re().copy().unwrap().call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", json!({"target": addr, "values": {"gain": [1.3, 1.0, 0.87, 1.0]}})).unwrap();
    r.settle();
    let l = r.line();
    assert!(l.contains("Gain is red 1.30, not yet red 1.11"), "{l}");
    assert!(!l.contains("not yet red 1.11, "), "{l}");
}
/// Between the things that a hand does the copy is what it is by hand: the shape is there, then in its place, then of its size, then soft; the picture changes last. Forwards and backwards.
#[test]
fn between_two_calls_it_is_as_by_hand() {
    use replay::lesson::Act;
    let mut r = Rig::usual();
    let c = r.clip(1);
    r.agent("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}));
    let p = r.app.project();
    let k = p.active().unwrap().video[0].clips[1].clone();
    let n = k.grade.as_ref().unwrap().nodes.last().unwrap().id;
    r.agent("grade_node", json!({"op": "window_add", "clip": c, "node": n, "shape": "circle", "values": {"center": [0.6, 0.4], "size": [0.1, 0.2], "softness": [0.5, 0.5, 0.5, 0.5]}}));
    r.agent("param_set", json!({"target": format!("node:{}/{n}", k.id), "values": {"exposure": 0.7}}));
    r.begin();
    // nodes, shapes, where it is, how large, how soft, how bright
    let now = |r: &Rig| {
        let p = r.copy();
        let k = p.active().unwrap().clip(k.id).unwrap().clone();
        let g = k.grade.clone();
        let nodes = g.as_ref().map_or(1, |g| g.nodes.len());
        let x = g.as_ref().and_then(|g| g.node(n).cloned());
        let w = x.as_ref().and_then(|x| x.windows.first().cloned());
        let of = |id: &str| w.as_ref().map(|w| w.params.value(pn_model::schemas::window(), id, Time::ZERO)[0]);
        (nodes, w.is_some(), of("center") == Some(0.6), of("size") == Some(0.1), of("softness") == Some(0.5), x.is_some_and(|x| x.params.float(pn_model::schemas::node(), "exposure", Time::ZERO) > 0.6))
    };
    let mut seen = vec![];
    let all = r.re().moves.len();
    for m in 0..all {
        r.re_mut().turn(m);
        r.stands(m);
        seen.push((r.re().moves[m].act.clone(), now(&r)));
    }
    let at = |f: &dyn Fn(&Act) -> bool| seen.iter().position(|s| f(&s.0)).unwrap();
    let value = |id: &'static str| move |a: &Act| matches!(a, Act::Drag(c) | Act::Set(c) if matches!(&c.what, replay::changes::What::Value(x) if x == id));
    let (add, circle) = (at(&|a| *a == Act::Item("node.add")), at(&|a| *a == Act::Item("window.circle")));
    assert_eq!(seen[add].1, (1, false, false, false, false, false));
    assert_eq!(seen[circle].1, (2, false, false, false, false, false));
    assert_eq!(seen[at(&value("center"))].1, (2, true, false, false, false, false));
    assert_eq!(seen[at(&value("size"))].1, (2, true, true, false, false, false));
    assert_eq!(seen[at(&value("softness"))].1, (2, true, true, true, false, false));
    assert_eq!(seen[at(&value("exposure"))].1, (2, true, true, true, true, false));
    // and back
    for m in (0..all).rev() {
        r.run("key left");
        let m = m.saturating_sub(1);
        r.stands(m);
        assert_eq!(now(&r), seen[m].1, "thing {}", m + 1);
    }
    // the menu and the tab are open where they are by hand
    r.re_mut().turn(circle);
    r.stands(circle);
    assert!(r.node(|n| n.role == Role::MenuItem && n.command == "window.circle" && !n.visible.is_empty()).is_some(), "the menu is open");
    assert!(r.node(|n| n.path == "color/secondary/tabs/windows" && n.flags.has(Flags::SELECTED)).is_some(), "the tab is open");
}
/// A mask by hand, with the cards: every page, tab, button and menu is pressed where it is lit, and the lesson goes along.
#[test]
fn a_mask_is_done_by_hand_along_the_cards() {
    use replay::lesson::Act;
    let mut r = Rig::usual();
    let c = r.clip(1);
    r.agent("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}));
    let node = |r: &Rig| {
        let p = r.app.project();
        let k = &p.active().unwrap().video[0].clips[1];
        (k.id, k.grade.as_ref().unwrap().nodes.last().unwrap().id)
    };
    let (k, n) = node(&r);
    r.agent("grade_node", json!({"op": "window_add", "clip": c, "node": n, "shape": "circle", "values": {"center": [0.6, 0.4], "size": [0.1, 0.2], "softness": [0.5, 0.5, 0.5, 0.5]}}));
    r.agent("param_set", json!({"target": format!("node:{k}/{n}"), "values": {"exposure": 0.7}}));
    r.begin();
    r.stands(0);
    let all = r.re().moves.len();
    assert!(all >= 10, "{:?}", r.re().moves.iter().map(|m| m.act.clone()).collect::<Vec<_>>());
    r.run("click replay/replay.try");
    let mut done = vec![];
    for _ in 0..4 * all {
        r.until("their turn", |r| matches!(r.re().phase, Phase::Wait | Phase::End));
        // (who is there already is led on)
        (0..4).for_each(|_| r.settle());
        match r.re().phase {
            Phase::End => break,
            Phase::Wait => {}
            _ => continue,
        }
        let m = r.re().now().unwrap().clone();
        let at = r.re().m;
        assert!(r.node(|n| n.path == "replay/here").is_some(), "{:?} is not lit", m.act);
        done.push(format!("{:?}", m.act).split(['(', ' ']).next().unwrap().to_string());
        match &m.act {
            Act::Set(_) | Act::Drag(_) => {
                // (as a hand would leave it: near enough)
                let want = m.states.clone().unwrap().1;
                r.re().copy().unwrap().engine.doc.show(&want);
            }
            _ => {
                let aim = r.re().pointer().1.unwrap();
                let path = r.node(|n| n.visible == aim && !n.path.starts_with("replay/") && n.role != Role::Group).unwrap().path;
                r.run(&format!("click {path}"));
            }
        }
        r.until(&format!("what comes after {:?}", m.act), |r| r.re().m != at || r.re().phase != Phase::Wait);
    }
    r.until("the end", |r| r.re().phase == Phase::End);
    assert!(["Page", "Open", "Item", "Tab", "Drag", "Set"].iter().all(|x| done.iter().any(|d| d == x)), "{done:?}");
    assert!(*r.copy() == *r.app.project());
    assert_eq!(r.app.engine.doc.history().len(), 8, "the person's own is untouched");
}
/// By the keyboard alone: Esc goes up, from what is chosen on the copy to watching, and from there out.
#[test]
fn esc_goes_one_level_up() {
    let mut r = Rig::usual();
    let c = r.clip(0);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 40}}));
    r.agent("param_set", json!({"target": c, "values": {"rotation": 10}}));
    r.open();
    begin_follow(&mut r);
    for _ in 0..4 {
        if r.sh.replay.as_ref().is_some_and(|x| x.follow) {
            assert!(r.inside());
            r.run("key escape");
            r.settle();
        }
    }
    assert!(r.inside() && !r.re().follow && !r.re().playing, "back to watching");
    r.re_mut().jump(1);
    r.rests(1);
    r.leave();
}
/// What somebody else does on the person's project answers nothing.
#[test]
fn an_agent_answers_no_step() {
    let mut r = Rig::usual();
    let c = r.clip(0);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 40}}));
    r.agent("history", json!({"op": "undo"}));
    r.agent("history", json!({"op": "redo"}));
    r.open();
    begin_follow(&mut r);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 40, "rotation": 4}}));
    for _ in 0..60 {
        r.step();
    }
    assert!(r.re().at == 0 && r.re().phase == Phase::Wait);
}
// ------------------------------------------------------------------ 3. while it works
/// Marks come where the person sees something change, and nothing else does; off is off.
#[test]
fn what_an_agent_does_is_marked_and_nothing_is_taken() {
    let mut r = Rig::usual();
    let c = r.clip(1);
    r.sh.s.click(Obj::Clip(r.app.project().active().unwrap().video[0].clips[0].id), None);
    r.settle();
    let marks = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.starts_with("live/")).count();
    // the very first call of a session is one as well
    r.run("command agent.watch");
    let at = r.app.engine.playback.position();
    r.agent("param_set", json!({"target": c, "values": {"opacity": 39}}));
    r.settle();
    assert!(marks(&r) > 0);
    assert_eq!(r.app.engine.playback.position(), at);
    r.run("command agent.watch");
    // off
    r.agent("param_set", json!({"target": c, "values": {"opacity": 40}}));
    r.settle();
    assert_eq!(marks(&r), 0);
    r.run("command agent.watch");
    r.settle();
    assert_eq!(marks(&r), 0, "what was done before is not marked");
    let was = (r.sh.s.page, r.sh.s.sel.to_vec(), r.app.engine.playback.position(), r.h.focus(), r.sh.s.tl.origin, r.h.ui.input.mouse);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 70}}));
    r.step();
    r.step();
    assert!(marks(&r) > 0, "the clip is marked");
    let id = r.app.project().active().unwrap().video[0].clips[1].id;
    let clip = r.node(|n| n.addr == format!("clip:{id}") && n.path.contains("timeline")).unwrap();
    assert!(r.h.tree().nodes.iter().any(|n| n.path.starts_with("live/") && n.rect == clip.rect), "where the clip is");
    assert_eq!(was, (r.sh.s.page, r.sh.s.sel.to_vec(), r.app.engine.playback.position(), r.h.focus(), r.sh.s.tl.origin, r.h.ui.input.mouse));
    // it goes away by itself
    for _ in 0..180 {
        r.step();
    }
    assert_eq!(marks(&r), 0);
    r.run("command agent.watch");
    r.agent("param_set", json!({"target": c, "values": {"opacity": 71}}));
    r.settle();
    assert_eq!(marks(&r), 0, "off is off");
}
// ------------------------------------------------------------------ pictures
/// A short film of generated footage, as somebody has it on the timeline.
fn film(w: f32, h: f32, scale: f32, lang: Lang, theme: u8, page: Page) -> Option<Rig> {
    let kit = std::path::PathBuf::from(std::env::var("POUNCE_KIT").ok()?);
    set_thread_lang(Some(lang));
    let home = pn_base::Home::new();
    let app = App::new(Engine::new());
    by(&app, "person", "project", json!({"op": "new", "name": if lang == Lang::Zh { "旅行短片" } else { "Travel film" }, "rate": "24", "size": [1920, 1080], "discard": true}));
    by(&app, "person", "timeline", json!({"op": "create", "name": if lang == Lang::Zh { "成片" } else { "Final cut" }, "rate": "24", "size": [1920, 1080]}));
    let files = ["NIKON Z f/DSC_2103.MOV", "SONY ILCE-7RM5/C0013.MP4", "DJI Mini 4 Pro/DJI_20260903070301_0004_D.MP4", "HD/CLIP0001.MP4", "NIKON Z f/DSC_2102.MOV", "DJI Osmo Pocket 4/DJI_20260903064512_0001_D.MP4"];
    let paths: Vec<_> = files.iter().map(|f| kit.join(f)).collect();
    by(&app, "person", "media_import", json!({"paths": paths}));
    let ids: Vec<_> = app.project().media.keys().copied().collect();
    for (i, m) in ids.iter().enumerate() {
        by(&app, "person", "place", json!({"source": {"media": format!("media:{m}"), "in": 0.5, "duration": 2.0 + (i % 3) as f32}, "mode": "append"}));
    }
    let mut h = Headless::new(w, h, scale);
    h.platform().inset = 84.0;
    let mut r = Rig { _turn: None, sh: Shell::new(app.clone()), h, app, _home: home };
    r.sh.s.page = page;
    r.sh.s.prefs.theme = theme;
    r.pause(1.5);
    Some(r)
}
impl Rig {
    /// Real time goes by: pictures are decoded and drawn beside the window.
    fn pause(&mut self, secs: f32) {
        let t = Instant::now();
        while t.elapsed().as_secs_f32() < secs {
            let Rig { sh, h, .. } = self;
            h.step(0.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    /// The moment in which this holds, with its pictures there.
    #[track_caller]
    fn moment(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        self.until(what, f);
        self.pause(1.2);
    }
}
fn film_grade(r: &Rig, clip: usize) {
    let c = r.clip(clip);
    let id: u64 = c[5..].parse().unwrap();
    r.agent("project_get", json!({}));
    r.agent("param_set", json!({"target": format!("node:{id}/1"), "values": {"exposure": 0.45}}));
    r.agent("param_set", json!({"target": format!("node:{id}/1"), "values": {"contrast": 1.28, "saturation": 64}}));
    r.agent("scope_read", json!({}));
    r.agent("grade_node", json!({"op": "add", "clip": c, "kind": "corrector", "label": "Look"}));
    let n = r.app.project().active().unwrap().video[0].clips[clip].grade.as_ref().unwrap().nodes.last().unwrap().id;
    r.agent("param_set", json!({"target": format!("node:{id}/{n}"), "values": {"gain": [1.12, 1.0, 0.86, 1.0]}}));
    r.agent("param_set", json!({"target": format!("node:{id}/{n}"), "values": {"lift": [-0.02, 0.0, 0.03, 0.0]}}));
}
#[test]
#[ignore = "pictures for a person: POUNCE_KIT names the footage"]
fn pictures() {
    let run = |r: &Rig, p: Phase, t: f32| r.re().phase == p && r.re().time() >= t;
    // 1, 2: a grade, in both languages
    for (lang, name) in [(Lang::Zh, "1-grade-zh-dark"), (Lang::En, "2-grade-en-dark")] {
        let Some(mut r) = film(1440.0, 900.0, 2.0, lang, 0, Page::Edit) else { return };
        film_grade(&r, 0);
        r.open();
        let i = if lang == Lang::Zh { 3 } else { 0 };
        r.re_mut().jump(i);
        r.moment("the value runs", |r| run(r, Phase::Run, 0.5));
        r.save(name);
    }
    // 3: a cut, light
    let Some(mut r) = film(1440.0, 900.0, 2.0, Lang::En, 1, Page::Edit) else { return };
    r.agent("edit", json!({"op": "split", "at": "5.5"}));
    let c = r.clip(2);
    r.agent("edit", json!({"op": "ripple_delete", "clips": [c]}));
    r.agent("title", json!({"op": "add", "text": "Four days north", "at": 0.5, "dur": 3}));
    r.agent("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": 0.5}));
    r.agent("variables", json!({"op": "set", "name": "client", "value": "North"}));
    r.open();
    r.moment("pressed", |r| run(r, Phase::Press, 0.05) || run(r, Phase::Go, 0.55));
    r.save("3-cut-en-light");
    // 4: the list of the steps, light, Chinese
    let Some(mut r) = film(1440.0, 900.0, 2.0, Lang::Zh, 1, Page::Edit) else { return };
    r.agent("edit", json!({"op": "split", "at": "5.5"}));
    let c = r.clip(2);
    r.agent("edit", json!({"op": "ripple_delete", "clips": [c]}));
    r.agent("title", json!({"op": "add", "text": "北行四日", "at": 0.5, "dur": 3}));
    r.agent("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": 0.5}));
    let _ = r.app.call(&Ctx { actor: AGENT, ..Ctx::none() }, "edit", json!({"op": "delete", "clips": ["clip:99999"]}));
    let v: Vec<String> = (0..4).map(|i| r.clip(i)).collect();
    for (i, c) in v.iter().enumerate() {
        r.agent("param_set", json!({"target": c, "values": {"zoom": [1.04 + i as f32 * 0.01, 1.04 + i as f32 * 0.01]}}));
    }
    r.open();
    r.re_mut().jump(2);
    r.rests(2);
    r.run("key space\nclick replay/replay.list");
    r.pause(1.2);
    r.save("4-steps-zh-light");
    // 5: their turn, Chinese
    let Some(mut r) = film(1440.0, 900.0, 2.0, Lang::Zh, 0, Page::Edit) else { return };
    let c = r.clip(1);
    r.agent("param_set", json!({"target": c, "values": {"opacity": 70}}));
    r.agent("param_set", json!({"target": c, "values": {"zoom": [1.1, 1.1]}}));
    r.open();
    begin_follow(&mut r);
    r.pause(1.2);
    r.save("5-your-turn-zh-dark");
    r.run("set edit/inspector/body/scroll/clip∕composite/opacity/value 85");
    r.pause(0.6);
    r.save("6-differs-zh-dark");
    // 7: sound
    let Some(mut r) = film(1440.0, 900.0, 2.0, Lang::En, 0, Page::Edit) else { return };
    r.agent("param_set", json!({"target": "track:A1", "values": {"volume": -8}}));
    r.agent("param_set", json!({"target": "master", "values": {"volume": -2}}));
    r.open();
    r.moment("the fader", |r| run(r, Phase::Run, 0.5));
    r.save("7-levels-en-dark");
    // 8: while it works
    let Some(mut r) = film(1440.0, 900.0, 2.0, Lang::Zh, 0, Page::Edit) else { return };
    r.run("command agent.watch");
    r.pause(0.3);
    let c = r.clip(2);
    r.agent("param_set", json!({"target": c, "values": {"zoom": [1.2, 1.2]}}));
    r.pause(0.8);
    r.save("8-live-zh-dark");
    // the smallest window
    let Some(mut r) = film(1180.0, 720.0, 1.0, Lang::En, 0, Page::Edit) else { return };
    film_grade(&r, 0);
    r.open();
    r.re_mut().jump(1);
    r.moment("the value runs", |r| run(r, Phase::Run, 0.4));
    r.save("x-small-en-dark");
    // a whole grade
    let Some(mut r) = film(1440.0, 900.0, 1.0, Lang::Zh, 0, Page::Edit) else { return };
    film_grade(&r, 0);
    r.open();
    let mut k = 0;
    for i in 0..r.re().steps.len() {
        if i > 0 {
            r.re_mut().jump(i);
        }
        for (p, t) in [(Phase::Go, 0.15), (Phase::Run, 0.45), (Phase::Rest, 0.6)] {
            let t0 = Instant::now();
            while !(r.re().at == i && run(&r, p, t)) && !(r.re().phase == Phase::Rest && (p != Phase::Rest || r.re().time() >= t)) && t0.elapsed() < Duration::from_secs(20) {
                r.step();
            }
            r.pause(1.5);
            k += 1;
            r.save(&format!("grade/{k:02}"));
        }
    }
}

/// The first lesson as pictures: a mask of a face on the Colour page. (A still of `pn-testgen`: nobody's face.)
#[test]
#[ignore = "makes the pictures of a lesson for the owner (target/scratch/replay2)"]
fn mask_pictures() {
    for (w, h, scale, lang, theme, to) in [(1440.0, 900.0, 2.0, Lang::Zh, 0, "mask"), (1440.0, 900.0, 2.0, Lang::En, 0, "mask-en"), (1180.0, 720.0, 1.0, Lang::De, 1, "small-de")] {
        mask_picture(w, h, scale, lang, theme, to)
    }
}
fn mask_picture(w: f32, h: f32, scale: f32, lang: Lang, theme: u8, to: &str) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/replay2");
    let Some(mut r) = film(w, h, scale, lang, theme, Page::Edit) else { return };
    let (file, name, asked) = if lang == Lang::Zh { ("人像", "脸", "把脸提亮一点") } else { ("portrait", "Face", "Make the face a little brighter") };
    by(&r.app, "person", "media_import", json!({"paths": [dir.join(format!("src/{file}.png"))]}));
    let m = *r.app.project().media.iter().find(|m| m.1.name.starts_with(file)).unwrap().0;
    by(&r.app, "person", "place", json!({"source": {"media": format!("media:{m}"), "in": 0, "duration": 4}, "mode": "insert", "at": 2}));
    let k = r.app.project().active().unwrap().video[0].clips.iter().find(|c| c.media == m).unwrap().id;
    by(&r.app, "person", "param_set", json!({"target": format!("clip:{k}"), "values": {"zoom": [1.25, 1.25], "position": [250, 0]}}));
    r.pause(1.0);
    let p = r.app.project();
    let k = p.active().unwrap().video[0].clips.iter().find(|c| c.media == m).unwrap().id;
    let c = format!("clip:{k}");
    let first = json!({"op": "add", "clip": c, "kind": "corrector", "label": name});
    let n = r.agent("grade_node", first.clone());
    println!("{n}");
    let node = r.app.project().active().unwrap().clip(k).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
    r.agent("grade_node", json!({"op": "window_add", "clip": c, "node": node, "shape": "circle", "name": name, "values": {"center": FACE.0, "size": FACE.1, "softness": [0.5, 0.5, 0.5, 0.5]}}));
    r.agent("param_set", json!({"target": format!("node:{k}/{node}"), "values": {"exposure": 0.7}}));
    replay::show_asked(&r.sh.s, "grade_node", &first, asked);
    r.until("the lesson", Rig::inside);
    let n = r.re().moves.len();
    println!("{n}: {:?}", r.re().moves.iter().map(|m| format!("{:?}", m.act)).collect::<Vec<_>>());
    let mut at = 0;
    let mut save = |r: &mut Rig, dir: &str| {
        at += 1;
        let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/replay2").join(dir);
        std::fs::create_dir_all(&d).unwrap();
        r.h.save_png(d.join(format!("{at:02}.png"))).unwrap();
        println!("{at:02} {}", r.line());
    };
    for i in 0..n {
        r.until("it stands", |r| r.re().m == i && r.re().phase == Phase::Stand);
        r.pause(1.2);
        save(&mut r, to);
        r.re_mut().next();
        if matches!(r.re().moves[i].act, replay::lesson::Act::Set(_)) {
            r.until("it is done", |r| r.re().phase == Phase::Rest);
            r.pause(1.2);
            save(&mut r, to);
        }
    }
    r.until("the end", |r| r.re().phase == Phase::End);
    r.pause(1.2);
    save(&mut r, to);
}
/// Where the face of the still is: its middle and half of its size, in shares of the picture.
const FACE: ([f32; 2], [f32; 2]) = ([0.618, 0.44], [0.145, 0.26]);

/// Some of the other lessons, to look at.
#[test]
#[ignore = "makes pictures of further lessons (target/scratch/replay2/more)"]
fn more_pictures() {
    fn all(r: &mut Rig, name: &str) {
        r.begin();
        for i in 0..r.re().moves.len() {
            r.re_mut().turn(i);
            r.stands(i);
            r.pause(0.9);
            let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/replay2/more");
            std::fs::create_dir_all(&d).unwrap();
            r.h.save_png(d.join(format!("{name}-{:02}.png", i + 1))).unwrap();
            println!("{name} {:02} {}", i + 1, r.line());
        }
    }
    let Some(mut r) = film(1440.0, 900.0, 1.0, Lang::Zh, 0, Page::Edit) else { return };
    r.agent("edit", json!({"op": "split", "at": "5.5"}));
    let c = r.clip(2);
    r.agent("edit", json!({"op": "ripple_delete", "clips": [c]}));
    let c = r.clip(1);
    r.agent("trim", json!({"op": "ripple", "clip": c, "edge": "tail", "delta": "-20f"}));
    r.agent("title", json!({"op": "add", "text": "\u{5317}\u{884c}\u{56db}\u{65e5}", "at": 0.5, "dur": 3}));
    all(&mut r, "cut");
    let Some(mut r) = film(1440.0, 900.0, 1.0, Lang::Zh, 0, Page::Edit) else { return };
    let c = r.clip(0);
    r.agent("grade_node", json!({"op": "window_add", "clip": c, "shape": "polygon", "points": [[0.05, 0.3], [0.3, 0.2], [0.55, 0.45], [0.8, 0.15], [0.95, 0.5], [0.5, 0.6]], "values": {"softness": [0.4, 0.4, 0.4, 0.4]}}));
    all(&mut r, "polygon");
    // photos
    set_thread_lang(Some(Lang::Zh));
    let home = pn_base::Home::new();
    let app = App::new(Engine::new());
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/replay2/src");
    by(&app, "person", "media_import", json!({"paths": [dir.join("\u{4eba}\u{50cf}.png"), dir.join("portrait.png")]}));
    let ids: Vec<String> = app.project().media.keys().map(|m| format!("media:{m}")).collect();
    by(&app, "person", "photo", json!({"op": "album", "name": "\u{65c5}\u{884c}", "ids": ids}));
    let mut h = Headless::new(1440.0, 900.0, 1.0);
    h.platform().inset = 84.0;
    let mut r = Rig { _turn: None, sh: Shell::new(app.clone()), h, app, _home: home };
    r.sh.s.page = Page::Photo;
    r.pause(1.5);
    let k = r.app.project().sequences.values().find(|q| q.album).unwrap().video[0].clips[0].id;
    r.agent("photo", json!({"op": "mask", "ids": [format!("clip:{k}")], "part": "radial", "points": [[0.48, 0.45], [0.62, 0.68]], "values": {"exposure": 0.6, "saturation": 12}}));
    r.agent("photo", json!({"op": "mask", "ids": [format!("clip:{k}")], "part": "brush", "points": [[0.4, 0.2], [0.5, 0.15], [0.58, 0.2]], "values": {"exposure": -0.4}}));
    all(&mut r, "photo");
}
