//! Replays of what came through the MCP server (b-replay): real runs of a client, recorded as every run is, shown in the window. (The window is one without a display.)
use crate::mcp::server;
use pn_commands::{App, Ctx};
use pn_mcp::TestClient;
use pn_mcp::testing::Setup;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Flags, Headless, Role, Ui, WindowId};
use pn_views::layout::PanelId;
use pn_views::replay::{self, Phase};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    app: Arc<App>,
    sh: Shell,
    h: Headless,
    c: TestClient,
}
impl Rig {
    fn new() -> Rig {
        set_thread_lang(Some(Lang::En));
        // (the log of calls is written by the threads of the server: in the home of the tests)
        let app = App::new(pn_engine::Engine::new());
        let person = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).unwrap();
        person("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
        for g in ["smpte_bars", "gradient", "solid"] {
            person("place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}));
        }
        let c = TestClient::with(&server(&app), Setup::modern().name("claude"));
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut sh = Shell::new(app.clone());
        sh.s.page = Page::Edit;
        let mut r = Rig { app, sh, h, c };
        r.settle();
        r
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value, String> {
        // (a batch is called by its name, the others as those are that are not listed)
        let r = if tool == "batch" { self.c.call(tool, a) } else { self.c.call("command_run", json!({"id": tool, "args": a})) }.map_err(|e| e.message)?;
        if r.raw["isError"] == true { Err(r.raw.to_string()) } else { Ok(r.structured.unwrap_or_default()) }
    }
    #[track_caller]
    fn did(&self, tool: &str, a: Value) {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"));
    }
    fn clip(&self, i: usize) -> u64 {
        self.app.project().active().unwrap().video[0].clips[i].id
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        (0..8).for_each(|_| self.step());
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(90), "{what} did not come");
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    /// The page and the panel that the line names are those that lie under the pointer.
    #[track_caller]
    fn placed(&self) {
        let r = self.sh.replay.as_ref().unwrap();
        let (p, aim) = r.pointer();
        let Some(w) = r.line().filter(|w| !w.place.is_empty() && aim.is_some()) else { return };
        let s = &r.inner.as_ref().unwrap().s;
        let over: Vec<_> = self.h.tree().nodes.iter().filter(|n| n.rect.contains(p) && n.win == WindowId::MAIN).collect();
        let panel = over.iter().filter(|n| n.role == Role::Panel).min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)));
        let named = match panel {
            // (the desk is called by the tab that is open in it)
            Some(n) if s.page == Page::Color && s.win.panel_at(p) == Some(PanelId::Inspector) => {
                self.h.tree().nodes.iter().find(|t| t.role == Role::Tab && t.flags.has(Flags::SELECTED) && n.rect.contains(t.rect.center())).map(|t| t.label.as_str())
            }
            Some(_) if s.win.panel_at(p) == Some(PanelId::Viewer) => Some(PanelId::Viewer.name().text),
            Some(n) => Some(n.label.as_str()),
            // (the tools over the timeline)
            None => over.iter().any(|n| n.path.ends_with("editbar")).then(|| PanelId::Timeline.name().text),
        };
        assert_eq!(w.place.last().map(String::as_str), named, "step {}: the line names another place than the one under the pointer ({p:?}): {:?}", r.at + 1, w.place);
    }
    /// The whole run is watched: at every step the window around the copy shows what the client left.
    #[track_caller]
    fn watch(&mut self, states: usize) -> Vec<String> {
        replay::show(&self.sh.s, "", None);
        self.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
        let n = self.sh.replay.as_ref().unwrap().steps.len();
        let (mut lines, mut shown) = (vec![], 0);
        for i in 0..n {
            self.sh.replay.as_mut().unwrap().jump(i);
            self.until(&format!("step {}", i + 1), |r| r.sh.replay.as_ref().is_some_and(|x| x.at == i && x.phase == Phase::Rest && x.now().is_some_and(|m| m.last)));
            self.settle();
            let r = self.sh.replay.as_ref().unwrap();
            if let Ok((_, after)) = &r.steps[i].states {
                shown += 1;
                assert!(*r.copy().unwrap().engine.doc.snapshot() == **after, "step {} shows another state than the client left", i + 1);
                assert!(*r.inner.as_ref().unwrap().s.f.p == **after, "step {}: the window shows another one", i + 1);
            }
            lines.push(r.line().map(|w| w.what.clone()).unwrap_or_default());
            self.placed();
        }
        assert!(shown >= states, "{shown} of {n} could be shown: {lines:?}");
        let last = self.sh.replay.as_ref().unwrap().copy().unwrap().engine.doc.snapshot();
        assert!(*last == *self.app.project(), "it ends where the run ended");
        self.h.key("escape");
        self.until("the person's window", |r| r.sh.replay.is_none() && !r.h.ui.in_world());
        lines
    }
}
/// A rough cut, a grade with nodes, titles, levels, a batch of sixty and a run that fails: each recorded by a client of the server, and watched.
#[test]
fn runs_of_a_client_are_watched() {
    // a rough cut
    let mut r = Rig::new();
    r.did("edit", json!({"op": "split", "at": "2"}));
    r.did("timeline_get", json!({}));
    let c = r.clip(1);
    r.did("edit", json!({"op": "ripple_delete", "clips": [format!("clip:{c}")]}));
    let c = r.clip(0);
    r.did("trim", json!({"op": "ripple", "clip": format!("clip:{c}"), "edge": "tail", "delta": "-10f"}));
    r.did("marker", json!({"op": "add", "at": "1", "name": "here"}));
    let l = r.watch(4);
    assert_eq!(l.len(), 4, "{l:?}");
    // a grade with nodes
    let mut r = Rig::new();
    let c = r.clip(1);
    r.did("grade_node", json!({"op": "add", "clip": format!("clip:{c}"), "kind": "corrector"}));
    r.did("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": 0.5, "contrast": 1.2}}));
    r.did("param_set", json!({"target": format!("node:{c}/1"), "values": {"gain": [1.11, 1.0, 0.87, 1.0]}}));
    r.did("grade", json!({"op": "set_curve", "clip": format!("clip:{c}"), "curve": "y", "points": [[0, 0], [0.5, 0.6], [1, 1]]}));
    let l = r.watch(4);
    assert!(l.len() == 4 && l[1].contains("Exposure"), "{l:?}");
    // titles and levels
    let mut r = Rig::new();
    r.did("title", json!({"op": "add", "text": "Hello", "at": 0, "dur": 2}));
    r.did("param_set", json!({"target": "track:A1", "values": {"volume": -6}}));
    let l = r.watch(2);
    assert!(l[1].contains("Volume"), "{l:?}");
    // sixty alike, in one batch
    let mut r = Rig::new();
    for _ in 0..57 {
        r.app.call(&Ctx { actor: "person", ..Ctx::none() }, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"})).unwrap();
    }
    let ops: Vec<Value> = (0..60).map(|i| json!({"tool": "param_set", "args": {"target": format!("clip:{}", r.clip(i)), "values": {"opacity": 60}}})).collect();
    let mut all = ops.clone();
    all.push(json!({"tool": "marker", "args": {"op": "add", "at": 0, "name": "done"}}));
    r.did("batch", json!({"ops": all}));
    let l = r.watch(3);
    assert!(l.len() == 3 && l[1].contains("59"), "{l:?}");
    // one that fails
    let mut r = Rig::new();
    assert!(r.call("edit", json!({"op": "delete", "clips": ["clip:999999"]})).is_err());
    let c = r.clip(0);
    r.did("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": 50}}));
    let l = r.watch(2);
    assert!(l[0].contains("Not done"), "{l:?}");
}
/// A client cannot open a replay, over the wire either.
#[test]
fn a_client_opens_no_replay() {
    let mut r = Rig::new();
    let c = r.clip(0);
    r.did("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": 50}}));
    let e = r.call("history", json!({"op": "replay"})).unwrap_err();
    assert!(e.contains("the person at this Mac"), "{e}");
    r.settle();
    assert!(r.sh.replay.is_none());
    let o = r.call("history", json!({"op": "steps"})).unwrap();
    assert_eq!(o["steps"].as_array().map(Vec::len), Some(1), "{o}");
}
