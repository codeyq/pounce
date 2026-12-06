//! What is for the eyes of the person alone is in no picture of the window that an agent asks for (`ui_snapshot kind=image`), as it is in no tree of it
//! (judge41a_live_window): the code of the page, the passphrase of SRT, the token of the HTTP endpoint of agents. Headless window; nothing listens beyond
//! 127.0.0.1, no device is opened.
use pn_base::sys;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_engine::live::Kind;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]})).unwrap();
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
        r.sh.host.set_limit(Duration::from_secs(60));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    /// A call from elsewhere while the window goes on.
    fn call(&mut self, actor: &'static str, tool: &'static str, a: Value) -> Result<Out, String> {
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = sys::spawn("test.asks", sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map_err(|e| format!("{e:#}")));
        });
        let end = std::time::Instant::now() + Duration::from_secs(60);
        while !call.is_finished() {
            assert!(std::time::Instant::now() < end, "{tool} did not answer");
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.step();
        call.join().unwrap();
        answer.recv().unwrap()
    }
    /// Scrolls the inspector until the element is seen whole.
    fn show(&mut self, path: &str) {
        for _ in 0..400 {
            let Some(n) = self.h.tree().nodes.iter().find(|n| n.path == path).cloned() else { panic!("no {path}") };
            if n.visible.h > n.rect.h - 1.0 {
                break;
            }
            let dy = if n.rect.y > 700.0 { -120.0 } else { 120.0 };
            let scroll = self
                .h
                .tree()
                .nodes
                .iter()
                .find(|x| x.path.ends_with("inspector/body/scroll"))
                .map(|x| x.path.clone())
                .unwrap_or_else(|| "edit/inspector/body/scroll".into());
            let Rig { sh, h, .. } = self;
            h.run(&format!("scroll {scroll} 0 {dy}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        }
        self.settle()
    }
    /// The picture that an agent gets, one pixel a point: RGBA of eight bits.
    fn picture(&mut self) -> (u32, Vec<[u8; 4]>) {
        let o = self.call("agent:claude", "ui_snapshot", json!({"kind": "image", "width": 1728})).expect("an agent may look at the window");
        assert_eq!((o.images.len(), o.images[0].mime), (1, "image/png"));
        let f = std::env::temp_dir().join(format!("b-mend50-shot-{}.png", std::process::id()));
        std::fs::write(&f, &o.images[0].bytes).unwrap();
        let i = pn_media::load_image(&f).unwrap();
        let _ = std::fs::remove_file(&f);
        assert_eq!(i.w, 1728, "one pixel a point");
        (i.w, i.px.iter().map(|p| p.map(|x| (x * 255.0).round() as u8)).collect())
    }
    /// Kinds of pixels inside of an element (a row of text has many).
    fn kinds(&self, (w, px): &(u32, Vec<[u8; 4]>), path: &str) -> usize {
        let n = self.h.tree().nodes.iter().find(|n| n.path == path).unwrap_or_else(|| panic!("no {path}"));
        let v = n.visible;
        let mut seen = std::collections::HashSet::new();
        for y in (v.y as u32 + 1)..(v.b() as u32).saturating_sub(1) {
            for x in (v.x as u32 + 1)..(v.r() as u32).saturating_sub(1) {
                seen.insert(px[(y * w + x) as usize]);
            }
        }
        seen.len()
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.sh.s.app.engine.live.stop(None);
    }
}

/// While the person reads the code and the address of SRT, a picture of the window for an agent has neither: their places are of one colour, the row of the
/// certificate beside them has its letters.
#[test]
fn an_agent_has_no_code_in_a_picture_of_the_window() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Streams]);
    r.call("person", "device", json!({"op": "remote_monitor", "action": "start", "network": false})).unwrap();
    r.call("person", "device", json!({"op": "stream_out", "action": "start", "network": false})).unwrap();
    let all = r.sh.s.app.engine.live.status();
    let code = all.iter().find(|s| s.kind == Kind::Monitor).unwrap().code.clone();
    let pass = all.iter().find(|s| s.kind == Kind::Srt).unwrap().urls[0].split("passphrase=").nth(1).unwrap().to_string();
    r.h.ui.persist.set_bool("section/app/live", true);
    r.h.ui.run("connections.show");
    r.settle();
    let find = |r: &Rig, what: &str| {
        r.h.tree()
            .nodes
            .iter()
            .find(|n| n.value.contains(what))
            .map(|n| n.path.clone())
            .unwrap_or_else(|| panic!("the window has {what}: {}", r.h.dump()))
    };
    let (code_at, pass_at) = (find(&r, &code), find(&r, &pass));
    let fingerprint = all.iter().find(|s| s.kind == Kind::Monitor).unwrap().fingerprint[..8].to_string();
    let print_at = find(&r, &fingerprint);
    for at in [&code_at, &pass_at] {
        r.show(at);
        let shot = r.picture();
        let tree = r.call("agent:claude", "ui_snapshot", json!({"kind": "tree"})).unwrap().json;
        let visible = |p: &str| r.h.tree().nodes.iter().any(|n| n.path == p && n.visible.h > n.rect.h - 1.0);
        assert!(visible(at), "{at} is seen whole");
        assert_eq!(r.kinds(&shot, at), 1, "{at}: what the person reads is in the picture for an agent");
        if visible(&print_at) {
            assert!(r.kinds(&shot, &print_at) > 2, "the row of the certificate beside it has its letters (the picture shows the window)");
        }
        let said = tree["elements"].as_array().unwrap().iter().find(|e| e["path"] == at.as_str()).cloned().unwrap_or_default();
        assert!(
            said["secret"] == true && said["value"].as_str().is_some_and(|v| v.contains("••••")),
            "the tree says that it is masked: {said}"
        );
    }
}

