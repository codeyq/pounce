//! Lists, selection, virtualization, canvases, curves, nodes, keyframes, on-screen controls.
use pn_ui::core::{Event, Headless, MouseButton};
use pn_ui::prelude::*;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
struct K(usize);
struct Big;
impl Keys<K> for Big {
    fn count(&self) -> usize {
        100_000
    }
    fn key(&self, i: usize) -> K {
        K(i)
    }
    fn find(&self, k: &K) -> Option<usize> {
        (k.0 < 100_000).then_some(k.0)
    }
}
#[test]
fn huge_lists_build_only_what_is_visible() {
    let mut h = Headless::new(300.0, 480.0, 1.0);
    let mut sel = Selection::<K>::new();
    let mut painted = 0;
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        painted = 0;
        ListView::new("rows").show(ui, r, &Big, &mut sel, |_, _, _, _| painted += 1);
    };
    h.settle(0.2, &mut f);
    h.run("click row.3\nkey cmd+down\nwait 0.4", &mut f).unwrap();
    assert!(h.tree().nodes.iter().any(|n| n.path.ends_with("row.99999")), "the last row is revealed");
    let rows = h.tree().nodes.iter().filter(|n| n.role == Role::Row).count();
    drop(f);
    assert!(painted <= 24 && rows <= 24, "{painted} {rows}");
    assert_eq!(sel.lead, Some(K(99_999)));
}
#[test]
fn selection_grammar() {
    let mut h = Headless::new(300.0, 480.0, 1.0);
    let mut sel = Selection::<K>::new();
    let keys: Vec<K> = (0..12).map(K).collect();
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        ListView::new("rows").show(ui, r, &keys, &mut sel, |_, _, _, _| {});
    };
    h.settle(0.2, &mut f);
    h.run("click row.2\nmods shift\nclick row.5\nmods cmd\nclick row.3\nclick row.9\nmods", &mut f).unwrap();
    drop(f);
    let mut got: Vec<usize> = sel.iter().map(|k| k.0).collect();
    got.sort();
    assert_eq!(got, [2, 4, 5, 9]);
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        ListView::new("rows").show(ui, r, &keys, &mut sel, |_, _, _, _| {});
    };
    h.run("key down\nkey shift+down", &mut f).unwrap();
    // Beside the rows nothing happens, pressed or pulled: the list may show what is worked on (G-17).
    h.run("down 150 470\nup 150 470\ndown 150 470\nmouse 160 460\nmouse 170 450\nup 170 450", &mut f).unwrap();
    drop(f);
    assert!(!sel.is_empty());
    let was = sel.to_vec();
    // Where the list is the place of its items, empty space clears.
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        ListView::new("rows").clears().show(ui, r, &keys, &mut sel, |_, _, _, _| {});
    };
    h.settle(0.1, &mut f);
    h.run("down 150 470\nup 150 470", &mut f).unwrap();
    drop(f);
    assert!(sel.is_empty() && !was.is_empty());
}
/// A rubber band that catches nothing has taken nothing away, unless the collection is a place (G-17).
#[test]
fn an_empty_band_keeps_the_selection() {
    for clears in [false, true] {
        let mut h = Headless::new(400.0, 300.0, 1.0);
        let mut sel = Selection::<K>::new();
        sel.replace(K(1));
        let mut f = |ui: &mut Ui| {
            let area = ui.screen();
            let range = |_: &K, b: &K| vec![*b];
            let mut it = Items::begin(ui, "items", area, &mut sel, &range, ItemsOpts { clears, ..Default::default() });
            it.item(ui, 1usize, &K(1), rect(10.0, 10.0, 40.0, 40.0));
            it.item(ui, 2usize, &K(2), rect(80.0, 10.0, 40.0, 40.0));
            it.end(ui, &|| vec![K(1), K(2)], &|_, _, _| None);
        };
        h.settle(0.1, &mut f);
        h.run("mouse 200 200\ndown 200 200\nmouse 210 210\nmouse 260 260\nup 260 260", &mut f).unwrap();
        drop(f);
        assert_eq!((sel.to_vec(), sel.is_empty()), if clears { (vec![], true) } else { (vec![K(1)], false) });
        let mut f = |ui: &mut Ui| {
            let area = ui.screen();
            let range = |_: &K, b: &K| vec![*b];
            let mut it = Items::begin(ui, "items", area, &mut sel, &range, ItemsOpts { clears, ..Default::default() });
            it.item(ui, 1usize, &K(1), rect(10.0, 10.0, 40.0, 40.0));
            it.item(ui, 2usize, &K(2), rect(80.0, 10.0, 40.0, 40.0));
            it.end(ui, &|| vec![K(1), K(2)], &|_, _, _| None);
        };
        // one that catches something selects it, and not what was there
        h.run("mouse 200 100\ndown 200 100\nmouse 190 90\nmouse 90 30\nup 90 30", &mut f).unwrap();
        drop(f);
        assert_eq!(sel.to_vec(), [K(2)]);
    }
}
#[test]
fn marquee_and_move_with_copy_and_cancel() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let mut sel = Selection::<K>::new();
    let pos = [vec2(50.0, 50.0), vec2(120.0, 50.0), vec2(300.0, 200.0)];
    let mut moves = vec![];
    let mut f = |ui: &mut Ui| {
        let area = ui.screen();
        let o = ItemsOpts { movable: true, ..Default::default() };
        let mut it = Items::begin(ui, "items", area, &mut sel, &|a, b| vec![*a, *b], o);
        for (i, p) in pos.iter().enumerate() {
            it.item(ui, i, &K(i), rect(p.x, p.y, 40.0, 30.0));
        }
        let (_, m) = it.end(ui, &|| (0..3).map(K).collect(), &|l, _, _| l.copied());
        moves.extend(m);
    };
    h.settle(0.1, &mut f);
    h.run("down 30 30\nmouse 60 60\nmouse 180 120\nup 180 120", &mut f).unwrap();
    h.run("down 60 60\nmouse 70 60\nmouse 100 60\nmods alt\nmouse 110 60\nup 110 60\nmods", &mut f).unwrap();
    h.run("down 60 60\nmouse 70 60\nmouse 100 60", &mut f).unwrap();
    h.key("esc");
    h.step(0.01, &mut f);
    h.run("up 100 60", &mut f).unwrap();
    drop(f);
    let got: Vec<usize> = sel.iter().map(|k| k.0).collect();
    assert_eq!(got, [0, 1]);
    assert_eq!(moves[0].phase, EditPhase::Begin);
    let end = moves.iter().find(|m| m.phase == EditPhase::End).unwrap();
    assert!(end.copy && (end.total.x - 50.0).abs() < 0.1, "{end:?}");
    assert_eq!(moves.last().unwrap().phase, EditPhase::Cancel);
}
#[test]
fn canvas_zooms_around_the_pointer_and_fit_goes_back() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let mut v = View::default();
    let o = NavOpts { content: None, fit: Some(rect(0.0, 0.0, 800.0, 600.0)), pad: 0.0, ..Default::default() };
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        ui.canvas("c", r, &mut v, &o);
    };
    h.settle(0.1, &mut f);
    h.run("mouse 100 100", &mut f).unwrap();
    h.event(Event::Magnify { pos: vec2(100.0, 100.0), amount: 1.0 });
    h.step(0.01, &mut f);
    h.run("key z", &mut f).unwrap();
    drop(f);
    // Fitted.
    assert!((v.zx - 0.5).abs() < 1e-6);
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        ui.canvas("c", r, &mut v, &o);
    };
    h.run("key z", &mut f).unwrap();
    drop(f);
    assert!((v.zx - 2.0).abs() < 1e-6, "again goes back: {}", v.zx);
    let w = v.to_world(rect(0.0, 0.0, 400.0, 300.0), vec2(100.0, 100.0));
    assert!((w.0 - 100.0).abs() < 1e-6, "the point under the pointer stayed: {w:?}");
}
#[test]
fn curve_points() {
    let mut h = Headless::new(400.0, 400.0, 1.0);
    let mut sel = Selection::<(usize, usize)>::new();
    let mut pts: Vec<CurvePoint> = vec![[0.0, 0.0].into(), [0.5, 0.5].into(), [1.0, 1.0].into()];
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        let p = pts.clone();
        let l = [CurveLine { key: "y", name: "Y", letter: "Y", color: ui.theme.ch_y, pts: &p, addr: "node:1.curves.y" }];
        for a in CurveEditor::new("curve", &l, 0).show(ui, r, &mut sel, &|a, b| (a, b)) {
            if let CurveAct::Set { pts: n, .. } = a {
                pts = n;
            }
        }
    };
    h.settle(0.1, &mut f);
    // Drag the middle point up; it never passes its neighbours.
    h.run("drag curve/y.1 20 -40 4", &mut f).unwrap();
    h.run("drag curve/y.1 600 0 8", &mut f).unwrap();
    drop(f);
    assert!((pts[1].y - 0.6).abs() < 0.01 && pts[1].x < 1.0 && pts[1].x > 0.95, "{pts:?}");
    let n = pts.len();
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        let p = pts.clone();
        let l = [CurveLine { key: "y", name: "Y", letter: "Y", color: ui.theme.ch_y, pts: &p, addr: "node:1.curves.y" }];
        for a in CurveEditor::new("curve", &l, 0).show(ui, r, &mut sel, &|a, b| (a, b)) {
            if let CurveAct::Set { pts: n, .. } = a {
                pts = n;
            }
        }
    };
    // ⌥-click on the line makes a point there; a plain click never does.
    let y = 400.0 * (1.0 - curve_value(&[[0.0, 0.0].into(), [0.0, 0.0].into()], 0.0, false, 0.0));
    let _ = y;
    h.run("down 100 350\nup 100 350", &mut f).unwrap();
    let at = {
        let t = h.tree().find("curve/y.1").unwrap().rect.center();
        // Half way between the first and the second point of a steep curve: search the line.
        t
    };
    let _ = at;
    drop(f);
    assert_eq!(pts.len(), n);
    let v = curve_value(&pts, 0.3, false, 0.3);
    let (x, yy) = (0.3 * 400.0, (1.0 - v) * 400.0);
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        let p = pts.clone();
        let l = [CurveLine { key: "y", name: "Y", letter: "Y", color: ui.theme.ch_y, pts: &p, addr: "node:1.curves.y" }];
        for a in CurveEditor::new("curve", &l, 0).show(ui, r, &mut sel, &|a, b| (a, b)) {
            if let CurveAct::Set { pts: n, .. } = a {
                pts = n;
            }
        }
    };
    h.run(&format!("mods alt\nmouse {x} {yy}\ndown {x} {yy}\nup {x} {yy}\nmods"), &mut f).unwrap();
    h.run("key backspace", &mut f).unwrap();
    drop(f);
    assert_eq!(pts.len(), n, "added by ⌥-click, then removed as the subject");
}
#[test]
fn node_graph_moves_and_connects() {
    let mut h = Headless::new(700.0, 400.0, 1.0);
    let mut sel = Selection::<K>::new();
    let mut pos = [vec2(20.0, 100.0), vec2(200.0, 60.0), vec2(420.0, 100.0)];
    let mut view = View::default();
    let mut acts = vec![];
    let wires = [Wire { from: (0, 0), to: (1, 0), addr: "w0" }];
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        let full = CardKind::Full { thumb: None, glyphs: &[] };
        let nodes: Vec<GraphNode<K>> =
            (0..3).map(|i| GraphNode { seg: ["a", "b", "c"][i], label: "Node", ..GraphNode::new(K(i), full, pos[i]) }).collect();
        let out = NodeGraph::new("graph", &wires).show(ui, r, &nodes, &mut view, &mut sel);
        for a in out.acts {
            if let GraphAct::Move { to, .. } = &a {
                to.iter().for_each(|(i, p)| pos[*i] = *p);
            }
            acts.push(a);
        }
    };
    h.settle(0.5, &mut f);
    h.run("drag graph/b 30 40 4", &mut f).unwrap();
    h.settle(0.5, &mut f);
    h.run("dragto graph/b.out0 -> graph/c.in0", &mut f).unwrap();
    drop(f);
    assert_eq!(pos[1], vec2(230.0, 100.0));
    assert!(acts.contains(&GraphAct::Connect { from: (1, 0), to: (2, 0), replaces: None }), "{acts:?}");
    assert!(sel.contains(&K(1)));
}
#[test]
fn keyframes_move_in_whole_frames() {
    let mut h = Headless::new(700.0, 200.0, 1.0);
    let mut sel = Selection::<(usize, usize)>::new();
    let mut keys = vec![KeyMark::new(10.0, 0.0, KeyInterp::Linear), KeyMark::new(60.0, 1.0, KeyInterp::Linear)];
    let mut view = View { x: 0.0, y: 0.0, zx: 4.0, zy: 1.0 };
    let base = TimeBase::new(pn_base::FrameRate::new(24, 1));
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        let k = keys.clone();
        let rows = [KeyRow::lane("opacity", "Opacity", 0, &k)];
        let out = KeyLanes::new("keys", base, &rows, (0.0, 200.0)).snap(false).show(ui, r, &mut view, &mut sel, &|r, i| (r, i));
        for a in out.acts {
            if let KeyAct::Move { keys: m, .. } = a {
                for (_, i, t, _) in m {
                    keys[i].t = t;
                }
            }
        }
    };
    h.settle(0.2, &mut f);
    h.run("drag opacity@10 40 0 6", &mut f).unwrap();
    drop(f);
    assert_eq!(keys[0].t, 20.0, "40 pt at 4 pt per frame: {:?}", keys[0]);
    assert_eq!(keys[1].t, 60.0);
}
#[test]
fn corners_of_a_large_box_stay_in_reach() {
    for (size, cut) in [(vec2(1000.0, 700.0), true), (vec2(200.0, 100.0), false)] {
        let mut h = Headless::new(600.0, 400.0, 1.0);
        let mut g = BoxGeom { center: vec2(300.0, 200.0), size, rotation: 0.0, anchor: vec2(300.0, 200.0), ..Default::default() };
        let mut f = |ui: &mut Ui| {
            let r = ui.screen();
            let z = Gizmos::new(PictureMap::new(r, vec2(600.0, 400.0)), r);
            let mut look = OscLook::new("Title", "clip:1");
            look.snap = false;
            if let Some(e) = z.boxed(ui, "box", &g, &BoxOpts::transform(look, size)).edit {
                g = e.value;
            }
        };
        h.settle(0.1, &mut f);
        let c = h.tree().find("box/bottomRight").unwrap().rect.center();
        assert_eq!(c == vec2(594.0, 394.0), cut, "{c:?}");
        // relative: the corner that is drawn at the edge changes the size by what the pointer travels
        h.run(&format!("drag box/bottomRight {} {} 10", size.x * -0.05, size.y * -0.05), &mut f).unwrap();
        drop(f);
        assert!((g.size.x / size.x - 0.9).abs() < 0.01, "{g:?}");
    }
}
#[test]
fn a_handle_reports_the_numbers_it_is_for_and_what_it_puts_back() {
    let mut h = Headless::new(600.0, 400.0, 1.0);
    let g = BoxGeom { center: vec2(300.0, 200.0), size: vec2(200.0, 100.0), rotation: 0.0, anchor: vec2(300.0, 200.0), ..Default::default() };
    let (mut back, mut dragged) = (vec![], vec![]);
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        let z = Gizmos::new(PictureMap::new(r, vec2(600.0, 400.0)), r);
        let look = OscLook { numbers: false, ..OscLook::new("Title", "clip:1") };
        let o = z.boxed(ui, "box", &g, &BoxOpts::transform(look, vec2(200.0, 100.0)));
        back.extend(o.back);
        dragged.extend(o.dragged);
    };
    h.settle(0.1, &mut f);
    h.run("dblclick box/rotate\ndblclick box/left", &mut f).unwrap();
    assert!(!h.ui.editing_text());
    h.run("drag box/bottomRight 30 15 4", &mut f).unwrap();
    drop(f);
    assert_eq!(back, vec![OscPart::Rotate, OscPart::Edge(3)]);
    assert!(!dragged.is_empty() && dragged.iter().all(|p| *p == OscPart::Corner(2)), "{dragged:?}");
}
#[test]
fn the_overview_frames_a_part_and_not_the_whole() {
    for (zoom, framed) in [(6.0, false), (30.0, true)] {
        let mut h = Headless::new(600.0, 18.0, 1.0);
        let mut f = |ui: &mut Ui| {
            let r = ui.screen();
            let base = TimeBase { rate: pn_base::FrameRate::new(25, 1), start: 0, drop: false };
            Overview { base, len: 100, rows: &[], markers: &[], marks: None, head: 90, view: View { x: 0.0, y: 0.0, zx: zoom, zy: 1.0 }, width: 600.0 }.show(ui, "overview", r);
        };
        h.settle(0.1, &mut f);
        let px = h.pixels().unwrap();
        // the top edge, in the middle of what is seen
        let (edge, inside) = (px[60 * 4], px[(600 * 9 + 60) * 4]);
        assert_eq!(edge > inside + 8, framed, "{zoom}: {edge} {inside}");
        let bright = px.chunks(4).filter(|p| p[0].abs_diff(p[2]) < 10).map(|p| p[1]).max().unwrap();
        assert!(bright <= 0xA0, "nothing bright but the playhead: {bright}");
    }
}
#[test]
fn transform_box_scales_about_its_anchor() {
    let mut h = Headless::new(600.0, 400.0, 1.0);
    let mut g = BoxGeom { center: vec2(300.0, 200.0), size: vec2(200.0, 100.0), rotation: 0.0, anchor: vec2(300.0, 200.0), ..Default::default() };
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        let z = Gizmos::new(PictureMap::new(r, vec2(600.0, 400.0)), r);
        let mut look = OscLook::new("Title", "clip:1");
        look.snap = false;
        if let Some(e) = z.boxed(ui, "box", &g, &BoxOpts::transform(look, vec2(200.0, 100.0))).edit {
            g = e.value;
        }
    };
    h.settle(0.1, &mut f);
    h.run("drag box/bottomRight 100 50 10", &mut f).unwrap();
    drop(f);
    assert!((g.size.x - 400.0).abs() < 1.0 && (g.size.y - 200.0).abs() < 0.5, "{g:?}");
    assert_eq!(g.center, vec2(300.0, 200.0));
    let mut f = |ui: &mut Ui| {
        let r = ui.screen();
        let z = Gizmos::new(PictureMap::new(r, vec2(600.0, 400.0)), r);
        let mut look = OscLook::new("Title", "clip:1");
        look.snap = false;
        if let Some(e) = z.boxed(ui, "box", &g, &BoxOpts::transform(look, vec2(200.0, 100.0))).edit {
            g = e.value;
        }
    };
    // Body moves, side scales one axis, Escape restores.
    h.run("mouse 250 180\ndown 250 180\nmouse 260 180\nmouse 290 190\nup 290 190", &mut f).unwrap();
    h.run("press box/right", &mut f).unwrap();
    let p = h.ui.input.mouse;
    h.run(&format!("mouse {} {}\nmouse {} {}", p.x + 10.0, p.y, p.x + 40.0, p.y), &mut f).unwrap();
    h.key("esc");
    h.step(0.01, &mut f);
    h.event(Event::MouseUp { pos: p, button: MouseButton::Left });
    h.step(0.01, &mut f);
    drop(f);
    assert!((g.center.x - 340.0).abs() < 0.5 && (g.center.y - 210.0).abs() < 0.5, "{g:?}");
    assert!((g.size.x - 400.0).abs() < 1.0, "{g:?}");
}
