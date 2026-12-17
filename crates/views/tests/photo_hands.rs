//! What a hand does on the Photo page: nothing is changed or removed that nobody meant, and the tools do what they say.
use pn_base::*;
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Flags, Headless, Role, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;

type Id = pn_base::Id;
struct Rig {
    sh: Shell,
    h: Headless,
    /// The photos of the album; the first three are one group where it was asked for.
    c: Vec<Id>,
    group: Id,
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
    /// Four photos in an album, the fourth one upright; the first is looked at.
    fn new(name: &str) -> Rig {
        Rig::sized(name, (1728.0, 1117.0))
    }
    fn sized(name: &str, (w, h): (f32, f32)) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-photo-hands-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, c: vec![], group: 0, dir, _home };
        r.settle();
        let files: Vec<PathBuf> = (0..4).map(|i| r.picture(&format!("DSC_07{:02}.png", i + 10), if i == 3 { (160, 240) } else { (240, 160) })).collect();
        let ids: Vec<Value> = r.call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
        let o = r.call("photo", json!({"op": "album", "name": "Real", "ids": ids}));
        r.c = o["added"].as_array().unwrap().iter().map(|c| id_of(&c["clip"]).unwrap()).collect();
        r.call("timeline", json!({"op": "activate", "timeline": o["album"]}));
        r.settle();
        r.look(0);
        r
    }
    /// The same with the first three as one group.
    fn grouped(name: &str) -> Rig {
        let mut r = Rig::new(name);
        let clips: Vec<String> = r.c[..3].iter().map(|c| format!("clip:{c}")).collect();
        let g = r.call("grade_group", json!({"op": "add", "clips": clips, "name": "G", "timeline": "Real"}));
        r.group = id_of(&g["group"]).unwrap();
        r.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"exposure": 0.1}}));
        // (each has something of its own too, as camera RAW has)
        clips.iter().for_each(|c| drop(r.call("photo", json!({"op": "edit", "ids": [c], "alone": true, "values": {"contrast": 2}}))));
        r.settle();
        r.look(0);
        r
    }
    /// Light from left to right, red on top and blue below.
    fn picture(&self, name: &str, (w, h): (u32, u32)) -> PathBuf {
        let f = self.dir.join(name);
        let px = (0..w * h)
            .map(|k| {
                let v = 0.1 + 0.8 * (k % w) as f32 / w as f32;
                if k / w < h / 2 { [v, v * 0.3, v * 0.3, 1.0] } else { [v * 0.3, v * 0.3, v, 1.0] }
            })
            .collect();
        pn_media::save_image(&f, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        f
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..8 {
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
    /// Until something is so, for some seconds (what is looked for in the background).
    fn until(&mut self, f: impl Fn(&Rig) -> bool) -> bool {
        for _ in 0..200 {
            if f(self) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            self.settle();
        }
        f(self)
    }
    fn look(&mut self, i: usize) {
        self.sh.s.reach(self.c[i]);
        self.settle();
    }
    fn said(&self) -> String {
        self.h.ui.said().map(|s| s.0.to_string()).unwrap_or_default()
    }
    fn has(&self, ends: &str) -> bool {
        self.h.tree().nodes.iter().any(|n| n.path.ends_with(ends))
    }
    fn label(&self, text: &str) -> bool {
        self.h.tree().nodes.iter().any(|n| n.label == text)
    }
    fn clip(&self, i: usize) -> ClipRef {
        self.sh.s.app.project().sequences.values().filter(|q| q.album).find_map(|q| q.clip(self.c[i]).cloned()).unwrap_or_else(|| panic!("photo {i} is gone"))
    }
    /// How many photos are in the album.
    fn photos(&self) -> usize {
        self.sh.s.app.project().active().unwrap().video[0].clips.len()
    }
    fn steps(&self) -> (usize, u64) {
        self.sh.s.app.engine.doc.position()
    }
    /// The path of the cell of a photo in the strip.
    fn cell(&self, i: usize) -> String {
        let a = format!("clip:{}", self.c[i]);
        self.h.tree().nodes.iter().find(|n| n.path.contains("shots/") && n.addr == a).unwrap_or_else(|| panic!("{}", self.h.dump())).path.clone()
    }
    /// A place of the photo in the viewer, in shares of what is seen of it.
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let a = self.sh.panels.viewer.shown().expect("a photo is shown").visible();
        (a.x + a.w * x, a.y + a.h * y)
    }
    fn press(&mut self, (x, y): (f32, f32)) {
        self.run(&format!("mouse {x} {y}"));
        self.run(&format!("down {x} {y}\nup {x} {y}"));
    }
    /// A pull by the left button, with a look at what is there before it is let go.
    fn pull(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.take_hold(a, b);
        self.h.mouse_up(b.0, b.1);
        self.settle();
    }
    fn take_hold(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.h.mouse_move(a.0, a.1);
        self.settle();
        self.h.mouse_down(a.0, a.1);
        self.settle();
        for k in 1..=8 {
            self.h.mouse_move(a.0 + (b.0 - a.0) * k as f32 / 8.0, a.1 + (b.1 - a.1) * k as f32 / 8.0);
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        self.settle();
    }
    /// Exposure of the group, and of a photo by itself.
    fn exposure(&self) -> (f32, Vec<f32>) {
        let of = |g: Option<&std::sync::Arc<Grade>>| g.map_or(0.0, |g| g.nodes.iter().map(|n| n.params.f(schemas::node(), schemas::np::EXPOSURE, Time::ZERO)).sum());
        let p = self.sh.s.app.project();
        (of(p.groups.iter().find(|g| g.id == self.group).and_then(|g| g.post.as_ref())), (0..self.c.len()).map(|i| of(self.clip(i).grade.as_ref())).collect())
    }
    fn looks(&self) -> Vec<bool> {
        (0..self.c.len()).map(|i| !pn_commands::tools::photo_looks::now(&self.clip(i)).0.is_empty()).collect()
    }
    /// What is lit: the group (true), or this photo.
    fn group_lit(&self) -> bool {
        let lit = |k: &str| self.h.tree().nodes.iter().any(|n| n.path.ends_with(k) && (n.flags.has(Flags::SELECTED) || n.flags.has(Flags::CHECKED)));
        assert!(lit("part.who/set") != lit("part.who/alone"), "{}", self.h.dump());
        assert_eq!(lit("part.who/set"), self.sh.s.target_node().unwrap().0 == self.group, "what is said is what is changed");
        lit("part.who/set")
    }
    fn spots(&self, i: usize) -> Vec<(u32, bool)> {
        pn_commands::tools::photo_repair::of(&self.clip(i)).iter().map(|s| (s.id, s.off)).collect()
    }
    fn mask(&mut self, a: Value) -> Id {
        let mut v = json!({"op": "mask", "ids": [format!("clip:{}", self.c[0])], "alone": true});
        v.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        let o = self.call("photo", v);
        self.settle();
        o["mask"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap()
    }
    /// The masks that are seen to be chosen.
    fn masks_lit(&self) -> Vec<Id> {
        let of = |p: &str| p.rsplit("parts/part.").next().and_then(|n| n.parse().ok());
        self.h.tree().nodes.iter().filter(|n| n.path.contains("inspector/parts/part.") && (n.flags.has(Flags::SELECTED) || n.flags.has(Flags::CHECKED))).filter_map(|n| of(&n.path)).collect()
    }
    /// A slider of the column is pulled.
    fn slide(&mut self, k: &str) {
        let s = self.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("{k}/slider"))).unwrap_or_else(|| panic!("{k}\n{}", self.h.dump())).rect;
        let y = s.y + s.h * 0.5;
        self.pull((s.x + s.w * 0.5, y), (s.x + s.w * 0.8, y));
    }
    fn node(&self, n: Id) -> Option<Node> {
        self.clip(0).grade.as_ref().and_then(|g| g.node(n).cloned())
    }
}
/// What is lit in a list is seen and changes nothing, however the list is closed; what is chosen is one step (G-81).
#[test]
fn a_list_is_only_looked_at() {
    let mut r = Rig::new("lists");
    r.run("click photo.tabs/photo.colour");
    let item = pn_color::looks::LOOKS[3].id;
    let (steps, before) = (r.steps(), r.sh.s.app.project());
    let same = |r: &Rig, why: &str| assert!(r.steps() == steps && *r.sh.s.app.project() == *before && !r.sh.s.dragging(), "{why}");
    let open = |r: &mut Rig| {
        r.run("click inspector/photo/look/value");
        r.run(&format!("hover look/popup/{item}"));
        for _ in 0..6 {
            r.settle()
        }
        same(r, "what is lit changes nothing");
        assert!(r.sh.s.preview.is_some(), "what is lit is seen")
    };
    open(&mut r);
    r.run("key escape");
    same(&r, "Esc");
    assert!(r.sh.s.preview.is_none());
    open(&mut r);
    r.press((700.0, 300.0));
    same(&r, "a press beside it");
    // (with the keys)
    r.run("click inspector/photo/look/value");
    r.run("key down\nkey down");
    r.settle();
    same(&r, "an arrow");
    assert!(r.sh.s.preview.is_some());
    r.run("key escape");
    same(&r, "Esc behind arrows");
    // the photo goes away under it
    open(&mut r);
    r.look(1);
    same(&r, "another photo");
    r.look(0);
    if r.h.ui.any_popup() {
        r.run("key escape")
    }
    open(&mut r);
    r.run(&format!("click look/popup/{item}"));
    assert!(r.looks() == [true, false, false, false] && r.steps().0 == steps.0 + 1, "what is chosen is one step");
    r.run("key cmd+z");
    assert_eq!(r.looks(), [false; 4], "and goes with one");
}
/// A repair that was just painted, or whose row was pressed, is chosen: ⌫ takes it away and nothing else. While somebody repairs no photo goes.
#[test]
fn a_repair_is_removed_and_no_photo() {
    let mut r = Rig::new("repair");
    r.run("click photo.tabs/photo.repair");
    r.run("click repair.brush");
    let p = r.at(0.5, 0.4);
    r.press(p);
    assert!(r.until(|r| r.spots(0).len() == 1), "{}", r.said());
    r.settle();
    r.run("key backspace");
    assert_eq!((r.spots(0).len(), r.photos()), (0, 4), "what was just painted goes: {}", r.said());
    r.run("key backspace");
    assert_eq!(r.photos(), 4, "no repair is chosen: nothing goes");
    assert!(r.said().to_lowercase().contains("repair"), "and it is said why: {}", r.said());
    // two of them, the first by its row
    for (x, n) in [(0.3, 1), (0.7, 2)] {
        let p = r.at(x, 0.4);
        r.press(p);
        assert!(r.until(|r| r.spots(0).len() == n));
    }
    r.run("key escape");
    r.run("click photo.repair/spot.1");
    r.run("key d");
    assert_eq!((r.spots(0), r.clip(0).enabled), (vec![(1, true), (2, false)], true), "D is the repair's: {}", r.said());
    r.run("key d");
    r.run("key backspace");
    assert_eq!((r.spots(0), r.photos()), (vec![(2, false)], 4), "{}", r.said());
    // what is not seen is not meant: on another tab the keys are the photo's
    r.run("click photo.repair/spot.2");
    r.run("click photo.tabs/photo.light");
    r.run("key d");
    assert_eq!((r.spots(0), r.clip(0).enabled), (vec![(2, false)], false), "{}", r.said());
    r.run("key d");
    assert!(r.clip(0).enabled);
    r.run("click photo.tabs/photo.repair");
    // with none chosen and no brush the photo is meant, as everywhere
    r.run("key escape");
    let cell = r.cell(0);
    r.run(&format!("click {cell}"));
    r.run("key backspace");
    assert_eq!(r.photos(), 3);
}
/// The group, or this photo: as the person set it, wherever they go in the group and whatever they change.
#[test]
fn what_is_lit_stays_lit() {
    let mut r = Rig::grouped("lit");
    assert!(r.group_lit());
    for go in ["key right", "key left", "key down", "key up", "key right", "key right", "key left"] {
        r.run("drag inspector/photo/exposure/slider 12 0");
        r.run(go);
        let seen = r.sh.s.target_clip().unwrap().id;
        assert!(r.c[..3].contains(&seen), "{go}");
        assert!(r.group_lit(), "{go} after a slider");
    }
    let (group, own) = r.exposure();
    assert!(group > 0.2 && own == [0.0; 4], "{group} {own:?}");
    let cell = r.cell(2);
    r.run(&format!("click {cell}"));
    assert!(r.group_lit());
    // this photo, from one to the next
    r.look(0);
    r.run("click part.who/alone");
    for (i, go) in [(0, "key right"), (1, "key right"), (2, "key left"), (1, "click"), (0, "key escape")] {
        assert!(!r.group_lit(), "{i}");
        assert_eq!(r.sh.s.target_clip().unwrap().id, r.c[i]);
        r.run("drag inspector/photo/exposure/slider 12 0");
        assert!(!r.group_lit(), "after a slider, {i}");
        if go == "click" {
            let cell = r.cell(0);
            r.run(&format!("click {cell}"))
        } else {
            r.run(go)
        }
    }
    assert!(!r.group_lit(), "Esc");
    let (g, own) = r.exposure();
    assert!(g == group && own[..3].iter().all(|v| *v > 0.0) && own[3] == 0.0, "{g} {group} {own:?}");
    r.run("key cmd+z");
    assert!(!r.group_lit(), "what is taken back");
    // a mask of the group lights the group as long as it is chosen, and no longer
    let m = r.call("photo", json!({"op": "mask", "ids": [format!("clip:{}", r.c[0])], "part": "linear", "points": [[0.5, 0.3], [0.5, 0.6]]}))["mask"].as_str().unwrap().to_string();
    r.settle();
    assert!(!r.group_lit());
    r.run(&format!("click inspector/parts/part.{}", m.rsplit('/').next().unwrap()));
    assert!(r.group_lit());
    r.run("click inspector/parts/part.whole");
    assert!(!r.group_lit());
    // whoever leaves the group finds the next one lit, and this one when they come back
    r.look(3);
    r.look(0);
    assert!(r.group_lit());
}
/// Looks go to what is lit, by a double press and by a drag.
#[test]
fn looks_go_to_what_is_lit() {
    let mut r = Rig::grouped("goes");
    r.run("click browser/tabs/looks");
    let rows: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.contains("looks/rows/builtin:") && n.path.ends_with("/row")).map(|n| n.path.clone()).collect();
    assert!(rows.len() > 2, "{}", r.h.dump());
    r.run(&format!("dblclick {}", rows[1]));
    assert_eq!(r.looks(), [true, true, true, false], "a double press");
    assert!(r.group_lit());
    r.run("key cmd+z");
    assert_eq!(r.looks(), [false; 4]);
    let cell = r.cell(1);
    r.run(&format!("dragto {} -> {cell}", rows[1]));
    assert_eq!(r.looks(), [true, true, true, false], "dropped on a photo of the strip");
    r.run("key cmd+z");
    let cell = r.cell(0);
    r.run(&format!("click {cell}"));
    let (x, y) = r.at(0.5, 0.5);
    let row = r.h.tree().nodes.iter().find(|n| n.path == rows[1]).unwrap().rect;
    r.pull((row.x + 20.0, row.y + row.h * 0.5), (x, y));
    assert_eq!(r.looks(), [true, true, true, false], "dropped on the photo");
    r.run("key cmd+z");
    // this photo
    let cell = r.cell(0);
    r.run(&format!("click {cell}"));
    r.run("click part.who/alone");
    r.run(&format!("dblclick {}", rows[1]));
    assert_eq!(r.looks(), [true, false, false, false], "this photo is lit");
    assert!(!r.group_lit());
    r.run("key cmd+z");
    // a look that was saved: of the group it is one of the group
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[3])], "values": {"exposure": 1.5}}));
    let saved = r.call("grade", json!({"op": "save", "clip": format!("clip:{}", r.c[3]), "name": "Bright"}))["path"].clone();
    r.settle();
    r.look(0);
    r.run("click part.who/set");
    let o = Obj::Preset(format!("grade:{}", saved.as_str().unwrap()).into());
    for alone in [false, true] {
        if alone {
            r.run("click part.who/alone")
        }
        let (tool, a) = pn_views::favourites::apply(&r.sh.s, &o, &[r.c[0]]).unwrap();
        r.call(tool, a);
        r.settle();
        let (g, own) = r.exposure();
        assert_eq!((g, &own[..3]), if alone { (0.1, &[1.5, 0.0, 0.0][..]) } else { (1.5, &[0.0; 3][..]) }, "alone {alone}");
        r.run("key cmd+z");
    }
}
/// The photo in the viewer has the keys of the page: whatever was pressed, a press on it chooses it again, and crop, reject and copy mean it.
#[test]
fn the_photo_has_the_keys() {
    let mut r = Rig::new("keys");
    let n = r.mask(json!({"part": "linear", "points": [[0.5, 0.3], [0.5, 0.6]]}));
    let mid = r.at(0.5, 0.8);
    let chosen = |r: &Rig| r.sh.s.subjects() == [Obj::Clip(r.c[0])];
    let cropping = |r: &Rig| pn_views::photo_crop::editing(&r.sh.s).is_some();
    let look = |r: &mut Rig| {
        r.run("click browser/tabs/looks");
        let row = r.h.tree().nodes.iter().find(|n| n.path.contains("looks/rows/builtin:") && n.path.ends_with("/row")).unwrap().path.clone();
        r.run(&format!("click {row}"));
        assert!(!chosen(r), "a look is chosen")
    };
    let mask = |r: &mut Rig| {
        r.run(&format!("click inspector/parts/part.{n}"));
        assert!(!chosen(r), "a mask is chosen")
    };
    let album = |r: &mut Rig| {
        r.run("click browser/tabs/albums");
        r.run("click albums/rows/0/row")
    };
    for (what, go) in [("look", &look as &dyn Fn(&mut Rig)), ("mask", &mask), ("album", &album)] {
        go(&mut r);
        r.press(mid);
        assert!(chosen(&r), "{what}: a press on the photo chooses it: {:?}", r.sh.s.subjects());
        go(&mut r);
        r.run("rclick viewer/program");
        assert!(r.label("Crop by hand") || r.has("popup/object.enable"), "{what}: the menu of the photo\n{}", r.h.dump());
        r.run("key escape");
        go(&mut r);
        r.run("key r");
        assert!(cropping(&r), "{what}: R crops: {}", r.said());
        r.run("key escape");
        go(&mut r);
        if what != "mask" {
            r.run("key d");
            assert!(!r.clip(0).enabled, "{what}: D rejects: {}", r.said());
            r.run("key d");
            assert!(r.clip(0).enabled, "{what}: and takes it back: {}", r.said());
            r.run("key cmd+c");
            assert_eq!(r.sh.s.app.clipboard_kind().as_deref(), Some("clips"), "{what}");
        } else {
            r.run("key d");
            assert!(r.clip(0).enabled && !r.node(n).unwrap().enabled, "D of a mask is the mask's");
            r.run("key d");
        }
    }
    // a slider that was pulled does not have them either: whoever develops a photo and crops it next, rejects it or copies its settings keeps the value
    r.run("click photo.tabs/photo.light");
    r.run("click inspector/parts/part.whole");
    r.run("drag inspector/photo/contrast/slider 20 0");
    let whole = r.sh.s.target_node().unwrap().1;
    let contrast = |r: &Rig| r.node(whole).unwrap().params.clone();
    let was = contrast(&r);
    assert!(!was.is_default("contrast") && !chosen(&r));
    r.run("key r");
    assert!(cropping(&r) && contrast(&r) == was, "R crops: {}", r.said());
    r.run("key r");
    r.run("click photo.tabs/photo.light\ndrag inspector/photo/contrast/slider 4 0");
    let was = contrast(&r);
    r.run("key cmd+c");
    assert_eq!(r.sh.s.app.clipboard_kind().as_deref(), Some("clips"));
    // (and they go to the next one, where a slider is pulled too)
    r.run(&format!("click {}", r.cell(1)));
    r.run("drag inspector/photo/shadows/slider 4 0\nkey alt+cmd+v");
    r.run("key enter");
    let of = |r: &Rig, i: usize| r.clip(i).grade.as_ref().unwrap().nodes.iter().map(|n| n.params.f(schemas::node(), schemas::np::CONTRAST, Time::ZERO)).fold(1.0, |a, b| a * b);
    assert!(of(&r, 0) != 1.0 && of(&r, 1) == of(&r, 0), "{} {}: {}", of(&r, 0), of(&r, 1), r.said());
    r.run(&format!("click {}", r.cell(0)));
    r.run("drag inspector/photo/contrast/slider 4 0");
    let was = contrast(&r);
    r.run("key d");
    assert!(!r.clip(0).enabled && contrast(&r) == was, "D rejects: {}", r.said());
    r.run("key d");
    assert!(r.clip(0).enabled);
    // its menu has them
    r.run("rclick inspector/photo/contrast/slider");
    let reset = r.h.tree().nodes.iter().find(|n| n.path.contains("popup") && n.path.ends_with("object.reset")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {reset}"));
    assert!(contrast(&r).is_default("contrast"), "{}", r.h.dump());
    // with a mask chosen D is the mask's
    r.run(&format!("click inspector/parts/part.{n}"));
    r.run("drag inspector/photo/contrast/slider 20 0\nkey d");
    assert!(r.clip(0).enabled && !r.node(n).unwrap().enabled && !r.node(n).unwrap().params.is_default("contrast"));
    r.run("key d");
    // what only came along with the photo is not what is rejected or cropped
    r.run("click photo.tabs/photo.light");
    r.run("click inspector/parts/part.whole");
    r.run("drag inspector/photo/exposure/slider 12 0");
    r.run("key right");
    r.run("key d");
    assert!(!r.clip(1).enabled, "{}", r.said());
}
fn crop_of(r: &Rig) -> [f64; 4] {
    let p = r.sh.s.app.project();
    let q = p.active().unwrap();
    let c = r.clip(0);
    pn_commands::tools::photo_room(q, &c, &p.media[&c.media]).crop()
}
fn turn_of(r: &Rig) -> f32 {
    r.clip(0).video.f(schemas::clip_video(), schemas::cv::ROTATION, Time::ZERO)
}
/// A corner of a crop goes as far as it is pulled, and the one across from it stays.
#[test]
fn a_corner_goes_as_far_as_it_is_pulled() {
    let mut r = Rig::new("corner");
    r.run("key r");
    let (from, to) = (r.at(1.0, 1.0), r.at(0.2, 0.2));
    let at = r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/crop/bottomRight")).unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
    r.pull((at.x + at.w * 0.5, at.y + at.h * 0.5), to);
    let c = crop_of(&r);
    assert!(c[0] < 1e-3 && c[1] < 1e-3 && (c[2] - 0.2).abs() < 0.02 && (c[3] - 0.2).abs() < 0.02, "{c:?}");
    r.run("key cmd+z");
    // past the corner across: a little is left, of the same shape
    let at = r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/crop/bottomRight")).unwrap().rect;
    r.pull((at.x + at.w * 0.5, at.y + at.h * 0.5), (from.0 - 2000.0, from.1 - 1500.0));
    let c = crop_of(&r);
    assert!(c[2] >= 0.0199 && c[2] < 0.05 && (c[2] - c[3]).abs() < 1e-3, "{c:?}");
    r.run("key cmd+z");
    // a side too
    let at = r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/crop/left")).unwrap().rect;
    let to = r.at(0.9, 0.5);
    r.pull((at.x + at.w * 0.5, at.y + at.h * 0.5), to);
    let c = crop_of(&r);
    assert!((c[0] - 0.9).abs() < 0.02 && (c[0] + c[2] - 1.0).abs() < 1e-3 && c[3] > 0.999, "{c:?}");
}
/// A pull beside the crop turns the photo: in what is cut off, and outside of the photo; one step, and Esc takes it back.
#[test]
fn a_pull_beside_the_crop_turns() {
    let mut r = Rig::new("turns");
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"crop": [0.3, 0.3, 0.4, 0.4]}}));
    r.settle();
    r.run("key r");
    let whole = r.sh.panels.viewer.shown().unwrap().visible();
    for (where_, a, b) in [("what is cut off", r.at(0.9, 0.5), r.at(0.9, 0.7)), ("outside", (whole.x + whole.w * 0.5, whole.y - 20.0), (whole.x + whole.w * 0.6, whole.y - 20.0))] {
        let steps = r.steps();
        r.pull(a, b);
        let t = turn_of(&r);
        assert!(t > 2.0 && t < 40.0, "{where_}: {t}");
        assert_eq!(r.steps().0, steps.0 + 1, "{where_}: one step");
        assert!(!r.sh.s.dragging());
        r.run("key cmd+z");
        assert_eq!(turn_of(&r), 0.0);
        // Esc while it is pulled
        let steps = r.steps();
        r.take_hold(a, b);
        assert!(turn_of(&r) != 0.0);
        r.run("key escape");
        r.h.mouse_up(b.0, b.1);
        r.settle();
        assert!(turn_of(&r) == 0.0 && r.steps() == steps && pn_views::photo_crop::editing(&r.sh.s).is_some(), "{where_}: Esc");
    }
    // what is left goes along with what is seen in it: a corner of the photo is no less of a crop
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"crop": [0.0, 0.0, 0.3, 0.3]}}));
    r.settle();
    let (a, b) = (r.at(0.9, 0.5), r.at(0.9, 0.4));
    r.pull(a, b);
    let (t, c) = (turn_of(&r), crop_of(&r));
    assert!(t < -5.0 && c[2] > 0.15 && (c[2] - c[3]).abs() < 0.01, "{t} {c:?}");
    r.run("key cmd+z\nkey cmd+z");
    // a press alone turns nothing
    let steps = r.steps();
    let p = r.at(0.9, 0.5);
    r.press(p);
    assert_eq!((r.steps(), turn_of(&r)), (steps, 0.0));
}
/// The crop by hand shows the whole photo, however near one was.
#[test]
fn a_crop_is_of_the_whole_photo() {
    let mut r = Rig::new("whole");
    r.large();
    let whole = r.sh.panels.viewer.shown().unwrap().visible();
    let (x, y) = r.at(0.3, 0.3);
    r.run(&format!("mouse {x} {y}"));
    r.run("key alt+z");
    let near = r.sh.panels.viewer.shown().unwrap().rect;
    assert!(near.w > whole.w * 1.5, "100 %: {near:?} {whole:?}");
    r.run("key r");
    let p = r.sh.panels.viewer.shown().unwrap();
    let now = p.visible();
    assert!((now.w - whole.w).abs() < 2.0 && (p.rect.w - near.w).abs() > 1.0, "{now:?} {whole:?}");
    let corner = |r: &Rig, k: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("viewer/crop/{k}"))).unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
    let (a, b) = (corner(&r, "topLeft"), corner(&r, "bottomRight"));
    // (a handle at the edge of the viewer is all in it)
    assert!((a.cx() - whole.x).abs() < 8.0 && (b.cx() - whole.r()).abs() < 8.0, "{a:?} {b:?} {whole:?}");
}
/// A shape that is lit stands upright when it is pressed again, and lies once more; its button says which.
#[test]
fn a_shape_stands_upright() {
    let mut r = Rig::new("upright");
    let shape = |r: &Rig, i: usize| {
        let p = r.sh.s.app.project();
        let room = pn_commands::tools::photo_room(p.active().unwrap(), &r.clip(i), &p.media[&r.clip(i).media]);
        let ([_, _, w, h], [pw, ph]) = (room.crop(), room.size());
        w * pw / (h * ph)
    };
    let says = |r: &Rig, key: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("photo/{key}"))).map(|n| (n.label.clone(), n.flags.has(Flags::CHECKED) || n.flags.has(Flags::SELECTED))).unwrap();
    for i in [0, 3] {
        r.look(i);
        r.run("click photo.tabs/photo.frame");
        for (key, k, turned) in [("5:4", 1.25, "4:5"), ("4:3", 4.0 / 3.0, "3:4"), ("16:9", 16.0 / 9.0, "9:16"), ("3:2", 1.5, "2:3")] {
            // (the photo begins as it is taken; an upright one has upright shapes first)
            let (first, then) = if i == 0 { ((k, key), (1.0 / k, turned)) } else { ((1.0 / k, turned), (k, key)) };
            // (3:2 is what the photo has: the button is lit before it is pressed)
            for (want, text) in if key == "3:2" { [then, first, then] } else { [first, then, first] } {
                r.run(&format!("click inspector/photo/{key}"));
                assert!((shape(&r, i) / want - 1.0).abs() < 0.02, "photo {i}, {key}: {} for {want}", shape(&r, i));
                assert_eq!(says(&r, key), (text.to_string(), true), "photo {i}");
            }
            r.run("click inspector/photo/original");
        }
    }
}
/// A mask has a name of its own and a menu of what can be done to it.
#[test]
fn a_mask_has_a_name_and_a_menu() {
    let mut r = Rig::new("mask");
    let n = r.mask(json!({"part": "linear", "points": [[0.5, 0.3], [0.5, 0.6]]}));
    let chip = format!("inspector/parts/part.{n}");
    r.run(&format!("click {chip}"));
    r.run("key enter");
    r.run("key cmd+a\ntype Dark top\nkey enter");
    assert_eq!(r.node(n).unwrap().label, "Dark top", "{}", r.said());
    assert!(r.label("Dark top") && r.clip(0).name != "Dark top", "its chip says it\n{}", r.h.dump());
    // Esc leaves it
    r.run("key enter");
    r.run("key cmd+a\ntype Other\nkey escape");
    assert_eq!(r.node(n).unwrap().label, "Dark top");
    // a double-click opens it, as a press does, and never names it (G-18); Return does
    r.run(&format!("dblclick {chip}"));
    assert!(!r.h.ui.is_editing(r.h.focus()), "a double-click names no mask:\n{}", r.h.dump());
    assert!(r.sh.s.sub.iter().any(|o| matches!(o, Obj::Node(_, k) if *k == n)), "it is open: {:?}", r.sh.s.sub.to_vec());
    r.run("key enter");
    r.run("key cmd+a\ntype Horizon\nkey enter");
    assert_eq!(r.node(n).unwrap().label, "Horizon");
    r.run("key cmd+z");
    assert_eq!(r.node(n).unwrap().label, "Dark top", "one step");
    // it is in the project that is saved
    let f = r.dir.join("a.pounce");
    r.call("project", json!({"op": "save", "path": f}));
    assert!(std::fs::read(&f).is_ok_and(|b| !b.is_empty()));
    let text = serde_json::to_string(&*r.sh.s.app.project()).unwrap();
    assert!(text.contains("Dark top"));
    // the menu
    r.run("click inspector/parts/part.whole");
    r.run(&format!("rclick {chip}"));
    for id in ["object.edit", "object.duplicate", "part.invert", "viewer.key", "object.enable", "object.copy", "object.remove"] {
        assert!(r.has(&format!("/{id}")), "{id}\n{}", r.h.dump());
    }
    r.run("click popup/part.invert");
    assert!(r.node(n).unwrap().windows[0].invert);
    r.run(&format!("rclick {chip}"));
    r.run("click popup/object.enable");
    assert!(!r.node(n).unwrap().enabled && r.clip(0).enabled);
    r.run(&format!("rclick {chip}"));
    r.run("click popup/object.edit");
    r.run("key cmd+a\ntype By menu\nkey enter");
    assert_eq!(r.node(n).unwrap().label, "By menu");
    r.run(&format!("rclick {chip}"));
    r.run("click popup/object.remove");
    assert!(r.node(n).is_none() && r.photos() == 4);
    // a name that Pounce has for a node of its own is none
    let m = r.mask(json!({"part": "light", "tones": [0.5, 1.0]}));
    let a = json!({"op": "mask", "mask": format!("node:{}/{m}", r.c[0]), "name": "Point colour"});
    assert!(r.sh.s.app.call(&Ctx::none(), "photo", a).is_err());
}
/// What an earlier version found in a photo is found again from the menu of its mask: one step, and undo has the mask of before back. A mask that was drawn has no such row.
#[test]
fn what_is_found_is_found_again_from_the_menu_of_its_mask() {
    let mut r = Rig::new("again");
    let n = r.mask(json!({"part": "linear", "points": [[0.5, 0.3], [0.5, 0.6]]}));
    let chip = format!("inspector/parts/part.{n}");
    r.run(&format!("rclick {chip}"));
    assert!(!r.has("/part.again"), "{}", r.h.dump());
    r.run("key escape");
    // (a sky that a version before found: its file does not say which)
    let o = Outline { way: 0, ..pn_vision::mask::open(OutlineOf::Sky, pn_vision::mask::PHOTO) };
    let (c, outline) = (r.c[0], o.clone());
    r.sh.s.app.engine.doc.edit("as before", "", |p| {
        let (q, id) = (p.active_sequence, p.new_id());
        let g = std::sync::Arc::make_mut(p.clip_mut(q, c)?.grade.as_mut().unwrap());
        g.nodes.iter_mut().find(|x| x.id == n).unwrap().windows[0] = Window { id, kind: WindowType::Matte, outline: Some(outline), ..Default::default() };
        Ok(())
    }).unwrap();
    let p = r.sh.s.app.project();
    let clip = p.active().unwrap().clip(c).unwrap().clone();
    let m = p.media[&clip.media].clone();
    let file = |o: &Outline| pn_render::mattes::place(o, &m, clip.stream);
    let mut t = pn_vision::mask::MaskTrack::new(m.pictured(), 0, pn_vision::mask::Subject::Sky, 1, 0, 8, 8);
    t.push(&pn_vision::mask::Mask { w: 8, h: 8, v: vec![255; 64] });
    t.way = 0;
    t.save(&file(&o)).unwrap();
    let old = std::fs::read(file(&o)).unwrap();
    r.settle();
    let at = r.steps();
    r.run(&format!("rclick {chip}"));
    assert!(r.has("/part.again"), "{}", r.h.dump());
    r.run("click popup/part.again");
    let way = |r: &Rig| r.node(n).unwrap().windows[0].outline.as_ref().unwrap().way;
    assert!(r.until(|r| way(r) == pn_vision::mask::WAY), "{}", r.h.dump());
    assert!(r.steps().0 == at.0 + 1 && std::fs::read(file(&o)).unwrap() == old);
    assert!(pn_vision::mask::MaskTrack::is_of_today(&file(r.node(n).unwrap().windows[0].outline.as_ref().unwrap())));
    r.run("key cmd+z");
    assert_eq!(way(&r), 0);
}
/// An album is chosen by a press, and the keys are its: Enter and its menu name it and never the photo that is seen, a double press opens it and never names it, ⌫ deletes neither it nor a photo. The photo in the
/// viewer stays what the sliders change, and what has no meaning for an album means the photo.
#[test]
fn an_album_is_named() {
    let mut r = Rig::new("album");
    let name = |r: &Rig| r.sh.s.app.project().active().unwrap().name.clone();
    let row = "albums/rows/0/row";
    r.run("click browser/tabs/albums");
    r.run(&format!("click {row}"));
    r.run("key enter");
    r.run("key cmd+a\ntype Paris\nkey enter");
    assert_eq!((name(&r), r.clip(0).name.clone()), ("Paris".to_string(), "DSC_0710.png".to_string()), "{}", r.said());
    // the photo is what is changed still
    assert!(r.sh.s.target_clip().is_some_and(|c| c.id == r.c[0]), "{:?}", r.sh.s.sel.to_vec());
    r.run("click photo.tabs/photo.light");
    r.run(&format!("click {row}"));
    assert!(r.has("inspector/photo/exposure/slider"), "{}", r.h.dump());
    r.run("key d");
    assert!(!r.clip(0).enabled, "D is the photo's: {}", r.said());
    r.run("key d");
    // a press opened it: ⌫ takes neither it nor a photo, and says where it goes
    let (album, steps) = (r.sh.s.app.project().active().unwrap().id, r.steps());
    for k in ["backspace", "shift+backspace", "cmd+x"] {
        r.run(&format!("key {k}"));
        assert!(r.sh.s.app.project().sequences.contains_key(&album) && r.photos() == 4 && r.steps() == steps, "{k}: {}", r.said());
    }
    r.run("key backspace");
    assert!(r.said().contains("from its menu"), "{}", r.said());
    r.run(&format!("rclick {row}"));
    r.run("click remove");
    assert!(!r.sh.s.app.project().sequences.contains_key(&album), "{}", r.said());
    r.run("key cmd+z");
    r.run(&format!("click {row}"));
    assert_eq!((name(&r), r.photos()), ("Paris".to_string(), 4));
    // a pull of a slider is for the photo, and then that is chosen
    let steps = r.steps();
    r.run("drag inspector/photo/exposure/slider 12 0");
    assert_eq!(r.steps().0, steps.0 + 1);
    assert!(r.clip(0).grade.is_some());
    r.run("key cmd+z");
    r.run(&format!("click {row}"));
    r.run("key right");
    assert!(r.sh.s.subjects() == [Obj::Clip(r.c[1])], "an arrow goes to the photo: {:?}", r.sh.s.subjects());
    r.run(&format!("click {row}"));
    r.run("key enter");
    r.run("key cmd+a\ntype Rome\nkey enter");
    assert_eq!(name(&r), "Rome");
    r.run(&format!("rclick {row}"));
    r.run("click rename");
    r.run("key cmd+a\ntype Oslo\nkey enter");
    assert_eq!(name(&r), "Oslo");
    r.run("key cmd+z");
    assert_eq!(name(&r), "Rome", "one step");
    // a photo that is pressed is what Enter names, also the one that is in the viewer already
    let cell = r.cell(1);
    r.run(&format!("click {row}"));
    assert!(r.sh.s.subjects() != [Obj::Clip(r.c[1])] && r.sh.s.target_clip().is_some_and(|c| c.id == r.c[1]));
    r.run(&format!("rclick {cell}"));
    assert_eq!(r.sh.s.subjects(), [Obj::Clip(r.c[1])], "its menu is of the photo");
    r.run("key escape");
    r.run(&format!("click {row}"));
    r.run(&format!("click {cell}"));
    assert_eq!(r.sh.s.subjects(), [Obj::Clip(r.c[1])]);
    r.run("key enter");
    r.run("key cmd+a\ntype Tower\nkey enter");
    let p = r.sh.s.app.project();
    assert!(name(&r) == "Rome" && (r.clip(1).name.contains("Tower") || p.media[&r.clip(1).media].name.contains("Tower")), "{}", r.clip(1).name);
    // a double-click on another album opens it, its photos, as a bin or a timeline is opened, and never names it (G-18)
    r.call("photo", json!({"op": "album", "name": "Other", "ids": [format!("media:{}", r.clip(3).media)]}));
    r.settle();
    let other = r.h.tree().nodes.iter().find(|n| n.path.contains("albums/") && n.label == "Other").unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("dblclick {other}"));
    let fields: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.contains("albums/") && matches!(n.role, Role::Field | Role::TextArea)).map(|n| n.path.clone()).collect();
    let typing = r.h.ui.is_editing(r.h.focus());
    if typing {
        r.run("key escape");
    }
    assert!(fields.is_empty() && !typing, "a double-click names no album: {fields:?}");
    assert_eq!((name(&r), r.photos()), ("Other".to_string(), 1), "it is open, its photos are seen");
    assert!(r.sh.s.app.project().sequences.values().any(|q| q.name == "Rome"), "the other keeps its name");
}
/// A double-click on a bin of albums or on a smart album opens it, as a press does, and never names it (G-18): a bin shows or hides its albums (as
/// its disclosure does), a smart album shows the photos it finds. Return and the menu name them.
#[test]
fn a_bin_of_albums_and_a_smart_album_are_opened_and_not_named_by_a_double_click() {
    let mut r = Rig::new("bins");
    let q = r.sh.s.seq().unwrap().id;
    let o = r.call("media_set", json!({"op": "bin_create", "name": "Trips"}));
    let b = o["bin"].as_u64().or_else(|| id_of(&o["bin"])).unwrap();
    r.call("media_set", json!({"op": "bin_move", "ids": [format!("timeline:{q}")], "bin": format!("bin:{b}")}));
    r.call("media_set", json!({"op": "bin_create", "name": "Stills", "query": "kind:still"}));
    r.settle();
    r.run("click browser/tabs/albums");
    let row = |r: &Rig, label: &str| r.h.tree().nodes.iter().find(|n| n.path.contains("albums/") && n.path.ends_with("/row") && n.label == label).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {label}:\n{}", r.h.dump()));
    let fields = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("albums/") && matches!(n.role, Role::Field | Role::TextArea)).map(|n| n.path.clone()).collect::<Vec<_>>();
    let shown = |r: &Rig| r.h.tree().nodes.iter().any(|n| n.path.contains("albums/") && n.path.ends_with("/row") && n.label == "Real");
    assert!(shown(&r), "{}", r.h.dump());
    let bin = row(&r, "Trips");
    r.run(&format!("dblclick {bin}"));
    let (named, typing) = (fields(&r), r.h.ui.is_editing(r.h.focus()));
    if typing {
        r.run("key escape");
    }
    assert!(named.is_empty() && !typing, "a double-click names no bin: {named:?}");
    assert!(!shown(&r), "a double-click opens and closes it as its disclosure does: its albums are hidden");
    r.run(&format!("dblclick {bin}"));
    assert!(shown(&r), "and shown again");
    let smart = row(&r, "Stills");
    r.run(&format!("dblclick {smart}"));
    let (named, typing) = (fields(&r), r.h.ui.is_editing(r.h.focus()));
    if typing {
        r.run("key escape");
    }
    assert!(named.is_empty() && !typing, "a double-click names no smart album: {named:?}");
    let p = r.sh.s.app.project();
    assert!(["Trips", "Stills"].iter().all(|n| p.bins.iter().any(|x| x.name == *n)), "their names stay");
}
impl Rig {
    /// The middle of what is at a path that ends so.
    fn mid(&self, ends: &str) -> (f32, f32) {
        let r = self.h.tree().nodes.iter().find(|n| n.path.ends_with(ends)).unwrap_or_else(|| panic!("{ends}\n{}", self.h.dump())).rect;
        (r.x + r.w * 0.5, r.y + r.h * 0.5)
    }
    fn lit(&self, ends: &str) -> bool {
        self.h.tree().nodes.iter().any(|n| n.path.ends_with(ends) && (n.flags.has(Flags::SELECTED) || n.flags.has(Flags::CHECKED)))
    }
    /// The only mask of the first photo.
    fn only_mask(&self) -> Node {
        let v: Vec<Node> = self.clip(0).grade.iter().flat_map(|g| g.nodes.clone()).filter(pn_commands::tools::photo_parts::is_mask).collect();
        assert_eq!(v.len(), 1, "{v:?}");
        v[0].clone()
    }
    /// A photo that is larger than the viewer is looked at.
    fn large(&mut self) {
        let f = self.picture("DSC_0799.png", (3600, 2400));
        let m = self.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        let o = self.call("photo", json!({"op": "album", "album": "Real", "ids": [m]}));
        let c = id_of(&o["added"][0]["clip"]).unwrap();
        self.settle();
        self.sh.s.reach(c);
        self.settle();
    }
}
/// A range of light has a strip from black to white: both ends of the band and their softness are pulled and typed, and the mask is seen meanwhile. As a piece of another mask it has a
/// button, and goes alone.
#[test]
fn a_range_of_light_is_pulled() {
    let mut r = Rig::new("light");
    let n = r.mask(json!({"part": "light"}));
    r.run(&format!("click inspector/parts/part.{n}"));
    let lum = |r: &Rig| r.node(n).unwrap().params.value(schemas::node(), "qual_lum", Time::ZERO);
    assert_eq!(lum(&r), [0.5, 1.0, 0.1, 0.1]);
    for (end, i, by) in [("low", 0, 30.0), ("high", 1, -40.0), ("softLow", 2, -20.0), ("softHigh", 3, 20.0)] {
        let (was, steps) = (lum(&r), r.steps());
        let a = r.mid(&format!("inspector/parts/qual_lum/{end}"));
        // (the handles of a softness lie in the lower half of the strip)
        let b = (a.0 + by, a.1);
        r.take_hold(a, b);
        assert!(pn_views::photo_brush::film(&mut r.h.ui, &r.sh.s).is_some_and(|f| f.1 == n), "{end}: the mask is seen while it is pulled");
        r.h.mouse_up(b.0, b.1);
        r.settle();
        let now = lum(&r);
        assert!((now[i] - was[i]).abs() > 0.02 && (0..4).all(|k| k == i || now[k] == was[k]), "{end}: {was:?} {now:?}");
        assert_eq!(r.steps().0, steps.0 + 1, "{end}: one step");
    }
    r.h.mouse_move(5.0, 5.0);
    r.until(|_| true);
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        r.settle();
    }
    assert!(pn_views::photo_brush::film(&mut r.h.ui, &r.sh.s).is_none(), "and no longer");
    // typed
    r.run("click inspector/parts/qual_lum/a");
    r.run("key cmd+a\ntype 25\nkey enter");
    assert_eq!(lum(&r)[0], 0.25);
    // (its numbers are whole ones from 0 to 100, each with its name, in the order in which the handles stand)
    let mut numbers: Vec<(f32, String, String)> = r.h.tree().nodes.iter().filter(|x| ["a", "b", "c", "d"].iter().any(|k| x.path.ends_with(&format!("parts/qual_lum/{k}")))).map(|x| (x.rect.x, x.label.clone(), x.value.clone())).collect();
    numbers.sort_by(|a, b| a.0.total_cmp(&b.0));
    let said: Vec<(&str, &str)> = numbers.iter().map(|x| (x.1.trim_start_matches("Tones "), x.2.as_str())).collect();
    let want = [2, 0, 1, 3].map(|i| format!("{:.0}", lum(&r)[i] * 100.0));
    assert_eq!(said, [("Low soft", want[0].as_str()), ("Low", "25"), ("High", want[2].as_str()), ("High soft", want[3].as_str())]);
    let Rig { sh, h, .. } = &mut r;
    let drawn: Vec<String> = h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|t| t.text).collect();
    assert!(drawn.iter().filter(|t| *t == "Soft").count() == 2 && drawn.iter().any(|t| t == "Low") && drawn.iter().any(|t| t == "High"), "{drawn:?}");
    // a piece of another mask
    let m = r.mask(json!({"part": "linear", "points": [[0.5, 0.3], [0.5, 0.6]]}));
    r.call("photo", json!({"op": "mask", "ids": [format!("clip:{}", r.c[0])], "mask": format!("node:{}/{m}", r.c[0]), "part": "light", "join": "intersect"}));
    r.settle();
    r.run(&format!("click inspector/parts/part.{m}"));
    assert!(!r.has("inspector/parts/qual_lum/low"), "the gradient is the chosen piece");
    r.run("click inspector/parts/piece.range");
    assert!(r.has("inspector/parts/qual_lum/low") && r.lit("inspector/parts/piece.range"), "{}", r.h.dump());
    let a = r.mid("inspector/parts/qual_lum/low");
    r.pull(a, (a.0 + 20.0, a.1));
    assert!(r.node(m).unwrap().params.value(schemas::node(), "qual_lum", Time::ZERO)[0] > 0.52);
    assert!(r.lit("inspector/parts/piece.range"), "it is the chosen piece still");
    r.run("key backspace");
    let x = r.node(m).unwrap();
    assert!(x.windows.len() == 1 && !pn_commands::tools::photo_parts::ranged(&x) && r.photos() == 4, "the range alone goes: {}", r.said());
}
/// A range of colour is of what was pressed in the photo: more of it, less of it, wider and softer.
#[test]
fn a_range_of_colour_is_picked() {
    use pn_commands::tools::photo_parts::picks;
    let mut r = Rig::new("colour");
    r.run("click inspector/parts/part.new");
    let item = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/color")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {item}"));
    let (red, blue) = (r.at(0.7, 0.25), r.at(0.7, 0.75));
    r.press(red);
    let one = picks(&r.only_mask());
    assert!(one.len() == 1 && one[0][0] > one[0][2] + 0.1, "{one:?}");
    r.run("click inspector/parts/part.pick_add");
    assert!(r.lit("inspector/parts/part.pick_add"));
    r.press(blue);
    let two = picks(&r.only_mask());
    assert!(two.len() == 2 && two[1][2] > two[1][0] + 0.1, "{two:?}");
    r.run("click inspector/parts/pick.1");
    assert_eq!(picks(&r.only_mask()), two[1..], "the red one is taken out");
    r.run("key cmd+z");
    assert_eq!(picks(&r.only_mask()), two, "one step");
    for id in ["qual_size", "qual_soft"] {
        let of = |r: &Rig| r.only_mask().params.value(schemas::node(), id, Time::ZERO)[0];
        let was = of(&r);
        r.run(&format!("drag inspector/parts/{id}/slider 20 0"));
        assert!(of(&r) > was + 0.01, "{id}: {was} {}", of(&r));
    }
    // another one in their place
    r.run("click inspector/parts/part.pick");
    r.press(blue);
    let last = picks(&r.only_mask());
    assert!(last.len() == 1 && last[0][2] > last[0][0] + 0.1, "{last:?}");
}
/// The brush of a mask shows that it is on, how large and soft it is and how much one stroke makes, before the first stroke and while it paints.
#[test]
fn the_brush_of_a_mask_is_seen() {
    let mut r = Rig::new("brush");
    let rows = ["inspector/parts/brush_size/slider", "inspector/parts/brush_soft/slider", "inspector/parts/brush_flow/slider"];
    assert!(rows.iter().all(|k| !r.has(k)));
    r.run("click inspector/parts/part.new");
    let item = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/brush")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {item}"));
    assert!(rows.iter().all(|k| r.has(k)) && r.lit("inspector/parts/part.paint"), "{}", r.h.dump());
    r.run("drag inspector/parts/brush_flow/slider -60 0");
    let (a, b) = (r.at(0.3, 0.5), r.at(0.6, 0.5));
    r.pull(a, b);
    let flow = r.only_mask().windows[0].paint[0].flow;
    assert!((0.05..0.95).contains(&flow), "{flow}");
    assert!(rows.iter().all(|k| r.has(k)) && r.lit("inspector/parts/part.paint"), "it goes on");
    r.pull(a, b);
    assert_eq!(r.only_mask().windows[0].paint.len(), 2);
    // Paint again: it is put away; once more: it is on
    r.run("click inspector/parts/part.paint");
    assert!(rows.iter().all(|k| !r.has(k)) && !r.lit("inspector/parts/part.paint"), "{}", r.h.dump());
    r.run("click inspector/parts/part.paint");
    assert!(rows.iter().all(|k| r.has(k)) && r.lit("inspector/parts/part.paint"));
    r.pull(a, b);
    let p = r.only_mask().windows[0].paint.clone();
    assert!(p.len() == 3 && (p[2].flow - flow).abs() < 0.01, "{p:?}");
    r.run("key escape");
    assert!(rows.iter().all(|k| !r.has(k)));
}
/// Something in the photo that is painted over roughly becomes a mask of all of it.
#[test]
fn a_thing_is_painted_over() {
    let mut r = Rig::new("thing");
    let (w, h) = (900u32, 600u32);
    let px = (0..w * h)
        .map(|k| {
            let (x, y) = ((k % w) as f32 / w as f32, (k / w) as f32 / h as f32);
            let n = (k.wrapping_mul(2654435761) >> 24) as f32 / 255.0 * 0.05;
            if ((x - 0.5) * 1.5).hypot(y - 0.5) < 0.2 { [0.85 - n, 0.4 + y * 0.1, 0.1 + n, 1.0] } else { [0.25 + n, 0.4 + n, 0.3 + y * 0.1, 1.0] }
        })
        .collect();
    let f = r.dir.join("DSC_0801.png");
    pn_media::save_image(&f, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let o = r.call("photo", json!({"op": "album", "album": "Real", "ids": [m]}));
    r.c[0] = id_of(&o["added"][0]["clip"]).unwrap();
    r.settle();
    r.look(0);
    let steps = r.steps();
    r.run("click inspector/parts/part.new");
    r.run("click popup/object");
    assert!(r.h.tree().nodes.iter().any(|n| n.path.ends_with("part.expected") && n.label.contains("Paint over it")), "{}", r.h.dump());
    r.run("key escape");
    assert!(!r.has("inspector/parts/part.expected") && r.steps() == steps, "Esc ends it");
    r.run("click inspector/parts/part.new");
    r.run("click popup/object");
    let (a, b) = (r.at(0.42, 0.48), r.at(0.58, 0.52));
    r.pull(a, b);
    assert!(r.until(|r| !r.masks_lit().is_empty()), "{}", r.said());
    let m = r.only_mask();
    assert!(m.windows.len() == 1 && m.windows[0].paint.len() == 1, "{m:?}");
    assert_eq!((pn_commands::tools::photo_parts::kind(&m.windows[0]), pn_views::photo_parts::name(&m).as_str()), ("object", "Object"));
    let k = pn_vision::mask::Kept::read(&m.windows[0].paint[0].kept).unwrap();
    assert!(k.at([0.5, 0.33]) > 0.5 && k.at([0.5, 0.67]) > 0.5 && k.at([0.39, 0.5]) > 0.5, "all of it");
    assert!(r.steps().0 == steps.0 + 1 && !r.has("inspector/parts/part.expected"), "one step, and the brush is put away")
}
/// Where a press on an object can mean two things, whoever presses is told so and "Another result" below the masks takes the other one: one step, the mask stays chosen, and once more the first comes back. The row is not
/// there where a press can mean one thing, nor for what was painted over. (Photographs of Open Images V7, CC BY 2.0: a table full of balls, an elephant.)
#[test]
fn a_press_has_another_result() {
    const BALL: [f32; 2] = [0.4702, 0.4765];
    const ELEPHANT: [f32; 2] = [0.5381, 0.3901];
    let mut r = Rig::new("another");
    let find = |id: &str| ["PN_REAL_IMAGES", "J73_IMAGES", "J73_SKY"].iter().filter_map(std::env::var_os).map(|d| std::path::PathBuf::from(d).join(format!("img/{id}.jpg"))).find(|f| f.is_file());
    let (Some(balls), Some(elephant)) = (find("05a149770e1013f1"), find("1430f5387b1cb9f1")) else { return pn_base::skips::missing("photographs of Open Images") };
    let ids: Vec<Value> = r.call("media_import", json!({"paths": [balls, elephant]}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    let o = r.call("photo", json!({"op": "album", "album": "Real", "ids": ids}));
    (r.c[0], r.c[1]) = (id_of(&o["added"][0]["clip"]).unwrap(), id_of(&o["added"][1]["clip"]).unwrap());
    r.settle();
    r.look(0);
    let button = "inspector/parts/part.another";
    let press = |r: &mut Rig, q: [f32; 2]| {
        r.run("click inspector/parts/part.new");
        r.run("click popup/object");
        let a = r.at(q[0], q[1]);
        r.press(a)
    };
    let steps = r.steps();
    press(&mut r, BALL);
    assert!(r.until(|r| !r.masks_lit().is_empty()), "{}", r.said());
    let first = r.only_mask().windows[0].clone();
    assert!(r.steps().0 == steps.0 + 1 && first.paint[0].pressed_at.is_some_and(|q| (q[0] - BALL[0]).abs() < 0.005 && (q[1] - BALL[1]).abs() < 0.005), "{first:?}");
    assert!(r.has(button) && r.said().contains("Another result"), "{}\n{}", r.said(), r.h.dump());
    r.run(&format!("click {button}"));
    assert!(r.until(|r| r.only_mask().windows[0] != first), "{}", r.said());
    let other = r.only_mask().windows[0].clone();
    assert!(r.steps().0 == steps.0 + 2 && other.paint[0].meant == [2, 2] && pn_vision::mask::alike(&other.paint[0].kept, &first.paint[0].kept) < 0.1, "{other:?}");
    assert!(r.until(|r| r.has(button) && !r.masks_lit().is_empty() && !r.has("inspector/parts/part.expected")), "it stays chosen\n{}", r.h.dump());
    r.run("key cmd+z");
    assert_eq!(r.only_mask().windows[0], first, "one step");
    r.run("key cmd+shift+z");
    assert_eq!(r.only_mask().windows[0], other);
    // from the menu of its chip: the first again
    let n = r.only_mask().id;
    r.run(&format!("rclick inspector/parts/part.{n}"));
    r.run("click popup/part.another");
    assert!(r.until(|r| r.only_mask().windows[0] == first), "{}", r.said());
    // a press on the photo changes nothing: it chooses the photo
    let (a, steps) = (r.at(BALL[0], BALL[1]), r.steps());
    r.press(a);
    r.press(a);
    assert!(r.steps() == steps && r.only_mask().windows[0] == first);
    // what can be one thing has no such row
    r.look(1);
    press(&mut r, ELEPHANT);
    assert!(r.until(|r| !r.masks_lit().is_empty()), "{}", r.said());
    assert!(!r.has(button) && !r.said().contains("Another result"), "{}\n{}", r.said(), r.h.dump());
}
/// A photo at 100 % goes along with the hand where no tool is on; one that is seen whole stays where it is.
#[test]
fn a_photo_is_moved_by_hand() {
    let mut r = Rig::new("moved");
    r.large();
    let of = |r: &Rig| r.sh.panels.viewer.shown().unwrap().rect;
    let (was, steps) = (of(&r), r.steps());
    let (a, b) = (r.at(0.6, 0.6), r.at(0.5, 0.52));
    r.pull(a, b);
    assert_eq!(of(&r), was, "seen whole");
    r.run(&format!("mouse {} {}", a.0, a.1));
    r.run("key alt+z");
    let was = of(&r);
    let chosen = r.sh.s.sel.to_vec();
    r.pull(a, b);
    let now = of(&r);
    assert!((now.x - was.x - (b.0 - a.0)).abs() < 2.0 && (now.y - was.y - (b.1 - a.1)).abs() < 2.0, "{was:?} {now:?}");
    assert!(r.steps() == steps && r.sh.s.sel.to_vec() == chosen);
    // with a tool in hand the pull is the tool's
    r.run("click inspector/parts/part.new");
    let item = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/linear")).unwrap().path.clone();
    r.run(&format!("click {item}"));
    let was = of(&r);
    r.pull(a, b);
    assert!(of(&r) == was && r.steps().0 == steps.0 + 1, "{was:?} {:?}", of(&r));
}
/// Filters add up, and what is on reads in plain words beside the search, where a press takes it away.
#[test]
fn filters_add_up() {
    let mut r = Rig::new("filters");
    let media = |r: &Rig, i: usize| format!("media:{}", r.clip(i).media);
    for (i, n) in [(0, 3), (1, 4), (2, 5)] {
        let m = media(&r, i);
        r.call("media_set", json!({"op": "set", "ids": [m], "values": {"rating": n}}));
    }
    r.call("param_set", json!({"target": format!("clip:{}", r.c[1]), "values": {"enabled": false}}));
    r.settle();
    let text = |r: &mut Rig| pn_views::photo_grid::view(&mut r.h.ui).ask.text.clone();
    let menu = |r: &mut Rig, way: &[&str]| {
        r.run("click shots/tools/shots.filter");
        for label in way {
            let n = r.h.tree().nodes.iter().find(|n| n.label == *label && n.path.contains("popup")).unwrap_or_else(|| panic!("{label}\n{}", r.h.dump())).path.clone();
            r.run(&format!("click {n}"));
        }
    };
    menu(&mut r, &["Rating", "At least 3 stars"]);
    menu(&mut r, &["Not rejected"]);
    assert_eq!(text(&mut r), "rating:>=3 -rating:reject");
    let cells = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("shots/") && n.addr.starts_with("clip:")).map(|n| n.addr.clone()).collect::<std::collections::BTreeSet<_>>().len();
    assert_eq!(cells(&r), 2, "{}", r.h.dump());
    assert!(r.label("At least 3 stars") && r.label("Not rejected"), "{}", r.h.dump());
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.ends_with("shots/tools/search") && format!("{:?}", n.value).contains("rating")), "{}", r.h.dump());
    // what is typed stands in the field, and is looked for beside them
    r.run("click shots/tools/search\ntype 0712\nkey enter");
    assert_eq!((text(&mut r), cells(&r)), ("rating:>=3 -rating:reject 0712".to_string(), 1));
    r.run("click shots/tools/filter.rating:>=3");
    assert_eq!(text(&mut r), "-rating:reject 0712");
    assert!(!r.label("At least 3 stars"));
}
/// A size of one's own for what is rendered is typed.
#[test]
fn a_size_of_ones_own() {
    let mut r = Rig::new("size");
    let long = |r: &Rig| r.h.ui.persist.get("photo.out").and_then(|t| serde_json::from_str::<Value>(t).ok()).map(|v| v["values"]["within"]["long"].clone()).unwrap_or_default();
    r.run("click shots/tools/export");
    // (nothing: as it is; a sum is worked out; what is out of the range is refused with it and changes nothing)
    for (typed, want) in [("1500", json!(1500)), ("2048", json!(2048)), ("", Value::Null), ("1500*2", json!(3000)), ("99999", json!(3000))] {
        let f = r.h.tree().nodes.iter().find(|n| n.path.ends_with("within-px")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
        r.run(&format!("click {f}"));
        r.run("key cmd+a\nkey backspace");
        if !typed.is_empty() {
            r.run(&format!("type {typed}"));
        }
        r.run("key enter");
        assert_eq!(long(&r), want, "{typed}");
    }
    assert!(r.h.dump().contains("16 – 16384"), "what is out of the range is refused without it:\n{}", r.h.dump());
}
/// What is saved as a look is all that is seen of a photo, also what its group does.
#[test]
fn a_saved_look_is_all_that_is_seen() {
    let mut r = Rig::grouped("saved");
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"exposure": 1.25, "vignette": -40}}));
    let path = r.call("grade", json!({"op": "save", "clip": format!("clip:{}", r.c[0]), "name": "All of it"}))["path"].clone();
    r.call("grade", json!({"op": "load", "path": path, "clips": [format!("clip:{}", r.c[3])]}));
    r.settle();
    let of = |k: usize| r.clip(3).grade.as_ref().unwrap().nodes.iter().map(|n| n.params.f(schemas::node(), k, Time::ZERO)).fold(0.0, |a: f32, b| if (b - 1.0).abs() < 1e-6 { a } else { a + b });
    assert_eq!(r.exposure().1[3], 1.25, "what its group does");
    assert!(of(schemas::np::CONTRAST) != 0.0, "what it does itself");
    assert_eq!(r.clip(3).fx.len(), 1, "{:?}", r.clip(3).fx);
    assert_eq!(r.clip(3).group, 0);
}
/// A job of the queue can be chosen on this page: its keys are its own, and the photo stays what is changed.
#[test]
fn a_job_is_chosen() {
    let mut r = Rig::new("jobs");
    for k in ["a", "b"] {
        let to = r.dir.join(k);
        r.call("render", json!({"op": "add", "photos": "Real", "values": {"format": "png"}, "path": to, "start": false, "name": format!("Job {k}")}));
    }
    r.run("key alt+cmd+8");
    let ids: Vec<Id> = r.sh.s.app.project().queue.iter().map(|j| j.id).collect();
    let row = r.h.tree().nodes.iter().find(|n| n.addr == format!("job:{}", ids[0])).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {row}"));
    assert_eq!(r.sh.s.sel.to_vec(), [Obj::Job(ids[0])]);
    assert!(r.sh.s.target_clip().is_some_and(|c| c.id == r.c[0]));
    r.run("click photo.tabs/photo.light");
    assert!(r.has("inspector/photo/exposure/slider"));
    r.run(&format!("click {row}"));
    r.run("key d");
    assert!(r.sh.s.app.project().queue[0].held && r.clip(0).enabled, "D holds the job: {}", r.said());
    r.run("key down");
    assert_eq!(r.sh.s.sel.to_vec(), [Obj::Job(ids[1])]);
    r.run("key backspace");
    assert!(r.sh.s.app.project().queue.iter().map(|j| j.id).eq([ids[0]]) && r.photos() == 4, "{}", r.said());
    // a press on the photo, an arrow and Esc go back to it
    let p = r.at(0.5, 0.5);
    r.press(p);
    assert!(r.sh.s.subjects() == [Obj::Clip(r.c[0])]);
    r.run(&format!("click {row}"));
    r.run("key escape");
    assert!(r.sh.s.subjects() == [Obj::Clip(r.c[0])], "{:?}", r.sh.s.subjects());
}
/// The new job of an album is one of photos: presets of photos, a folder, how many they are; its button adds it. That of a film is one of a film.
#[test]
fn the_new_job_of_an_album_is_of_photos() {
    let mut r = Rig::new("draft");
    r.run("key alt+cmd+8");
    let texts = |r: &mut Rig| -> Vec<String> {
        let Rig { sh, h, .. } = r;
        h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|t| t.text).collect()
    };
    let t = texts(&mut r);
    assert!(t.iter().any(|x| x == "Full size") && t.iter().any(|x| x.starts_with("4 photos · JPEG")), "{t:?}");
    assert!(!t.iter().any(|x| x.contains("YouTube") || x == "File name" || x == "Render range" || x.contains("MP4")), "{t:?}");
    let to = r.dir.join("out");
    r.call("param_set", json!({"target": "job:0", "values": {"location": to}}));
    r.settle();
    assert!(texts(&mut r).iter().any(|x| x == "Full size"), "it stays one of photos when its folder is chosen");
    r.run("click queue/scroll/draft/job.add");
    let p = r.sh.s.app.project();
    let x = p.queue[0].photos.clone().expect("a job of photos");
    assert_eq!((p.queue.len(), p.queue[0].sequence, x.clips.len(), p.queue[0].params.text("location"), p.queue[0].preset.as_str()), (1, p.active().unwrap().id, 0, to.to_str().unwrap(), "full"));
    // another preset of photos
    r.call("render", json!({"op": "set", "job": "job:0", "photos": true, "preset": "small"}));
    r.settle();
    assert!(texts(&mut r).iter().any(|x| x.starts_with("4 photos · JPEG · Long side 1200")));
    // a film has its own
    r.run("command page.deliver");
    let f = r.call("timeline", json!({"op": "create", "name": "Film"}));
    r.call("timeline", json!({"op": "activate", "timeline": f["timeline"]}));
    r.settle();
    assert!(r.sh.s.seq().is_some_and(|q| !q.album), "{}", r.h.dump());
    let t = texts(&mut r);
    assert!(t.iter().any(|x| x.contains("YouTube")) && !t.iter().any(|x| x.starts_with("4 photos")), "{t:?}");
    r.run("command page.photo");
    let t = texts(&mut r);
    assert!(t.iter().any(|x| x.starts_with("4 photos · JPEG · Long side 1200")), "that of the album is as it was: {t:?}");
}
/// All masks of a photo are seen at once, each with its name, whatever the language and the size of the window.
#[test]
fn every_mask_is_seen() {
    for (n, size) in [(0, (1280.0, 800.0)), (1, (1728.0, 1117.0))] {
        let mut r = Rig::sized(&format!("masks{n}"), size);
        let mut all = vec![];
        for (i, part) in ["radial", "linear", "radial", "brush", "light", "linear", "radial"].iter().enumerate() {
            let y = 0.2 + 0.08 * i as f64;
            all.push(r.mask(json!({"part": part, "points": [[0.3, y], [0.5, y + 0.3]]})))
        }
        for lang in [Lang::En, Lang::Zh] {
            set_thread_lang(Some(lang));
            r.settle();
            let chips: Vec<(String, pn_base::Rect)> = all.iter().map(|m| r.h.tree().nodes.iter().find(|x| x.path.ends_with(&format!("parts/part.{m}"))).map(|x| (x.label.clone(), x.rect)).unwrap_or_else(|| panic!("{lang:?} {size:?}: mask {m} is hidden\n{}", r.h.dump()))).collect();
            let column = r.h.tree().nodes.iter().find(|x| x.path.ends_with("inspector/panel")).unwrap().rect;
            assert!(chips.iter().all(|c| c.1.x >= column.x && c.1.r() <= column.r() && c.1.w > 20.0), "{lang:?} {size:?}: {chips:?}");
            assert!((0..7).all(|a| (a + 1..7).all(|b| chips[a].1.intersect(&chips[b].1).is_empty() && chips[a].0 != chips[b].0)), "{lang:?} {size:?}: {chips:?}");
            // each is reached, and what is below them is below them
            for m in &all {
                r.run(&format!("click parts/part.{m}"));
                assert_eq!(r.sh.s.target_node().map(|t| t.1), Some(*m));
            }
            let low = chips.iter().map(|c| c.1.b()).fold(0.0, f32::max);
            assert!(r.mid("parts/amount/slider").1 > low);
        }
        set_thread_lang(Some(Lang::En))
    }
}
/// A step says what became of which photo: of one, of its group, of a mask.
#[test]
fn history_says_photo_and_value() {
    let mut r = Rig::grouped("history");
    let last = |r: &Rig| { let h = r.sh.s.app.engine.doc.history(); h.iter().find(|x| x.current).unwrap().label.clone() };
    let pull = |r: &mut Rig, row: &str| {
        let a = r.mid(&format!("inspector/photo/{row}/slider"));
        r.pull(a, (a.0 + 22.0, a.1));
    };
    pull(&mut r, "exposure");
    let l = last(&r);
    assert!(l.starts_with("Exposure +") && l.ends_with(" · Group of 3"), "{l}");
    r.run("click part.who/alone");
    pull(&mut r, "contrast");
    let l = last(&r);
    assert!(l.starts_with("Contrast +") && l.ends_with(" · DSC_0710.png"), "{l}");
    // typed
    r.run("click inspector/photo/contrast/value");
    r.run("key cmd+a\ntype 12\nkey enter");
    assert_eq!(last(&r), "Contrast +12 · DSC_0710.png");
    let m = r.mask(json!({"part": "radial", "points": [[0.3, 0.3], [0.5, 0.5]]}));
    r.run(&format!("click parts/part.{m}"));
    pull(&mut r, "exposure");
    let l = last(&r);
    assert!(l.starts_with("Exposure +") && l.ends_with(" · Ellipse · DSC_0710.png"), "{l}");
    // what is pulled in the photo says the mask too, and so does the line of hints: no window
    let m = r.mask(json!({"part": "linear", "points": [[0.5, 0.3], [0.5, 0.6]]}));
    r.run(&format!("click parts/part.{m}"));
    let b = r.mid("/softB");
    r.pull(b, (b.0, b.1 + 40.0));
    let l = last(&r);
    assert!(l.ends_with(" · Gradient · DSC_0710.png"), "{l}");
    let hint = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("hint")).map(|n| n.label.clone()).unwrap_or_default();
    assert!(hint(&r).contains("Gradient") && !hint(&r).contains("Window"), "{}", hint(&r));
    // an effect, and several photos
    r.look(3);
    r.run("click photo.tabs/photo.detail");
    pull(&mut r, "clarity");
    let l = last(&r);
    assert!(l.starts_with("Clarity +") && l.ends_with(" · DSC_0713.png"), "{l}");
    // what is taken back and done again keeps its name
    assert_eq!(r.h.ui.cmds.label("edit.undo"), format!("Undo {l}"));
    // in Chinese too
    set_thread_lang(Some(Lang::Zh));
    r.settle();
    r.run("click photo.tabs/photo.light");
    pull(&mut r, "exposure");
    let l = last(&r);
    assert!(l.starts_with("曝光 +") && l.ends_with(" · DSC_0713.png"), "{l}");
    // the list: the state that was opened is called one
    r.run("key alt+cmd+9");
    let rows: Vec<String> = r.h.tree().nodes.iter().filter(|x| x.path.contains("history/") && x.addr.starts_with("step:")).map(|x| x.label.clone()).collect();
    assert!(rows.iter().any(|x| *x == l) && !rows.iter().any(|x| x == "打开"), "{rows:?}");
    set_thread_lang(Some(Lang::En));
}
/// Numbers below the wheel have names: hue, saturation, luminance.
#[test]
fn the_wheel_has_hue_saturation_luminance() {
    let mut r = Rig::new("wheel");
    r.run("click photo.tabs/photo.colour");
    r.h.ui.persist.set_bool("section/photo.grading", true);
    r.settle();
    let value = |r: &Rig| r.sh.s.target_node().and_then(|(_, n)| r.node(n)).unwrap().params.value(schemas::node(), "log_shadow", Time::ZERO);
    for k in ["hue", "saturation", "luminance"] {
        assert!(r.has(&format!("grading_{k}/value")), "{k}\n{}", r.h.dump());
    }
    let bare: Vec<String> = r.h.tree().nodes.iter().filter(|x| x.path.contains("log_shadow/") && ["Y", "R", "G", "B"].iter().any(|c| x.path.ends_with(&format!("/{c}")))).map(|x| x.path.clone()).collect();
    assert!(bare.is_empty(), "{bare:?}");
    let mut set = |r: &mut Rig, k: &str, v: &str| {
        r.run(&format!("click grading_{k}/value"));
        r.run(&format!("key cmd+a\ntype {v}\nkey enter"));
    };
    // (a hue of no colour is kept until there is some of it)
    set(&mut r, "hue", "120");
    assert_eq!(value(&r)[3], 0.0);
    set(&mut r, "saturation", "40");
    let v = value(&r);
    assert!(v[1] > 0.05 && (v[0] - v[2]).abs() < 1e-3 && v[0] < -0.02, "green: {v:?}");
    let shown = |r: &Rig, k: &str| r.h.tree().nodes.iter().find(|x| x.path.ends_with(&format!("grading_{k}/value"))).unwrap().value.clone();
    assert_eq!((shown(&r, "hue").trim_end_matches('°').trim(), shown(&r, "saturation").as_str()), ("120", "40"));
    set(&mut r, "luminance", "-50");
    let w = value(&r);
    assert!((w[3] + 0.05).abs() < 1e-4 && w[..3] == v[..3], "{w:?}");
    // a pull of a slider is one step
    let steps = r.steps();
    let a = r.mid("grading_hue/slider");
    r.pull(a, (a.0 + 30.0, a.1));
    let x = value(&r);
    assert!(x[..3] != w[..3] && x[3] == w[3] && r.steps().0 == steps.0 + 1, "{x:?}");
}
/// The page says what is the matter: a file that is damaged, an album that is empty, repairs that are there.
#[test]
fn the_page_says_what_is_the_matter() {
    let mut r = Rig::new("says");
    // half of a JPEG, as a copy that broke off leaves it
    let whole = {
        let px = (0..320 * 240).map(|k| { let v = (k % 320) as f32 / 320.0; [v, 0.5, 1.0 - v, 1.0] }).collect();
        pn_media::encode_image(&pn_media::Image { w: 320, h: 240, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap()
    };
    // what is written as TIFF, whatever it is called: its size, 8 bits of red, green and blue, and where its one strip lies
    let tiff = {
        let tags: [(u16, u16, u32, u32); 9] = [(256, 3, 1, 320), (257, 3, 1, 240), (258, 3, 1, 8), (259, 3, 1, 1), (262, 3, 1, 1), (273, 4, 1, 122), (277, 3, 1, 1), (278, 3, 1, 240), (279, 4, 1, 320 * 240)];
        let mut d = b"II*\0\x08\0\0\0\x09\0".to_vec();
        tags.iter().for_each(|t| d.extend([&t.0.to_le_bytes()[..], &t.1.to_le_bytes(), &t.2.to_le_bytes(), &t.3.to_le_bytes()].concat()));
        d.extend([0; 4]);
        d.extend((0..320 * 240).map(|k| (k % 255) as u8));
        d
    };
    let cut = &tiff[..tiff.len() / 3];
    for (name, bytes) in [("half.jpg", &whole[..whole.len() * 2 / 3]), ("whole.jpg", &whole[..]), ("top.jpg", cut), ("all.tif", &tiff[..])] {
        std::fs::write(r.dir.join(name), bytes).unwrap();
        let m = r.call("media_import", json!({"paths": [r.dir.join(name)]}))["imported"][0]["id"].clone();
        let o = r.call("photo", json!({"op": "album", "album": "Real", "ids": [m]}));
        r.c.push(id_of(&o["added"][0]["clip"]).unwrap());
    }
    let said = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("/damaged")).map(|n| n.label.clone());
    r.look(4);
    assert!(r.until(|r| said(r).is_some()), "{}", r.h.dump());
    assert_eq!(said(&r).unwrap(), "The file is damaged, a part of the photo is missing: half.jpg");
    r.look(5);
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(30));
        r.settle();
    }
    assert_eq!(said(&r), None, "a whole one says nothing");
    r.look(6);
    assert!(r.until(|r| said(r).is_some()), "{}", r.h.dump());
    assert!(said(&r).unwrap().ends_with("top.jpg"));
    r.look(7);
    r.until(|r| said(r).is_none());
    assert_eq!(said(&r), None);
    let o = r.call("photo", json!({"op": "export", "ids": [format!("clip:{}", r.c[6])], "folder": r.dir.join("out"), "format": "jpeg"}));
    assert!(o.to_string().contains("is not whole"), "{o}");
    // the tab of repairs has a dot
    let dot = |r: &Rig| r.h.dump().lines().any(|l| l.contains("photo.tabs/photo.repair") && l.contains("modified"));
    r.look(0);
    assert!(!dot(&r));
    r.call("photo", json!({"op": "repair", "ids": [format!("clip:{}", r.c[0])], "how": "heal", "points": [[0.5, 0.5]], "radius": 0.05}));
    r.settle();
    assert!(dot(&r), "{}", r.h.dump());
    r.look(1);
    assert!(!dot(&r));
    // an album with nothing in it
    let o = r.call("photo", json!({"op": "album", "name": "Empty", "ids": [format!("clip:{}", r.c[0])]}));
    let one = id_of(&o["added"][0]["clip"]).unwrap();
    r.call("timeline", json!({"op": "activate", "timeline": o["album"]}));
    r.call("photo", json!({"op": "album", "album": "Empty", "ids": [format!("clip:{one}")], "take_out": true}));
    r.settle();
    assert!(r.label("No photos in this album") && r.h.tree().nodes.iter().any(|n| n.path.contains("viewer") && n.label == "Import photos"), "{}", r.h.dump());
}
/// The menu of a photo fits on a small display, with what is used most on its first level; that of a look speaks of looks.
#[test]
fn menus_are_short_and_of_photos() {
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::sized(&format!("menu{lang:?}"), (1280.0, 800.0));
        set_thread_lang(Some(lang));
        let clips: Vec<String> = r.c[..3].iter().map(|c| format!("clip:{c}")).collect();
        r.call("grade_group", json!({"op": "add", "clips": clips, "name": "G", "timeline": "Real"}));
        r.settle();
        r.look(0);
        r.run(&format!("rclick {}", r.cell(0)));
        let rows: Vec<(String, pn_base::Rect)> = r.h.tree().nodes.iter().filter(|n| n.path.contains("/popup/") && n.rect.h > 10.0 && n.rect.h < 30.0).map(|n| (n.label.clone(), n.rect)).collect();
        assert!(rows.len() > 12 && rows.len() <= 28, "{} rows: {rows:?}", rows.len());
        assert!(rows.iter().all(|x| x.1.y >= 0.0 && x.1.b() <= 800.0), "{rows:?}");
        for id in ["photo.export", "photo.camera", "grade.auto", "media.show"] {
            assert!(r.has(&format!("popup/{id}")), "{id}\n{}", r.h.dump());
        }
        for id in ["photo.denoise", "version.new", "flag.blue", "photo.print", "grade.ungroup"] {
            assert!(!r.has(&format!("popup/{id}")), "{id} is one step further");
        }
        r.run("key escape");
        set_thread_lang(Some(Lang::En));
    }
}
/// At more than its whole size the next photo, of another shape, is what is seen, and not what lies beside it.
#[test]
fn the_next_photo_fills_the_viewer() {
    let mut r = Rig::new("shape");
    let wide = r.picture("wide.png", (2400, 1600));
    let high = r.picture("high.png", (1200, 2400));
    let ids: Vec<Value> = r.call("media_import", json!({"paths": [wide, high]}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    let o = r.call("photo", json!({"op": "album", "album": "Real", "ids": ids}));
    r.c.extend(o["added"].as_array().unwrap().iter().map(|c| id_of(&c["clip"]).unwrap()));
    r.settle();
    r.look(4);
    let (x, y) = r.at(0.9, 0.9);
    r.run(&format!("mouse {x} {y}\nkey z"));
    let area = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/panel")).map(|n| n.rect);
    let seen = |r: &Rig| r.sh.panels.viewer.shown().expect("a photo").visible();
    let full = seen(&r);
    assert!(full.w > 600.0 && full.h > 400.0, "{full:?} {:?}", area(&r));
    r.run("key right");
    let now = seen(&r);
    // (the upright one has 1200 pixels of width: as wide as the viewer, or all of it)
    assert!(now.w >= full.w.min(1199.0) - 1.0 && now.h >= full.h - 1.0, "{full:?} then {now:?}");
    r.run("key left");
    let back = seen(&r);
    assert!((back.w - full.w).abs() < 1.5 && (back.h - full.h).abs() < 1.5, "{full:?} then {back:?}");
}
/// While the crop of a photo changes, its picture in the strip is the one that there was, and nothing that lies beside the photo.
#[test]
fn the_strip_shows_no_black_while_a_crop_changes() {
    let mut r = Rig::new("strip");
    let clip = format!("clip:{}", r.c[0]);
    r.call("photo", json!({"op": "edit", "ids": [clip], "values": {"aspect": "4:1", "exposure": 0.5}}));
    r.settle();
    // the share of the cell that is black
    let black = |r: &mut Rig| -> f32 {
        let path = r.cell(0);
        let c = r.h.tree().nodes.iter().find(|n| n.path == path).unwrap().rect;
        // (its picture, without the outline and the line of its name)
        let (x0, x1, y0, y1) = (c.x + 8.0, c.r() - 8.0, c.y + 8.0, c.b() - 40.0);
        let (w, px) = (r.h.pixel_size().0 as usize, r.h.pixels().unwrap());
        let at: Vec<bool> = (y0 as usize..y1 as usize).flat_map(|y| (x0 as usize..x1 as usize).map(move |x| (x, y))).map(|(x, y)| px[(y * w + x) * 4..][..3].iter().all(|v| *v < 6)).collect();
        at.iter().filter(|b| **b).count() as f32 / at.len().max(1) as f32
    };
    // (its picture is made in the background)
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        r.settle();
    }
    assert!(black(&mut r) < 0.02, "{}", black(&mut r));
    for aspect in ["1:1", "4:5"] {
        r.sh.s.drag(pn_ui::prelude::EditPhase::Begin, "Crop", "photo", json!({"op": "edit", "ids": [clip], "values": {"aspect": aspect}})).unwrap();
        // (a gesture that nothing carries ends after some frames)
        let Rig { sh, h, .. } = &mut r;
        for _ in 0..2 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        assert!(r.sh.s.dragging());
        let n = black(&mut r);
        assert!(n < 0.02, "{aspect}: {n} of it is black");
        let _ = r.sh.s.drag(pn_ui::prelude::EditPhase::Cancel, "Crop", "photo", Value::Null);
        r.settle();
    }
}

/// From the moment a mask is asked for until it is there the sliders are nobody's: the photo and its group stay as they are, the column says what is looked for, and Esc gives it up.
#[test]
fn sliders_wait_for_the_mask() {
    use std::sync::atomic::Ordering::Relaxed;
    let hold = |on: bool| pn_views::photo_parts::HOLD.with(|h| h.store(on, Relaxed));
    for group in [false, true] {
        let mut r = if group { Rig::grouped("waits-g") } else { Rig::new("waits") };
        r.slide("exposure");
        let was = r.exposure();
        hold(true);
        r.run("click inspector/parts/part.new");
        r.run("click popup/light");
        assert!(r.has("part.expected"), "it is said where the sliders are\n{}", r.h.dump());
        assert!(r.masks_lit().is_empty());
        r.slide("exposure");
        r.slide("contrast");
        // (and by keys)
        r.run("key ]");
        assert_eq!(r.exposure(), was, "nothing but the mask is changed");
        // it is there: the sliders are its
        hold(false);
        assert!(r.until(|r| !r.masks_lit().is_empty()), "{}", r.h.dump());
        assert!(!r.has("part.expected"));
        let n = r.masks_lit()[0];
        r.slide("exposure");
        assert_eq!(r.exposure().1[1..], was.1[1..]);
        let of = |r: &Rig| r.sh.s.node(r.sh.s.target_node().unwrap().0, n).unwrap().params.f(schemas::node(), schemas::np::EXPOSURE, Time::ZERO);
        assert!(of(&r) > 0.1);
        // Esc gives it up, and the photo has the sliders again
        hold(true);
        let steps = r.steps();
        r.run("click inspector/parts/part.new");
        r.run("click popup/light");
        assert!(r.has("part.expected"));
        r.run("key escape");
        assert!(!r.has("part.expected"));
        hold(false);
        r.until(|r| r.sh.s.tasks.running() == 0);
        r.settle();
        assert_eq!(r.steps(), steps, "no mask comes that was given up");
        // whoever goes on to another photo meanwhile stays there
        hold(true);
        r.run("click inspector/parts/part.new");
        r.run("click popup/light");
        r.look(3);
        assert!(!r.has("part.expected"));
        hold(false);
        r.until(|r| r.sh.s.tasks.running() == 0);
        r.settle();
        assert_eq!(r.sh.s.target_clip().unwrap().id, r.c[3]);
        assert!(r.masks_lit().is_empty());
    }
}
/// A mask that is drawn or pressed in the photo: at once it is said what is to be done, in the column and in the hint line, wherever the pointer is; the column shows no other mask
/// meanwhile, and the tab is one that has sliders for it.
#[test]
fn a_mask_says_what_it_waits_for() {
    let mut r = Rig::new("expects");
    let n = r.mask(json!({"part": "linear", "points": [[0.5, 0.3], [0.5, 0.6]]}));
    r.run(&format!("click inspector/parts/part.{n}"));
    for (what, text) in [("color", "Press a colour in the photo"), ("linear", "Drag from full to nothing")] {
        r.run("click inspector/photo.tabs/photo.frame");
        r.run(&format!("click inspector/parts/part.{n}"));
        r.run("click inspector/parts/part.new");
        r.run(&format!("click popup/{what}"));
        assert!(r.h.tree().nodes.iter().any(|n| n.path.ends_with("part.expected") && n.label.contains(text)), "{}", r.h.dump());
        assert!(r.said().contains(text), "{}", r.said());
        assert!(r.masks_lit().is_empty() && !r.has("parts/intersect"), "the mask before is not what is made\n{}", r.h.dump());
        assert!(r.has("exposure/slider"), "and the tab is Light\n{}", r.h.dump());
        r.run("key escape");
        assert!(!r.has("part.expected"));
        assert_eq!(r.masks_lit(), [n]);
    }
}
/// What is lit is what ⌫ takes: with a mask lit the mask goes, however it came to be lit; with none lit the photo.
#[test]
fn backspace_takes_what_is_lit() {
    let drawn = || json!({"part": "linear", "points": [[0.5, 0.3], [0.5, 0.6]]});
    // a slider of it was pulled
    let mut r = Rig::new("lit-one");
    let n = r.mask(drawn());
    r.run(&format!("click inspector/parts/part.{n}"));
    r.slide("exposure");
    r.run("key enter");
    r.run("key cmd+a\ntype Top\nkey enter");
    assert_eq!(r.node(n).unwrap().label, "Top", "Enter names what is lit");
    r.slide("exposure");
    r.run("key backspace");
    assert!(r.node(n).is_none() && r.photos() == 4, "{}", r.said());
    // it is back: lit, and it goes again
    r.run("key cmd+z");
    let lit = r.masks_lit();
    r.run("key backspace");
    assert_eq!((r.node(n).is_none(), r.photos()), if lit == [n] { (true, 4) } else { (false, 3) });
    r.run("key cmd+z");
    // to the next photo and back
    r.run(&format!("click inspector/parts/part.{n}"));
    r.run("key right");
    assert!(r.masks_lit().is_empty());
    r.run("key left");
    assert!(r.masks_lit().is_empty(), "no mask is lit that the keys are not for");
    // (nor by a row that is no value of a node)
    r.run("rclick inspector/photo/hdr/value");
    r.run("key escape");
    assert!(r.masks_lit().is_empty());
    let cell = r.cell(0);
    r.run(&format!("click {cell}"));
    r.run("key backspace");
    assert_eq!(r.photos(), 3);
    r.run("key cmd+z");
    assert!(r.photos() == 4 && r.node(n).is_some());
    // its photo is pressed, or has its menu: the photo is meant
    r.run(&format!("click inspector/parts/part.{n}"));
    let cell = r.cell(0);
    r.run(&format!("rclick {cell}"));
    r.run("key escape");
    assert!(r.masks_lit().is_empty());
    r.run(&format!("click inspector/parts/part.{n}"));
    r.run("click inspector/photo.tabs/photo.colour");
    assert_eq!(r.masks_lit(), [n]);
    r.run("key backspace");
    assert!(r.node(n).is_none() && r.photos() == 4);
    r.run("key cmd+z");
    // the same mask of the next photo came along
    r.look(0);
    r.run("key cmd+c");
    r.look(1);
    r.run("key cmd+v");
    r.settle();
    r.look(0);
    r.run(&format!("click inspector/parts/part.{n}"));
    r.run("key right");
    if let [m] = r.masks_lit()[..] {
        r.run("key backspace");
        assert!(r.photos() == 4 && r.clip(1).grade.as_ref().is_none_or(|g| g.node(m).is_none()) && r.node(n).is_some(), "{}", r.said())
    }
    // of several photos
    let mut r = Rig::new("lit-n");
    let n = r.mask(drawn());
    r.run("key cmd+a");
    r.run(&format!("click inspector/parts/part.{n}"));
    assert_eq!(r.masks_lit(), [n]);
    r.run("key backspace");
    assert!(r.node(n).is_none() && r.photos() == 4);
    // of a photo's own slider nothing goes, and it is said in words of photos
    r.look(1);
    r.slide("exposure");
    r.run("key backspace");
    assert_eq!(r.photos(), 4);
    assert!(!r.said().contains("keyframe") && !r.h.ui.hint().contains("keyframe"), "{} {}", r.said(), r.h.ui.hint());
}

/// Photos are culled in a filter: the one that leaves it makes room for the next one, which is looked at and chosen, at the end for the one before; ⌘Z brings it back and shows it.
#[test]
fn culling_goes_on_where_it_was() {
    let mut r = Rig::new("cull");
    let here = |r: &Rig| (r.c.iter().position(|c| *c == r.sh.s.target_clip().unwrap().id).unwrap(), r.c.iter().position(|c| *c == r.sh.s.clip_under_playhead().unwrap().id).unwrap());
    pn_views::photo_grid::view(&mut r.h.ui).ask.text = "-rating:reject".into();
    r.settle();
    let cell = r.cell(1);
    r.run(&format!("click {cell}"));
    r.run("key d");
    assert!(!r.clip(1).enabled);
    assert_eq!(here(&r), (2, 2), "the next one");
    assert_eq!(r.sh.s.sel.to_vec(), [Obj::Clip(r.c[2])]);
    r.run("key right");
    assert_eq!(here(&r), (3, 3));
    r.run("key d");
    assert_eq!(here(&r), (2, 2), "at the end the one before");
    r.run("key cmd+z");
    assert_eq!((here(&r), r.clip(3).enabled), ((3, 3), true));
    r.run("key cmd+z");
    assert_eq!((here(&r), r.clip(1).enabled), ((1, 1), true));
    // stars, of one that was not the first
    for i in 0..4 {
        let m = format!("media:{}", r.clip(i).media);
        r.call("media_set", json!({"op": "set", "ids": [m], "values": {"rating": 4}}));
    }
    pn_views::photo_grid::view(&mut r.h.ui).ask.text = "rating:>=3".into();
    r.settle();
    let cell = r.cell(2);
    r.run(&format!("click {cell}"));
    r.run("key 1");
    assert_eq!(here(&r), (3, 3));
    // whoever looks at one that is not shown goes on from there
    r.look(2);
    r.run("key left");
    assert_eq!(here(&r), (1, 1));
}

/// A second range of a mask: both stand as its pieces, each has its rows, the sliders stay those of the mask, and ⌫ takes the piece that is chosen.
#[test]
fn a_second_range_is_beside_the_first() {
    let mut r = Rig::new("second");
    let n = r.mask(json!({"part": "light", "tones": [0.4, 1.0]}));
    r.run(&format!("click inspector/parts/part.{n}"));
    r.run("click inspector/parts/intersect");
    r.run("click popup/color");
    let at = r.at(0.8, 0.2);
    r.press(at);
    assert!(r.has("parts/piece.range") && r.has("parts/piece.second"), "{}", r.h.dump());
    assert_eq!(r.masks_lit(), [n], "one mask");
    assert!(r.has("parts/qual_size/slider") && !r.has("parts/qual_lum/low"), "what came is what is seen");
    assert!(r.has("parts/pick.1"));
    r.slide("exposure");
    let exposure = |r: &Rig| r.node(n).unwrap().params.f(schemas::node(), schemas::np::EXPOSURE, Time::ZERO);
    assert!(exposure(&r) > 0.1, "the sliders are the mask's");
    r.run("click inspector/parts/piece.range");
    assert!(r.has("parts/qual_lum/low") && !r.has("parts/qual_size/slider"));
    r.run("click inspector/parts/piece.second");
    r.run("key backspace");
    assert!(r.node(n).is_some() && !r.has("parts/piece.second") && r.photos() == 4, "{}", r.said());
    assert_eq!(pn_commands::tools::photo_parts::range_kind(&r.node(n).unwrap()), "light");
    r.run("key cmd+z");
    // what came first goes as well, and the mask with it all
    r.run("click inspector/parts/piece.range");
    r.run("key backspace");
    assert_eq!(pn_commands::tools::photo_parts::range_kind(&r.node(n).unwrap()), "color");
    r.run("key cmd+z");
    r.run(&format!("click inspector/parts/part.{n}"));
    r.run("click inspector/parts/part.whole");
    r.run(&format!("rclick inspector/parts/part.{n}"));
    r.run("click popup/object.remove");
    assert!(r.node(n).is_none() && r.masks_lit().is_empty() && !r.h.tree().nodes.iter().any(|x| x.label.contains("range") && x.path.contains("parts/part.")), "{}", r.h.dump());
}
/// Words of the page: of photos, one for one thing, and the photo's name in every step.
#[test]
fn the_page_speaks_of_photos() {
    let mut r = Rig::new("words");
    let name = r.clip(0).name.clone();
    let last = |r: &Rig| { let h = r.sh.s.app.engine.doc.history(); h.iter().find(|x| x.current).unwrap().label.clone() };
    // rejected, and taken back
    let cell = r.cell(0);
    r.run(&format!("rclick {cell}"));
    let menu = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("popup/")).map(|n| format!("{} {}", n.path.rsplit('/').next().unwrap(), n.label)).collect::<Vec<_>>();
    let m = menu(&r);
    assert!(m.iter().any(|x| x.starts_with("object.enable Reject")) && !m.iter().any(|x| x.starts_with("object.why") || x.starts_with("object.address")), "{m:?}");
    r.run("key escape");
    r.run("key d");
    assert_eq!(last(&r), format!("Reject · {name}"));
    r.run("key d");
    assert_eq!(last(&r), format!("Undo reject · {name}"));
    // a shape is said once, with the photo
    r.run("click inspector/photo.tabs/photo.frame");
    r.run("click inspector/photo/1:1");
    assert_eq!(last(&r), format!("Crop 1:1 · {name}"));
    // masks and repairs
    r.run("click inspector/photo.tabs/photo.light");
    r.run("click inspector/parts/part.new");
    r.run("click popup/light");
    assert!(r.until(|r| !r.masks_lit().is_empty()));
    assert_eq!(last(&r), format!("Light range · {name}"));
    // a tip of a slider names no node
    let s = r.h.tree().nodes.iter().find(|n| n.path.ends_with("highlights/slider")).unwrap().rect;
    r.h.mouse_move(s.x + s.w * 0.4, s.y + s.h * 0.5);
    for _ in 0..90 {
        let Rig { sh, h, .. } = &mut r;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    assert!(!r.h.dump().contains("node:") || !r.h.tree().nodes.iter().any(|n| n.path.contains("tooltip") && n.label.contains("node:")), "{}", r.h.dump());
    // Esc leaves the search
    r.run("click shots/tools/search\ntype 0712");
    assert!(r.h.ui.editing_text());
    r.run("key escape");
    assert!(!r.h.ui.editing_text() && pn_views::photo_grid::view(&mut r.h.ui).ask.text.is_empty());
}

/// A right press on an album chooses it, and loses none of the photos that were chosen: its menu makes an album of them, also where the album that is pressed is another one.
#[test]
fn an_album_of_what_was_chosen() {
    for other in [false, true] {
        let mut r = Rig::new(if other { "of-other" } else { "of-own" });
        if other {
            let m = format!("media:{}", r.clip(3).media);
            r.call("photo", json!({"op": "album", "name": "Second", "ids": [m], "plain": true}));
            r.settle();
        }
        let a = r.cell(1);
        r.run(&format!("click {a}"));
        r.sh.s.sel.add(Obj::Clip(r.c[2]));
        r.settle();
        assert_eq!(r.sh.s.sel.len(), 2, "{}", r.h.dump());
        let want: Vec<Id> = [1, 2].map(|i| r.clip(i).media).into();
        let row = if other { "Second" } else { "Real" };
        let path = r.h.tree().nodes.iter().find(|n| n.path.contains("albums/") && n.label == row).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
        r.run(&format!("rclick {path}"));
        let item = r.h.tree().nodes.iter().find(|n| n.label == "New album of the chosen photos").unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
        r.run(&format!("click {item}"));
        let p = r.sh.s.app.project();
        let new = p.sequences.values().find(|q| q.album && !["Real", "Second"].contains(&q.name.as_str())).expect("a new album");
        assert_eq!(new.video[0].clips.iter().map(|c| c.media).collect::<Vec<_>>(), want);
    }
}
/// What was done to a photo stands in Info, newest first: seen while the pointer is on it, gone back to with a press, and that is one step.
#[test]
fn the_history_of_a_photo_is_in_info() {
    let mut r = Rig::grouped("past");
    let lines = |r: &Rig| -> Vec<(String, bool)> { r.h.tree().nodes.iter().filter(|n| n.path.rsplit('/').next().is_some_and(|k| k.strip_prefix("past.").is_some_and(|k| k.parse::<u32>().is_ok()))).map(|n| (n.label.clone(), n.flags.has(Flags::CHECKED))).collect() };
    let with = |r: &Rig, n: usize, first: &str| lines(r).len() == n && lines(r)[0].0.starts_with(first) && lines(r)[0].1;
    // (nothing is said of one that nothing was done to)
    r.look(3);
    r.run("click photo.tabs/photo.info");
    assert!(lines(&r).is_empty() && !r.label("History"), "{}", r.h.dump());
    r.run("click photo.tabs/photo.light");
    // a slider that is pulled twice is one line
    r.run("drag inspector/photo/exposure/slider 12 0");
    let one = r.exposure().1[3];
    r.run("drag inspector/photo/exposure/slider 12 0");
    let two = r.exposure().1[3];
    assert!(two > one && one > 0.0, "{one} {two}");
    r.run("drag inspector/photo/contrast/slider 12 0");
    r.run("click photo.tabs/photo.info");
    assert!(r.until(|r| with(r, 3, "Contrast +")), "{:?}", lines(&r));
    let l = lines(&r);
    assert!(l[1].0.starts_with("Exposure +") && !l[1].0.contains("DSC"), "{l:?}");
    assert_eq!(l[2].0, "Before the first edit");
    // under the pointer it is seen, and nothing is changed
    let at = r.steps();
    r.run("hover inspector/info/past.2");
    assert_eq!((r.steps(), r.exposure().1[3], r.sh.s.preview.is_some()), (at, two, true));
    // a press goes there, ⌘Z comes back, and the list stays
    r.run("click inspector/info/past.1");
    assert_eq!(r.steps().0, at.0 + 1);
    assert_eq!(lines(&r).iter().map(|l| l.1).collect::<Vec<_>>(), [false, true, false]);
    let step = r.sh.s.app.engine.doc.history().last().unwrap().label.clone();
    assert!(step.starts_with("Back to: Exposure +") && step.ends_with(" · DSC_0713.png"), "{step}");
    r.run("click inspector/info/past.2");
    assert_eq!(r.exposure().1[3], 0.0);
    r.run("key cmd+z");
    r.run("key cmd+z");
    assert_eq!((r.steps().0, r.exposure().1[3]), (at.0, two));
    assert!(r.until(|r| with(r, 3, "Contrast +")), "{:?}", lines(&r));
    // a group has it in each of its photos, and goes along
    r.look(0);
    r.run("click photo.tabs/photo.light");
    let was = r.exposure();
    r.run("drag inspector/photo/exposure/slider 12 0");
    r.run("click photo.tabs/photo.info");
    assert!(r.until(|r| lines(r).first().is_some_and(|l| l.0.starts_with("Exposure +") && l.1)), "{:?}", lines(&r));
    r.look(1);
    assert!(r.until(|r| lines(r).first().is_some_and(|l| l.0.starts_with("Exposure +") && l.1)), "{:?}", lines(&r));
    r.run("click inspector/info/past.1");
    assert_eq!(r.exposure(), was);
}