/// The token of the endpoint of agents over HTTP, which the panel of agents shows to be copied, is the person's to give, as a code is.
struct Endpoint;
const TOKEN: &str = "0123456789abcdef0123456789abcdef";
impl pn_views::agent::Service for Endpoint {
    fn clients(&self) -> Vec<(String, String)> {
        vec![]
    }
    fn address(&self) -> Option<String> {
        Some("stdio".into())
    }
    fn http(&self) -> Option<(String, String)> {
        Some(("http://127.0.0.1:9/mcp".into(), TOKEN.into()))
    }
    fn set(&self, _: bool, _: Option<u16>) -> std::result::Result<(), String> {
        Ok(())
    }
}
#[test]
fn an_agent_reads_no_token_in_the_window() {
    let mut r = Rig::new();
    r.sh.s.agent.set_service(Some(Arc::new(Endpoint)));
    r.sh.s.prefs.agent = true;
    pn_views::agent::show(&mut r.sh.s);
    r.settle();
    let at = |r: &Rig, end: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(end) && !n.visible.is_empty()).map(|n| n.path.clone());
    // the section How to connect, and in it HTTP
    if at(&r, "agent.how/http").is_none() {
        let head =
            r.h.tree()
                .nodes
                .iter()
                .find(|n| n.label == "Connect an agent" || n.path.ends_with("agent.connect"))
                .map(|n| n.path.clone())
                .unwrap_or_else(|| panic!("no section to connect: {}", r.h.dump()));
        let Rig { sh, h, .. } = &mut r;
        h.run(&format!("click {head}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        r.settle();
    }
    let http = at(&r, "agent.how/http").unwrap_or_else(|| panic!("no choice HTTP: {}", r.h.dump()));
    let Rig { sh, h, .. } = &mut r;
    h.run(&format!("click {http}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    r.settle();
    assert!(r.h.tree().nodes.iter().any(|n| n.value.contains(TOKEN) && !n.visible.is_empty()), "the person sees the token: {}", r.h.dump());
    let tree = r.call("agent:claude", "ui_snapshot", json!({"kind": "tree"})).unwrap().json.to_string();
    assert!(!tree.contains(TOKEN) && tree.contains("127.0.0.1:9"), "an agent reads the token in the window");
}
