//! Browser: bins, search, rename, drag, Trash, colour of cameras, library items, files without importing, ten thousand items.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::browser::{Browser, View, catalog::smart};
use pn_views::{Kind, Obj, Session};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

type Id = pn_base::Id;
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("pounce-browser-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn touch(&self, name: &str) -> String {
        let p = self.0.join(name);
        std::fs::write(&p, b"").unwrap();
        p.to_string_lossy().into_owned()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// (name, camera, space)
const ITEMS: [(&str, &str, &str); 8] = [
    ("DSC_0001", "NIKON Z f", "nlog"),
    ("DSC_0002", "NIKON Z f", "nlog"),
    ("C0001", "ILCE-7RM5", "slog3-sgamut3cine"),
    ("DJI_0001", "Mini 4 Pro", "dlogm"),
    ("DJI_0002", "Osmo Pocket 4", "dlog-dgamut"),
    ("IMG_0001", "iPhone 17 Pro", "applelog"),
    ("沙丘日出", "ILCE-7RM5", "slog3-sgamut3cine"),
    ("音乐", "", ""),
];
fn media(name: &str, camera: &str, space: &str, path: String) -> MediaItem {
    let mut m = MediaItem { name: name.into(), path, ..Default::default() };
    m.info.duration = Time::SECOND * 5;
    if space.is_empty() {
        m.info.audio.push(AudioStream { channels: 2, sample_rate: 48000, ..Default::default() });
    } else {
        m.info.video.push(VideoStream { width: 3840, height: 2160, rate: FrameRate::new(25, 1), frames: 125, codec: "prores_422_hq".into(), ..Default::default() });
        m.info.color_space = space.into();
        m.info.color_confidence = 0.9;
        m.info.meta.insert("camera.model".into(), camera.into());
    }
    m
}
struct Rig {
    s: Session,
    b: Browser,
    h: Headless,
    view: View,
    _dir: Dir,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn step(s: &mut Session, b: &mut Browser, view: View, ui: &mut Ui) {
    if ui.cmds.get("media.import").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    let r = ui.screen();
    b.ui(ui, s, r, view);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new(name: &str, view: View) -> Rig {
        Rig::with(name, view, |d, p| {
            for (n, c, sp) in ITEMS {
                let path = d.touch(&format!("{n}.mov"));
                p.add_media(media(n, c, sp, path));
            }
        })
    }
    fn with(name: &str, view: View, f: impl FnOnce(&Dir, &mut Project)) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let d = Dir::new(name);
        let mut p = Project::default();
        f(&d, &mut p);
        let mut r = Rig { s: Session::new(App::new(Engine::with(Document::new(p)))), b: Browser::default(), h: Headless::new(1200.0, 700.0, 1.0), view, _dir: d, _home };
        // the disk is asked in the background which files are there
        for _ in 0..40 {
            r.idle();
            std::thread::sleep(Duration::from_millis(3));
        }
        r
    }
    fn idle(&mut self) {
        let Rig { s, b, h, view, .. } = self;
        h.step(1.0 / 60.0, &mut |ui| step(s, b, *view, ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { s, b, h, view, .. } = self;
        if let Err(e) = h.run(script, &mut |ui| step(s, b, *view, ui)) {
            panic!("{script}: {e:#}\n{}", h.dump());
        }
        h.settle(0.5, &mut |ui| step(s, b, *view, ui));
    }
    /// Until something is true.
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        for _ in 0..600 {
            if f(self) {
                return;
            }
            self.idle();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what} did not happen\n{}", self.h.dump());
    }
    fn p(&self) -> ProjectRef {
        self.s.app.engine.doc.snapshot()
    }
    fn by_name(&self, n: &str) -> Arc<MediaItem> {
        self.p().media.values().find(|m| m.name == n).cloned().unwrap_or_else(|| panic!("no {n}"))
    }
    fn names(&self) -> Vec<String> {
        self.b.pool_list().iter().map(|o| self.s.name(o)).collect()
    }
    /// Path of the card of an item.
    fn card(&self, n: &str) -> String {
        assert!(self.names().iter().any(|x| x == n), "{n} is not shown: {:?}", self.names());
        n.to_string()
    }
}
#[test]
fn search_finds_by_any_word() {
    let mut r = Rig::new("search", View::Pool);
    assert_eq!(r.names().len(), 8);
    for (q, n) in [("zf", 2), ("cam:nikon", 2), ("space:slog3", 2), ("shaqiu", 1), ("sqrc", 1), ("日出", 1), ("N-Log", 2), ("zzzz", 0), ("kind:audio", 1)] {
        r.run(&format!("set pool/tools/search {q}"));
        assert_eq!(r.names().len(), n, "{q}: {:?}", r.names());
    }
    r.run("set pool/tools/search x\nclick pool/tools/search\nkey cmd+a\nkey backspace");
    assert_eq!(r.names().len(), 8);
}
#[test]
fn bins_by_hand() {
    let mut r = Rig::new("bins", View::Pool);
    // a new bin is named at once
    r.run("command bin.new");
    r.run("type Day 01");
    r.run("key enter");
    let bin = r.p().bins.iter().find(|b| b.name.ends_with("Day 01")).map(|b| b.id);
    let bin = bin.unwrap_or_else(|| panic!("{:?}\n{}", r.p().bins, r.h.dump()));
    // two items are dragged into it
    let (a, c) = (r.card("DSC_0001"), r.card("DSC_0002"));
    r.run(&format!("click {a}\nmods shift\nclick {c}\nmods"));
    assert_eq!(r.s.ids(Kind::Media).len(), 2);
    r.run(&format!("dragto {a} -> bins/rows/1/row"));
    assert!(r.p().media.values().filter(|m| m.bin == bin).count() == 2, "{:?}", r.p().media.values().map(|m| (m.name.clone(), m.bin)).collect::<Vec<_>>());
    // one step of the history
    r.s.app.engine.doc.undo();
    assert!(r.p().media.values().all(|m| m.bin == 0));
    r.s.app.engine.doc.redo();
    // the bin opens, the smart bins count
    r.run("click bins/rows/1/row");
    let mut v = r.names();
    v.sort();
    assert_eq!(v, ["DSC_0001", "DSC_0002"]);
    assert_eq!(r.s.media.bin, bin);
    // off: out of searches, still there
    r.run("click bins/rows/1/row\nkey d");
    assert!(r.p().bins.iter().any(|b| b.id == bin && b.off));
    r.run("set pool/tools/search DSC");
    assert_eq!(r.names().len(), 0);
    r.run("key escape\nclick bins/rows/1/row\nkey d");
    assert!(r.p().bins.iter().all(|b| !b.off));
    // removed: into the Trash with what it holds
    r.run("click pool/tools/search\nkey cmd+a\nkey backspace\nkey escape");
    r.run("click bins/rows/1/row\nkey backspace");
    let t = r.p().bins.iter().find(|b| b.trash).map(|b| b.id).unwrap_or_else(|| panic!("no Trash: {:?} {:?} {:?}", r.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>(), r.h.ui.hint(), r.s.sel.to_vec()));
    assert!(r.p().bins.iter().any(|b| b.id == bin && b.parent == t), "{:?}", r.p().bins);
    assert_eq!(r.p().media.values().filter(|m| m.bin == bin).count(), 2);
    r.run("click bins/rows/0/row");
    assert_eq!(r.names().len(), 6);
    // and back from there
    r.s.app.engine.doc.undo();
    assert!(r.p().bins.iter().any(|b| b.id == bin && b.parent == 0));
    r.s.app.engine.doc.redo();
    r.idle();
    r.run("command media.import");
    pn_views::verbs::media::empty_trash(&mut r.s, &mut r.h.ui);
    assert_eq!((r.p().media.len(), r.p().bins.len()), (6, 1));
}
#[test]
fn smart_bins_count_their_matches() {
    let mut r = Rig::new("smart", View::Pool);
    r.s.app.call(&pn_commands::Ctx::none(), "media_set", serde_json::json!({"op": "bin_create", "name": "Nikon", "query": "cam:nikon"})).unwrap();
    r.until("the count", |r| r.h.dump().lines().any(|l| l.contains("\"Nikon\" = 2")));
    let id = r.p().media.values().find(|m| m.name == "DSC_0001").unwrap().id;
    r.s.app.call(&pn_commands::Ctx::none(), "media_set", serde_json::json!({"op": "trash", "ids": [format!("media:{id}")]})).unwrap();
    r.until("the new count", |r| r.h.dump().lines().any(|l| l.contains("\"Nikon\" = 1")));
    // the same numbers for the Inspector: it is told at the beginning of a frame, so a count that arrives during one is there in the next
    let b = r.p().bins.iter().find(|b| b.name == "Nikon").unwrap().id;
    r.until("the Inspector's count", |r| r.s.media.automatic.get(&b) == Some(&1));
    assert_eq!(r.s.media.automatic.get(&smart::ALL), Some(&7));
}
#[test]
fn manual_order_by_keys_and_by_hand() {
    let mut r = Rig::new("order", View::Pool);
    r.run("click pool/tools/browser.sort\nwait 0.3\nclick popup/manual");
    assert!(r.s.media.manual);
    assert_eq!(r.names()[..3], ["DSC_0001", "DSC_0002", "C0001"]);
    r.run("click grid/rows/0/0/DSC_0001\nkey ]\nkey ]");
    assert_eq!(r.names()[..3], ["DSC_0002", "C0001", "DSC_0001"]);
    r.run("key cmd+[");
    assert_eq!(r.names()[0], "DSC_0001");
    // dropped onto the right half of a card: after it
    let at = |r: &Rig, n: &str| r.h.tree().find(n).unwrap().rect;
    let (a, b) = (at(&r, "DSC_0001"), at(&r, "C0001"));
    r.run(&format!("drag DSC_0001 {} 0 10", b.r() - 20.0 - a.cx()));
    assert_eq!(r.names()[..3], ["DSC_0002", "C0001", "DSC_0001"]);
    // one step each
    r.s.app.engine.doc.undo();
    r.idle();
    assert_eq!(r.names()[0], "DSC_0001");
    // in another order the keys say why not
    r.run("click pool/tools/browser.sort\nwait 0.3\nclick popup/name\nclick C0001\nkey ]");
    assert!(!r.s.media.manual);
    assert_eq!(r.by_name("C0001").order, 0.0);
}
#[test]
fn looks_off_and_out_of_the_library() {
    let mut r = Rig::with("looks", View::All, |d, p| {
        p.add_media(media("A", "NIKON Z f", "nlog", d.touch("a.mov")));
    });
    let lib = pn_engine::looks::library_folder();
    assert!(lib.starts_with(r._home.path()), "never the real one");
    let name = format!("pounce test {}", std::process::id());
    std::fs::create_dir_all(&lib).unwrap();
    let file = lib.join(format!("{name}.cube"));
    std::fs::write(&file, "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
    r.run(&format!("click tabs/looks\nset looks/search {}", std::process::id()));
    r.until("the file", |r| r.h.dump().contains(&name));
    let row = r.h.dump().lines().find(|l| l.contains(&format!("\"{name}\""))).and_then(|l| l.split("  row ").next()).unwrap().to_string();
    r.run(&format!("click {row}\nkey d"));
    let o = Obj::Lut(file.to_string_lossy().as_ref().into());
    assert!(pn_views::browser::apply::off(&r.h.ui, &o));
    r.run("key r");
    assert!(!pn_views::browser::apply::off(&r.h.ui, &o));
    // what is known about it
    r.run("command object.why\nwait 0.3");
    assert!(r.h.dump().contains("Nothing says where this LUT comes from"), "{}", r.h.dump());
    r.run("key escape");
    r.run(&format!("click {row}\nkey backspace"));
    r.until("the file is gone from the library", |_| !file.exists());
    r.s.app.call(&pn_commands::Ctx::none(), "lut", serde_json::json!({"op": "restore", "paths": [file]})).unwrap();
    assert!(file.exists());
    std::fs::remove_file(&file).unwrap();
}
/// GT-3 for media, bins and timelines: every key does what the table says, or there is a reason.
#[test]
fn keys_of_media_and_bins() {
    let mut r = Rig::new("keys", View::Pool);
    let id = |r: &Rig, n: &str| r.p().media.values().find(|m| m.name == n).map(|m| m.id).unwrap_or(0);
    let pick = |r: &mut Rig, o: Obj| {
        r.s.sel.replace(o);
        r.s.held = true;
        r.idle();
    };
    let on = |r: &Rig, c: &str| r.h.ui.cmds.reason(c).is_none();
    // media: a copy in the open bin, attributes onto another one
    let first = id(&r, "DSC_0001");
    pick(&mut r, Obj::Media(first));
    assert!(!on(&r, "object.paste"), "nothing was copied yet");
    r.run("command object.copy");
    r.idle();
    assert!(on(&r, "object.paste") && on(&r, "object.pasteOnto"));
    r.run("command object.paste");
    let copy = id(&r, "DSC_0001 2");
    assert_eq!((r.p().media.len(), r.s.sel.to_vec()), (9, vec![Obj::Media(copy)]), "{:?} {:?}", r.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>(), r.h.ui.hint());
    pick(&mut r, Obj::Media(first));
    r.run("command media.rate\ncommand media.rate\ncommand object.copy");
    let other = id(&r, "C0001");
    pick(&mut r, Obj::Media(other));
    r.run("command object.pasteOnto");
    assert_eq!(r.p().media[&other].rating, 2);
    // a bin: off, copied with what it holds, beside it, its settings onto another, moved among its neighbours
    r.s.sel.clear();
    r.run("command bin.new");
    let a = r.p().bins[0].id;
    r.run("key escape");
    r.s.app.call(&pn_commands::Ctx::none(), "media_set", serde_json::json!({"op": "bin_move", "ids": [format!("media:{first}")], "bin": format!("bin:{a}")})).unwrap();
    pick(&mut r, Obj::Bin(a));
    r.run("command object.enable");
    assert!(r.p().bins[0].off);
    r.run("command object.duplicate");
    let bins = |r: &Rig| r.p().bins.clone();
    assert_eq!(bins(&r).len(), 2);
    let b = bins(&r)[1].clone();
    assert!(b.off && b.name != bins(&r)[0].name && r.s.sel.contains(&Obj::Bin(b.id)), "{b:?} {:?}", r.s.sel.to_vec());
    assert_eq!(r.p().media.values().filter(|m| m.bin == b.id).map(|m| m.name.clone()).collect::<Vec<_>>(), ["DSC_0001"]);
    pick(&mut r, Obj::Bin(a));
    r.run("command object.reset");
    assert!(!bins(&r)[0].off);
    r.run("command object.copy\ncommand object.paste");
    assert_eq!(bins(&r).len(), 3);
    pick(&mut r, Obj::Bin(a));
    r.run("command object.copy");
    pick(&mut r, Obj::Bin(b.id));
    r.run("command object.pasteOnto");
    assert!(!bins(&r)[1].off);
    let order = |r: &Rig| pn_engine::files::bins_in(&r.p(), 0, false).iter().map(|b| b.id).collect::<Vec<_>>();
    let was = order(&r);
    pick(&mut r, Obj::Bin(was[0]));
    r.run("command object.nudgeForward");
    assert_eq!(order(&r), [was[1], was[0], was[2]]);
    r.run("command object.nudgeForwardStepped");
    assert_eq!(order(&r), [was[1], was[2], was[0]]);
    // a bin that Pounce fills says so
    pick(&mut r, Obj::Bin(smart::ALL));
    let why = r.h.ui.cmds.reason("object.duplicate").unwrap_or("").to_string();
    assert!(why.contains("Pounce"), "{why}");
}
/// GT-3 for looks and presets.
#[test]
fn keys_of_looks_and_presets() {
    let mut r = Rig::with("library-keys", View::All, |d, p| {
        let m = p.add_media(media("A", "NIKON Z f", "nlog", d.touch("a.mov")));
        let c = Clip { id: p.new_id(), media: m, dur: Time::SECOND * 2, name: "c".into(), ..Default::default() };
        let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], target: true, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() });
    });
    let shelf = || pn_engine::library::shelf();
    let pick = |r: &mut Rig, o: Obj| {
        r.s.sel.replace(o);
        r.s.held = true;
        r.idle();
    };
    let own = |r: &Rig| match r.s.sel.lead.clone() {
        Some(Obj::Preset(k)) if k.starts_with("own:") => k.to_string(),
        o => panic!("{o:?}"),
    };
    // a preset of one's own: a copy, a name, values, applied, moved, removed, put back
    r.run("click tabs/effects\nset effects/search gaosi\nclick fx:gaussian_blur/row\ncommand object.duplicate");
    let a = own(&r);
    r.run("click effects/search\nkey cmd+a\nkey backspace\nkey escape");
    r.idle();
    assert!(r.h.dump().contains(&format!("{a}/row")), "{}", r.h.dump());
    r.run("command object.edit");
    r.idle();
    r.run("set name Dream");
    r.idle();
    assert_eq!(shelf().own(&a).unwrap().name, "Dream");
    let id = schemas::video_fx("gaussian_blur").unwrap().defs[0].id;
    r.s.app.set_clipboard(serde_json::json!({"pounce": "fx", "fx": [{"type": "gaussian_blur", "values": {id: 33.0}}]}));
    pick(&mut r, Obj::Preset(a.as_str().into()));
    r.run("command object.pasteOnto");
    assert_eq!(shelf().own(&a).unwrap().values[id].as_f64(), Some(33.0));
    r.run(&format!("dblclick {a}/row"));
    let c = r.p().active().unwrap().video[0].clips[0].clone();
    assert_eq!(c.fx[0].params.f(schemas::video_fx("gaussian_blur").unwrap(), 0, Time::ZERO), 33.0);
    // a copy has the name that is shown, whatever the command calls it
    r.s.app.call(&pn_commands::Ctx::none(), "library", serde_json::json!({"op": "set", "keys": ["fx:mosaic"], "name": "马赛克"})).unwrap();
    pick(&mut r, Obj::Preset("fx:mosaic".into()));
    r.run("command object.duplicate");
    let named = own(&r);
    assert_eq!(shelf().own(&named).unwrap().name, "马赛克");
    r.run("command object.remove");
    r.s.app.call(&pn_commands::Ctx::none(), "library", serde_json::json!({"op": "reset", "keys": ["fx:mosaic"]})).unwrap();
    // delivered ones stay, and say how to get one of your own
    pick(&mut r, Obj::Preset("fx:gaussian_blur".into()));
    r.run("command object.pasteOnto");
    r.run("command object.paste");
    let b = own(&r);
    assert_ne!(a, b);
    r.run("command object.nudgeBack");
    assert!(shelf().place(&b) < shelf().place(&a));
    r.run("command object.remove");
    assert!(shelf().own(&b).is_none());
    r.s.app.call(&pn_commands::Ctx::none(), "library", serde_json::json!({"op": "restore", "keys": [b]})).unwrap();
    assert!(shelf().own(&b).is_some());
    for k in [&a, &b] {
        pick(&mut r, Obj::Preset(k.as_str().into()));
        r.run("command object.remove");
    }
    // out of the favourites
    pick(&mut r, Obj::Preset("fx:sharpen".into()));
    pn_views::browser::apply::star(&mut r.h.ui, &Obj::Preset("fx:sharpen".into()));
    r.run("command object.remove");
    assert!(!pn_views::browser::apply::starred(&r.h.ui).contains(&"fx:sharpen".to_string()));
    // looks: a name, a copy as a file of the library, strength, order, out of the list and back
    let look = format!("builtin:{}", pn_color::looks::LOOKS[0].id);
    r.run("click tabs/looks");
    r.until("looks", |r| r.s.app.engine.looks.library_seen(&r.p()).is_some() && r.h.dump().contains(&look));
    pick(&mut r, Obj::Lut(look.as_str().into()));
    r.run("command object.edit");
    r.idle();
    r.run("set name Mine");
    r.idle();
    assert_eq!(shelf().name(&format!("lut:{look}")), Some("Mine"));
    r.run("command object.duplicate");
    let file = match r.s.sel.lead.clone() {
        Some(Obj::Lut(p)) => p.to_string(),
        o => panic!("{o:?}"),
    };
    assert!(std::path::Path::new(&file).starts_with(pn_engine::looks::library_folder()) && file.ends_with(".cube"));
    r.s.app.call(&pn_commands::Ctx::none(), "library", serde_json::json!({"op": "set", "keys": [format!("lut:{file}")], "mix": 0.3})).unwrap();
    r.run("command object.copy");
    pick(&mut r, Obj::Lut(look.as_str().into()));
    r.run("command object.pasteOnto");
    assert_eq!(shelf().mix(&look), 0.3);
    let clip = format!("clip:{}", c.id);
    r.run(&format!("dblclick {look}/row"));
    let _ = clip;
    let g = r.p().active().unwrap().video[0].clips[0].grade.clone().unwrap();
    assert_eq!((g.pipeline.look.as_str(), g.pipeline.look_mix), (look.as_str(), 0.3));
    // the order of the list that is shown
    let second = format!("builtin:{}", pn_color::looks::LOOKS[1].id);
    let y = |r: &Rig, p: &str| r.h.tree().find(&format!("{p}/row")).map_or(0.0, |n| n.rect.y);
    assert!(y(&r, &look) < y(&r, &second));
    pick(&mut r, Obj::Lut(look.as_str().into()));
    r.run("command object.nudgeForward");
    r.idle();
    r.idle();
    assert!(y(&r, &look) > y(&r, &second), "{}", r.h.dump());
    r.run("command object.reset");
    assert_eq!((shelf().mix(&look), shelf().name(&format!("lut:{look}"))), (1.0, None));
    r.run("command object.remove");
    r.until("the look is out of the list", |r| shelf().hidden(&format!("lut:{look}")) && !r.h.dump().contains(&format!("{look}/row")));
    r.s.app.call(&pn_commands::Ctx::none(), "library", serde_json::json!({"op": "restore", "keys": [format!("lut:{look}")]})).unwrap();
    r.s.app.call(&pn_commands::Ctx::none(), "library", serde_json::json!({"op": "reset", "keys": [format!("lut:{second}"), format!("lut:{look}"), format!("lut:{file}")]})).unwrap();
    std::fs::remove_file(&file).unwrap();
}
/// What dropping on a bin does is said in words, on the plate of what is dragged.
#[test]
fn a_drop_on_a_bin_is_said_before_it_happens() {
    let mut r = Rig::new("drop-words", View::Pool);
    r.run("command bin.new\nkey escape");
    let bin = r.p().bins[0].clone();
    r.idle();
    let at = |r: &Rig, p: &str| r.h.tree().find(p).unwrap_or_else(|| panic!("{p}\n{}", r.h.dump())).rect;
    let (a, b) = (at(&r, &r.card("DSC_0001")), at(&r, "bins/rows/1/row"));
    r.h.mouse_move(a.cx(), a.cy());
    r.idle();
    r.h.mouse_down(a.cx(), a.cy());
    r.idle();
    for k in 1..=6 {
        let f = k as f32 / 6.0;
        r.h.mouse_move(a.cx() + (b.cx() - a.cx()) * f, a.cy() + (b.cy() - a.cy()) * f);
        r.idle();
    }
    r.idle();
    let words = r.h.tree().nodes.iter().filter(|n| n.path.ends_with("drag.words")).map(|n| n.label.clone()).collect::<Vec<_>>();
    assert_eq!(words, [format!("Move 1 → {}", bin.name)], "{}", r.h.dump());
    if let Some(d) = std::env::var_os("POUNCE_SHOTS") {
        r.h.save_png(PathBuf::from(d).join("bin-drop.png")).unwrap();
    }
    r.h.mouse_up(b.cx(), b.cy());
    r.idle();
    r.idle();
    assert_eq!(r.by_name("DSC_0001").bin, bin.id);
}
/// An import brings folders as bins, selects all it brought, and the place is remembered; a path can be typed.
#[test]
fn folders_come_as_bins_and_everything_is_selected() {
    let mut r = Rig::with("folders", View::Files, |_, _| {});
    let d = r._dir.0.join("Trip");
    for n in ["Day 1/a.wav", "Day 1/b.wav", "Day 2/c.wav"] {
        let p = d.join(n);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, wav(1)).unwrap();
    }
    // nothing but the path field leads there
    r.run("command media.folder");
    r.idle();
    assert!(r.h.tree().find("path").is_some(), "{}", r.h.dump());
    r.run(&format!("set path {}", r._dir.0.display()));
    r.until("the folder", |r| r.s.media.folder == r._dir.0 && r.h.dump().contains("Trip"));
    r.run("command media.folder\nset path /nowhere/at/all");
    r.idle();
    assert_eq!(r.s.media.folder, r._dir.0, "what is not there is said, nothing changes");
    r.run("click Trip\ncommand media.import");
    r.until("the import", |r| r.p().media.len() == 3);
    r.until("the selection", |r| r.s.ids(Kind::Media).len() == 3);
    r.view = View::Pool;
    for _ in 0..4 {
        r.idle();
    }
    assert_eq!(r.s.ids(Kind::Media).len(), 3, "showing one of them leaves the others selected");
    let p = r.p();
    let place = |n: &str| {
        let m = p.media.values().find(|m| m.name == n).unwrap();
        let b = p.bins.iter().find(|b| b.id == m.bin).unwrap();
        (p.bins.iter().find(|x| x.id == b.parent).map(|x| x.name.clone()), b.name.clone())
    };
    assert_eq!(place("a.wav"), (Some("Trip".into()), "Day 1".into()));
    assert_eq!(place("c.wav"), (Some("Trip".into()), "Day 2".into()));
    // the place is there the next time
    r.view = View::Locations;
    r.idle();
    r.idle();
    assert!(r.h.dump().contains("Recent") && r.h.dump().contains("\"Trip\""), "{}", r.h.dump());
}
/// Filter and sort stand in the same order everywhere; names are whole, facts are whole.
#[test]
fn the_same_order_of_tools_and_whole_facts() {
    let mut r = Rig::new("tools", View::Pool);
    let x = |r: &Rig, p: &str| r.h.tree().find(p).unwrap_or_else(|| panic!("{p}\n{}", r.h.dump())).rect.x;
    let pool = (x(&r, "pool/tools/browser.filter"), x(&r, "pool/tools/browser.sort"));
    for n in r.h.tree().nodes.iter().filter(|n| n.path.ends_with("/facts")) {
        assert!(!n.label.is_empty() && !n.label.ends_with('·') && !n.label.contains('…'), "{}", n.label);
    }
    r.s.media.folder = r._dir.0.clone();
    r.view = View::Files;
    r.until("files", |r| r.h.tree().find("files/tools/browser.filter").is_some());
    let files = (x(&r, "files/tools/browser.filter"), x(&r, "files/tools/browser.sort"));
    assert!(pool.0 < pool.1 && files.0 < files.1, "{pool:?} {files:?}");
}
/// The cameras at the width they have on the Edit page: every choice can be read; automatic bins have a number and an address with a word.
#[test]
fn cameras_at_the_width_of_the_edit_page() {
    let mut r = Rig::new("narrow", View::All);
    r.h.resize(354.0, 600.0, 1.0);
    r.run("key escape");
    for _ in 0..3 {
        r.idle();
    }
    r.h.ui.post(pn_views::browser::pool::OpenBin(smart::CAMERAS));
    r.until("cameras", |r| r.h.dump().contains("/transform"));
    let t = r.h.tree();
    let v: Vec<_> = t.nodes.iter().filter(|n| n.path.contains("cameras/") && ["/transform", "/lut", "/look"].iter().any(|k| n.path.ends_with(k))).collect();
    assert!(v.len() >= 6, "{}", r.h.dump());
    for n in &v {
        assert!(n.rect.w >= 60.0, "{} is {} wide", n.path, n.rect.w);
    }
    if let Some(d) = std::env::var_os("POUNCE_SHOTS") {
        r.h.save_png(PathBuf::from(d).join("cameras-narrow.png")).unwrap();
    }
    assert_eq!(r.s.addr(&Obj::Bin(smart::OFFLINE)), "bin:offline");
    assert!(r.s.media.automatic[&smart::CAMERAS] > 0);
    // the address is understood by the commands, also that of a camera
    let key = pn_engine::looks::CameraKey { model: "NIKON Z f".into(), space: "nlog".into() };
    let a = r.s.addr(&Obj::Bin(pn_views::browser::catalog::camera_bin(&key)));
    let o = r.s.app.call(&pn_commands::Ctx::none(), "media_get", serde_json::json!({"bin": a})).unwrap().json;
    assert_eq!(o["total"], 2, "{a} {o}");
    let o = r.s.app.call(&pn_commands::Ctx::none(), "media_get", serde_json::json!({"bin": "bin:unused"})).unwrap().json;
    assert_eq!(o["total"], 8);
    // the same items as the window shows in it: not what has no picture, not what a person has set
    let mut p = (*r.s.app.engine.doc.snapshot()).clone();
    let ids: Vec<u64> = p.media.iter().filter(|m| m.1.info.has_video() && !m.1.info.is_still()).map(|m| *m.0).take(3).collect();
    for (id, sure) in ids.iter().zip([0.3, 0.6, 0.3]) {
        let m = std::sync::Arc::make_mut(p.media.get_mut(id).unwrap());
        m.info.color_confidence = sure;
    }
    std::sync::Arc::make_mut(p.media.get_mut(&ids[2]).unwrap()).color_space_override = "slog3".into();
    r.s.app.engine.doc.edit("sure", "", |x| { *x = p; Ok(()) }).unwrap();
    for _ in 0..3 {
        r.idle();
    }
    let o = r.s.app.call(&pn_commands::Ctx::none(), "media_get", serde_json::json!({"bin": "bin:unsure"})).unwrap().json;
    let said: Vec<&str> = o["items"].as_array().unwrap().iter().filter_map(|m| m["id"].as_str().or(m["media"].as_str())).collect();
    assert_eq!((o["total"].as_u64(), r.s.media.automatic[&smart::UNSURE], said), (Some(1), 1, vec![format!("media:{}", ids[0]).as_str()]), "{o}");
}
/// Little room: the names stay, the last ones stand in a menu, and the one that is shown is always there.
#[test]
fn tabs_with_little_room() {
    let mut r = Rig::new("narrow-tabs", View::All);
    r.h.resize(354.0, 600.0, 1.0);
    r.run("key escape");
    r.idle();
    let dump = r.h.dump();
    assert!(dump.contains("tabs/pool") && dump.contains("tabs/more") && !dump.contains("tabs/index"), "{dump}");
    r.run("click tabs/more");
    r.idle();
    r.run("click tabs/popup/looks");
    r.idle();
    assert!(r.h.tree().find("tabs/looks").is_some_and(|n| n.flags.has(pn_ui::prelude::Flags::SELECTED)), "{}", r.h.dump());
    r.h.resize(1200.0, 600.0, 1.0);
    r.run("key escape");
    r.idle();
    assert!(!r.h.dump().contains("tabs/more") && r.h.tree().find("tabs/index").is_some());
}
/// Several items: what differs is a dash, not the value of the first; the rating is five stars.
#[test]
fn several_items_in_the_inspector() {
    let mut r = Rig::new("several", View::Pool);
    let mut i = pn_views::inspector::Inspector::default();
    r.s.page = pn_views::session::Page::Media;
    let ids: Vec<Id> = ["DSC_0001", "C0001"].iter().map(|n| r.by_name(n).id).collect();
    r.s.sel.set(ids.iter().map(|i| Obj::Media(*i)));
    r.s.held = true;
    let mut frame = |r: &mut Rig, script: &str| {
        let Rig { s, h, .. } = r;
        let mut f = |ui: &mut Ui| {
            s.begin_frame();
            pn_views::verbs::update(s, ui);
            let a = ui.screen();
            i.ui(ui, s, a, pn_views::inspector::Width::Narrow);
            pn_views::verbs::dispatch(s, ui);
            s.end_frame();
        };
        h.run(script, &mut f).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        h.settle(0.5, &mut f);
    };
    frame(&mut r, "key escape");
    r.s.sel.set(ids.iter().map(|i| Obj::Media(*i)));
    frame(&mut r, "key f13");
    let name = r.h.tree().nodes.iter().find(|n| n.path.contains("name/value")).cloned();
    let name = name.unwrap_or_else(|| panic!("{}", r.h.dump()));
    assert!(name.flags.has(pn_ui::prelude::Flags::MIXED) && name.value != "DSC_0001", "{name:?}");
    frame(&mut r, "click rating/4");
    assert_eq!(ids.iter().map(|i| r.p().media[i].rating).collect::<Vec<_>>(), [4, 4]);
    frame(&mut r, "click rating/4");
    assert_eq!(ids.iter().map(|i| r.p().media[i].rating).collect::<Vec<_>>(), [0, 0]);
}
/// An amount that is dragged onto several clips reaches all of them, also when the first one is at its limit (48).
#[test]
fn a_mixed_number_is_scrubbed_past_the_limit_of_one() {
    let mut r = Rig::with("mixed", View::Pool, |d, p| {
        let m = p.add_media(media("A", "", "rec709", d.touch("a.mov")));
        let mut v = vec![];
        for (i, o) in [100.0, 40.0].into_iter().enumerate() {
            let mut c = Clip { id: p.new_id(), media: m, dur: Time::SECOND, start: Time::SECOND * i as i64, name: format!("c{i}"), ..Default::default() };
            c.video.set_json(schemas::clip_video(), "opacity", &serde_json::json!(o), None).unwrap();
            v.push(Arc::new(c));
        }
        let t = Track { id: p.new_id(), clips: v, target: true, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() });
    });
    let mut i = pn_views::inspector::Inspector::default();
    r.s.page = pn_views::session::Page::Edit;
    let clips: Vec<Id> = r.p().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    let opacity = |r: &Rig, i: usize| r.p().active().unwrap().video[0].clips[i].video.f(schemas::clip_video(), schemas::clip_video().defs.iter().position(|d| d.id == "opacity").unwrap(), Time::ZERO);
    assert_eq!((opacity(&r, 0), opacity(&r, 1)), (100.0, 40.0));
    let mut frame = |r: &mut Rig, script: &str| {
        let Rig { s, h, .. } = r;
        let mut f = |ui: &mut Ui| {
            s.begin_frame();
            pn_views::verbs::update(s, ui);
            let a = ui.screen();
            i.ui(ui, s, a, pn_views::inspector::Width::Narrow);
            pn_views::verbs::dispatch(s, ui);
            s.end_frame();
        };
        h.run(script, &mut f).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        h.settle(0.5, &mut f);
    };
    r.s.sel.set(clips.iter().map(|i| Obj::Clip(*i)));
    r.s.held = true;
    frame(&mut r, "key f13");
    r.s.sel.set(clips.iter().map(|i| Obj::Clip(*i)));
    frame(&mut r, "key f13");
    let path = r.h.tree().nodes.iter().find(|n| n.path.contains("opacity/") && n.path.ends_with("value")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    frame(&mut r, &format!("drag {path} 60 0 12"));
    assert_eq!(opacity(&r, 0), 100.0);
    assert!(opacity(&r, 1) > 45.0, "{}", opacity(&r, 1));
}
fn wav(seconds: usize) -> Vec<u8> {
    let data = vec![0u8; 96_000 * seconds];
    let mut w = vec![];
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&48000u32.to_le_bytes());
    w.extend_from_slice(&96000u32.to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data.len() as u32).to_le_bytes());
    w.extend_from_slice(&data);
    w
}
#[test]
fn a_camera_card_is_copied_verified_and_imported() {
    let mut r = Rig::with("card", View::Files, |_, _| {});
    let card = r._dir.0.join("CARD");
    let clips = card.join("PRIVATE/M4ROOT/CLIP");
    std::fs::create_dir_all(&clips).unwrap();
    std::fs::create_dir_all(card.join("DCIM/100MSDCF")).unwrap();
    for n in ["C0001.WAV", "C0002.WAV", "C0003.WAV"] {
        std::fs::write(clips.join(n), wav(2)).unwrap();
    }
    let to = r._dir.0.join("Disk");
    std::fs::create_dir_all(&to).unwrap();
    r.s.media.folder = card.clone();
    r.until("the card", |r| r.h.tree().find("camera-card").is_some());
    let n = r.h.tree().find("camera-card").unwrap().label.clone();
    assert!(n.contains("Sony XAVC") && n.contains('3'), "{n}");
    // the clips without their folders
    r.run("click C0001.WAV\nkey cmd+a");
    assert_eq!(r.s.sel.len(), 3);
    // the destination is asked once and kept
    r.h.platform().open_answers.push_back(vec![to.clone()]);
    r.run("click ingest/copy-to");
    r.idle();
    assert_eq!(r.s.media.copy_to, to);
    r.run("click ingest/media.ingest");
    r.until("the copies in the project", |r| r.p().media.len() == 3);
    r.until("the selection of what came in", |r| r.s.ids(Kind::Media).len() == 3);
    let p = r.p();
    assert!(p.media.values().all(|m| m.path.starts_with(to.to_string_lossy().as_ref())), "{:?}", p.media.values().map(|m| &m.path).collect::<Vec<_>>());
    // what was proven is said
    assert!(r.s.notices.iter().any(|n| n.text.contains("3 files copied") && n.text.contains("read back")), "{:?}", r.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>());
    // a list of checksums lies beside them
    let mhl = |d: &std::path::Path| walk(d).iter().any(|p| p.extension().is_some_and(|e| e == "mhl"));
    assert!(mhl(&to));
}
/// What lies on the disk is held against its checksum list from the window: the folder that is shown, or what is chosen; a file that changed and one that is
/// gone are named. (media-clone-verify)
#[test]
fn copies_are_held_against_their_list() {
    let mut r = Rig::with("verify", View::Files, |_, _| {});
    let card = r._dir.0.join("CARD");
    std::fs::create_dir_all(&card).unwrap();
    for n in ["A.WAV", "B.WAV", "C.WAV"] {
        std::fs::write(card.join(n), wav(2)).unwrap();
    }
    let to = r._dir.0.join("Disk");
    let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    r.s.app.call(&c, "media_manage", json!({"op": "clone", "paths": [card], "to": to, "name": "DAY"})).unwrap();
    let day = to.join("DAY");
    let said = |r: &mut Rig, word: &str| {
        let word = word.to_string();
        r.until("what the list says", |r| r.s.notices.iter().any(|n| n.text.contains(&word)));
        r.s.notices.iter().rev().find(|n| n.text.contains(&word)).map(|n| n.text.to_string()).unwrap()
    };
    // the folder that is shown
    r.s.media.folder = day.clone();
    r.idle();
    r.run("command media.verifyCopies");
    let t = said(&mut r, "checksum list says");
    assert!(t.starts_with("3 files are as"), "{t}");
    // a bit that fell over, a file that went away, one that is in no list
    let f = walk(&day).into_iter().find(|p| p.ends_with("B.WAV")).unwrap();
    let mut d = std::fs::read(&f).unwrap();
    d[1000] ^= 1;
    std::fs::write(&f, d).unwrap();
    std::fs::remove_file(f.with_file_name("C.WAV")).unwrap();
    std::fs::write(f.with_file_name("new.txt"), b"x").unwrap();
    r.s.notices.clear();
    r.run("command media.verifyCopies");
    let t = said(&mut r, "are not as");
    assert!(t.contains("2 of 3 files") && t.contains("B.WAV") && t.contains("C.WAV") && t.contains("1 files are in no checksum list"), "{t}");
    // a folder without a list says so
    r.s.notices.clear();
    r.s.media.folder = card.clone();
    r.idle();
    r.run("command media.verifyCopies");
    r.until("the reason", |r| r.s.notices.iter().any(|n| n.text.contains("list")));
}
/// A preset is named in the Inspector of the application from what the bar of the files view says, changed there, chosen in the bar, and a card that is put in
/// is offered: one press copies it under new names into the bin of the preset. Removed, it comes back with one press. (media-ingest)
#[test]
fn a_card_is_copied_by_a_preset() {
    use pn_engine::files::{Card, Volume, VolumeKind};
    struct Cards(std::sync::Arc<parking_lot::Mutex<Vec<Volume>>>);
    impl pn_engine::disks::Disks for Cards {
        fn volumes(&self) -> Vec<Volume> {
            self.0.lock().clone()
        }
        fn unmount(&self, _: &Volume) -> pn_base::Result<(bool, String)> {
            unreachable!()
        }
    }
    let mut r = Rig::with("preset", View::Files, |_, _| {});
    let vols = std::sync::Arc::new(parking_lot::Mutex::new(vec![]));
    r.s.app.engine.files.set_disks(std::sync::Arc::new(Cards(vols.clone())));
    let card = r._dir.0.join("SONY");
    std::fs::create_dir_all(card.join("PRIVATE/M4ROOT/CLIP")).unwrap();
    for n in ["C0001.WAV", "C0002.WAV"] {
        std::fs::write(card.join("PRIVATE/M4ROOT/CLIP").join(n), wav(2)).unwrap();
    }
    let to = r._dir.0.join("Disk");
    std::fs::create_dir_all(&to).unwrap();
    r.s.media.copy_to = to.clone();
    // kept, with what the bar says, and chosen
    let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    let keep = |r: &Rig, v: serde_json::Value, over: bool| r.s.app.call(&c, "media_manage", json!({"op": "ingest_save", "name": "Doc", "values": v, "overwrite": over})).unwrap();
    keep(&r, json!({"to": to, "rename": "DOC_{counter}", "bin": "Rushes", "values": {"keywords": ["one"]}}), true);
    pn_engine::ingest_presets::look_again();
    r.s.media.folder = card.clone();
    r.until("the bar has presets", |r| r.h.tree().find("ingest/ingest-preset").is_some());
    r.run("click ingest/ingest-preset\nkey down\nkey enter");
    assert_eq!(pn_views::ingest_presets::chosen(&r.h.ui).map(|p| p.name), Some("Doc".into()));
    r.idle();
    // a card that is put in is said, with what one press does
    r.until("the disks were looked at", |r| r.s.win.ingest.is_ready());
    vols.lock().push(Volume { path: card.to_string_lossy().into_owned(), name: "SONY 1".into(), kind: VolumeKind::External, total: 1 << 30, free: 1 << 29, read_only: false, fs: "exfat".into(), card: Some(Card { system: "Sony XAVC", clips: vec![] }) });
    r.until("the card is said", |r| r.s.notices.iter().any(|n| n.text.contains("SONY 1") && n.text.contains("Sony XAVC")));
    r.run("command media.ingestCard");
    r.until("the card in the project", |r| r.p().media.len() == 2);
    let p = r.p();
    let names: std::collections::BTreeSet<String> = p.media.values().map(|m| pn_base::file_name(&m.path).to_string()).collect();
    assert_eq!(names.into_iter().collect::<Vec<_>>(), ["DOC_001.WAV", "DOC_002.WAV"]);
    let bin = p.bins.iter().find(|b| b.name == "Rushes").unwrap().id;
    assert!(p.media.values().all(|m| m.bin == bin && m.keywords == ["one"]));
    // the button of the bar copies by the preset too
    r.run("click C0001.WAV\nclick ingest/media.ingest");
    r.until("the copy is over", |r| r.s.media.copying.as_ref().is_none_or(|t| t.state() != pn_views::tasks::TaskState::Running));
    // (a file that is named alone is copied without the folders of its card)
    let names: Vec<String> = walk(&to).iter().filter(|f| f.extension().is_some_and(|e| e == "WAV")).map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert!(names.len() == 3 && names.iter().all(|n| n.starts_with("DOC_")), "{names:?}");
    r.until("it is in the project", |r| r.p().media.len() == 3 && r.p().media.values().all(|m| m.keywords == ["one"]));
    // without a card: why not
    vols.lock().clear();
    r.until("no card", |r| r.h.ui.cmds.reason("media.ingestCard").is_some());
}
/// Two folders in the panel are two copies, each proven; what is said when one of them cannot be written names it. (media-clone-verify)
#[test]
fn a_card_goes_into_two_places() {
    let mut r = Rig::with("card2", View::Files, |_, _| {});
    let card = r._dir.0.join("CARD");
    std::fs::create_dir_all(card.join("DCIM/100MEDIA")).unwrap();
    std::fs::write(card.join("DCIM/100MEDIA/DJI_0001.WAV"), wav(2)).unwrap();
    let (a, b) = (r._dir.0.join("Disk A"), r._dir.0.join("Disk B"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    r.s.media.folder = card.clone();
    r.until("the card", |r| r.h.tree().find("camera-card").is_some());
    r.h.platform().open_answers.push_back(vec![a.clone(), b.clone()]);
    r.run("click DJI_0001.WAV\nclick ingest/copy-to");
    r.idle();
    assert_eq!((&r.s.media.copy_to, &r.s.media.copy_also), (&a, &vec![b.clone()]));
    r.run("click ingest/media.ingest");
    r.until("the copy in the project", |r| r.p().media.len() == 1);
    let has = |d: &std::path::Path| walk(d).iter().any(|p| p.ends_with("DJI_0001.WAV"));
    assert!(has(&a) && has(&b));
    assert!(r.p().media.values().all(|m| m.path.starts_with(a.to_string_lossy().as_ref())));
    r.until("the word", |r| r.s.notices.iter().any(|n| n.text.contains("read back")));
    assert!(r.s.notices.iter().any(|n| n.text.contains("are on one disk")), "two folders, and one disk that can fail");
    // one of them is a file: the other has its copy, and the one that has none is named
    let (c, d) = (r._dir.0.join("Disk C"), r._dir.0.join("Disk D"));
    std::fs::create_dir_all(&c).unwrap();
    std::fs::write(&d, b"no folder").unwrap();
    r.h.platform().open_answers.push_back(vec![c.clone(), d.clone()]);
    r.run("click DJI_0001.WAV\nclick ingest/copy-to");
    r.idle();
    r.run("click ingest/media.ingest");
    r.until("what failed", |r| r.s.notices.iter().any(|n| n.text.contains("not proven")));
    assert!(has(&c));
    // one folder again
    r.h.platform().open_answers.push_back(vec![a.clone()]);
    r.run("click ingest/copy-to");
    r.idle();
    assert!(r.s.media.copy_also.is_empty());
}
/// A card with a folder that cannot be read: the list says so, and the copy does not claim to be complete.
#[test]
fn an_unreadable_folder_is_said() {
    use std::os::unix::fs::PermissionsExt;
    let mut r = Rig::with("closed", View::Files, |_, _| {});
    let card = r._dir.0.join("CARD");
    for n in ["100MEDIA", "101MEDIA"] {
        std::fs::create_dir_all(card.join("DCIM").join(n)).unwrap();
        std::fs::write(card.join("DCIM").join(n).join(format!("DJI_{n}.WAV")), wav(1)).unwrap();
    }
    let closed = card.join("DCIM/101MEDIA");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    r.s.media.folder = card.clone();
    r.until("the card", |r| r.h.tree().find("camera-card").is_some());
    let said = r.h.dump().lines().any(|l| l.contains("101MEDIA") && l.contains("permission denied"));
    assert!(said, "{}", r.h.dump());
    if let Some(d) = std::env::var_os("POUNCE_SHOTS") {
        r.h.save_png(PathBuf::from(d).join("closed.png")).unwrap();
    }
    // the whole card: what could be read is copied, the rest is named
    let to = r._dir.0.join("Disk");
    std::fs::create_dir_all(&to).unwrap();
    r.s.media.copy_to = to;
    r.s.sel.set([Obj::File(card.to_string_lossy().as_ref().into())]);
    r.idle();
    r.run("command media.ingest");
    r.until("the end of the copy", |r| r.s.media.copying.is_none() && r.p().media.len() == 1);
    r.idle();
    let t: Vec<&str> = r.s.notices.iter().map(|n| n.text.as_str()).collect();
    assert!(t.iter().any(|t| t.contains("101MEDIA") && t.contains("permission denied")), "{t:?}");
    assert!(!t.iter().any(|t| t.contains("read back")), "{t:?}");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).unwrap();
}
fn walk(d: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_dir(d).into_iter().flatten().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
}
#[test]
fn a_copy_shows_progress_and_can_be_cancelled() {
    let mut r = Rig::with("cancel", View::Files, |_, _| {});
    let card = r._dir.0.join("CARD/DCIM/100MEDIA");
    std::fs::create_dir_all(&card).unwrap();
    for i in 0..3 {
        // sparse: nothing is stored; the copy is cancelled long before all of it is written
        std::fs::File::create(card.join(format!("DJI_000{i}.MP4"))).unwrap().set_len(2 << 30).unwrap();
    }
    let to = r._dir.0.join("Disk");
    std::fs::create_dir_all(&to).unwrap();
    r.s.media.copy_to = to.clone();
    r.s.media.folder = r._dir.0.join("CARD");
    r.until("the card", |r| r.h.tree().find("camera-card").is_some());
    r.run("click DJI_0000.MP4\nkey cmd+a\nclick ingest/media.ingest");
    r.until("progress", |r| r.s.media.copying.as_ref().and_then(|t| t.fraction()).is_some_and(|f| f > 0.0));
    r.idle();
    assert!(r.h.tree().find("ingest/cancel-copy").is_some() && r.h.tree().find("ingest/copying").is_some(), "{}", r.h.dump());
    if let Some(d) = std::env::var_os("POUNCE_SHOTS") {
        r.h.save_png(PathBuf::from(d).join("copying.png")).unwrap();
    }
    let task = r.s.media.copying.clone().unwrap();
    r.run("click ingest/cancel-copy");
    r.until("the end", |r| r.s.media.copying.is_none());
    assert_eq!(task.state(), pn_views::tasks::TaskState::Cancelled);
    assert!(r.p().media.is_empty());
    // whole files only
    for f in walk(&to) {
        assert_eq!(std::fs::metadata(&f).unwrap().len(), 2 << 30, "{}", f.display());
    }
    // the bar is as it was
    assert!(r.h.tree().find("ingest/media.ingest").is_some());
}
#[test]
fn offline_media_is_relinked_from_the_view() {
    let mut r = Rig::with("relink", View::Pool, |d, p| {
        std::fs::create_dir_all(d.0.join("Old")).unwrap();
        std::fs::create_dir_all(d.0.join("Project/New place")).unwrap();
        for n in ["a", "b", "c"] {
            let to = d.0.join(format!("Project/New place/{n}.wav"));
            std::fs::write(&to, wav(1)).unwrap();
            let mut m = media(n, "", "", d.0.join(format!("Old/{n}.wav")).to_string_lossy().into_owned());
            m.info.file_size = std::fs::metadata(&to).unwrap().len();
            m.info.fingerprint = pn_media::fingerprint(&to).unwrap();
            p.add_media(m);
            // a recording with the same name and size that is another one
            let mut other = wav(1);
            let k = other.len() - 9;
            other[k] = 1;
            std::fs::create_dir_all(d.0.join("Project/Card 2")).unwrap();
            std::fs::write(d.0.join(format!("Project/Card 2/{n}.wav")), other).unwrap();
        }
        // something that is there, so that it is clear where to look
        let here = d.0.join("Project/here.wav");
        std::fs::write(&here, wav(1)).unwrap();
        p.add_media(media("here", "", "", here.to_string_lossy().into_owned()));
    });
    r.until("three offline", |r| r.h.dump().lines().any(|l| l.contains("\"Offline\" = 3")));
    let row = r.h.dump().lines().find(|l| l.contains("\"Offline\" = 3")).and_then(|l| l.split_whitespace().next()).unwrap().to_string();
    r.run(&format!("click {row}"));
    r.until("suggestions", |r| r.h.tree().find("offline/rows/0/use").is_some());
    assert_eq!(r.h.dump().matches("\"Same content\"").count(), 3, "{}", r.h.dump());
    if let Some(d) = std::env::var_os("POUNCE_SHOTS") {
        r.h.save_png(PathBuf::from(d).join("relink.png")).unwrap();
    }
    // one by hand, the others together
    r.run("click offline/rows/0/use");
    r.until("one is back", |r| r.p().media.values().filter(|m| m.path.contains("New place")).count() == 1);
    r.until("two are left", |r| r.h.dump().lines().any(|l| l.contains("\"Offline\" = 2")));
    r.run("click relink-all");
    r.until("all are back", |r| r.p().media.values().filter(|m| m.path.contains("New place")).count() == 3);
    r.until("the view says so", |r| r.h.dump().contains("All media is online"));
}
/// A folder that a person names is looked through by timecode too: a copy of another name and codec is offered, and never taken by itself.
#[test]
fn a_chosen_folder_is_searched_by_timecode() {
    let make = |to: &std::path::Path| {
        let a = ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=25", "-c:v", "mpeg4", "-timecode", "10:20:30:05"];
        std::process::Command::new("ffmpeg").args(a).arg(to).status().is_ok_and(|s| s.success())
    };
    let mut made = false;
    let mut r = Rig::with("relink-tc", View::Pool, |d, p| {
        std::fs::create_dir_all(d.0.join("archive")).unwrap();
        std::fs::create_dir_all(d.0.join("project")).unwrap();
        let to = d.0.join("archive/Sunrise small.mov");
        made = make(&to);
        let Ok(mut info) = pn_media::probe(&to) else { return };
        (info.file_size, info.fingerprint) = (1, 12345);
        p.add_media(MediaItem { name: "A001".into(), path: d.0.join("project/A001.mov").to_string_lossy().into_owned(), info, ..Default::default() });
    });
    if !made {
        return;
    }
    r.until("one offline", |r| r.h.dump().lines().any(|l| l.contains("\"Offline\" = 1")));
    let row = r.h.dump().lines().find(|l| l.contains("\"Offline\" = 1")).and_then(|l| l.split_whitespace().next()).unwrap().to_string();
    r.run(&format!("click {row}\nwait 0.5"));
    let dir = r._dir.0.join("archive");
    assert!(r.h.tree().find("offline/rows/0/use").is_none(), "not before it is asked for: {}", r.h.dump());
    r.h.platform().open_answers.push_back(vec![dir]);
    r.run("command selection.none\ncommand media.relink");
    r.until("the copy", |r| r.h.tree().find("offline/rows/0/use").is_some());
    assert!(r.h.dump().contains("\"Same timecode and length, another file\""), "{}", r.h.dump());
    assert!(r.p().media.values().all(|m| m.path.contains("project/A001")), "not by itself");
    r.run("click offline/rows/0/use");
    r.until("it is linked", |r| r.p().media.values().all(|m| m.path.ends_with("archive/Sunrise small.mov")));
}
/// I and O while a card is skimmed set the marks of that item at the frame that it shows; nothing else is marked, selected or moved, and without
/// skimming they are about the axis that is driven.
#[test]
fn the_card_under_the_pointer_is_marked() {
    let mut r = Rig::new("hovermarks", View::Pool);
    let (a, b) = (r.card("C0001"), r.card("DSC_0001"));
    r.run(&format!("click {b}"));
    let rect = r.h.tree().find(&a).unwrap().rect;
    let over = |f: f32| format!("mouse {} {}\nwait 0.1", rect.x + rect.w * f, rect.y + 30.0);
    let marks = |r: &Rig, n: &str| { let m = r.by_name(n); (m.mark_in, m.mark_out) };
    let frame = FrameRate::new(25, 1).frame_dur();
    let near = |t: Option<Time>, secs: f64| t.is_some_and(|t| (t.secs() - secs).abs() < 0.06 && t.0 % frame.0 == 0);
    // without skimming the card is not meant
    r.run(&over(0.5));
    r.run("key i");
    let own = marks(&r, "DSC_0001");
    assert_eq!((marks(&r, "C0001"), own), ((None, None), (Some(Time::ZERO), None)), "the selected item is");
    r.s.toggles.skim = true;
    let n = r.s.app.engine.doc.position().0;
    r.run(&over(0.4));
    r.run("key i");
    let (i, o) = marks(&r, "C0001");
    assert!(near(i, 2.0) && o.is_none(), "{i:?} {o:?}");
    assert_eq!(r.s.app.engine.doc.position().0, n + 1);
    assert!(r.s.app.engine.doc.history().last().unwrap().label.contains("C0001"), "{:?}", r.s.app.engine.doc.history().last().unwrap().label);
    r.run(&over(0.8));
    r.run("key o");
    let (i, o) = marks(&r, "C0001");
    assert!(near(i, 2.0) && near(o, 4.0 + 0.04), "{i:?} {o:?}");
    // they never cross: an in point behind the out point takes it away
    r.run(&over(0.95));
    r.run("key i");
    let (i, o) = marks(&r, "C0001");
    assert!(near(i, 4.72) && o.is_none(), "{i:?} {o:?}");
    assert_eq!(marks(&r, "DSC_0001"), own, "what is selected is not meant");
    assert_eq!(r.s.ids(Kind::Media), [r.by_name("DSC_0001").id]);
    assert!(r.p().sequences.values().all(|q| q.mark_in.is_none() && q.mark_out.is_none()));
    // away from the cards it is the selected item again
    r.run("mouse 600 690\nwait 0.1\nkey o");
    assert!(marks(&r, "DSC_0001").1.is_some() && near(marks(&r, "C0001").0, 4.72) && marks(&r, "C0001").1.is_none());
}
/// Nothing sounds by itself: an item is heard by a press on the strip that says so, from there; a drag goes on from where the pointer is, the mark at
/// its end stops.
#[test]
fn an_item_is_heard_by_a_press() {
    let mut r = Rig::new("listen", View::Pool);
    r.s.toggles.skim = true;
    let (music, film) = (r.card("音乐"), r.card("C0001"));
    let strip = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.label == "Listen from here").map(|n| n.rect);
    let plays = |r: &Rig| r.s.app.engine.source.is_playing();
    assert!(strip(&r).is_none(), "not before the pointer is there");
    r.run(&format!("hover {film}\nwait 0.2"));
    assert!(strip(&r).is_none(), "it has no sound");
    r.run(&format!("hover {music}\nwait 1"));
    let at = strip(&r).unwrap_or_else(|| panic!("{}", r.h.dump()));
    assert!(!plays(&r) && r.s.source.media == 0, "the pointer alone sounds nothing");
    let x = |f: f32| at.x + (at.w - 6.0) * f;
    r.run(&format!("down {0} {1}\nwait 0.05\nup {0} {1}", x(0.4), at.cy()));
    let id = r.by_name("音乐").id;
    assert!(plays(&r) && r.s.source.media == id);
    let t = r.s.app.engine.source.position().secs();
    assert!((1.9..4.0).contains(&t), "{t}");
    // it goes on when the pointer leaves, and the strip stays
    r.run("mouse 600 690\nwait 0.1");
    assert!(strip(&r).is_some() && plays(&r));
    r.run(&format!("down {} {}\nmouse {} {}\nwait 0.05", x(0.1), at.cy(), x(0.02), at.cy()));
    let t = r.s.app.engine.source.position().secs();
    assert!(t < 1.5, "dragged back: {t}");
    r.run(&format!("up {} {}", x(0.02), at.cy()));
    let stop = r.h.tree().nodes.iter().find(|n| n.label == "Stop listening").map(|n| n.rect).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("down {0} {1}\nup {0} {1}\nwait 0.1", stop.cx(), stop.cy()));
    assert!(!plays(&r));
    // the command does the same for what is selected, and is off for what has no sound
    r.run(&format!("click {music}\ncommand media.listen\nwait 0.1"));
    assert!(plays(&r) && r.s.source.media == id);
    r.run("command media.listen\nwait 0.1");
    assert!(!plays(&r));
    r.run(&format!("click {film}\ncommand media.listen\nwait 0.1"));
    assert!(!plays(&r), "it has no sound");
}
/// One short clip through the proxy encoder: run by hand (`--ignored`), encoders take turns (docs/WORKING.md).
#[test]
#[ignore]
fn proxies_are_made_and_attached() {
    let clip = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/ramp-25.mov");
    let Ok(clip) = clip.canonicalize() else { return };
    let mut r = Rig::with("proxy", View::Pool, |_, p| {
        p.add_media(pn_engine::import::item(&clip).unwrap());
    });
    r.until("the card", |r| r.names().len() == 1);
    let n = r.names()[0].clone();
    r.run(&format!("click {n}\ncommand media.proxies"));
    r.until("the proxy", |r| r.p().media.values().all(|m| !m.proxy_path.is_empty()));
    let m = r.p().media.values().next().unwrap().clone();
    assert!(std::path::Path::new(&m.proxy_path).is_file(), "{}", m.proxy_path);
    r.run("command media.proxyRemove");
    assert!(r.p().media.values().all(|m| m.proxy_path.is_empty()));
}
#[test]
fn rename_rate_label_trash() {
    let mut r = Rig::new("verbs", View::Pool);
    let c = r.card("C0001");
    r.run(&format!("click {c}"));
    assert_eq!(r.s.source.media, r.by_name("C0001").id, "the selected item is the source");
    r.run("key enter");
    r.run("key cmd+a\ntype Dune wide\nkey enter");
    assert_eq!(r.p().media.values().filter(|m| m.name == "Dune wide").count(), 1);
    // rejected and back
    r.run("key d");
    assert_eq!(r.by_name("Dune wide").rating, -1);
    r.run("key d");
    assert_eq!(r.by_name("Dune wide").rating, 0);
    r.run("command media.rate\ncommand media.rate");
    assert_eq!(r.by_name("Dune wide").rating, 2);
    // own values back to what was detected
    r.s.app.call(&pn_commands::Ctx::none(), "media_set", serde_json::json!({"op": "set", "ids": [format!("media:{}", r.by_name("Dune wide").id)], "values": {"color_space": "rec709", "exposure": 1.0}})).unwrap();
    r.run("key r");
    let m = r.by_name("Dune wide");
    assert!(m.color_space_override.is_empty() && m.exposure == 0.0);
    // the Trash is a bin; timelines keep their clips
    r.run("key backspace");
    let t = r.p().bins.iter().find(|b| b.trash).map(|b| b.id).unwrap_or_else(|| panic!("no Trash: {:?} {:?} {:?}", r.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>(), r.h.ui.hint(), r.s.sel.to_vec()));
    assert_eq!(r.by_name("Dune wide").bin, t);
    assert_eq!(r.names().len(), 7);
    r.s.app.engine.doc.undo();
    assert_eq!(r.by_name("Dune wide").bin, 0);
    // a copy beside it
    let c = r.card("DSC_0001");
    r.run(&format!("click {c}\nkey cmd+d"));
    assert!(r.p().media.values().any(|m| m.name == "DSC_0001 2"));
}
#[test]
fn cameras_are_set_together() {
    let mut r = Rig::new("cameras", View::Pool);
    let cams = pn_views::browser::catalog::Catalog::default();
    drop(cams);
    // the strip of the Nikon camera: bypass for all its N-Log clips
    let dump = r.h.dump();
    assert!(dump.contains("NIKON Z f · N-Log"), "{dump}");
    let row = dump.lines().find(|l| l.contains("\"NIKON Z f · N-Log\"")).and_then(|l| l.split_whitespace().next()).unwrap().to_string();
    r.run(&format!("click {row}"));
    assert_eq!(r.names().len(), 2);
    r.run("click strip/transform/bypass");
    let rule = r.p().camera_rules.clone();
    assert_eq!(rule.len(), 1);
    assert_eq!((rule[0].matches.as_str(), rule[0].pipeline.mode), ("nlog", PipelineMode::Bypass));
    // all clips of other cameras are as they were
    assert_eq!(r.p().resolve_pipeline(None, Some(&r.by_name("C0001"))).mode, PipelineMode::Managed);
    r.s.app.engine.doc.undo();
    assert!(r.p().camera_rules.is_empty());
}
/// The buttons that open a page of a camera maker open those of the list that Settings shows, all of them and no others.
#[test]
fn buttons_open_the_listed_hosts_only() {
    let buttons = |r: &Rig| -> Vec<String> { r.h.tree().nodes.iter().filter(|n| n.label == "Where to get it").map(|n| n.path.clone()).collect() };
    // the page of the cameras: one button for each
    let mut r = Rig::new("pages", View::Pool);
    let row = r.h.dump().lines().find(|l| l.contains("treeitem \"Cameras\"")).and_then(|l| l.split_whitespace().next()).expect("the cameras").to_string();
    r.run(&format!("click {row}"));
    r.until("a button for every camera", |r| buttons(r).len() == 5);
    for b in buttons(&r) {
        r.run(&format!("click {b}"));
    }
    let opens = |r: &mut Rig| -> Vec<String> { r.h.platform().log.iter().filter_map(|x| x.strip_prefix("open_url ").map(str::to_string)).collect() };
    let mut opened = opens(&mut r);
    assert_eq!(opened.len(), 5, "{opened:?}");
    // and the list of looks
    let mut r = Rig::with("pages-looks", View::All, |d, p| {
        let m = p.add_media(media("A", "NIKON Z f", "nlog", d.touch("a.mov")));
        let c = Clip { id: p.new_id(), media: m, dur: Time::SECOND * 2, name: "c".into(), ..Default::default() };
        let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], target: true, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() });
    });
    r.run("click tabs/looks");
    r.until("a button in the list of looks", |r| r.s.app.engine.looks.library_seen(&r.p()).is_some() && !buttons(r).is_empty());
    let b = buttons(&r);
    r.run(&format!("click {}", b[0]));
    let more = opens(&mut r);
    assert_eq!(more.len(), 1, "{more:?}");
    opened.extend(more);
    let hosts = pn_engine::looks::hosts();
    let of = |u: &str| hosts.iter().find(|h| h.pages.iter().any(|p| p.url() == u)).map(|h| h.host);
    assert!(opened.iter().all(|u| of(u).is_some()), "{opened:?}");
    let mut seen: Vec<&str> = opened.iter().filter_map(|u| of(u)).collect();
    seen.sort();
    seen.dedup();
    // (the makers of the cameras that the page has; the other hosts are of cameras that a project may have)
    assert_eq!(seen, ["developer.apple.com", "downloadcenter.nikonimglib.com", "sony-cinematography.com", "www.dji.com"], "{opened:?}");
}
#[test]
fn library_applies_to_the_target() {
    let mut r = Rig::with("library", View::All, |d, p| {
        let m = p.add_media(media("A", "NIKON Z f", "nlog", d.touch("a.mov")));
        let mut v = vec![];
        for i in 0..2 {
            v.push(Arc::new(Clip { id: p.new_id(), media: m, dur: Time::SECOND * 2, start: Time::SECOND * 2 * i, src_in: Time::SECOND, name: format!("c{i}"), ..Default::default() }));
        }
        let t = Track { id: p.new_id(), clips: v, target: true, ..Default::default() };
        let q = Sequence { name: "T".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() };
        p.active_sequence = p.add_sequence(q);
    });
    let first = |r: &Rig| r.p().active().unwrap().video[0].clips[0].clone();
    r.run("click tabs/effects\nset effects/search gaosi");
    r.run("dblclick fx:gaussian_blur/row");
    assert_eq!(first(&r).fx.iter().map(|f| f.kind.clone()).collect::<Vec<_>>(), ["gaussian_blur"]);
    // the new object is what is adjusted next
    assert_eq!(r.s.sel.to_vec(), [Obj::Fx(first(&r).id, first(&r).fx[0].id)]);
    // the list is as it was: the group of recent things comes when the list is opened again
    r.run("click effects/search\nkey cmd+a\nkey backspace\nkey escape");
    let at = |r: &Rig, p: &str| r.h.tree().find(p).map(|n| n.rect.y);
    let y = at(&r, "fx:gaussian_blur/row");
    assert!(y.is_some() && !r.h.dump().contains("Recent"), "{}", r.h.dump());
    r.run("dblclick fx:directional_blur/row");
    assert_eq!(at(&r, "fx:gaussian_blur/row"), y);
    assert_eq!(first(&r).fx.len(), 2);
    r.run("click tabs/titles");
    r.idle();
    r.run("click tabs/effects");
    r.idle();
    assert!(r.h.dump().contains("Recent"), "{}", r.h.dump());
    // an object that stands there twice is lit where it was pressed
    r.run("click effects/rows/fx:gaussian_blur/row");
    let lit = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.ends_with("fx:gaussian_blur/row") && n.flags.has(pn_ui::prelude::Flags::SELECTED)).count();
    assert_eq!(lit(&r), 1, "{}", r.h.dump());
    r.run("set effects/search gaosi");
    // kept as a favourite
    r.run("set effects/search film");
    r.run("click fx:film_grain/star");
    assert!(pn_views::browser::apply::starred(&r.h.ui).contains(&"fx:film_grain".to_string()));
    // transitions as well: those that were starred stand at the top, of this kind alone
    r.run("click tabs/transitions");
    r.idle();
    let favourites = |r: &Rig| -> Vec<String> {
        let t = r.h.tree();
        let y = |n: &pn_ui::prelude::Node| n.rect.y;
        let Some(head) = t.nodes.iter().find(|n| n.path.contains("/rows/") && n.label == "Favourites") else { return vec![] };
        let end = t.nodes.iter().filter(|n| n.path.contains("/rows/") && n.flags.has(pn_ui::prelude::Flags::EXPANDED) && y(n) > y(head)).map(y).fold(f32::MAX, f32::min);
        let mut v: Vec<(i32, String)> = t.nodes.iter().filter(|n| n.path.ends_with("/row") && y(n) > y(head) && y(n) < end).map(|n| (y(n) as i32, n.path.rsplit('/').nth(1).unwrap().to_string())).collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    };
    assert!(favourites(&r).is_empty(), "{:?}", favourites(&r));
    r.run("click transition:wipe/star");
    r.run("click tabs/titles");
    r.idle();
    r.run("click tabs/transitions");
    r.idle();
    assert_eq!(favourites(&r), ["transition:wipe"], "{}", r.h.dump());
    let starred: Vec<String> = pn_views::browser::apply::starred(&r.h.ui);
    assert!(starred.contains(&"transition:wipe".to_string()) && starred.contains(&"fx:film_grain".to_string()));
    r.run("click tabs/transitions\ndblclick transition:cross_dissolve/row");
    let q = r.p().active().cloned().unwrap();
    assert!(q.video[0].clips.iter().any(|c| c.head.is_some() || c.tail.is_some()));
    assert!(matches!(r.s.sel.lead, Some(Obj::Transition(..))), "{:?}", r.s.sel.lead);
    r.run("click tabs/titles\nset titles/search lower_third");
    r.run("dblclick title:lower_third/row");
    let q = r.p().active().cloned().unwrap();
    let title = q.tracks().flat_map(|t| t.clips.iter()).find(|c| c.kind == ClipKind::Title).unwrap().id;
    assert_eq!(r.s.sel.to_vec(), [Obj::Clip(title)]);
    r.s.app.engine.doc.undo();
    r.s.sel.clear();
    // the camera's conversion becomes the camera transform, a look the look
    r.run("click tabs/looks");
    r.until("looks", |r| r.s.app.engine.looks.library_seen(&r.p()).is_some() && r.h.dump().contains("builtin:nlog_to_rec709"));
    r.idle();
    r.run("dblclick builtin:nlog_to_rec709/row");
    let g = first(&r).grade.clone().expect("a pipeline");
    assert_eq!((g.pipeline.mode, g.pipeline.lut.as_str()), (PipelineMode::Lut, "builtin:nlog_to_rec709"));
    // the index lists the objects themselves
    r.run("click tabs/index\nclick rows/rows/0/row.0");
    assert!(matches!(r.s.sel.lead, Some(Obj::Clip(_))));
}
#[test]
fn files_are_looked_at_without_importing() {
    let mut r = Rig::with("files", View::Files, |_, _| {});
    let d = r._dir.0.clone();
    for n in ["a.wav", "b.wav"] {
        std::fs::write(d.join(n), wav(1)).unwrap();
    }
    std::fs::create_dir(d.join("Sub")).unwrap();
    r.s.media.folder = d.clone();
    r.until("the folder", |r| r.h.tree().find("grid/rows/0/2/b.wav").is_some());
    assert!(r.h.tree().find("grid/rows/0/0/Sub").is_some());
    r.run("click a.wav");
    r.until("the file in the viewer", |r| r.s.source.file.as_ref().is_some_and(|m| m.name.starts_with('a')));
    assert!(r.p().media.is_empty(), "looking is not importing");
    r.run("mods shift\nclick b.wav\nmods");
    r.run("command media.import");
    r.until("the import", |r| r.p().media.len() == 2);
    r.until("the selection of what was imported", |r| r.s.ids(Kind::Media).len() == 2);
    // folders open
    r.run("dblclick Sub");
    assert_eq!(r.s.media.folder, d.join("Sub"));
}
/// Before anything is imported: the film of a folder is looked at by moving over its card, the viewer shows its picture of that time, and leaving the
/// card brings back what was there; a folder is kept as a favourite, opened from there, and let go again.
#[test]
fn files_are_skimmed_and_folders_are_kept() {
    let mut r = Rig::with("skimmed", View::Files, |_, _| {});
    let d = r._dir.0.clone();
    let film = d.join("four.mp4");
    let mut c = std::process::Command::new("ffmpeg");
    c.args(["-v", "error", "-y"]);
    let colours = [("red", [1.0, 0.0, 0.0]), ("lime", [0.0, 1.0, 0.0]), ("blue", [0.0, 0.0, 1.0]), ("white", [1.0, 1.0, 1.0])];
    for (n, _) in colours {
        c.args(["-f", "lavfi", "-t", "0.4", "-i", &format!("color=c={n}:size=160x90:rate=25")]);
    }
    c.args(["-filter_complex", "[0:v][1:v][2:v][3:v]concat=n=4:v=1:a=0,format=yuv420p", "-threads", "4", "-c:v", "libx264", "-preset", "veryfast", "-g", "5", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    if !c.arg(&film).status().is_ok_and(|s| s.success()) {
        pn_base::skips::missing("ffmpeg");
        return;
    }
    std::fs::create_dir_all(d.join("Sub")).unwrap();
    std::fs::write(d.join("Sub/in.wav"), wav(1)).unwrap();
    r.s.media.folder = d.clone();
    let card = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("/four.mp4")).map(|n| n.rect);
    r.until("the folder", |r| card(r).is_some());
    let rect = card(&r).unwrap();
    // what the source viewer shows
    let shown = |r: &Rig| {
        let pb = &r.s.app.engine.source;
        let x = pb.program()?;
        let q = x.project.seq(x.seq)?.clone();
        let e = Engine::with(Document::new((*x.project).clone()));
        let at = pb.peeked()?;
        let img = e.render_frame(&q, at, &pn_render::RenderOpts::new(16, 9)).ok()?;
        let n = img.px.len() as f32;
        Some((at, img.px.iter().fold([0.0f32; 3], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n])))
    };
    let before = r.s.app.engine.source.program().map(|p| p.seq);
    r.s.toggles.skim = true;
    let rate = FrameRate::new(25, 1);
    let over = |r: &mut Rig, f: f32| {
        r.run(&format!("mouse {} {}\nwait 0.1", rect.x + rect.w * f, rect.y + 20.0));
        for _ in 0..4 {
            r.idle();
        }
    };
    over(&mut r, 0.5);
    r.until("what the file is", |r| r.s.app.engine.source.program().is_some());
    for (k, (name, want)) in colours.iter().enumerate() {
        for f in [0.1, 0.5, 0.9] {
            over(&mut r, (k as f32 + f) / 4.0);
            let there = move |r: &Rig| r.s.app.engine.source.peeked().is_some_and(|t| (rate.to_frame(t) - ((k as f32 + f) * 10.0) as i64).abs() <= 1);
            r.until("the time under the pointer", there);
            let (at, got) = shown(&r).unwrap_or_else(|| panic!("nothing is shown at {name}"));
            // the pointer's place along the card is the time, and the picture is the file's of that time
            let n = rate.to_frame(at);
            assert!(n / 10 == k as i64, "{name} {f}: frame {n}");
            assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.12), "{name} {f}: {got:?}");
        }
    }
    assert!(r.p().media.is_empty() && r.p().sequences.is_empty(), "looking is not importing");
    r.run(&format!("mouse {} {}\nwait 0.2", rect.x + 4.0, 690.0));
    for _ in 0..4 {
        r.idle();
    }
    assert_eq!(r.s.app.engine.source.program().map(|p| p.seq), before, "what was there before");
    // a folder is kept, stands with the places, leads there, and goes again
    let favourites = |r: &Rig| pn_views::verbs::media::favourites(&r.h.ui);
    let sub = d.join("Sub").to_string_lossy().into_owned();
    let pick = |r: &mut Rig, word: &str| {
        r.view = View::Files;
        r.s.media.folder = d.clone();
        r.until("the folder", |r| r.h.tree().nodes.iter().any(|n| n.path.ends_with("/Sub")));
        for _ in 0..4 {
            r.idle();
        }
        r.run("rclick grid/rows/0/0/Sub\nwait 0.3");
        let at = r.h.tree().nodes.iter().find(|n| n.label == word).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {word}\n{}", r.h.dump()));
        r.run(&format!("click {at}\nwait 0.2"));
    };
    pick(&mut r, "Add to favourites");
    assert_eq!(favourites(&r), [sub.clone()]);
    r.view = View::Locations;
    for _ in 0..4 {
        r.idle();
    }
    assert!(r.h.dump().contains("Favourites") && r.h.dump().contains("\"Sub\""), "{}", r.h.dump());
    let at = r.h.tree().nodes.iter().find(|n| n.label == "Sub" && !n.path.ends_with("/open")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {at}"));
    r.view = View::Files;
    r.until("the place", |r| r.s.media.folder == d.join("Sub"));
    pick(&mut r, "Remove from favourites");
    assert!(favourites(&r).is_empty());
    assert!(r.p().media.is_empty());
}
#[test]
fn dropped_files_are_imported_once() {
    use pn_ui::prelude::{DragPhase, Event, vec2};
    let mut r = Rig::with("drop", View::Pool, |_, _| {});
    let f = r._dir.touch("x.txt");
    r.h.event(Event::Files { phase: DragPhase::Drop, pos: vec2(700.0, 400.0), paths: vec![f.into()] });
    r.idle();
    r.until("one task", |r| r.s.tasks.list().len() == 1);
    for _ in 0..20 {
        r.idle();
    }
    assert_eq!(r.s.tasks.list().len(), 1);
}
#[test]
fn ten_thousand_items() {
    let n = 10_000;
    let mut r = Rig::with("many", View::Pool, |_, p| {
        for i in 0..n {
            let (_, c, sp) = ITEMS[i % 7];
            p.add_media(media(&format!("CLIP_{i:05}"), c, sp, format!("/nowhere/CLIP_{i:05}.mov")));
        }
    });
    r.until("search texts", |r| r.names().len() == n);
    let mut worst = 0.0f64;
    let mut sum = 0.0;
    let frames = 120;
    for i in 0..frames {
        let Rig { s, b, h, view, .. } = &mut r;
        h.event(pn_ui::prelude::Event::Scroll { pos: pn_ui::prelude::vec2(700.0, 400.0), delta: pn_ui::prelude::vec2(0.0, -400.0), precise: true, phase: pn_ui::prelude::Phase::Changed });
        h.step(1.0 / 120.0, &mut |ui| step(s, b, *view, ui));
        if i > 4 {
            worst = worst.max(h.cpu_ms);
            sum += h.cpu_ms;
        }
    }
    println!("10,000 items, scrolling: {:.2} ms mean, {worst:.2} ms worst", sum / (frames - 5) as f64);
    assert!(sum / ((frames - 5) as f64) < 12.0);
    // the table as well
    r.run("click browser.table");
    let Rig { s, b, h, view, .. } = &mut r;
    for _ in 0..20 {
        h.step(1.0 / 120.0, &mut |ui| step(s, b, *view, ui));
    }
    println!("table: {:.2} ms", h.cpu_ms);
    // searching all of them
    let t = std::time::Instant::now();
    r.run("set pool/tools/search CLIP_0999");
    assert_eq!(r.names().len(), 10);
    println!("search typed and shown: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    assert!(smart::is(smart::ALL) && !smart::is(12 as Id));
}
/// A bin goes to a file and comes back as a bin: by its commands, and as a file that is dropped among others.
#[test]
fn a_bin_is_saved_and_imported() {
    let mut r = Rig::new("binfile", View::Pool);
    let call = |r: &Rig, a: serde_json::Value| r.s.app.call(&pn_commands::Ctx::none(), "media_set", a).unwrap().json;
    let b = call(&r, serde_json::json!({"op": "bin_create", "name": "Day 1"}))["bin"].as_u64().unwrap();
    let m = r.by_name(ITEMS[0].0).id;
    call(&r, serde_json::json!({"op": "bin_move", "ids": [format!("media:{m}")], "bin": format!("bin:{b}")}));
    // without a bin it says what is missing
    r.s.sel.replace(Obj::Media(m));
    r.s.hold();
    r.idle();
    assert_eq!(r.h.ui.cmds.reason("bin.save").as_deref(), Some("No bin is selected"));
    r.s.sel.replace(Obj::Bin(b));
    r.s.hold();
    r.idle();
    let f = r._dir.0.join("Day 1.pouncebin");
    r.h.platform().save_answers.push_back(Some(f.clone()));
    r.run("command bin.save");
    r.until("the file", |_| f.is_file());
    assert!(r.h.platform().log.iter().any(|l| l == "save_panel Day 1.pouncebin"), "{:?}", r.h.platform().log);
    r.s.sel.clear();
    r.h.platform().open_answers.push_back(vec![f.clone()]);
    r.run("command bin.import");
    r.until("the bin", |r| r.p().bins.len() == 2);
    let new = r.p().bins.iter().find(|x| x.id != b).unwrap().clone();
    assert!(new.name == "Day 1 2" && new.parent == 0, "{new:?}");
    r.until("it is selected", |r| r.s.sel.to_vec() == [Obj::Bin(new.id)]);
    let (p, n) = (r.p(), r.p().media.len());
    let Rig { s, h, .. } = &mut r;
    pn_views::verbs::media::import(s, &mut h.ui, vec![f.to_string_lossy().into_owned()], b);
    r.until("the bin in the bin", |r| r.p().bins.iter().any(|x| x.parent == b));
    assert_eq!(r.p().media.len(), n, "the same recordings are used");
    r.run("command edit.undo");
    assert!(*r.p() == *p);
    // what does not come with it is said, and listed
    let said = |r: &Rig| r.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>();
    assert!(said(&r).iter().all(|t| !t.contains("differences")), "{:?}", said(&r));
    call(&r, serde_json::json!({"op": "set", "ids": [format!("media:{m}")], "values": {"notes": "x"}}));
    let mut other = (*r.p()).clone();
    other.color.output = "p3_d65".into();
    let file = pn_model::serialize::project_bytes(&other, None).unwrap();
    std::fs::write(&f, file).unwrap();
    let Rig { s, h, .. } = &mut r;
    pn_views::verbs::media::import(s, &mut h.ui, vec![f.to_string_lossy().into_owned()], 0);
    r.until("what is left out", |r| said(r).iter().any(|t| t == "Day 1.pouncebin: one difference from the file"));
}
/// The menu of a bin saves it when it can be saved; a bin that Pounce fills and the Trash cannot.
#[test]
fn bins_that_are_files_say_so_in_their_menu() {
    let mut r = Rig::new("binmenu", View::Pool);
    let call = |r: &Rig, a: serde_json::Value| r.s.app.call(&pn_commands::Ctx::none(), "media_set", a).unwrap().json;
    let id = |v: serde_json::Value| v["bin"].as_u64().unwrap();
    let own = id(call(&r, serde_json::json!({"op": "bin_create", "name": "Day 1"})));
    let search = id(call(&r, serde_json::json!({"op": "bin_create", "name": "Best", "query": "rating:>=4"})));
    let m = r.by_name(ITEMS[0].0).id;
    call(&r, serde_json::json!({"op": "trash", "ids": [format!("media:{m}")]}));
    r.idle();
    let trash = r.p().bins.iter().find(|b| b.trash).unwrap().id;
    for (bin, saved, taken) in [(own, true, true), (search, true, true), (smart::ALL, false, true), (trash, false, false)] {
        r.s.sel.replace(Obj::Bin(bin));
        r.s.hold();
        r.idle();
        let menu = pn_views::browser::menus::menu(&r.h.ui, &r.s, Some(&Obj::Bin(bin)));
        let has = |id: &str| menu.items.iter().any(|i| i.id == id);
        assert_eq!((has("bin.save"), has("bin.import")), (saved, taken), "{bin}");
        assert_eq!(r.h.ui.cmds.reason("bin.save").is_none(), saved, "{bin}");
    }
}
/// Pictures with numbers are stills; one clip is made of them by the choice of the panel, or by the command for selected files.
#[test]
fn numbered_pictures_are_one_clip_when_asked() {
    let mut r = Rig::with("numbered", View::Files, |_, _| {});
    let d = r._dir.0.join("Slides");
    std::fs::create_dir_all(&d).unwrap();
    let i = pn_media::Image { w: 16, h: 16, px: vec![[0.5, 0.5, 0.5, 1.0]; 256], color_space: "srgb".into() };
    for k in 1..=9 {
        pn_media::save_image(&d.join(format!("slide_{k}.png")), &i, pn_media::ImageFormat::Png8, 1.0).unwrap()
    }
    let f: Vec<PathBuf> = (1..=9).map(|k| d.join(format!("slide_{k}.png"))).collect();
    let shape = |r: &Rig| {
        let mut v: Vec<i64> = r.p().media.values().map(|m| m.info.video[0].frames).collect();
        v.sort_unstable();
        v
    };
    let take_back = |r: &mut Rig| {
        r.s.app.engine.doc.undo();
        r.s.sel.clear();
        r.until("nothing", |r| r.p().media.is_empty());
        r.until("the end", |r| r.s.media.importing.is_none());
    };
    // the panel: as it stands, with the choice, and the command that comes with it
    for (cmd, choice, want) in [("media.import", None, vec![1; 9]), ("media.import", Some(true), vec![9]), ("media.importSequence", None, vec![9]), ("media.importSequence", Some(false), vec![1; 9])] {
        r.h.platform().open_answers.push_back(f.clone());
        r.h.platform().choice_answers.extend(choice);
        r.run(&format!("command {cmd}"));
        r.until("the import", |r| !r.p().media.is_empty());
        assert_eq!(shape(&r), want, "{cmd}, the choice {choice:?}");
        let said = format!("choice Numbered pictures as one clip {}", cmd == "media.importSequence");
        assert!(r.h.platform().log.contains(&said), "{:?}", r.h.platform().log);
        r.h.platform().log.clear();
        take_back(&mut r);
    }
    // what came one by one is made one clip by the toast that says so, once
    r.h.platform().open_answers.push_back(f.clone());
    r.run("command media.import");
    r.until("the import", |r| !r.p().media.is_empty());
    r.until("the end", |r| r.s.media.importing.is_none());
    assert_eq!(r.h.ui.cmds.reason("media.asOneClip"), None);
    r.run("click Import as one clip");
    r.until("the clip", |r| shape(r) == [1, 1, 1, 1, 1, 1, 1, 1, 1, 9]);
    r.until("the end", |r| r.s.media.importing.is_none());
    r.idle();
    assert!(r.h.ui.cmds.reason("media.asOneClip").is_some());
    r.s.app.engine.doc.undo();
    take_back(&mut r);
    // selected files
    r.s.media.folder = d.clone();
    // (the first one stands in the toast that offers one clip)
    r.until("the folder", |r| r.h.dump().contains("slide_3.png"));
    r.run("click slide_1.png\nkey cmd+a\nrclick slide_3.png\nwait 0.3");
    assert!(r.h.tree().find("popup/media.importSequence").is_some(), "{}", r.h.dump());
    r.run("click popup/media.importSequence");
    r.until("the import", |r| !r.p().media.is_empty());
    assert_eq!(shape(&r), [9]);
    assert!(r.p().media.values().next().unwrap().name.contains("slide_1-9"), "{:?}", r.p().media.values().next().unwrap().name);
    take_back(&mut r);
    r.run("click slide_1.png\nkey cmd+a\ncommand media.import");
    r.until("the import", |r| !r.p().media.is_empty());
    assert_eq!(shape(&r), vec![1; 9]);
}
/// Bins inside bins: Shoot > Day01 > CamA, with an item in each, and a timeline of the innermost.
fn nested(name: &str) -> (Rig, [Id; 3], [Id; 3]) {
    let mut ids = ([0; 3], [0; 3]);
    let r = Rig::with(name, View::Pool, |d, p| {
        let mut up = 0;
        for (k, n) in ["Shoot", "Day01", "CamA"].into_iter().enumerate() {
            let b = p.new_id();
            p.bins.push(Bin { id: b, name: n.into(), parent: up, ..Default::default() });
            (ids.0[k], up) = (b, b);
        }
        for (k, (n, bin)) in [("one", ids.0[0]), ("two", ids.0[1]), ("three", ids.0[2])].into_iter().enumerate() {
            let path = d.touch(&format!("{n}.mov"));
            let m = p.add_media(media(n, "", "rec709", path));
            p.media_mut(m).unwrap().bin = bin;
            ids.1[k] = m;
        }
        let c = Clip { id: p.new_id(), media: ids.1[2], name: "three".into(), dur: Time::SECOND, ..Default::default() };
        let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    });
    (r, ids.0, ids.1)
}
/// A search finds what lies in bins inside the bin that is named (media-search-sort), in the field, in a smart bin and in its number.
#[test]
fn a_bin_that_is_searched_has_what_its_bins_hold() {
    let (mut r, _, _) = nested("nestedsearch");
    let call = |r: &Rig, a: serde_json::Value| r.s.app.call(&pn_commands::Ctx::none(), "media_set", a).unwrap().json;
    for (q, want) in [("bin:shoot", &["one", "three", "two"][..]), ("bin:day01", &["three", "two"]), ("bin:=day01", &["two"]), ("bin:shoot/day", &["three", "two"]), ("bin:shoot/day01/cama", &["three"])] {
        r.run(&format!("set tools/search {q}"));
        let mut got = r.names();
        got.sort();
        assert_eq!(got, want, "{q}");
        // the same as agents find
        let found = r.s.app.call(&pn_commands::Ctx::none(), "media_get", serde_json::json!({"text": q})).unwrap().json;
        assert_eq!(found["total"], want.len(), "{q}");
        r.run("set tools/search x\nkey escape");
        let b = call(&r, serde_json::json!({"op": "bin_create", "name": "Found", "query": q}))["bin"].as_u64().unwrap();
        let row = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.contains("/rows/") && n.label == "Found").map(|n| n.value.clone());
        r.until("its number", |r| row(r).is_some_and(|v| v == want.len().to_string()));
        r.h.ui.post(pn_views::browser::pool::OpenBin(b));
        r.idle();
        r.idle();
        let mut got = r.names();
        got.sort();
        assert_eq!(got, want, "a smart bin: {q}");
        r.s.app.engine.doc.undo();
        r.h.ui.post(pn_views::browser::pool::OpenBin(0));
        r.idle();
    }
    // the label of an item is a word of the search too
    let m = r.by_name("three").id;
    call(&r, serde_json::json!({"op": "set", "ids": [format!("media:{m}")], "values": {"label": "blue"}}));
    for (q, want) in [("label:blue", 1), ("label:=blue", 1), ("label:navy", 0), ("label:any", 1), ("-label:any", 2)] {
        r.run(&format!("set tools/search {q}"));
        let n = r.names().iter().filter(|n| *n != "T").count();
        assert_eq!(n, want, "{q}: {:?}", r.names());
    }
}
/// Reveal in the pool (media-find-links): the bin of the item is open and in sight, whatever was folded or searched, and the item is chosen and in
/// sight; in the Finder it is its file that is shown.
#[test]
fn a_clip_is_found_in_its_bin_and_in_the_finder() {
    let (mut r, [shoot, day, cam], [one, _, three]) = nested("reveal");
    let shown = |r: &Rig, id: Id| r.h.tree().nodes.iter().any(|n| n.path.contains("/rows/") && n.role == pn_ui::prelude::Role::TreeItem && n.label == r.p().bins.iter().find(|b| b.id == id).unwrap().name);
    // everything is folded away, and a search hides the rest
    let fold = |r: &mut Rig, name: &str| {
        let row = r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::TreeItem && n.label == name).unwrap_or_else(|| panic!("no {name}\n{}", r.h.dump())).path.clone();
        r.run(&format!("click {}/open", row.strip_suffix("/row").unwrap()));
    };
    fold(&mut r, "Day01");
    fold(&mut r, "Shoot");
    assert!(!shown(&r, day) && !shown(&r, cam), "{}", r.h.dump());
    r.run("set tools/search nothinglikeit");
    let clip = r.p().active().unwrap().video[0].clips[0].id;
    r.s.sel.replace(Obj::Clip(clip));
    r.s.hold();
    r.idle();
    r.run("command go.reveal");
    r.idle();
    assert_eq!(r.s.media.bin, cam, "its bin is open");
    assert_eq!(r.names(), ["three"]);
    assert_eq!(r.s.sel.to_vec(), [Obj::Media(three)]);
    assert!(shown(&r, shoot) && shown(&r, day) && shown(&r, cam), "the bin is in sight\n{}", r.h.dump());
    let card = r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::GridItem && n.label == "three").unwrap_or_else(|| panic!("{}", r.h.dump()));
    assert!(card.flags.has(pn_ui::prelude::Flags::SELECTED) && !r.h.dump().lines().any(|l| l.contains(&*card.path) && l.ends_with("offscreen")), "{card:?}");
    // in the Finder: the file of the item, of a clip, of several
    let paths = |r: &mut Rig| r.h.platform().log.iter().filter_map(|l| l.strip_prefix("reveal ").map(str::to_string)).collect::<Vec<_>>();
    let file = |r: &Rig, i: Id| r.p().media[&i].path.clone();
    r.run("command media.show");
    assert_eq!(paths(&mut r), [file(&r, three)]);
    r.s.sel.replace(Obj::Clip(clip));
    r.s.hold();
    r.idle();
    r.run("command media.show");
    assert_eq!(paths(&mut r)[1..], [file(&r, three)]);
    r.s.sel.set(vec![Obj::Media(one), Obj::Media(three)]);
    r.s.hold();
    r.idle();
    r.run("command media.show");
    assert_eq!(paths(&mut r)[2..], [file(&r, one), file(&r, three)]);
    r.s.sel.clear();
    r.s.sub.clear();
    r.s.held = true;
    r.idle();
    assert_eq!(r.h.ui.cmds.reason("media.show").as_deref(), Some("Nothing is selected"), "nothing to show");
}
/// media-import: files that are dropped on the pool come into it: a picture, a sound, what lies in a folder; a file that is none of them is said and nothing comes of it.
#[test]
fn dropped_files_arrive_in_the_pool() {
    use pn_ui::prelude::{DragPhase, Event, vec2};
    let mut r = Rig::with("arrive", View::Pool, |_, _| {});
    let d = r._dir.0.clone();
    std::fs::write(d.join("plate.png"), pn_ui::render::png::encode_rgba(32, 18, &[90u8; 32 * 18 * 4])).unwrap();
    std::fs::write(d.join("tone.wav"), wav(1)).unwrap();
    std::fs::create_dir_all(d.join("Day 1")).unwrap();
    std::fs::write(d.join("Day 1/second.png"), pn_ui::render::png::encode_rgba(32, 18, &[40u8; 32 * 18 * 4])).unwrap();
    std::fs::write(d.join("broken.mov"), b"no movie").unwrap();
    let paths: Vec<_> = ["plate.png", "tone.wav", "Day 1", "broken.mov"].iter().map(|n| d.join(n).to_string_lossy().to_string().into()).collect();
    let before = r.s.app.engine.doc.position().0;
    // over it nothing has come yet
    r.h.event(Event::Files { phase: DragPhase::Over, pos: vec2(700.0, 400.0), paths: paths.clone() });
    r.idle();
    r.idle();
    assert!(r.p().media.is_empty());
    r.h.event(Event::Files { phase: DragPhase::Drop, pos: vec2(700.0, 400.0), paths });
    r.until("the files", |r| r.p().media.len() == 3);
    for _ in 0..30 {
        r.idle();
    }
    let p = r.p();
    let mut v: Vec<(String, bool, bool)> = p.media.values().map(|m| (m.name.clone(), m.info.has_video(), !m.info.audio.is_empty())).collect();
    v.sort();
    assert_eq!(v, [("plate.png".into(), true, false), ("second.png".into(), true, false), ("tone.wav".into(), false, true)]);
    // a folder is a bin, as it is by the command
    let second = p.media.values().find(|m| m.name == "second.png").unwrap().bin;
    assert_eq!(p.bins.iter().find(|b| b.id == second).map(|b| b.name.as_str()), Some("Day 1"));
    // they are seen there
    for n in ["plate.png", "tone.wav"] {
        assert!(r.h.tree().nodes.iter().any(|x| x.path.contains("pool/grid") && x.path.ends_with(&format!("/{n}"))), "{n}: {}", r.h.dump());
    }
    // the one that could not be read is named
    let said = r.s.notices.iter().map(|n| n.text.clone()).chain(r.s.tasks.list().iter().map(|t| format!("{:?} {}", t.state(), t.note()))).collect::<Vec<_>>().join(" | ");
    assert!(said.contains("broken.mov"), "{said}");
    // one step
    assert_eq!(r.s.app.engine.doc.position().0, before + 1);
    assert!(r.s.app.engine.doc.undo());
    assert!(r.p().media.is_empty());
}
