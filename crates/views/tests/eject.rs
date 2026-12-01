//! Eject in the interface (P11): a button beside every volume that can go, the menu of the volume, the palette; by `media_release`. What stays is said
//! with the reason, in both languages. The volumes are those of the test.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::disks::Disks;
use pn_engine::files::{Volume, VolumeKind};
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::Obj;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

struct Fake {
    vols: parking_lot::Mutex<Vec<Volume>>,
    asked: parking_lot::Mutex<Vec<String>>,
    says: parking_lot::Mutex<Option<String>>,
}
impl Disks for Fake {
    fn volumes(&self) -> Vec<Volume> {
        self.vols.lock().clone()
    }
    fn unmount(&self, v: &Volume) -> Result<(bool, String)> {
        self.asked.lock().push(v.name.clone());
        if let Some(s) = self.says.lock().clone() {
            return Ok((false, s));
        }
        self.vols.lock().retain(|x| x.path != v.path);
        Ok((true, String::new()))
    }
}
fn wav(seconds: usize) -> Vec<u8> {
    let data = vec![0u8; 96000 * seconds];
    let mut w = b"RIFF".to_vec();
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1, 0, 1, 0]);
    w.extend(48000u32.to_le_bytes());
    w.extend(96000u32.to_le_bytes());
    w.extend([2, 0, 16, 0]);
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    w
}
struct T {
    sh: Shell,
    hl: Headless,
    fake: Arc<Fake>,
    dir: PathBuf,
    _home: Home,
}
impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl T {
    fn new(name: &str, lang: Lang) -> T {
        let home = Home::new();
        pn_ui::i18n::set_thread_lang(Some(lang));
        let dir = std::env::temp_dir().join(format!("pounce-eject-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["CARD/DCIM", "WORK", "INNER"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let dir = dir.canonicalize().unwrap();
        for n in ["a", "b", "c"] {
            std::fs::write(dir.join(format!("CARD/DCIM/{n}.wav")), wav(20)).unwrap();
        }
        let vol = |n: &str, kind, card| Volume { path: dir.join(n).to_string_lossy().into_owned(), name: n.into(), kind, total: 1 << 30, free: 1 << 29, read_only: false, fs: "exfat".into(), card };
        let card = pn_engine::files::card_of(&dir.join("CARD"));
        let vols = vec![vol("INNER", VolumeKind::Internal, None), vol("CARD", VolumeKind::External, card), vol("WORK", VolumeKind::Network, None)];
        let fake = Arc::new(Fake { vols: vols.into(), asked: Default::default(), says: Default::default() });
        let app = App::new(Engine::with(Document::new(Project::default())));
        app.engine.files.set_disks(fake.clone());
        app.engine.sound.set_silent();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Media;
        let mut hl = Headless::new(1728.0, 1117.0, 1.0);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, fake, dir, _home: home };
        t.until("the volumes", |t| t.node("WORK").is_some());
        t
    }
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    /// Until it happens; the limit only ends a test that hangs, whatever else the Mac does.
    fn until(&mut self, what: &str, f: impl Fn(&T) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(180), "{what} did not happen; said: {:?}\n{}", self.said(), self.hl.dump());
            self.frames(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn go(&mut self, script: &str) {
        let T { sh, hl, .. } = self;
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", hl.dump()));
    }
    fn at(&self, n: &str) -> String {
        self.dir.join(n).to_string_lossy().into_owned()
    }
    /// Row of a volume in the places.
    fn node(&self, n: &str) -> Option<(String, Rect)> {
        self.hl.tree().nodes.iter().find(|x| x.path.ends_with(&format!("{}/row", self.at(n).replace('/', "∕"))) || x.path.contains("places/") && x.path.ends_with("/row") && (x.label == n || x.label.starts_with(&format!("{n} ")))).map(|x| (x.path.clone(), x.rect))
    }
    /// The button beside a volume: (path, name, where, reason it is unavailable).
    fn button(&self, n: &str) -> Option<(String, String, Rect)> {
        let row = self.node(n)?.1;
        self.hl.tree().nodes.iter().find(|x| x.path.ends_with("/eject") && row.contains(x.rect.center())).map(|x| (x.path.clone(), x.label.clone(), x.rect))
    }
    /// The answers about the volumes; what else is said meanwhile is no answer.
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).filter(|t| ["CARD ", "WORK "].iter().any(|v| t.starts_with(v))).collect()
    }
    fn press(&mut self, n: &str) {
        let r = self.button(n).unwrap_or_else(|| panic!("no button beside {n}\n{}", self.hl.dump())).2.center();
        self.hl.mouse_move(r.x, r.y);
        self.frames(2);
        self.hl.mouse_down(r.x, r.y);
        self.frames(1);
        self.hl.mouse_up(r.x, r.y);
        self.frames(2);
    }
    fn asked(&self) -> usize {
        self.fake.asked.lock().len()
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    fn wait_said(&mut self, n: usize) -> String {
        self.until("an answer", |t| t.said().len() >= n);
        self.said().last().cloned().unwrap()
    }
}
#[test]
fn a_card_goes_out_by_its_button() {
    for (lang, name, done) in [(Lang::En, "Eject CARD", "CARD is ejected: it can be taken out"), (Lang::Zh, "推出 CARD", "CARD 已推出，可以取下")] {
        let mut t = T::new(&format!("button-{lang:?}"), lang);
        let b = t.button("CARD").expect("a button beside the card");
        assert_eq!(b.1, name);
        assert!(b.2.w >= 22.0 && b.2.h >= 22.0, "{:?}", b.2);
        assert!(t.button("WORK").is_some() && t.button("INNER").is_none(), "an internal disk has none: {}", t.hl.dump());
        // the folder that is shown and the selection are on the card
        t.sh.s.media.folder = t.dir.join("CARD/DCIM");
        t.sh.s.sel.replace(Obj::File(t.at("CARD").as_str().into()));
        t.frames(3);
        t.press("CARD");
        let said = t.wait_said(1);
        assert_eq!(said, done);
        assert_eq!(*t.fake.asked.lock(), ["CARD"]);
        t.until("the card is gone from the places", |t| t.node("CARD").is_none());
        // nothing points to what is not there any more
        assert!(t.sh.s.media.folder.as_os_str().is_empty(), "{:?}", t.sh.s.media.folder);
        assert!(t.sh.s.sel.is_empty());
        if let Some(d) = std::env::var_os("POUNCE_SHOTS") {
            t.hl.save_png(PathBuf::from(d).join(format!("ejected-{lang:?}.png"))).unwrap();
        }
    }
}
/// What plays from it, and what is copied, keep it; the reason is said and nothing is asked of the system.
#[test]
fn what_stays_is_said_with_the_reason() {
    for lang in [Lang::En, Lang::Zh] {
        let zh = lang == Lang::Zh;
        let mut t = T::new(&format!("stays-{lang:?}"), lang);
        t.call("media_import", json!({"paths": [t.at("CARD")]}));
        let media = *t.sh.s.app.engine.doc.snapshot().media.keys().next().unwrap();
        t.call("timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
        t.frames(3);
        t.sh.s.app.engine.playback.set_loop(true);
        t.sh.s.app.engine.playback.play(1.0);
        t.press("CARD");
        let said = t.wait_said(1);
        assert!(said.starts_with(if zh { "CARD 未推出：" } else { "CARD was not ejected: " }), "{said}");
        assert!(said.contains(if zh { "正在播放" } else { "the viewer plays it" }) && said.contains(if zh { "暂停" } else { "pause" }), "{said}");
        assert_eq!(t.asked(), 0);
        t.sh.s.app.engine.playback.pause();
        // what has its turn just now ends first (a sound that is prepared: `release_sound` and `eject_sound` are about that)
        let card = t.at("CARD");
        t.until("nothing reads the card", |t| t.call("media_release", json!({"volume": card}))["ok"] == true);
        // the system has the last word
        *t.fake.says.lock() = Some("dissented by PID 77 (Finder)".into());
        t.press("CARD");
        let said = t.wait_said(2);
        assert!(said.contains("Finder") && said.contains("macOS"), "{said}");
        *t.fake.says.lock() = None;
        assert!(t.node("CARD").is_some());
        // a copy from the card, held in its second file
        let (go, at) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let h = std::thread::spawn({
            let (app, go, at, from, to) = (t.sh.s.app.clone(), go.clone(), at.clone(), t.at("CARD"), t.at("WORK"));
            move || {
                let progress = |_: f64, note: &str| {
                    if note.contains("b.wav") {
                        at.store(true, SeqCst);
                        while !go.load(SeqCst) {
                            std::thread::sleep(Duration::from_millis(2));
                        }
                    }
                };
                app.call(&Ctx { progress: &progress, ..Ctx::none() }, "media_ingest", json!({"paths": [from], "to": to})).map(drop)
            }
        });
        t.until("the copy", |_| at.load(SeqCst));
        let before = t.asked();
        t.press("CARD");
        let a = t.wait_said(3);
        t.press("WORK");
        let b = t.wait_said(4);
        go.store(true, SeqCst);
        h.join().unwrap().unwrap();
        for (said, name, way) in [(a, "CARD", if zh { "正在从中拷贝" } else { "being copied from it" }), (b, "WORK", if zh { "正在向其拷贝" } else { "being copied to it" })] {
            assert!(said.contains(name) && said.contains(way) && said.contains(if zh { "1/3" } else { "1 of 3" }), "{said}");
        }
        assert_eq!(t.asked(), before, "not asked while it copies");
        // and then it goes
        t.press("CARD");
        let said = t.wait_said(5);
        assert!(said.contains(if zh { "已推出" } else { "is ejected" }), "{said}");
        t.until("the card is gone from the places", |t| t.node("CARD").is_none());
        // where the project is stays
        t.call("project", json!({"op": "save_as", "path": t.at("WORK/film.pounce")}));
        t.press("WORK");
        let said = t.wait_said(6);
        assert!(said.contains(if zh { "项目文件在上面" } else { "the project is on it" }), "{said}");
        // every sentence is of one language
        for x in t.said() {
            let han = x.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
            assert_eq!(han, zh, "{x}");
        }
    }
}
/// The menu of the volume and the palette do the same; a folder and an internal disk say why not.
#[test]
fn the_menu_and_the_palette() {
    for (lang, word) in [(Lang::En, "Eject"), (Lang::Zh, "推出")] {
        let mut t = T::new(&format!("menu-{lang:?}"), lang);
        let menu = |t: &mut T, n: &str| {
            let row = t.node(n).unwrap().0;
            t.go(&format!("rclick {row}"));
            t.frames(6);
            t.hl.tree().nodes.iter().find(|x| x.path.ends_with("/eject") && x.role == pn_ui::prelude::Role::MenuItem).map(|x| (x.path.clone(), x.label.clone(), x.reason.clone()))
        };
        let m = menu(&mut t, "INNER").unwrap_or_else(|| panic!("{}", t.hl.dump()));
        assert!(m.1 == word && !m.2.is_empty(), "{m:?}");
        assert_eq!(m.2.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)), lang == Lang::Zh, "{m:?}");
        t.go("key escape");
        t.frames(3);
        let m = menu(&mut t, "CARD").unwrap_or_else(|| panic!("{}", t.hl.dump()));
        assert!(m.1 == word && m.2.is_empty(), "{m:?}");
        t.go(&format!("click {}", m.0));
        t.wait_said(1);
        assert_eq!(*t.fake.asked.lock(), ["CARD"]);
        // as a command: no key, found by its word, for the volume that is selected or shown
        let c = t.hl.ui.cmds.get("media.eject").expect("the command");
        assert!((c.en, c.zh) == ("Eject", "推出"));
        assert!(t.hl.ui.cmds.shortcuts("media.eject").is_empty(), "no key");
        t.sh.s.sel.clear();
        t.sh.s.media.folder = t.dir.clone();
        t.frames(3);
        assert!(t.hl.ui.cmds.reason("media.eject").is_some(), "no volume is selected");
        t.sh.s.sel.replace(Obj::File(t.at("INNER").as_str().into()));
        t.frames(3);
        assert!(t.hl.ui.cmds.reason("media.eject").is_some(), "an internal disk");
        t.sh.s.sel.clear();
        t.sh.s.media.folder = t.dir.join("WORK");
        t.frames(3);
        assert_eq!(t.hl.ui.cmds.reason("media.eject"), None, "the folder that is shown is on it");
        t.go("command media.eject");
        t.wait_said(2);
        assert_eq!(*t.fake.asked.lock(), ["CARD", "WORK"]);
    }
}
/// A long name, the free space and the button of a volume have room of their own.
#[test]
fn the_row_of_a_volume_has_room_for_all() {
    let mut t = T::new("row", Lang::En);
    for v in t.fake.vols.lock().iter_mut() {
        v.name = format!("{} a volume with a name that does not fit 很长的卷名称", v.name);
    }
    let all = t.fake.vols.lock().clone();
    t.sh.s.app.engine.files.set_disks(Arc::new(Fake { vols: all.into(), asked: Default::default(), says: Default::default() }));
    t.until("the long names", |t| t.hl.tree().nodes.iter().any(|n| n.label.starts_with("CARD a volume")));
    for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
        for scale in [1.0, 2.0] {
            for lang in [Lang::En, Lang::Zh] {
                pn_ui::i18n::set_thread_lang(Some(lang));
                t.hl.resize(w, h, scale);
                t.frames(4);
                let at = format!("{w} {scale}x {lang:?}");
                let drawn = {
                    let T { sh, hl, .. } = &mut t;
                    hl.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui))
                };
                let nodes = t.hl.tree().nodes.clone();
                let buttons: Vec<Rect> = nodes.iter().filter(|n| n.path.ends_with("/eject")).map(|n| n.rect).collect();
                assert_eq!(buttons.len(), 2, "{at}");
                for b in buttons {
                    let row = nodes.iter().find(|n| n.path.ends_with("/row") && n.rect.contains(b.center())).unwrap().rect;
                    assert!(b.r() <= row.r() + 0.5 && b.w >= 22.0, "{at}: {b:?} in {row:?}");
                    let mut here: Vec<_> = drawn.iter().filter(|d| row.contains(d.visible.center()) && d.visible.w > 1.0).collect();
                    here.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
                    assert!(here[0].text.chars().count() > 8, "{at}: the name: {here:?}");
                    for (x, next) in here.iter().zip(here.iter().skip(1).map(|d| d.rect.x).chain([b.x + 4.0])) {
                        assert!(x.rect.r() <= next + 0.5 && x.visible.w >= x.rect.w - 0.5, "{at}: {here:?} {b:?}");
                    }
                    // the free space is beside it where there is room
                    assert!(here.len() == 2 || w < 1700.0, "{at}: {here:?}");
                }
                if let (Some(d), true) = (std::env::var_os("POUNCE_SHOTS"), scale == 2.0 && w < 1300.0) {
                    t.hl.save_png(PathBuf::from(d).join(format!("volumes-{lang:?}.png"))).unwrap();
                }
            }
        }
    }
}
