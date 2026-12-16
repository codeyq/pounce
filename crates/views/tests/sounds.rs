//! The Sounds panel (aud-sound-library): a sound is heard when it is pressed, its waveform is the sound, and a press on it plays from there.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Role, Ui};
use pn_views::Session;
use pn_views::browser::{Browser, ShowTab, View};
use serde_json::json;
use std::path::PathBuf;

const W: f32 = 520.0;
const H: f32 = 600.0;
struct Rig {
    s: Session,
    b: Browser,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
    _one: std::sync::MutexGuard<'static, ()>,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn step(s: &mut Session, b: &mut Browser, ui: &mut Ui) {
    if ui.cmds.get("media.import").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    b.ui(ui, s, rect(0.0, 0.0, W, H), View::All);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
/// Seconds of a level each: what is in the file.
const PARTS: [f32; 4] = [0.0, 0.9, 0.3, 0.0];
impl Rig {
    fn new() -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        // (there is one library in a process, so one test of it at a time)
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("pn-sounds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wav = |name: &str, parts: &[f32]| {
            let x: Vec<f32> = (0..48000 * parts.len()).flat_map(|i| [(i as f32 * 0.05).sin() * parts[i / 48000]; 2]).collect();
            pn_audio::offline::write_wav(&dir.join(name), 48000, 2, 16, &x).unwrap();
        };
        wav("door slam.wav", &PARTS);
        wav("rain.wav", &[0.2; 3]);
        let app = App::new(Engine::with(Document::new(Project::default())));
        app.engine.sound.set_silent();
        // (the library in memory is that of the test before this one: its folders, that of the sounds of Pounce in its home among them, went with it)
        for r in &pn_engine::sounds::library().roots {
            pn_engine::sounds::forget(r).unwrap();
        }
        app.call(&Ctx::none(), "sound_library", json!({"op": "index", "paths": [dir]})).unwrap();
        let mut r = Rig { s: Session::new(app), b: Browser::default(), h: Headless::new(W, H, 2.0), dir, _home, _one: one };
        r.frames(6);
        {
            let Rig { s, b, h, .. } = &mut r;
            h.step(1.0 / 60.0, &mut |ui| {
                ui.post(ShowTab("sounds"));
                step(s, b, ui)
            });
        }
        r.frames(4);
        r
    }
    fn frames(&mut self, n: usize) {
        let Rig { s, b, h, .. } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui| step(s, b, ui));
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { s, b, h, .. } = self;
        h.run(script, &mut |ui| step(s, b, ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.frames(3);
    }
    /// The row of a sound.
    fn row(&self, name: &str) -> Vec2 {
        let d = self.h.tree().nodes.iter().find(|n| n.path.contains("sounds/rows") && n.label.contains(name) && n.rect.h < 60.0);
        d.unwrap_or_else(|| panic!("no {name}\n{}", self.h.dump())).rect.center()
    }
    fn press(&mut self, p: Vec2) {
        self.run(&format!("mouse {0} {1}\nwait 0.05\ndown {0} {1}\nup {0} {1}", p.x, p.y));
    }
    fn wave(&self) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.role == Role::Slider && n.path.ends_with("/wave")).unwrap_or_else(|| panic!("no waveform\n{}", self.h.dump())).rect
    }
    /// What the source viewer plays: the file, and whether it does.
    fn heard(&self) -> Option<String> {
        let p = &self.s.app.engine.source;
        let m = p.program()?.project.media.values().next()?.path.clone();
        p.is_playing().then(|| PathBuf::from(m).file_name().unwrap().to_string_lossy().into_owned())
    }
    fn stop(&mut self) {
        self.s.app.call(&Ctx::none(), "sound_library", json!({"op": "stop"})).unwrap();
        self.frames(2);
    }
}
#[test]
fn a_sound_is_heard_from_where_its_waveform_is_pressed() {
    let mut r = Rig::new();
    assert_eq!(r.heard(), None);
    // a press on a sound plays it from its beginning
    let p = r.row("door slam");
    r.press(p);
    assert_eq!(r.heard().as_deref(), Some("door slam.wav"));
    assert!(r.s.app.engine.source.position() < Time::SECOND, "{}", r.s.app.engine.source.position().secs());
    r.stop();
    assert_eq!(r.heard(), None);
    // its waveform: as high as it is loud, where it is
    let ink = |r: &mut Rig| -> [f32; 4] {
        let w = r.wave();
        let px = r.h.pixels().unwrap();
        let n = (W * 2.0) as usize;
        let at = |x: f32, y: f32| { let i = (y as usize * n + x as usize) * 4; [px[i], px[i + 1], px[i + 2]] };
        // (the edge of the strip is its ground)
        let ground = at((w.x + 1.0) * 2.0, w.cy() * 2.0);
        std::array::from_fn(|k| {
            let x = (w.x + 4.0 + (w.w - 8.0) * (k as f32 + 0.5) / 4.0) * 2.0;
            let rows = ((w.y + 4.0) * 2.0) as usize..((w.b() - 4.0) * 2.0) as usize;
            let differ = rows.clone().filter(|y| (0..3).any(|c| at(x, *y as f32)[c].abs_diff(ground[c]) > 12)).count();
            differ as f32 / rows.len() as f32
        })
    };
    let t = std::time::Instant::now();
    let seen = loop {
        r.frames(3);
        let v = ink(&mut r);
        if v[1] > 0.6 || t.elapsed().as_secs() > 20 {
            break v;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    // the strip is a little higher than the sound is drawn
    assert!(seen[0] < 0.06 && seen[3] < 0.06 && (seen[1] - 0.85).abs() < 0.12 && (seen[2] / seen[1] - 1.0 / 3.0).abs() < 0.08, "{seen:?}");
    // a press on it plays from there, whatever is played, also while it plays
    let w = r.wave();
    for (part, from) in [(0.5, 2.0), (0.125, 0.5), (0.9, 3.6)] {
        r.press(vec2(w.x + 4.0 + (w.w - 8.0) * part, w.cy()));
        let at = r.s.app.engine.source.position().secs();
        assert_eq!(r.heard().as_deref(), Some("door slam.wav"), "{part}");
        assert!(at >= from - 0.03 && at < from + 1.0, "{part}: {at}");
    }
    r.stop();
    // where the pointer is, is said before it is pressed
    r.run(&format!("mouse {} {}\nwait 0.1", w.x + 4.0 + (w.w - 8.0) * 0.5, w.cy()));
    assert!(r.h.ui.hint().contains("2.0") && r.h.ui.hint().contains("plays from there"), "{}", r.h.ui.hint());
    // another sound: its own waveform, which is as long as it
    let p = r.row("rain");
    r.press(p);
    assert_eq!(r.heard().as_deref(), Some("rain.wav"));
    r.stop();
    r.press(vec2(w.x + 4.0 + (w.w - 8.0) * 0.5, w.cy()));
    let at = r.s.app.engine.source.position().secs();
    assert!(r.heard().as_deref() == Some("rain.wav") && at >= 1.47 && at < 1.95, "{at}");
    let t = std::time::Instant::now();
    let seen = loop {
        r.frames(3);
        let v = ink(&mut r);
        if v.iter().all(|x| (x - 0.19).abs() < 0.05) || t.elapsed().as_secs() > 20 {
            break v;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert!(seen.iter().all(|x| (x - 0.19).abs() < 0.05), "its own waveform: {seen:?}");
    r.stop();
    // sounds are not played when they are chosen, when it is switched off; opened, and on the waveform, they are
    r.run("click play");
    let p = r.row("door slam");
    r.press(p);
    assert_eq!(r.heard(), None);
    let path = r.h.tree().nodes.iter().find(|n| n.path.contains("sounds/rows") && n.label.contains("door slam") && n.rect.h < 60.0).unwrap().path.clone();
    r.run(&format!("dblclick {path}"));
    assert_eq!(r.heard().as_deref(), Some("door slam.wav"), "opened");
    r.stop();
    r.press(vec2(w.x + 4.0 + (w.w - 8.0) * 0.25, w.cy()));
    assert_eq!(r.heard().as_deref(), Some("door slam.wav"));
    r.stop();
}
/// "Again" looks through every folder there is: what came into one meanwhile is in the list.
#[test]
fn every_folder_is_looked_through_again() {
    let mut r = Rig::new();
    let there = |r: &Rig, n: &str| r.h.tree().nodes.iter().any(|x| x.path.contains("sounds/rows") && x.label.contains(n));
    assert!(there(&r, "rain") && !there(&r, "thunder"));
    pn_audio::offline::write_wav(&r.dir.join("thunder.wav"), 48000, 2, 16, &vec![0.1; 96000]).unwrap();
    let again = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/again")).unwrap_or_else(|| panic!("{}", r.h.dump())).rect.center();
    r.press(again);
    let t = std::time::Instant::now();
    while !there(&r, "thunder") {
        assert!(t.elapsed().as_secs() < 20, "{:?}\n{}", r.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>(), r.h.dump());
        r.frames(3);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(there(&r, "rain"));
}
