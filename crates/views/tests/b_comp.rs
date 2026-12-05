//! Compositions by hand, what is new of them: viewers of nodes (comp-viewers), keyframes as a table and backwards (comp-curves), settings of a group
//! (comp-macro), notes, routers, instances, versions (comp-organize), nodes that are lit in a menu (G-81), strokes (comp-paint), mattes by name
//! (comp-channels). Every one the command that an agent calls.
use looked::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_ui::core::Event;
use pn_ui::i18n::set_lang;
use pn_ui::prelude::{Lang, MouseButton, RectExt};
use pn_views::viewer::nodes::Sub;
use pn_views::{Obj, Page};
use serde_json::{Value, json};

mod looked;

/// A composition as a clip on the Color page: a solid, and what is added to it.
struct R {
    t: T,
    comp: Id,
    clip: Id,
}
impl R {
    fn new() -> R {
        set_lang(Lang::En);
        let mut t = T::with(1600.0, |_, _| {});
        t.sh.s.page = Page::Color;
        t.frames(6);
        let clip = t.sh.s.f.p.active().unwrap().video[0].clips[0].id;
        let o = t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "comp", json!({"op": "create", "clips": [format!("clip:{clip}")], "name": "Card"})).unwrap().json;
        let comp = o["comp"].as_str().unwrap()[5..].parse().unwrap();
        let clip = t.sh.s.app.engine.doc.snapshot().active().unwrap().video[0].clips[0].id;
        let mut r = R { t, comp, clip };
        r.t.sh.s.click(Obj::Clip(clip), None);
        r.t.frames(8);
        r.run("click nodes/tabs/comp");
        r
    }
    fn run(&mut self, script: &str) {
        self.t.go(script);
        self.t.frames(4)
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let r = self.t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.t.frames(40);
        r
    }
    fn p(&self) -> ProjectRef {
        self.t.sh.s.app.engine.doc.snapshot()
    }
    fn g(&self) -> comp::CompRef {
        self.p().comp(self.comp).unwrap().clone()
    }
    fn steps(&self) -> usize {
        self.t.sh.s.app.engine.doc.position().0
    }
    fn add(&mut self, kind: &str, more: Value) -> Id {
        let mut a = json!({"op": "add", "comp": self.comp, "kind": kind});
        for (k, v) in more.as_object().unwrap() {
            a[k.as_str()] = v.clone()
        }
        let o = self.call("comp", a);
        o["node"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap()
    }
    fn n(&self, id: Id) -> comp::CompNode {
        self.g().find(id).unwrap().clone()
    }
    fn undo(&mut self) {
        assert!(self.t.sh.s.app.engine.doc.undo());
        self.t.frames(4)
    }
    /// Where a widget of the window is, by the end of its path.
    fn path(&self, end: &str) -> String {
        self.t.hl.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {end}\n{}", self.t.hl.dump()))
    }
    fn has(&self, end: &str) -> bool {
        self.t.hl.tree().nodes.iter().any(|n| n.path.ends_with(end))
    }
    /// The menu of a node, and a way through it.
    fn menu(&mut self, node: Id, way: &[&str]) {
        self.run(&format!("rclick nodes/graph/node.{node}"));
        for w in way {
            let p = self.path(w);
            self.run(&format!("click {p}"));
        }
    }
    /// Scrolls the Inspector until a widget of it is seen.
    fn reveal(&mut self, path: &str) {
        let body = self.t.hl.tree().nodes.iter().find(|n| n.path.ends_with("inspector/body/header/target")).map(|n| n.rect).unwrap();
        let c = pn_ui::prelude::vec2(body.cx(), body.y + 140.0);
        for _ in 0..200 {
            let n = self.t.hl.tree().nodes.iter().find(|n| n.path == path).cloned().unwrap_or_else(|| panic!("{path} is gone"));
            if n.visible.h > n.rect.h - 1.0 {
                return self.t.frames(2);
            }
            self.t.hl.event(Event::MouseMove { pos: c, delta: c - self.t.hl.ui.input.mouse });
            let d = pn_ui::prelude::vec2(0.0, if n.rect.y < c.y { 60.0 } else { -60.0 });
            self.t.hl.event(Event::Scroll { pos: c, delta: d, precise: true, phase: pn_ui::core::Phase::Changed });
            self.t.frames(1);
        }
        panic!("{path} does not come into view");
    }
    fn to(&mut self, x: f32, y: f32) {
        self.t.hl.mouse_move(x, y);
        self.t.frames(2)
    }
    fn down(&mut self, x: f32, y: f32) {
        self.to(x, y);
        self.t.hl.mouse_down(x, y);
        self.t.frames(2)
    }
    fn up(&mut self, x: f32, y: f32) {
        self.t.hl.mouse_up(x, y);
        self.t.frames(6)
    }
    /// The viewer until its pictures are there.
    fn drawn(&mut self) {
        for _ in 0..60 {
            self.t.frames(2);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

// ------------------------------------------------------------------ comp-viewers
#[test]
fn two_viewers_show_nodes() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let a = r.add("gain", json!({"after": l, "values": {"exposure": 1}}));
    let b = r.add("gain", json!({"after": a, "values": {"exposure": -3}}));
    assert!(!r.has("node.view0/split"));
    let n = r.steps();
    r.t.picture();
    r.menu(a, &["view.1"]);
    r.menu(b, &["view.2"]);
    let v = &r.t.sh.s.viewer.nodes;
    assert!(v.on && !v.one);
    assert_eq!((v.views[0].node(), v.views[1].node()), (Some((r.comp, a)), Some((r.comp, b))));
    // no step: what is looked at is not of the project
    assert_eq!(r.steps(), n);
    let press = |r: &mut R, i: usize, key: &str| {
        let p = r.t.hl.tree().nodes.iter().find(|n| n.path.contains(&format!("node.view.{i}/")) && n.path.ends_with(key)).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {key} of {i}\n{}", r.t.hl.dump()));
        r.run(&format!("click {p}"))
    };
    // the second buffer, and a line between both
    press(&mut r, 0, "nview.b");
    assert_eq!(r.t.sh.s.viewer.nodes.views[0].shown, 1);
    r.menu(b, &["view.1"]);
    assert_eq!(r.t.sh.s.viewer.nodes.views[0].buffers, [Some((r.comp, a)), Some((r.comp, b))]);
    press(&mut r, 0, "nview.split");
    assert!(r.t.sh.s.viewer.nodes.views[0].split);
    // a channel, the LUT, a small picture
    press(&mut r, 1, "nview.channel");
    let p = r.path("/Alpha");
    r.run(&format!("click {p}"));
    assert_eq!(r.t.sh.s.viewer.nodes.views[1].channel.map(|c| format!("{c:?}")).as_deref(), Some("Alpha"));
    press(&mut r, 1, "nview.lut");
    assert!(r.t.sh.s.viewer.nodes.views[1].no_lut);
    press(&mut r, 1, "nview.sub");
    let p = r.path("/nview.sub_result");
    r.run(&format!("click {p}"));
    assert_eq!(r.t.sh.s.viewer.nodes.views[1].sub, Sub::Result);
    r.drawn();
    // a part of the frame, drawn
    press(&mut r, 1, "nview.roi");
    assert!(r.t.sh.s.viewer.nodes.views[1].choosing);
    let pane = r.t.hl.tree().nodes.iter().filter(|n| n.path.contains("node.view.1")).map(|n| n.rect).reduce(|a, b| a.union(&b)).unwrap();
    let (x, y) = (pane.cx(), pane.cy());
    r.down(x - 60.0, y - 30.0);
    r.to(x + 60.0, y + 30.0);
    r.up(x + 60.0, y + 30.0);
    let roi = r.t.sh.s.viewer.nodes.views[1].roi.expect("a part");
    assert!(roi[2] > 0.05 && roi[3] > 0.05 && roi[0] >= 0.0 && roi[0] + roi[2] <= 1.0, "{roi:?}");
    r.drawn();
    // a flipbook of it, and one viewer
    press(&mut r, 1, "nview.flip");
    let f = r.t.sh.s.viewer.nodes.views[1].flip.clone().expect("a flipbook");
    assert!(f.frames > 10 && f.node == (r.comp, b), "{f:?}");
    r.drawn();
    press(&mut r, 0, "nview.one");
    assert!(r.t.sh.s.viewer.nodes.one);
    press(&mut r, 0, "nview.close");
    assert!(!r.t.sh.s.viewer.nodes.on);
    // the command of the palette turns them on again
    r.t.hl.ui.run("viewer.nodes");
    r.t.frames(4);
    assert!(r.t.sh.s.viewer.nodes.on);
    assert_eq!(r.steps(), n, "nothing of it is a step");
}

// ------------------------------------------------------------------ comp-curves
#[test]
fn keyframes_of_a_node_are_a_table() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let a = r.add("gain", json!({"after": l}));
    let addr = format!("comp:{}/{a}", r.comp);
    for (t, v) in [(0.0, 0.0), (1.0, 2.0), (3.0, -1.0)] {
        r.call("keyframe", json!({"op": "add", "target": addr, "param": "exposure", "at": t, "value": v}));
    }
    r.t.sh.s.set_sub(Obj::CompNode(r.comp, a));
    r.t.frames(6);
    r.t.hl.ui.run("keyframe.sheet");
    r.t.frames(6);
    let cells: Vec<String> = r.t.hl.tree().nodes.iter().filter(|n| n.path.contains("/cell.comp")).map(|n| n.value.clone()).collect();
    assert_eq!(cells.len(), 3, "{cells:?}\n{}", r.t.hl.dump());
    let cell = r.t.hl.tree().nodes.iter().find(|n| n.path.contains("/cell.comp") && n.value.starts_with('2')).unwrap().path.clone();
    let n = r.steps();
    r.run(&format!("dblclick {cell}\nkey cmd+a\ntype 3\nkey enter"));
    let keys = |r: &R| {
        let n = r.n(a);
        n.params.keys("exposure").unwrap().iter().map(|k| (k.t, k.v[0])).collect::<Vec<_>>()
    };
    assert_eq!(r.steps(), n + 1);
    assert!((keys(&r)[1].1 - 3.0).abs() < 1e-6, "{:?}", keys(&r));
    // backwards: one step
    r.t.hl.ui.run("keyframe.sheet");
    r.t.frames(4);
    let before = keys(&r);
    r.t.sh.s.sub.clear();
    for k in &before {
        r.t.sh.s.sub.add(Obj::Key(format!("{addr}.exposure").into(), k.0));
    }
    r.t.frames(4);
    let n = r.steps();
    r.t.hl.ui.run("keyframe.reverse");
    r.t.frames(6);
    assert_eq!(r.steps(), n + 1, "{:?}", r.t.hl.ui.said().map(|s| s.0.to_string()));
    let (a0, z) = (before[0].0, before[2].0);
    let want: Vec<(Time, f32)> = before.iter().rev().map(|k| (a0 + z - k.0, k.1)).collect();
    assert_eq!(keys(&r), want);
    r.undo();
    assert_eq!(keys(&r), before);
}

// ------------------------------------------------------------------ comp-macro
#[test]
fn the_settings_of_a_group_are_laid_out() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let a = r.add("gain", json!({"after": l}));
    let b = r.add("filter.defocus", json!({"after": a}));
    let o = r.call("comp", json!({"op": "group", "comp": r.comp, "nodes": [a, b], "name": "Look"}));
    let g: Id = o["node"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap();
    for (n, p) in [(a, "exposure"), (b, "radius")] {
        r.call("comp", json!({"op": "publish", "comp": r.comp, "node": n, "param": p}));
    }
    r.t.sh.s.set_sub(Obj::CompNode(r.comp, g));
    r.t.frames(8);
    let list = |r: &R| r.n(g).inner.unwrap().published.clone();
    let first = list(&r)[0].clone();
    let name = r.path(&format!("{}/name", first.id));
    let n = r.steps();
    r.reveal(&name);
    r.run(&format!("set {name} Brightness"));
    assert_eq!((list(&r)[0].name.as_str(), r.steps()), ("Brightness", n + 1), "{}", r.t.hl.dump());
    let page = r.path(&format!("{}/page", first.id));
    r.reveal(&page);
    r.run(&format!("set {page} Light"));
    let range = r.path(&format!("{}/range", first.id));
    r.reveal(&range);
    r.run(&format!("set {range} 0..2"));
    let x = list(&r)[0].clone();
    assert_eq!((x.page.as_str(), x.range), ("Light", Some([0.0, 2.0])));
    // its place in the list
    let more = r.path(&format!("{}/macro.more", first.id));
    r.reveal(&more);
    r.run(&format!("click {more}"));
    let down = r.path("/down");
    r.run(&format!("click {down}"));
    assert_eq!(list(&r)[1].id, first.id);
    // of a parameter that nobody sets any more: taken from the list
    let more = r.path(&format!("{}/macro.more", first.id));
    r.reveal(&more);
    r.run(&format!("click {more}"));
    let remove = r.path("/remove");
    r.run(&format!("click {remove}"));
    assert!(list(&r).iter().all(|x| x.id != first.id));
}

// ------------------------------------------------------------------ comp-organize
#[test]
fn notes_stand_in_the_graph() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let c = r.comp;
    let o = r.call("comp", json!({"op": "annotate", "comp": c, "note": "underlay", "text": "Key", "rect": [-60, -60, 420, 300]}));
    let id = o["mark"].as_u64().unwrap();
    r.call("comp", json!({"op": "annotate", "comp": c, "note": "bookmark", "text": "Start", "rect": [0, 0, 100, 100]}));
    let was = r.n(l).pos;
    let m = r.path(&format!("mark.{id}"));
    // an underlay is taken by its head, with what lies on it: one step
    let at = r.t.hl.tree().find(&m).unwrap().rect;
    let n = r.steps();
    r.down(at.x + 30.0, at.y + 8.0);
    r.to(at.x + 70.0, at.y + 28.0);
    r.up(at.x + 70.0, at.y + 28.0);
    assert_eq!(r.steps(), n + 1, "one drag is one step");
    let (now, mark) = (r.n(l).pos, r.g().marks.iter().find(|m| m.id == id).unwrap().clone());
    let by = [mark.rect[0] + 60.0, mark.rect[1] + 60.0];
    assert!(by[0] > 5.0 && by[1] > 2.0, "{by:?}");
    assert!((now[0] - was[0] - by[0]).abs() < 1.5 && (now[1] - was[1] - by[1]).abs() < 1.5, "{now:?} {was:?} {by:?}");
    r.undo();
    assert_eq!(r.n(l).pos, was);
    // its menu
    let m = r.path(&format!("mark.{id}"));
    let at = r.t.hl.tree().find(&m).unwrap().rect;
    let p = pn_ui::prelude::vec2(at.x + 30.0, at.y + 8.0);
    r.to(p.x, p.y);
    r.t.hl.event(Event::MouseDown { pos: p, button: MouseButton::Right, clicks: 1 });
    r.t.hl.event(Event::MouseUp { pos: p, button: MouseButton::Right });
    r.t.frames(4);
    let x = r.path("/remove");
    r.run(&format!("click {x}"));
    assert!(r.g().marks.iter().all(|m| m.id != id));
}
#[test]
fn instances_versions_and_kept_nodes_are_in_the_menu() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let a = r.add("gain", json!({"after": l, "values": {"exposure": 1}}));
    let exposure = |r: &R, n: Id| {
        let n = r.n(n);
        n.params.float(n.schema().unwrap(), "exposure", Time::ZERO)
    };
    // an instance is the same node once more
    let n = r.steps();
    r.menu(a, &["/instance"]);
    assert_eq!(r.steps(), n + 1);
    let i = r.g().nodes.iter().find(|x| x.instance != 0 && x.id != a).expect("an instance").id;
    r.call("param_set", json!({"target": format!("comp:{}/{a}", r.comp), "values": {"exposure": 2}}));
    assert_eq!(exposure(&r, i), 2.0);
    r.menu(i, &["/independent"]);
    r.call("param_set", json!({"target": format!("comp:{}/{a}", r.comp), "values": {"exposure": -1}}));
    assert_eq!((exposure(&r, i), exposure(&r, a)), (2.0, -1.0));
    // versions: another one, changed, and the first again
    r.menu(a, &["/sub.versions", "/version_new"]);
    assert_eq!((r.n(a).versions.len(), r.n(a).version), (2, 1));
    r.call("param_set", json!({"target": format!("comp:{}/{a}", r.comp), "values": {"exposure": 3}}));
    // one that is lit is seen (G-81), and nothing has happened
    let n = r.steps();
    r.run(&format!("rclick nodes/graph/node.{a}"));
    let p = r.path("/sub.versions");
    r.run(&format!("click {p}"));
    let p = r.path("/version.1");
    r.run(&format!("hover {p}"));
    r.t.pass(0.3);
    r.t.frames(4);
    assert_eq!(r.steps(), n);
    let shown = r.t.sh.s.f.p.comp(r.comp).unwrap().find(a).unwrap().clone();
    let pb = r.t.sh.s.app.engine.playback.program().expect("a program");
    let seen = pb.project.comp(r.comp).unwrap().find(a).unwrap().clone();
    assert_eq!(shown.params.float(shown.schema().unwrap(), "exposure", Time::ZERO), 3.0);
    assert_eq!(seen.params.float(seen.schema().unwrap(), "exposure", Time::ZERO), -1.0, "the viewer shows the version that is lit");
    r.run(&format!("click {p}"));
    assert_eq!((exposure(&r, a), r.steps()), (-1.0, n + 1));
    // kept on disk
    let n = r.steps();
    r.menu(a, &["/keep"]);
    assert!(r.n(a).keep && r.steps() == n + 1);
    r.menu(a, &["/keep"]);
    assert!(!r.n(a).keep);
}
#[test]
fn routers_are_points_of_a_wire() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let a = r.add("gain", json!({"after": l}));
    let o = r.add("router", json!({"after": l}));
    assert_eq!((r.n(o).inputs.clone(), r.n(a).inputs.clone()), (vec![l], vec![o]));
    // small, and wired as every other
    let t = r.t.hl.tree();
    let (small, large) = (t.find(&format!("nodes/graph/node.{o}")).unwrap().rect, t.find(&format!("nodes/graph/node.{a}")).unwrap().rect);
    assert!(small.w < large.w * 0.6 && small.h < large.h * 0.6, "{small:?} {large:?}");
    let k = r.add("mask.ellipse", json!({}));
    let n = r.steps();
    // a mask into a router of pictures is refused, and nothing happens
    r.run(&format!("dragto nodes/graph/node.{k}.outk nodes/graph/node.{o}.in0"));
    assert_eq!((r.steps(), r.n(o).inputs.clone()), (n, vec![l]));
}
/// Every kind of the menu has a name, stands in a category, and is one step with what it makes; one that is lit is tried.
#[test]
fn new_kinds_are_in_the_menu() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    for kind in ["filter.defocus", "gen.sky", "shape.star", "warp.displace", "channel.swizzle", "time.average", "custom", "paint", "mat.plain", "flow.tween", "flow.smooth", "saver", "deep.read", "channel.fog"] {
        r.t.sh.s.set_sub(Obj::CompNode(r.comp, l));
        r.t.frames(4);
        let n = r.steps();
        let nodes = r.g().nodes.len();
        r.run(&format!("rclick nodes/graph/node.{l}"));
        let cat = comp_kinds::kind(kind).unwrap().category;
        let add = r.t.hl.tree().nodes.iter().find(|n| n.path.ends_with("popup/sub.0")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no add\n{}", r.t.hl.dump()));
        r.run(&format!("click {add}"));
        let p = r.path(&format!("/sub.{cat}"));
        r.run(&format!("click {p}"));
        let p = r.path(&format!("/add:{kind}"));
        r.run(&format!("hover {p}"));
        r.t.pass(0.3);
        r.t.frames(4);
        assert_eq!(r.steps(), n, "{kind}: only looked at");
        let seen = r.t.sh.s.app.engine.playback.program().expect("a program").project.comp(r.comp).unwrap().nodes.len();
        assert_eq!(seen, nodes + 1, "{kind}: what is lit is seen");
        r.run(&format!("click {p}"));
        assert_eq!((r.steps(), r.g().nodes.len()), (n + 1, nodes + 1), "{kind}");
        r.undo();
    }
    // all of them are named in both languages
    for id in comp_kinds::all() {
        let k = comp_kinds::kind(&id).unwrap();
        assert!(!k.en.is_empty() && !k.zh.is_empty(), "{id}")
    }
}

