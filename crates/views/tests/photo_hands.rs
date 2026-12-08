//! What a hand does on the Photo page: nothing is changed or removed that nobody meant, and the tools do what they say.
use pn_base::*;
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Flags, Headless, Ui};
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
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-photo-hands-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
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
    // what only came along with the photo is not what is rejected or cropped
    r.run("click photo.tabs/photo.light");
    r.run("click inspector/parts/part.whole");
    r.run("drag inspector/photo/exposure/slider 12 0");
    r.run("key right");
    r.run("key d");
    assert!(!r.clip(1).enabled, "{}", r.said());
}
