//! What is on the screen of a large photo is drawn alone while something is dragged : with the network for noise as soon as the whole photo was drawn, whose noise it
//! goes by; the same pixels come out, also when what is dragged stands behind it.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_base::Id;
use pn_gpu::fmt;
use pn_model::*;
use pn_render::{Plan, RenderOpts, Renderer};
use serde_json::{Value, json};

const SIZE: (u32, u32) = (3000, 2000);
/// Edges, fine detail, colours beside black and white: what effects that look around themselves change.
fn scene(x: u32, y: u32) -> [f64; 3] {
    let (u, v) = (x as f64, y as f64);
    let fine = ((u * 0.9).sin() * (v * 0.7).cos()) * 0.06;
    let edge = if ((x / 130) + (y / 90)) % 2 == 0 { 0.45 } else { 0.05 };
    [edge + fine + 0.1 * (u / SIZE.0 as f64), edge * 0.9 + fine, edge * 0.7 + 0.12 * (v / SIZE.1 as f64)].map(|v| v.clamp(0.0, 1.0))
}
struct Shown {
    d: Desk,
    seq: SequenceRef,
    clip: Id,
    said: String,
}
fn shown(name: &str) -> Shown {
    let d = desk(name);
    let p = d.dir.join("DSC_1.DNG");
    dng::write(&p, SIZE.0, SIZE.1, "2026:09:03 06:45:12", scene);
    let id = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": [id]}));
    d.f.call("photo", json!({"op": "auto", "album": "A"}));
    let seq = d.f.app.project().seq(o["album"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap()).unwrap().clone();
    let said = o["added"][0]["clip"].as_str().unwrap().to_string();
    Shown { clip: seq.video[0].clips[0].id, d, seq, said }
}
impl Shown {
    fn edit(&self, v: Value) {
        self.d.f.call("photo", json!({"op": "edit", "ids": [self.said], "values": v}));
    }
    fn plan(&self, w: u32, h: u32) -> Plan {
        let p = self.d.f.app.project();
        let seq = p.seq(self.seq.id).unwrap().clone();
        let at = seq.clip(self.clip).unwrap().start;
        Plan::build(&p, &seq, at, &RenderOpts { exact: true, ..RenderOpts::new(w, h) })
    }
}

#[test]
fn a_part_goes_by_the_noise_of_the_whole_photo() {
    let s = shown("b40-seen");
    let e = &s.d.f.app.engine;
    let seen = [1400, 900, 260, 180];
    let tl = format!("timeline:{}", s.seq.id);
    s.edit(json!({"exposure": 0.2}));
    let g = s.d.f.app.project().seq(s.seq.id).unwrap().clip(s.clip).unwrap().grade.clone().unwrap();
    let node = format!("node:{}/{}", s.clip, g.output);
    s.d.f.call("param_set", json!({"timeline": tl, "target": node, "values": {"nr_net": 100}}));
    let whole = |p: &Plan| e.picture_part(p, fmt::RGBA16F, seen).unwrap().image;
    // nobody knows the noise of it: all of it is drawn
    let plan = s.plan(SIZE.0, SIZE.1);
    assert!(Renderer::global().part_of(&plan, seen).is_none());
    whole(&plan);
    for (name, v) in [("as it was drawn", json!({"nr_net": 100})), ("less of it", json!({"nr_net": 60})), ("the light behind it", json!({"contrast": 20}))] {
        s.d.f.call("param_set", json!({"timeline": tl, "target": node, "values": v}));
        let plan = s.plan(SIZE.0, SIZE.1);
        let part = Renderer::global().part_of(&plan, seen).unwrap_or_else(|| panic!("{name}: all of it is drawn"));
        let alone = e.picture_part(&plan.cut(part), fmt::RGBA16F, [seen[0] - part[0], seen[1] - part[1], seen[2], seen[3]]).unwrap().image;
        let all = whole(&plan);
        let off: Vec<f32> = all.px.iter().zip(&alone.px).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs() * 255.0).fold(0.0, f32::max)).collect();
        let (most, other) = (off.iter().fold(0.0f32, |a, b| a.max(*b)), 100.0 * off.iter().filter(|x| **x >= 0.5).count() as f32 / off.len() as f32);
        println!("{name}: {part:?}, {most:.2} steps of 8 bits apart at the most, {other:.2} % of the pixels by half a step");
        assert!(other < 1.0 && most < 2.0, "{name}: {most} steps, {other} %");
    }
}