// ------------------------------------------------------------------ comp-3d-scene
/// Something in space is added to what is drawn, is seen there while it is lit, and is one step; a light joins it, a material goes onto the thing that is chosen.
#[test]
fn things_in_space_stand_where_they_are_drawn() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let lit = |r: &mut R, node: Id, cat: &str, kind: &str| -> (usize, String) {
        r.t.sh.s.set_sub(Obj::CompNode(r.comp, node));
        r.t.frames(4);
        r.run(&format!("rclick nodes/graph/node.{node}"));
        let add = r.t.hl.tree().nodes.iter().find(|n| n.path.ends_with("popup/sub.0")).map(|n| n.path.clone()).unwrap();
        r.run(&format!("click {add}"));
        let p = r.path(&format!("/sub.{cat}"));
        r.run(&format!("click {p}"));
        let p = r.path(&format!("/add:{kind}"));
        r.run(&format!("hover {p}"));
        r.t.pass(0.3);
        r.t.frames(4);
        let seen = r.t.sh.s.app.engine.playback.program().expect("a program").project.comp(r.comp).unwrap().clone();
        (seen.nodes.len(), p)
    };
    let n = r.steps();
    let (many, p) = lit(&mut r, l, "three", "3d.shape");
    assert_eq!((many, r.steps()), (3, n), "the solid and what draws it are seen, and only looked at");
    let program = r.t.sh.s.app.engine.playback.program().unwrap().project.comp(r.comp).unwrap().clone();
    let drawn = program.node(program.output).unwrap();
    assert!(drawn.kind == "3d.render" && drawn.inputs.contains(&l), "over the footage");
    r.run(&format!("click {p}"));
    assert_eq!((r.steps(), r.g().nodes.len()), (n + 1, 3));
    let g = r.g();
    let solid = g.nodes.iter().find(|n| n.kind == "3d.shape").unwrap().id;
    let draw = g.nodes.iter().find(|n| n.kind == "3d.render").unwrap().id;
    assert!(g.output == draw && g.find(draw).unwrap().input(0) == solid);
    // a light: the two become a merge
    let (many, p) = lit(&mut r, solid, "three", "3d.light");
    assert_eq!(many, 5);
    r.run(&format!("click {p}"));
    let g = r.g();
    let merge = g.find(g.find(draw).unwrap().input(0)).unwrap().clone();
    let light = g.nodes.iter().find(|n| n.kind == "3d.light").unwrap().id;
    assert!(merge.kind == "3d.merge" && merge.inputs == [solid, light] && r.steps() == n + 2, "{:?}", merge.inputs);
    // a camera comes into the same one
    let (_, p) = lit(&mut r, solid, "three", "3d.camera");
    r.run(&format!("click {p}"));
    assert_eq!(r.g().find(merge.id).unwrap().inputs.len(), 3);
    // a material goes onto the solid
    let (_, p) = lit(&mut r, solid, "material", "mat.pbr");
    r.run(&format!("click {p}"));
    let g = r.g();
    let mat = g.nodes.iter().find(|n| n.kind == "mat.pbr").unwrap().id;
    assert_eq!(g.find(solid).unwrap().input(0), mat);
    for _ in 0..4 {
        r.undo()
    }
    assert_eq!(r.g().nodes.len(), 1)
}
/// A model is asked for as a file, and stands in the scene; a camera is written where the panel says.
#[test]
fn models_come_from_files_and_cameras_go_there() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let file = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../three/tests/files/more.usdc"));
    r.t.hl.platform().open_answers.push_back(vec![file.clone()]);
    r.menu(l, &["popup/sub.0", "/sub.three", "/add:3d.model"]);
    r.t.frames(60);
    let g = r.g();
    let m = g.nodes.iter().find(|n| n.kind == "3d.model").unwrap_or_else(|| panic!("no model: {:?}", g.nodes.iter().map(|n| &n.kind).collect::<Vec<_>>()));
    assert!(m.params.text("path").ends_with("more.usdc") && m.label == "more" && g.nodes.iter().any(|n| n.kind == "3d.render" && n.input(0) == m.id));
    let id = m.id;
    let out = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/views-camera.usda"));
    let _ = std::fs::remove_file(&out);
    r.t.hl.platform().save_answers.push_back(Some(out.clone()));
    r.menu(id, &["/space.export"]);
    r.t.frames(60);
    assert!(std::fs::read_to_string(&out).unwrap().contains("def Camera"));
    // a camera can be tracked from here: what cannot be says why
    let c = r.add("3d.camera", json!({}));
    r.t.frames(8);
    r.menu(c, &["/space.solve"]);
    r.t.frames(60);
    assert!(!r.g().find(c).unwrap().params.animated("position"), "a solid has no footage")
}
/// title-3d by hand: the sections are in the Inspector, the switch makes bodies in one step.
#[test]
fn a_title_is_made_of_bodies_in_the_inspector() {
    let mut r = R::new();
    let o = r.call("title", json!({"op": "add", "text": "AB", "at": 0, "dur": 2}));
    let id: Id = o["clip"].as_str().unwrap()[5..].parse().unwrap();
    r.t.sh.s.page = Page::Edit;
    r.t.sh.s.click(Obj::Clip(id), None);
    r.t.frames(12);
    // the sections lie far down
    let find = |r: &R, end: &str| r.t.hl.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.path.clone());
    for x in ["title∕d3", "title∕d3_camera", "title∕d3_light"] {
        assert!(find(&r, &format!("scroll/{x}")).is_some(), "{x}\n{}", r.t.hl.dump())
    }
    let on = |r: &R| r.t.sh.s.app.engine.doc.snapshot().active().unwrap().clip(id).unwrap().gen_params.float(schemas::title(), "d3", Time::ZERO);
    let n = r.steps();
    let switch = find(&r, "title∕d3/enable").unwrap_or_else(|| panic!("no switch\n{}", r.t.hl.dump()));
    r.reveal(&switch);
    r.run(&format!("click {switch}"));
    assert_eq!((on(&r), r.steps()), (1.0, n + 1));
    r.undo();
    assert_eq!(on(&r), 0.0)
}
// ------------------------------------------------------------------ comp-custom
#[test]
fn a_program_is_typed_in_the_inspector() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let a = r.add("custom", json!({"after": l, "values": {"code": "a"}}));
    r.t.sh.s.set_sub(Obj::CompNode(r.comp, a));
    r.t.frames(8);
    let code = |r: &R| r.n(a).params.text("code").to_string();
    let f = r.path("/code");
    r.reveal(&f);
    let n = r.steps();
    // what is not sound stays in its field, and says where; the node is as it was
    r.run(&format!("click {f}\nkey cmd+a\ntype a * nix"));
    let why = r.t.hl.tree().nodes.iter().find(|n| n.path.ends_with("/why")).map(|n| n.label.clone()).unwrap_or_default();
    assert!(why.contains("Line 1, column 5") && why.contains("nix"), "{why}");
    r.run("key cmd+enter");
    r.t.frames(4);
    assert_eq!((code(&r).as_str(), r.steps()), ("a", n));
    let shown = r.t.hl.tree().find(&f).map(|n| n.value.clone()).unwrap_or_default();
    assert_eq!(shown, "a * nix");
    // sound it is set, in one step; its values are parameters
    r.run(&format!("click {f}\nkey cmd+a\ntype param gain = 2 in 0..4; out = a * gain;\nkey cmd+enter"));
    r.t.frames(6);
    assert_eq!((code(&r).as_str(), r.steps()), ("param gain = 2 in 0..4; out = a * gain;", n + 1), "{}", r.t.hl.dump());
    let addr = format!("comp:{}/{a}.gain", r.comp);
    assert!(r.t.hl.tree().nodes.iter().any(|n| n.addr == addr), "{}", r.t.hl.dump());
    r.undo();
    assert_eq!(code(&r), "a");
}

