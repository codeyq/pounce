//! Keys and words of film on the Photo page: a key means what it means everywhere, and what is of film does nothing there and says why.
use pn_base::*;
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Shortcut, Ui};
use pn_views::photo_keys::{Here, of};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;

type Id = pn_base::Id;
struct Rig {
    sh: Shell,
    h: Headless,
    /// The photos of the album.
    c: Vec<Id>,
    dir: PathBuf,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// So many photos in an album; the first is looked at. None: the page as it is before there are any.
    fn new(name: &str, (w, h): (f32, f32), photos: usize, lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-photo-keys-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, c: vec![], dir, _home };
        r.settle();
        if photos > 0 {
            let files: Vec<PathBuf> = (0..photos).map(|i| r.picture(&format!("DSC_05{:02}.png", i + 10), if i == 1 { (160, 240) } else { (240, 160) })).collect();
            let ids: Vec<Value> = r.call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
            let o = r.call("photo", json!({"op": "album", "name": "Real", "ids": ids}));
            r.c = o["added"].as_array().unwrap().iter().map(|c| id_of(&c["clip"]).unwrap()).collect();
            r.call("timeline", json!({"op": "activate", "timeline": o["album"]}));
            r.settle();
            r.look(0);
        }
        r
    }
    fn large(name: &str) -> Rig {
        Rig::new(name, (1728.0, 1117.0), 3, Lang::En)
    }
    fn picture(&self, name: &str, (w, h): (u32, u32)) -> PathBuf {
        let f = self.dir.join(name);
        let px = (0..w * h).map(|k| [0.4 + 0.1 * (k % w) as f32 / w as f32; 3]).map(|[a, b, c]| [a, b, c, 1.0]).collect();
        pn_media::save_image(&f, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        f
    }
    /// A film of three clips of 2 s in the same project, on the Edit page, its second clip chosen.
    fn film(&mut self) -> (Id, Vec<Id>) {
        self.run("command page.edit");
        let g = json!({"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "2"});
        let o = self.call("timeline", json!({"op": "create", "name": "Film", "rate": "25"}));
        (0..3).for_each(|_| drop(self.call("place", json!({"source": g, "mode": "append"}))));
        self.settle();
        let q = self.sh.s.seq().unwrap_or_else(|| panic!("{o}")).clone();
        let v: Vec<Id> = q.video[0].clips.iter().map(|c| c.id).collect();
        self.sh.s.click(Obj::Clip(v[1]), None);
        self.settle();
        (q.id, v)
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    fn look(&mut self, i: usize) {
        self.sh.s.reach(self.c[i]);
        self.settle();
    }
    /// What the hint line answers to a key.
    fn says(&mut self, key: &str) -> String {
        self.run(&format!("key {key}"));
        self.said()
    }
    fn said(&self) -> String {
        self.h.ui.said().map(|s| s.0.to_string()).unwrap_or_default()
    }
    fn texts(&mut self) -> Vec<(String, Rect)> {
        let Rig { sh, h, .. } = self;
        h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).iter().map(|t| (t.text.to_string(), t.rect)).collect()
    }
    fn at(&self, ends: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(ends)).map(|n| n.rect).unwrap_or_else(|| panic!("{ends}\n{}", self.h.dump()))
    }
    fn key_of(&self, id: &str) -> String {
        self.h.ui.cmds.shortcut(id).unwrap().label()
    }
    /// What no key of film changes.
    fn seen(&self) -> impl PartialEq + std::fmt::Debug + use<> {
        let s = &self.sh.s;
        let doc = &s.app.engine.doc;
        let p = doc.snapshot();
        let photos: Vec<(Id, Id, bool, Time)> = p.sequences.values().flat_map(|q| q.tracks().flat_map(|t| t.clips.iter().map(|c| (q.id, c.id, c.enabled, c.start)).collect::<Vec<_>>()).collect::<Vec<_>>()).collect();
        let time = (s.playback().position(), s.playback().is_playing(), s.app.engine.source.is_playing());
        ((s.page, s.seq().map(|q| q.id), s.sel.to_vec(), s.solo.len()), time, photos, (doc.history().len(), doc.position(), doc.changes()), (s.toggles.clone(), s.overlays.clone()), self.h.ui.any_popup())
    }
}
/// What has a key and changes something of what is looked at in this test, as it should: photos are gone to, starred, rejected, taken out, doubled; pages and projects change; ways to look.
const MAY: &[&str] = &[
    "selection.", "step.", "go.", "number.", "page.", "project.", "edit.", "viewer.", "view.", "app.", "agent.", "panel.", "param.", "window.", "find.open", "menu.subject", "pointer.menu", "ui.", "layout.reset", "media.", "job.", "version.", "grade.fromPrev", "photo.", "object.enable", "object.remove", "object.removeClose",
    "object.cut", "object.copy", "object.paste", "object.pasteOnto", "object.duplicate", "object.edit", "object.open", "object.reset", "object.why", "object.address", "pick.color", "favourite.", "memory.",
];
/// A microphone is not opened by a test, whatever else is wrong.
const NEVER: &[&str] = &["audio.record", "capture.record", "capture.liveGrade"];

/// Every key of the registry, pressed with a photo chosen: what is of film changes nothing, plays nothing, makes no step, leaves the page and says why; everything else is of photos,
/// of the window, or on the list above.
#[test]
fn no_key_of_film_touches_photos() {
    let mut r = Rig::large("every");
    let (mut bad, mut pressed) = (vec![], 0);
    for d in pn_views::registry::CMDS.iter().filter(|d| !d.keys.is_empty()) {
        let film = matches!(of(d.id), Some(Here::Film | Here::Off));
        for key in d.keys.split(", ") {
            if !film && MAY.iter().any(|m| d.id == *m || m.ends_with('.') && d.id.starts_with(m)) {
                continue;
            }
            if NEVER.contains(&d.id) && r.h.ui.cmds.reason(d.id).is_none() {
                bad.push(format!("{key} ({}) would open a device", d.id));
                continue;
            }
            pressed += 1;
            let before = r.seen();
            r.run("mouse 800 400");
            r.run(&format!("key {key}"));
            let (said, film_said) = (r.said(), r.h.ui.cmds.reason(d.id).is_some());
            if film && !(film_said && said.contains("nly for film")) {
                bad.push(format!("{key} ({}) says: {said}", d.id));
            }
            if r.seen() != before {
                bad.push(format!("{key} ({})\n  {before:?}\n  {:?}", d.id, r.seen()));
                r = Rig::large("every");
            }
        }
    }
    assert!(pressed > 120, "{pressed} keys");
    assert!(bad.is_empty(), "{} of {pressed}:\n{}", bad.len(), bad.join("\n"));
}
/// K held with J or L is slow motion on the pages of film: an album does not play by that either. And the space bar, held and let go.
#[test]
fn nothing_plays() {
    let mut r = Rig::large("plays");
    r.run("keydown k\nkeydown l\nwait 1.2\nkeyup l\nkeyup k");
    r.run("keydown space\nwait 1.0\nkeyup space");
    assert!(!r.sh.s.playback().is_playing() && r.sh.s.clip_under_playhead().map(|c| c.id) == Some(r.c[0]));
    // an agent that plays it: the photo that is chosen stays the one that is seen
    r.sh.s.playback().play(1.0);
    r.settle();
    assert!(!r.sh.s.playback().is_playing());
    assert_eq!(r.sh.s.clip_under_playhead().map(|c| c.id), r.sh.s.target_clip().map(|c| c.id));
}
/// The photo in the viewer is chosen whatever was pressed: keys mean it after Esc too, and Esc still leaves a panel that fills the page.
#[test]
fn the_photo_in_the_viewer_is_chosen() {
    let mut r = Rig::large("chosen");
    r.look(1);
    for k in ["escape", "escape", "escape", "shift+cmd+a", "space", "l", "escape"] {
        r.run(&format!("key {k}"));
        assert_eq!((r.sh.s.sel.to_vec(), r.sh.s.clip_under_playhead().map(|c| c.id)), (vec![Obj::Clip(r.c[1])], Some(r.c[1])), "{k}");
    }
    r.run("key r");
    assert!(pn_views::photo_crop::editing(&r.sh.s).is_some(), "{}", r.said());
    r.run("key escape");
    r.run("mouse 800 400\nkey `");
    assert!(r.sh.s.win.max.is_some());
    r.run("key escape");
    assert!(r.sh.s.win.max.is_none() && r.sh.s.sel.to_vec() == [Obj::Clip(r.c[1])]);
}
/// Film that plays stops when the photos are opened; what is of film can be used again behind that, under its own names.
#[test]
fn film_stops_and_comes_back() {
    let mut r = Rig::large("stops");
    let (film, v) = r.film();
    r.sh.s.playback().play(1.0);
    r.settle();
    assert!(r.sh.s.playback().is_playing() && r.h.ui.cmds.reason("cut.split").is_none());
    r.run("command page.photo");
    assert!(!r.sh.s.playback().is_playing() && r.sh.s.seq().is_some_and(|q| q.album));
    assert_eq!(r.sh.s.clip_under_playhead().map(|c| c.id), r.sh.s.target_clip().map(|c| c.id), "the photo in the viewer is the one that is chosen");
    assert!(r.h.ui.cmds.reason("cut.split").is_some() && r.h.ui.cmds.label("viewer.bypass") == "Hide all edits");
    r.run("command page.edit");
    assert_eq!((r.sh.s.seq().map(|q| q.id), r.sh.s.sel.to_vec()), (Some(film), vec![Obj::Clip(v[1])]));
    assert!(r.h.ui.cmds.reason("cut.split").is_none() && r.h.ui.cmds.label("viewer.bypass") == "Bypass everything" && r.h.ui.cmds.label("media.import") == "Import media");
    r.run("key space");
    assert!(r.sh.s.playback().is_playing());
}
/// A film and no photos: nothing of the film is on the page, no key changes it where nobody sees it, and it is as it was when one goes back.
#[test]
fn a_film_is_not_changed_from_an_empty_page() {
    let mut r = Rig::new("empty-film", (1728.0, 1117.0), 0, Lang::En);
    let (film, v) = r.film();
    r.sh.s.place_playhead(Time::from_secs(2.5), false);
    r.settle();
    let t = r.sh.s.playback().position();
    r.run("command page.photo");
    assert!(r.sh.s.seq().is_none() && r.sh.s.sel.is_empty() && r.sh.s.target_clip().is_none());
    let steps = |r: &Rig| (r.sh.s.app.engine.doc.history().len(), r.sh.s.app.engine.doc.snapshot().seq(film).unwrap().clone());
    let before = steps(&r);
    for k in ["backspace", "shift+backspace", "d", "cmd+x", "cmd+d", "r", "3", "8", "b", "x", "cmd+t", "cmd+e", "alt+cmd+e", "right", "down", "end", ";", "v", "alt+cmd+r", "shift+1", "cmd+v", "]", "space"] {
        r.run(&format!("key {k}"));
        assert!(steps(&r) == before && r.sh.s.page == Page::Photo && !r.sh.s.playback().is_playing(), "{k}: {}", r.said());
        assert!(!r.said().contains("timeline"), "{k}: {}", r.said());
    }
    assert!(r.says("cmd+e").contains("No photos yet"));
    r.run("key escape");
    r.run("command page.edit");
    assert_eq!((r.sh.s.seq().map(|q| q.id), r.sh.s.sel.to_vec(), r.sh.s.playback().position()), (Some(film), vec![Obj::Clip(v[1])], t));
    // photos that come while it is so: their album opens, and the film is still the one that one goes back to
    let other = r.call("timeline", json!({"op": "create", "name": "Other", "rate": "25"}));
    r.call("timeline", json!({"op": "activate", "timeline": format!("timeline:{film}")}));
    r.settle();
    r.run("command page.photo");
    let f = r.picture("one.png", (240, 160));
    r.call("media_import", json!({"paths": [f]}));
    r.settle();
    assert!(r.sh.s.seq().is_some_and(|q| q.album), "{other}\n{}", r.h.dump());
    r.run("command page.edit");
    assert_eq!(r.sh.s.seq().map(|q| q.id), Some(film));
}
/// A key that a photographer knows from elsewhere names the key that does it here, whichever the person gave it.
#[test]
fn what_was_meant_is_named() {
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(&format!("meant{lang:?}"), (1728.0, 1117.0), 3, lang);
        let film = if lang == Lang::En { "Only for film" } else { "只用于影片" };
        for (key, id, what) in [("x", "object.enable", ["Reject", "弃用"]), ("\\", "viewer.compare", ["Before and after", "前后对比"]), ("g", "viewer.lightbox", ["All photos", "所有照片"]), ("u", "object.enable", ["Reject", "弃用"])] {
            let (said, want) = (r.says(key), r.key_of(id));
            assert!(said.contains(film) && said.contains(what[(lang == Lang::Zh) as usize]) && said.ends_with(&want), "{key}: {said} ({want})");
        }
        // what takes the stars off is the number of them
        let said = r.says("0");
        assert!(said.ends_with("1 – 5"), "{said}");
        r.run("key 3");
        let said = r.says("0");
        assert!(said.ends_with(&r.key_of("number.3")) && said.contains(film), "{said}");
        // a rejected one is taken back
        r.run("key d");
        assert!(r.says("u").contains(["Take the photo back", "取消弃用"][(lang == Lang::Zh) as usize]), "{}", r.said());
        r.run("key d");
        r.h.ui.cmds.bind("object.enable", vec![Shortcut::parse("f5").unwrap()]);
        assert!(r.says("x").ends_with("F5"), "{}", r.said());
        // and so says what is hidden how it is shown again
        let said = r.says("p");
        assert!(said.contains(&r.key_of("viewer.bypass")) && r.sh.s.toggles.bypass && said.contains(["edits are hidden", "隐藏"][(lang == Lang::Zh) as usize]), "{said}");
        r.run("key p");
        assert!(!r.sh.s.toggles.bypass);
        // what finder a photo has stands in its menu
        assert!(r.says("cmd+r").contains(["in the menu of the photo", "在照片的菜单里"][(lang == Lang::Zh) as usize]), "{}", r.said());
    }
}
/// Edits that are hidden are shown when something is changed that could not be seen.
#[test]
fn hidden_edits_come_back_with_a_change() {
    let mut r = Rig::large("hidden");
    r.run("key p");
    r.run("click photo.tabs/photo.detail");
    r.run("click inspector/photo/clarity/value\nkey cmd+a\ntype 40\nkey enter");
    assert!(!r.sh.s.toggles.bypass);
}
/// ⌘K with nothing typed offers what is done with photos; something of film that is typed is found, with the reason why it cannot be used.
#[test]
fn the_palette_begins_with_photos() {
    let rows = |r: &Rig| -> Vec<(String, String, bool)> {
        let t = r.h.tree().nodes.iter().filter(|n| n.path.contains("palette") && n.role == pn_ui::prelude::Role::MenuItem);
        t.map(|n| (n.path.rsplit('/').next().unwrap().to_string(), format!("{} {}", n.label, n.value), n.reason.is_empty())).collect()
    };
    for photos in [3, 0] {
        let mut r = Rig::new(&format!("palette{photos}"), (1728.0, 1117.0), photos, Lang::En);
        // (what was used last is offered as well, where it can be used)
        r.h.ui.persist.set("palette/recent", "cut.split\nphoto.group\ntransition.add");
        r.run("key cmd+k");
        let v = rows(&r);
        assert!(v.len() >= 10, "{v:?}\n{}", r.h.dump());
        for (id, name, _) in &v {
            let h = of(id);
            assert!(h.is_some() && h != Some(Here::Film), "{id}: {name}\n{v:?}");
        }
        assert!(v.iter().take(if photos > 0 { 10 } else { 4 }).all(|x| matches!(of(&x.0), Some(Here::Photos | Here::Coming)) && x.2), "{v:?}");
        r.run("type split");
        let v = rows(&r);
        let split = v.iter().find(|x| x.0 == "cut.split").unwrap_or_else(|| panic!("{v:?}"));
        assert!(!split.2 && r.h.tree().nodes.iter().any(|n| n.path.ends_with("cut.split") && n.reason.starts_with("Only for film")), "{v:?}");
        r.run("key escape\nkey escape");
        r.run("key cmd+k\ntype cross dissolve");
        let v = rows(&r);
        assert!(v.iter().any(|x| x.0.starts_with("transition:")) && v.iter().filter(|x| x.0.starts_with("transition:")).all(|x| !x.2), "{v:?}");
        r.run("key escape\nkey escape");
    }
}
/// The page before there are photos says how they come, in the middle, and nothing of film.
#[test]
fn an_empty_page_says_how_photos_come() {
    const FILM: [&[&str]; 2] = [&["imeline", "clip", "Shots", "track", "no album yet", "in no album"], &["时间线", "片段", "镜头", "轨道", "不在相册"]];
    for (lang, says) in [(Lang::En, ["No photos yet", "Drop photos here", "Import photos"]), (Lang::Zh, ["还没有照片", "拖到这里", "导入照片"])] {
        for size in [(1728.0, 1117.0), (1280.0, 800.0)] {
            for film in [false, true] {
                let mut r = Rig::new(&format!("empty{lang:?}{film}{}", size.0), size, 0, lang);
                if film {
                    r.film();
                    r.run("command page.photo");
                }
                let texts = r.texts();
                let of: Vec<&String> = texts.iter().map(|t| &t.0).filter(|t| FILM[(lang == Lang::Zh) as usize].iter().any(|w| t.contains(w))).collect();
                assert!(of.is_empty(), "{of:?}");
                let viewer = r.at("viewer/panel");
                for t in says {
                    let at = texts.iter().find(|x| x.0.contains(t) && viewer.contains(x.1.center())).unwrap_or_else(|| panic!("{t}: {texts:?}")).1;
                    assert!((at.cx() - viewer.cx()).abs() < 160.0 && (at.cy() - viewer.cy()).abs() < 100.0, "{t}: {at:?} in {viewer:?}");
                }
                // once: the column and the strip say nothing else
                assert_eq!(texts.iter().filter(|x| x.0.contains(says[0])).count(), 1, "{texts:?}");
                // and it is a button
                let b = r.h.tree().nodes.iter().find(|n| n.path.contains("viewer") && n.command == "media.import").map(|n| n.reason.clone());
                assert_eq!(b.as_deref(), Some(""), "{}", r.h.dump());
            }
        }
    }
}
/// Photos that are dropped onto the empty page come into an album, which opens.
#[test]
fn photos_are_dropped_onto_the_page() {
    use pn_ui::prelude::{DragPhase, Event};
    let mut r = Rig::new("drop", (1728.0, 1117.0), 0, Lang::En);
    let f = r.picture("one.png", (240, 160));
    let (pos, paths) = (r.at("viewer/panel").center(), vec![f]);
    r.h.event(Event::Files { phase: DragPhase::Over, pos, paths: paths.clone() });
    r.settle();
    r.h.event(Event::Files { phase: DragPhase::Drop, pos, paths });
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while r.sh.s.seq().is_none() && std::time::Instant::now() < end {
        r.settle();
        std::thread::sleep(std::time::Duration::from_millis(5))
    }
    let q = r.sh.s.seq().unwrap_or_else(|| panic!("{}", r.h.dump()));
    assert!(q.album && q.video[0].clips.len() == 1);
}
/// "This photo" of a group shows what its group does beside each row that it changes, so that nobody takes it for lost: on the row, beside the slider that stays at its own.
#[test]
fn this_photo_says_what_its_group_does() {
    for (lang, size) in [(Lang::En, (1728.0, 1117.0)), (Lang::En, (1280.0, 800.0)), (Lang::Zh, (1280.0, 800.0))] {
        let mut r = Rig::new(&format!("group{lang:?}{}", size.0), size, 4, lang);
        let v: Vec<String> = [0, 2].map(|i| format!("clip:{}", r.c[i])).to_vec();
        r.call("grade_group", json!({"op": "add", "clips": v, "name": "G", "timeline": "Real"}));
        r.call("photo", json!({"op": "edit", "ids": [v[0]], "values": {"exposure": 1.62, "contrast": -20, "clarity": 40, "saturation": 15, "blue_hue": 30, "black_and_white": 100}}));
        r.settle();
        r.look(0);
        let said = |r: &Rig| -> Vec<(String, Rect)> { r.h.tree().nodes.iter().filter(|n| n.path.contains("inspector") && n.path.ends_with("group") && n.role == pn_ui::prelude::Role::Text).map(|n| (n.label.clone(), n.rect)).collect() };
        assert!(said(&r).is_empty(), "the group is lit: its sliders say it. {:?}", said(&r));
        r.run("click parts/part.who/alone");
        r.run("click photo.tabs/photo.light");
        let g = if lang == Lang::En { "Group" } else { "分组" };
        let v = said(&r);
        assert_eq!(v.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), [format!("{g} +1.62"), format!("{g} −20")], "{}", r.h.dump());
        // it is drawn between the name and the slider, over neither
        let texts = r.texts();
        for (key, n) in [("exposure", "+1.62"), ("contrast", "−20")] {
            let slider = r.at(&format!("photo/{key}/slider"));
            let row = |t: &&(String, Rect)| (t.1.cy() - slider.cy()).abs() < 4.0;
            let at = texts.iter().filter(row).find(|t| t.0.ends_with(n)).unwrap_or_else(|| panic!("{n}: {texts:?}")).1;
            let name = texts.iter().filter(row).filter(|t| t.1.x < at.x && !t.0.ends_with(n)).map(|t| t.1.r()).fold(0.0, f32::max);
            assert!(name > 0.0 && at.x >= name + 1.0 && at.r() <= slider.x, "{key}: {at:?} behind {name}, before {slider:?}");
        }
        let own = |r: &Rig, k: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("photo/{k}/value"))).unwrap().value.clone();
        assert!(own(&r, "exposure").starts_with("0.00"), "{}", own(&r, "exposure"));
        for (tab, want) in [("detail", vec!["+40"]), ("colour", vec!["+15", if lang == Lang::En { "On" } else { "开" }])] {
            r.run(&format!("click photo.tabs/photo.{tab}"));
            let v = said(&r);
            assert!(v.iter().map(|x| x.0.trim_start_matches(g).trim()).eq(want.iter().copied()), "{tab}: {v:?}\n{}", r.h.dump());
        }
        // (the colour of the mixer that is lit)
        if size.1 > 1000.0 {
            r.run("click inspector/photo/photo.blue");
            assert!(said(&r).iter().any(|x| x.0.ends_with("+30")), "{:?}\n{}", said(&r), r.h.dump());
        }
        // a photo in no group has none of it
        r.look(3);
        assert!(said(&r).is_empty());
    }
}
/// Photos are rendered by ⌘E the first time too: how is asked where it always is.
#[test]
fn the_first_render_asks_how() {
    let mut r = Rig::large("render");
    r.run("key cmd+e");
    assert!(r.h.tree().nodes.iter().any(|n| n.label == "Render this photo…"), "{}", r.h.dump());
    assert!(!r.said().contains("once"), "{}", r.said());
    r.run("key escape");
    assert!(!r.h.ui.any_popup());
}
/// Tab goes through the rows that are there, in their order.
#[test]
fn tab_goes_to_a_row_that_is_there() {
    let mut r = Rig::large("tab");
    // (the Inspector of the pages of film was open before)
    r.film();
    r.run("command page.photo");
    r.run("click photo.tabs/photo.light");
    r.look(0);
    let mut seen = vec![];
    for k in ["tab", "tab", "tab", "shift+tab"] {
        r.run(&format!("key {k}"));
        let a = r.h.ui.subject().to_string();
        assert!(r.h.tree().nodes.iter().any(|n| n.path.contains("inspector/") && n.addr == a), "{k}: {a}\n{}", r.h.dump());
        seen.push(a.rsplit('.').next().unwrap().to_string())
    }
    assert_eq!(seen, ["exposure", "contrast", "highlights", "contrast"]);
    // in another tab, whose rows are no parameters of one thing
    r.run("click photo.tabs/photo.detail");
    r.look(1);
    r.run("key tab");
    let a = r.h.ui.subject().to_string();
    assert!(a.contains("sharpening"), "{a}");
    r.run("key tab\nkey tab");
    assert!(r.h.ui.subject().contains("sharpening_masking"), "{}", r.h.ui.subject());
}
/// The words of this page are those of photographers, on this page alone.
#[test]
fn words_of_photographers() {
    let mut r = Rig::large("words");
    let label = |r: &Rig, id: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("bottom/{id}"))).map(|n| n.label.clone()).unwrap_or_default();
    assert_eq!(["viewer.key", "viewer.bypass", "viewer.limits"].map(|id| label(&r, id)), ["Show mask", "Hide all edits", "Clipping warning"]);
    let filter = r.h.tree().nodes.iter().find(|n| n.path.ends_with("shots.filter")).unwrap().label.clone();
    assert_eq!(filter, "Filter and order");
    r.run("click photo/shots/tools/shots.filter");
    r.run("hover photo/shots/tools/popup/sub.0\nwait 0.6");
    let items: Vec<String> = r.h.tree().nodes.iter().map(|n| n.label.clone()).filter(|l| l.starts_with("At least")).collect();
    assert_eq!(items, ["At least 5 stars", "At least 4 stars", "At least 3 stars", "At least 2 stars", "At least 1 star"]);
    r.run("key escape\nkey escape\nkey escape");
    r.film();
    assert_eq!(["viewer.key", "viewer.bypass"].map(|id| label(&r, id)), ["Show key", "Bypass everything"]);
}
/// A name that has no room below its photo keeps what tells it from the others.
#[test]
fn names_in_the_strip_keep_their_number() {
    let mut r = Rig::new("names", (1280.0, 800.0), 5, Lang::En);
    r.run("mouse 640 300");
    let strip = r.at("shots/panel");
    let cell = r.h.tree().nodes.iter().find(|n| n.path.contains("shots/") && n.addr == format!("clip:{}", r.c[1])).unwrap().rect;
    let texts = r.texts();
    let name = &texts.iter().find(|t| strip.contains(t.1.center()) && t.1.x >= cell.x - 1.0 && t.1.r() <= cell.r() + 1.0).unwrap_or_else(|| panic!("{texts:?}")).0;
    assert!(name.ends_with("11") && !name.contains(".png"), "{name} in {cell:?}");
}
/// The hint of a slider says as much as there is room for, and is not cut in the middle of a word.
#[test]
fn the_hint_of_a_slider_is_whole() {
    for size in [(1728.0, 1117.0), (1280.0, 800.0)] {
        let mut r = Rig::new(&format!("hint{}", size.0), size, 3, Lang::En);
        r.run("click photo.tabs/photo.light");
        r.run("hover inspector/photo/mid_detail/slider");
        let bar = r.at("bottom/hint");
        let shown: Vec<String> = r.texts().into_iter().filter(|t| t.1.y > bar.y && t.0.contains("Drag")).map(|t| t.0).collect();
        assert!(shown.len() == 1 && !shown[0].contains('…'), "{size:?}: {shown:?}");
        assert!(size.0 < 1700.0 || shown[0].ends_with("double-click to reset"), "{shown:?}");
    }
}
/// A double-click on the name of a slider puts it back (on the slider too: values_back).
#[test]
fn the_name_of_a_slider_puts_it_back() {
    let mut r = Rig::new("names_back", (1728.0, 1117.0), 3, Lang::En);
    let mut tried = 0;
    for tab in ["photo.light", "photo.colour", "photo.detail", "photo.optics"] {
        let t = format!("photo.tabs/{tab}");
        if !r.h.tree().nodes.iter().any(|n| n.path.ends_with(&t)) {
            continue;
        }
        r.run(&format!("click {t}"));
        let rows: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.role == pn_ui::prelude::Role::Number && n.path.contains("inspector/photo/") && n.path.ends_with("/value") && n.visible.h > 10.0).map(|n| n.path.trim_end_matches("/value").to_string()).collect();
        for row in rows {
            let value = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path == format!("{row}/value")).map(|n| n.value.clone());
            let dot = |r: &Rig| r.h.tree().nodes.iter().any(|n| n.path == format!("{row}/modified"));
            let was = value(&r);
            if dot(&r) || r.h.tree().nodes.iter().any(|n| n.path == format!("{row}/value") && n.flags.has(pn_ui::prelude::Flags::UNAVAILABLE)) {
                continue;
            }
            // (chosen by its name: a click on the number types it, G-43)
            let b = r.h.tree().nodes.iter().find(|n| n.path == row).unwrap().rect;
            let p = vec2(b.x + 22.0, b.y + b.h.min(24.0) * 0.5);
            r.run(&format!("mouse {} {}\ndown {} {}\nup {} {}\nkey ]", p.x, p.y, p.x, p.y, p.x, p.y));
            if !dot(&r) {
                continue;
            }
            r.run(&format!("mouse {} {}", p.x, p.y));
            assert!(r.h.ui.hint().ends_with("double-click to reset"), "{row}: {}", r.h.ui.hint());
            for clicks in [1, 2] {
                r.h.event(pn_ui::core::Event::MouseDown { pos: p, button: pn_ui::core::MouseButton::Left, clicks });
                r.h.event(pn_ui::core::Event::MouseUp { pos: p, button: pn_ui::core::MouseButton::Left });
            }
            r.settle();
            assert!(!dot(&r) && value(&r) == was && !r.h.ui.is_editing(r.h.focus()), "{row}: {was:?}, {:?}", value(&r));
            tried += 1;
        }
    }
    assert!(tried > 12, "{tried}");
}
/// The crop by hand of a photo that is looked at at 100 % shows all of it.
#[test]
fn a_crop_by_hand_shows_the_whole_photo() {
    let mut r = Rig::large("crop");
    r.run("mouse 800 400");
    let zoom = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/zoom")).unwrap().value.clone();
    let fits = zoom(&r);
    r.run("key z");
    let near = zoom(&r);
    assert_ne!(near, fits);
    r.run("key r");
    assert!(pn_views::photo_crop::editing(&r.sh.s).is_some());
    assert_eq!(zoom(&r), fits);
    // it can be looked at from near while it is cropped
    r.run("key alt+z");
    assert_ne!(zoom(&r), fits);
    r.settle();
    assert_ne!(zoom(&r), fits);
}
/// A copied photo that is pasted comes into the album that is open, and lies over no other; where it is already, the key for its settings is named.
#[test]
fn a_pasted_photo_lies_over_no_other() {
    let mut r = Rig::large("paste");
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"exposure": 1}}));
    r.settle();
    r.look(0);
    let clips = |r: &Rig, name: &str| r.sh.s.app.project().sequences.values().find(|q| q.name == name).unwrap().video[0].clips.iter().map(|c| (c.media, c.start)).collect::<Vec<_>>();
    let all = clips(&r, "Real");
    r.run("key cmd+c");
    r.look(1);
    let said = r.says("cmd+v");
    assert!(clips(&r, "Real") == all && said.ends_with(&r.key_of("object.pasteOnto")), "{said}");
    let m = r.call("photo", json!({"op": "album", "name": "Two", "ids": [format!("media:{}", all[2].0)]}));
    r.call("timeline", json!({"op": "activate", "timeline": m["album"]}));
    r.settle();
    r.run("key cmd+v");
    let two = clips(&r, "Two");
    assert_eq!(two.iter().map(|c| c.0).collect::<Vec<_>>(), [all[2].0, all[0].0], "{}", r.said());
    assert_eq!(r.sh.s.target_clip().map(|c| c.media), Some(all[0].0), "and is chosen");
    r.run("key cmd+z");
    assert_eq!(clips(&r, "Two").len(), 1);
}
/// Shapes and mirroring by command are those of the page: no corner is empty, and each is one step.
#[test]
fn shapes_by_command() {
    let mut r = Rig::large("shapes");
    let steps = |r: &Rig| r.sh.s.app.engine.doc.history().len();
    let n = steps(&r);
    r.run("command crop.r11");
    let c = r.sh.s.target_clip().unwrap();
    let q = r.sh.s.seq().unwrap().clone();
    let [_, _, w, h] = pn_commands::tools::photo_part(&q, &c, r.sh.s.f.p.media.get(&c.media).unwrap());
    assert!((w * q.width as f32 - h * q.height as f32).abs() < 2.0 && steps(&r) == n + 1, "{w} {h} {}", r.said());
    r.run("command crop.reset");
    // of one that is turned too: the page takes the crop as it is
    let ids = json!([format!("clip:{}", r.c[0])]);
    r.call("photo", json!({"op": "edit", "ids": ids, "alone": true, "values": {"straighten": 12}}));
    r.settle();
    r.run("command crop.r11");
    let got = r.call("photo", json!({"op": "get", "ids": ids}));
    let crop = got["photos"][0]["crop"].clone();
    assert!(crop.is_array(), "{got}");
    r.call("photo", json!({"op": "edit", "ids": ids, "alone": true, "values": {"crop": crop}}));
    r.settle();
    let n = steps(&r);
    r.run("command clip.flipH");
    let c = r.sh.s.target_clip().unwrap();
    assert!(c.video.float(schemas::clip_video(), "flip_h", Time::ZERO) > 0.5 && steps(&r) == n + 1);
    r.run("command clip.flipH");
    assert!(r.sh.s.target_clip().unwrap().video.float(schemas::clip_video(), "flip_h", Time::ZERO) < 0.5);
}
