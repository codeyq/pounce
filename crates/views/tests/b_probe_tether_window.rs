//! photo-tether in the window: the person connects a camera on the Photo page, sets it, sees through it, focuses and takes a photo, which comes into the album; an agent's hand does none of
//! what is the person's. The camera stands in for one (`Simulated`); none of this Mac is opened or looked for.
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::tether::simulated::Simulated;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Node, Ui};
use pn_views::{Page, Shell};
use serde_json::json;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    c: Simulated,
    _home: pn_base::Home,
}
impl Rig {
    fn new(lang: Lang, c: Simulated) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-probe-tether-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        app.call(&Ctx::none(), "project", json!({"op": "new", "path": dir.canonicalize().unwrap().join("film.pounce")})).unwrap();
        app.engine.tether.stand_in(c.clone());
        app.engine.sound.set_silent();
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), c, _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
        r.sh.host.set_limit(Duration::from_secs(60));
        r.sh.s.page = Page::Photo;
        r.settle();
        r
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(40);
        while !f(self) {
            assert!(Instant::now() < end, "never happened: {what}: {:?} {:?} {:?} {}", self.photos(), self.sh.s.app.engine.tether.status(), self.toasts(), self.h.dump());
            self.settle();
        }
    }
    fn at(&self, end: &str) -> Option<Node> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).cloned()
    }
    #[track_caller]
    fn press(&mut self, end: &str) {
        let p = self.at(end).unwrap_or_else(|| panic!("no {end}: {}", self.h.dump())).path;
        self.run(&format!("click {p}"))
    }
    /// What is in the album of the camera. (The Photo page makes one of all photos by itself where there was none.)
    fn photos(&self) -> Vec<String> {
        self.sh.s.app.project().sequences.values().filter(|s| s.album && s.name == "Tethered").flat_map(|s| s.video[0].clips.iter().map(|c| c.name.clone())).collect()
    }
    /// An agent presses something in the window.
    fn agent_presses(&mut self, end: &str) -> String {
        let path = self.at(end).unwrap_or_else(|| panic!("no {end}")).path;
        self.sh.s.prefs.agent = true;
        self.sh.s.prefs.agent_rights = 1;
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = sys::spawn("test.agent", sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, "ui_control", json!({"op": "act", "path": path, "gesture": "click"})).map(|o| o.json.to_string()).unwrap_or_else(|e| format!("{e:#}")));
        });
        let end = Instant::now() + Duration::from_secs(40);
        while !call.is_finished() {
            assert!(Instant::now() < end, "no answer");
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(2));
        }
        call.join().unwrap();
        (0..10).for_each(|_| self.settle());
        answer.recv().unwrap()
    }
    fn toasts(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.sh.s.app.engine.tether.end();
        self.sh.s.app.engine.watched.end(None);
    }
}
#[test]
fn the_person_uses_a_camera_on_the_photo_page() {
    for (lang, live, shown) in [(Lang::En, "Live view", "1/60"), (Lang::Zh, "实时取景", "1/60")] {
        let mut r = Rig::new(lang, Simulated::sony());
        // it is off: it says where it is switched on, and opens nothing
        r.run("command photo.tether");
        assert!(!r.toasts().is_empty() && r.c.0.lock().asked.is_empty(), "{:?}", r.toasts());
        r.sh.s.app.doors.set(&[Door::Capture]);
        r.run("command photo.tether");
        assert!(r.c.0.lock().asked.is_empty(), "what is asked first opens nothing");
        let f = r.at("tether/name").unwrap().path;
        r.run(&format!("click {f}\ntype Anna_{{counter:3}}\nkey return"));
        r.press("tether/tether.connect");
        r.until("it is connected", |r| r.at("tether/camera").is_some_and(|n| n.label.contains("ILCE-7RM5") && n.label.contains("64")));
        assert!(r.h.ui.cmds.is_on("photo.tether"));
        // a setting
        r.press("tether/shutter");
        let item = r.h.tree().nodes.iter().find(|n| n.label == shown && n.path != r.at("tether/shutter").unwrap().path).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {shown}: {}", r.h.dump()));
        r.run(&format!("click {item}"));
        r.until("the camera has it", |r| r.c.value(0xD20D) == Some(1 << 16 | 60));
        // one that the camera has in its own hands says so
        assert!(!r.at("tether/program").unwrap().reason.is_empty());
        // what it sees
        assert_eq!(r.at("tether/tether.live").unwrap().label, live);
        r.press("tether/tether.live");
        r.until("it is in the viewer", |r| r.at("viewer/tethered").is_some_and(|n| n.value.contains("160")));
        let grey = (pn_color::Transfer::Srgb.encode(r.c.0.lock().light()) * 255.0).round() as i32;
        let at = r.at("viewer/tethered").unwrap().rect;
        let px = { let w = r.h.pixel_size().0 as usize; let p = r.h.pixels().unwrap(); p[((at.cy() as usize) * w + at.cx() as usize) * 4 + 1] as i32 };
        assert!((px - grey).abs() <= 6, "{px}, {grey} is right");
        // its focus
        r.c.turned(0x500A, 1);
        r.press("tether/tether.far");
        r.until("it is farther", |r| r.c.0.lock().focus == 1);
        r.press("tether/tether.near");
        r.until("it is back", |r| r.c.0.lock().focus == 0);
        // its button
        r.press("tether/tether.shoot");
        r.until("the photo is in an album", |r| r.photos() == ["Anna_001.jpg"]);
        // the photo is seen when what the camera sees is not
        r.press("tether/tether.live");
        r.until("the photo", |r| r.at("viewer/tethered").is_none());
        r.press("tether/tether.end");
        r.until("it is let go", |r| r.sh.s.app.engine.tether.status().is_none() && !r.h.ui.cmds.is_on("photo.tether"));
        assert!(r.at("tether/camera").is_none());
    }
}
/// What a camera cannot do is said where it would be done.
#[test]
fn a_camera_of_the_standard_says_what_it_has_not() {
    let mut r = Rig::new(Lang::En, Simulated::standard());
    r.sh.s.app.doors.set(&[Door::Capture]);
    r.run("command photo.tether");
    r.press("tether/tether.connect");
    r.until("it is connected", |r| r.at("tether/camera").is_some());
    assert_eq!(r.at("tether/tether.live").unwrap().reason, "This camera does not show what it sees");
    r.press("tether/tether.shoot");
    r.until("the photo is there", |r| r.photos().len() == 1);
    // an agent's hand takes none, and does not let it go
    let n = |r: &Rig| r.c.0.lock().asked.iter().filter(|o| **o == 0x100E).count();
    let was = n(&r);
    let said = r.agent_presses("tether/tether.shoot");
    assert_eq!(n(&r), was, "{said}");
    let said = r.agent_presses("tether/tether.end");
    assert!(r.sh.s.app.engine.tether.status().is_some(), "{said}");
}
