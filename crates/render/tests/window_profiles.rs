//! What windows cover against the formulas of color-spaces.md 9.5 (tools/qa/window_reference.py, which has no code of Pounce): profiles of circle,
//! rectangle and gradient with softness on each side, place, size, rotation, tracking, opacity, invert, and windows upon windows. Polygons and
//! curves: window_shapes.rs.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::Value;
use std::sync::Arc;

const NODE: Id = 301;
#[test]
fn windows_cover_what_the_formulas_say() {
    let r: Value = serde_json::from_str(include_str!("reference/windows.json")).unwrap();
    let n = |v: &Value| v.as_f64().unwrap();
    let (w, h) = (n(&r["size"][0]) as u32, n(&r["size"][1]) as u32);
    let at: Vec<(usize, usize)> = r["at"].as_array().unwrap().iter().map(|p| (n(&p[0]) as usize, n(&p[1]) as usize)).collect();
    let mut bad = vec![];
    let cases = r["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 17);
    for c in cases {
        let mut node = Node { id: NODE, ..Default::default() };
        for (k, x) in c["windows"].as_array().unwrap().iter().enumerate() {
            let kind = serde_json::from_value(x["kind"].clone()).unwrap();
            let op = serde_json::from_value(x["op"].clone()).unwrap();
            let mut win = Window { id: 500 + k as Id, kind, op, invert: x["invert"].as_bool().unwrap(), ..Default::default() };
            for (k, v) in x["values"].as_object().unwrap() {
                win.params.set_json(schemas::window(), k, v, None).unwrap()
            }
            node.windows.push(win)
        }
        // a node without a tool has a key as well
        node.params.set_f(schemas::node(), "exposure", 1.0).unwrap();
        let mut s = Setup::new(w, h);
        s.clip.grade = Some(Arc::new(Grade { nodes: vec![node], output: NODE, ..Default::default() }));
        let o = RenderOpts { key: Some((s.clip.id, NODE)), ..opts(w, h) };
        let (p, q) = s.build();
        let f = scene_frame(Scene::Vista, w as usize, h as usize);
        let key = render_at(&p, &q, Time::ZERO, &o, &move |_: &Need| Some(f.clone()));
        let want = c["want"].as_array().unwrap();
        assert_eq!(want.len(), at.len());
        let (worst, k) = at
            .iter()
            .zip(want)
            .enumerate()
            .map(|(k, ((x, y), v))| ((key.at(*x, *y)[0] as f64 - n(v)).abs(), k))
            .fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
        println!("{:<32} {worst:.5}", c["name"]);
        if worst > n(&r["tolerance"]) {
            bad.push(format!("{}: at {:?} {:.4}, the formula gives {:.4}", c["name"], at[k], key.at(at[k].0, at[k].1)[0], n(&want[k])))
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
