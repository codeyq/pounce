//! Outlines with a limit of work (mend6): many small ones that are joined by an operation are drawn as lines, and look as each of them does by itself; what an outline
//! is drawn of has an end, and it is said.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 160;
const H: usize = 90;
fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap_or_else(|| panic!("{kind}"));
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap_or_else(|e| panic!("{kind}.{id}: {e}"))
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
fn then(p: &mut Project, g: Id, from: Id, kind: &str, v: Value) -> Id {
    let n = add(p, g, kind, v);
    connect_comp_nodes(p, g, from, n, 0).unwrap();
    n
}
fn drawn(make: impl FnOnce(&mut Project, Id) -> Id) -> (Pic, RenderInfo) {
    let (p, s) = Setup::space(W as u32, H as u32, "rec709").build();
    let mut p = Project::clone(&p);
    let (_, g) = comp_of_clips(&mut p, s.id, &[s.video[0].clips[0].id], "").unwrap();
    let a = make(&mut p, g);
    let r = then(&mut p, g, a, "shape.render", json!({}));
    connect_comp_nodes(&mut p, g, r, 0, 0).unwrap();
    let p = Arc::new(p);
    let s = p.seq(s.id).unwrap().clone();
    let f = frame(&Pic::from_fn(W, H, |_, _, _, _| [0.5, 0.5, 0.5, 1.0]));
    let plan = Plan::build(&p, &s, Time::SECOND, &RenderOpts { transparent: true, ..opts(W as u32, H as u32) });
    render_info(&plan, &move |_: &Need| Some(f.clone()))
}
fn boolean(p: &mut Project, g: Id, op: &str) -> Id {
    let a = add(p, g, "shape.star", json!({"size": [400, 400], "sides": 5}));
    let b = add(p, g, "shape.star", json!({"size": [300, 500], "sides": 7}));
    let m = add(p, g, "shape.boolean", json!({"op": op}));
    connect_comp_nodes(p, g, a, m, 0).unwrap();
    connect_comp_nodes(p, g, b, m, 1).unwrap();
    m
}
#[test]
fn many_booleans_are_drawn_as_lines() {
    for op in ["union", "subtract", "intersect", "exclude"] {
        pn_render::comp::purge();
        let (one, _) = drawn(|p, g| boolean(p, g, op));
        // nine of them are drawn in the other way: the others lie outside of the picture
        let nine = |spacing: f32| {
            drawn(|p, g| {
                let m = boolean(p, g, op);
                then(p, g, m, "shape.grid", json!({"columns": 3, "rows": 3, "spacing": [spacing, spacing]}))
            }).0
        };
        // (over each other they cover what each of them does)
        let over = nine(90.0);
        let hole = one.px.iter().zip(&over.px).filter(|(a, b)| a[3] > 0.99 && b[3] < 0.98).count();
        assert_eq!(hole, 0, "{op}");
        let nine = nine(5000.0);
        let d = one.px.iter().zip(&nine.px).flat_map(|(a, b)| (0..4).map(move |c| (a[c] - b[c]).abs())).fold(0.0f32, f32::max);
        let far = one.px.iter().zip(&nine.px).filter(|(a, b)| (0..4).any(|c| (a[c] - b[c]).abs() > 0.1)).count();
        assert!(far * 200 < W * H && one.px.iter().any(|c| c[3] > 0.9) && one.px.iter().any(|c| c[3] < 0.1), "{op}: {far} points are others, {d}");
    }
    let (_, info) = drawn(|p, g| {
        let m = boolean(p, g, "exclude");
        then(p, g, m, "shape.grid", json!({"columns": 64, "rows": 64, "spacing": [20, 14]}))
    });
    assert!(info.passes < 100, "{} passes", info.passes);
}
#[test]
fn an_outline_has_an_end() {
    let told = |x: &RenderInfo| x.warnings.iter().any(|w| w.contains("lines, the first of them are drawn"));
    // many: all of them
    let (_, info) = drawn(|p, g| {
        let a = add(p, g, "shape.star", json!({"size": [40, 40], "sides": 64}));
        let a = then(p, g, a, "shape.grid", json!({"columns": 64, "rows": 64, "spacing": [20, 14]}));
        then(p, g, a, "shape.outline", json!({"width": 2, "dash": 3, "gap": 3}))
    });
    assert!(!told(&info), "{:?}", info.warnings);
    // where it would cost too much to take out what lies inside, every line is drawn, and it is said
    let (_, info) = drawn(|p, g| {
        let a = add(p, g, "shape.star", json!({"size": [40, 40], "sides": 64}));
        let a = then(p, g, a, "shape.grid", json!({"columns": 32, "rows": 32, "spacing": [40, 28]}));
        let m = add(p, g, "shape.boolean", json!({"op": "subtract"}));
        connect_comp_nodes(p, g, a, m, 0).unwrap();
        let b = add(p, g, "shape.star", json!({"size": [20, 20], "sides": 64}));
        let b = then(p, g, b, "shape.grid", json!({"columns": 32, "rows": 32, "spacing": [40, 28]}));
        connect_comp_nodes(p, g, b, m, 1).unwrap();
        then(p, g, m, "shape.outline", json!({"width": 2}))
    });
    assert!(info.warnings.iter().any(|w| w.contains("too many outlines to take out")), "{:?}", info.warnings);
    // three times as many at every step: at the ninth it has ended
    let (pic, info) = drawn(|p, g| {
        let mut a = add(p, g, "shape.star", json!({"size": [400, 400], "sides": 64}));
        for _ in 0..8 {
            a = then(p, g, a, "shape.outline", json!({"width": 2, "dash": 1, "gap": 1}));
        }
        a
    });
    assert!(told(&info), "{:?}", info.warnings);
    assert!(pic.px.iter().flatten().all(|v| v.is_finite()));
}