// ------------------------------------------------------------------ comp-paint, comp-channels: in the picture
#[test]
fn a_stroke_is_drawn_in_the_viewer() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let a = r.add("paint", json!({"after": l}));
    r.t.sh.s.set_sub(Obj::CompNode(r.comp, a));
    r.t.frames(10);
    let pic = r.t.hl.tree().nodes.iter().find(|n| n.path.ends_with("viewer/program")).map(|n| n.rect).unwrap_or_else(|| panic!("{}", r.t.hl.dump()));
    let n = r.steps();
    r.down(pic.x + pic.w * 0.3, pic.y + pic.h * 0.4);
    let mut at = (0.0, 0.0);
    for i in 1..=20 {
        at = (pic.x + pic.w * (0.3 + 0.015 * i as f32), pic.y + pic.h * (0.4 + 0.1 * (i as f32 * 0.5).sin()));
        r.to(at.0, at.1)
    }
    r.up(at.0, at.1);
    let s = r.n(a).shapes.clone();
    assert_eq!((s.len(), r.steps()), (1, n + 1), "{:?}", r.t.hl.ui.said().map(|s| s.0.to_string()));
    let p = s[0].at(Time::ZERO);
    assert!(s[0].open && p.len() > 3 && p.len() <= 22, "{}", p.len());
    assert!((p[0].p[0] - 0.3).abs() < 0.01 && (p[0].p[1] - 0.4).abs() < 0.01 && (p.last().unwrap().p[0] - 0.6).abs() < 0.01, "{:?}", p[0]);
    r.undo();
    assert!(r.n(a).shapes.is_empty());
}
/// A picture of 64 x 36 with two things in it, the left and the right one, as Cryptomatte writes them: an uncompressed OpenEXR file.
fn two_things(path: &std::path::Path) {
    const W: i32 = 64;
    const H: i32 = 36;
    let names = ["A", "B", "CryptoObject00.A", "CryptoObject00.B", "CryptoObject00.G", "CryptoObject00.R", "G", "R"];
    let id = |x: i32| f32::from_bits(if x < W / 2 { 0x3f1a_2b3c } else { 0x40aa_bb01 });
    let mut o = vec![0x76, 0x2f, 0x31, 0x01, 2, 0, 0, 0];
    let mut attr = |n: &str, t: &str, d: &[u8]| {
        for x in [n, t] {
            o.extend(x.as_bytes());
            o.push(0)
        }
        o.extend((d.len() as u32).to_le_bytes());
        o.extend(d)
    };
    let mut list = vec![];
    for n in names {
        list.extend(n.as_bytes());
        list.push(0);
        for v in [2i32, 0, 1, 1] {
            list.extend(v.to_le_bytes())
        }
    }
    list.push(0);
    let window: Vec<u8> = [0, 0, W - 1, H - 1].iter().flat_map(|v: &i32| v.to_le_bytes()).collect();
    attr("channels", "chlist", &list);
    attr("compression", "compression", &[0]);
    attr("cryptomatte/1a2b3c4/conversion", "string", b"uint32_to_float32");
    attr("cryptomatte/1a2b3c4/hash", "string", b"MurmurHash3_32");
    attr("cryptomatte/1a2b3c4/manifest", "string", br#"{"left":"3f1a2b3c","right":"40aabb01"}"#);
    attr("cryptomatte/1a2b3c4/name", "string", b"CryptoObject");
    attr("dataWindow", "box2i", &window);
    attr("displayWindow", "box2i", &window);
    attr("lineOrder", "lineOrder", &[0]);
    attr("pixelAspectRatio", "float", &1f32.to_le_bytes());
    attr("screenWindowCenter", "v2f", &[0; 8]);
    attr("screenWindowWidth", "float", &1f32.to_le_bytes());
    o.push(0);
    let line = 8 + names.len() * W as usize * 4;
    let first = o.len() + H as usize * 8;
    (0..H as usize).for_each(|y| o.extend(((first + y * line) as u64).to_le_bytes()));
    for y in 0..H {
        o.extend(y.to_le_bytes());
        o.extend((line as i32 - 8).to_le_bytes());
        for n in names {
            for x in 0..W {
                let v = match n {
                    "CryptoObject00.R" => id(x),
                    "CryptoObject00.G" | "A" => 1.0,
                    "CryptoObject00.B" | "CryptoObject00.A" => 0.0,
                    _ => 0.3,
                };
                o.extend(v.to_le_bytes())
            }
        }
    }
    std::fs::write(path, o).unwrap()
}
#[test]
fn a_thing_is_picked_in_the_viewer() {
    let mut r = R::new();
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_comp_views");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("two-{}.exr", std::process::id()));
    two_things(&path);
    r.call("media_import", json!({"paths": [path]}));
    let m = *r.p().media.keys().next().unwrap();
    let l = r.add("media", json!({"media": format!("media:{m}")}));
    // from the menu of the loader: of the file that it shows
    r.t.sh.s.set_sub(Obj::CompNode(r.comp, l));
    r.t.frames(4);
    r.menu(l, &["popup/sub.0", "/sub.channel", "/add:channel.crypto"]);
    let a = r.g().nodes.iter().find(|n| n.kind == "channel.crypto").expect("a node").clone();
    assert_eq!(a.media, m);
    r.t.sh.s.set_sub(Obj::CompNode(r.comp, a.id));
    r.t.frames(10);
    r.t.picture();
    r.t.frames(4);
    let pic = r.t.hl.tree().nodes.iter().find(|n| n.path.ends_with("viewer/program")).map(|n| n.rect).unwrap();
    let picked = |r: &R| r.n(a.id).params.text("pick").to_string();
    let press = |r: &mut R, x: f32| {
        let (x, y) = (pic.x + pic.w * x, pic.y + pic.h * 0.5);
        r.down(x, y);
        r.up(x, y)
    };
    let n = r.steps();
    press(&mut r, 0.2);
    assert_eq!((picked(&r).as_str(), r.steps()), ("left", n + 1), "{:?}", r.t.hl.ui.said().map(|s| s.0.to_string()));
    press(&mut r, 0.8);
    assert_eq!(picked(&r), "left, right");
    r.t.hl.event(Event::Mods(pn_ui::core::Mods::ALT));
    press(&mut r, 0.2);
    r.t.hl.event(Event::Mods(pn_ui::core::Mods::NONE));
    assert_eq!((picked(&r).as_str(), r.steps()), ("right", n + 3));
    std::fs::remove_file(&path).unwrap();
}
#[test]
fn a_grid_is_dragged_in_the_viewer() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let a = r.add("warp.grid", json!({"after": l}));
    r.t.sh.s.set_sub(Obj::CompNode(r.comp, a));
    r.t.frames(10);
    r.t.picture();
    r.t.frames(4);
    let pic = r.t.hl.tree().nodes.iter().find(|n| n.path.ends_with("viewer/program")).map(|n| n.rect).unwrap();
    let pts = |r: &R| r.n(a).shapes[0].at(Time::ZERO);
    let was = pts(&r);
    let i = was.iter().position(|p| p.p[0] > 0.2 && p.p[0] < 0.8 && p.p[1] > 0.2 && p.p[1] < 0.8).unwrap();
    let h = r.path(&format!("grid{i}"));
    let n = r.steps();
    r.run(&format!("drag {h} {} {} 5", pic.w * 0.1, pic.h * 0.05));
    let now = pts(&r);
    assert_eq!(r.steps(), n + 1, "one drag is one step");
    assert!((now[i].p[0] - was[i].p[0] - 0.1).abs() < 0.006 && (now[i].p[1] - was[i].p[1] - 0.05).abs() < 0.006, "{:?} {:?}", was[i].p, now[i].p);
    assert!((0..was.len()).all(|k| k == i || now[k].p == was[k].p));
    r.undo();
    assert_eq!(pts(&r)[i].p, was[i].p);
}

// ------------------------------------------------------------------ comp-io
/// A saver writes its files from its menu, as `comp op=write` does, and that is no step.
#[test]
fn a_saver_writes_from_its_menu() {
    let mut r = R::new();
    let l = r.g().nodes[0].id;
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("b-comp-saver-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let s = r.add("saver", json!({"after": l, "values": {"path": dir.join("out.####.png").to_string_lossy(), "format": "png16"}}));
    let n = r.steps();
    r.menu(s, &["/write"]);
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let clip = r.p().active().unwrap().clip(r.clip).unwrap().clone();
    let frames = r.p().active().unwrap().rate.to_frame_round(clip.dur) as usize;
    assert!(files.len() == frames && files.iter().any(|f| f == "out.1001.png"), "{files:?} of {frames}");
    assert_eq!(r.steps(), n, "writing files is no step");
    // (only its own folder, by its path)
    std::fs::remove_dir_all(&dir).unwrap();
}
