//! ASC CDL (color-cdl): through every file there is, grades that are one, and what is said where a grade is more.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 64;
const H: u32 = 48;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    clips: Vec<Id>,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(name: &str, n: usize) -> Rig {
        let dir = std::env::temp_dir().join(format!("pounce-b-cdl-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = Rig { app: App::new(Engine::new()), dir, clips: vec![] };
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        let px = (0..W * H).map(|i| [0.2 + 0.6 * (i % W) as f32 / W as f32, 0.25 + 0.5 * (i / W) as f32 / H as f32, 0.7 - 0.4 * (i % W) as f32 / W as f32, 1.0]).collect();
        let path = r.dir.join("shot.png");
        pn_media::save_image(&path, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        let m = r.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].clone();
        r.ok("color_manage", json!({"op": "input", "ids": [m], "space": "slog3-sgamut3cine"}));
        for i in 0..n {
            let o = r.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}));
            let id: Id = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
            r.ok("param_set", json!({"target": format!("clip:{id}"), "values": {"name": format!("shot {i}")}}));
            r.clips.push(id)
        }
        r
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn clip(&self, k: usize) -> String {
        format!("clip:{}", self.clips[k])
    }
    fn picture(&self, k: usize) -> Image {
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame(&q, Time::from_secs(k as f64 + 0.5), &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) }).unwrap()
    }
}
type Sop = [f64; 10];
/// What the corrector of a clip is as a CDL, of its wheels (gain, lift, gamma, saturation).
fn of(p: &Project, seq: Id, clip: Id) -> Sop {
    let g = p.seq(seq).unwrap().clip(clip).unwrap().grade.clone().unwrap();
    let n = g.nodes.iter().find(|n| n.kind == NodeType::Corrector).unwrap();
    let v = |id: &str| n.params.value(schemas::node(), id, Time::ZERO).map(|x| x as f64);
    let (gain, lift, gamma, sat) = (v("gain"), v("lift"), v("gamma"), v("saturation"));
    let mut o = [0.0; 10];
    for i in 0..3 {
        o[i] = gain[i] * (1.0 - lift[i]);
        o[3 + i] = gain[i] * lift[i];
        o[6 + i] = 1.0 / gamma[i];
    }
    o[9] = sat[0];
    o
}
fn near(a: &Sop, b: &Sop, tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}
/// Corrections of every size, as long as wheels hold them.
fn some(n: usize) -> Vec<Sop> {
    let mut s = 99u64;
    let mut r = move |lo: f64, hi: f64| {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        lo + (hi - lo) * (s >> 40) as f64 / (1u64 << 24) as f64
    };
    (0..n)
        .map(|k| {
            let wide = k % 2 == 1;
            let mut o = [0.0; 10];
            (0..3).for_each(|i| {
                o[i] = if wide { r(0.2, 3.0) } else { r(0.9, 1.1) };
                o[3 + i] = if wide { r(-0.2, 0.3) } else { r(-0.02, 0.02) };
                o[6 + i] = if wide { r(0.4, 2.5) } else { r(0.9, 1.1) };
            });
            o[9] = if wide { r(0.0, 2.0) } else { r(0.9, 1.1) };
            o
        })
        .collect()
}
fn set(r: &Rig, k: usize, c: &Sop) {
    r.ok("grade", json!({"op": "cdl_set", "clips": [r.clip(k)], "slope": c[..3], "offset": c[3..6], "power": c[6..9], "sat": c[9]}));
}
/// The criterion: slope, offset, power and saturation to 1e-6 through CC, CCC, CDL and the comments of an EDL.
#[test]
fn corrections_come_back_through_every_file() {
    const N: usize = 24;
    let r = Rig::new("files", N);
    let all = some(N);
    let seq = r.app.project().active().unwrap().id;
    for (k, c) in all.iter().enumerate() {
        set(&r, k, c);
        let is = of(&r.app.project(), seq, r.clips[k]);
        assert!(near(&is, c, 1e-6), "{k}: {is:?} {c:?}");
    }
    let clips: Vec<String> = (0..N).map(|k| r.clip(k)).collect();
    let mut worst = 0f64;
    let mut held = |what: &str, p: &Project, seq: Id, ids: &[Id]| {
        for (k, c) in all.iter().enumerate() {
            let is = of(p, seq, ids[k]);
            let far = is.iter().zip(c).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
            worst = worst.max(far);
            assert!(far <= 1e-6, "{what} {k}: {is:?} {c:?}");
        }
    };
    for ext in ["ccc", "cdl", "cc"] {
        let files: Vec<(PathBuf, Vec<String>)> = match ext {
            "cc" => clips.iter().enumerate().map(|(k, c)| (r.dir.join(format!("{k}.cc")), vec![c.clone()])).collect(),
            _ => vec![(r.dir.join(format!("all.{ext}")), clips.clone())],
        };
        for (f, of) in &files {
            let o = r.ok("grade", json!({"op": "cdl_export", "clips": of, "path": f}));
            assert!(o["warnings"].is_null(), "{o}");
        }
        r.ok("grade", json!({"op": "reset", "clips": clips}));
        assert!(r.app.project().seq(seq).unwrap().clip(r.clips[1]).unwrap().grade.as_ref().is_none_or(|g| g.nodes.iter().all(|n| n.params.is_empty())));
        for (f, of) in &files {
            r.ok("grade", json!({"op": "cdl_import", "path": f, "clips": of}));
        }
        held(ext, &r.app.project(), seq, &r.clips);
    }
    let f = r.dir.join("cut.edl");
    r.ok("interchange", json!({"op": "export", "format": "edl", "path": f}));
    let text = std::fs::read_to_string(&f).unwrap();
    assert_eq!((text.matches("ASC_SOP").count(), text.matches("ASC_SAT").count()), (N, N), "{text}");
    r.ok("interchange", json!({"op": "import", "path": f}));
    let p = r.app.project();
    let new = p.sequences.values().find(|s| s.id != seq).expect("the list as a timeline");
    let mut ids: Vec<(Time, Id)> = new.video.iter().flat_map(|t| &t.clips).map(|c| (c.start, c.id)).collect();
    ids.sort();
    held("edl", &p, new.id, &ids.iter().map(|x| x.1).collect::<Vec<_>>());
    println!("worst: {worst:.1e}");
}
/// A grade that is one CDL together, with contrast and in several nodes: the file has all of it, and makes the same picture on another clip.
#[test]
fn grades_become_one_cdl_where_they_are_one() {
    let r = Rig::new("whole", 4);
    let node = |k: usize, values: Value| {
        let o = r.ok("grade_node", json!({"op": "add", "clip": r.clip(k)}));
        let n = o["node"].clone();
        r.ok("param_set", json!({"target": format!("node:{}/{n}", r.clips[k]), "values": values}));
    };
    let make = [
        // contrast about the grey of the space, and about a pivot; offset behind gain
        vec![json!({"gain": [1.1, 1.0, 0.95, 1.0], "lift": [0.01, 0.0, -0.01, 0.0], "contrast": 1.25}), json!({"offset": [0.01, -0.02, 0.0, 0.0], "contrast": 0.9, "pivot": 0.4})],
        // a power in the last one, saturation behind it
        vec![json!({"gain": [0.9, 1.0, 1.1, 1.0]}), json!({"gain": [1.2, 1.1, 1.0, 1.0], "gamma": [1.1, 1.0, 0.9, 1.0]}), json!({"saturation": 1.3}), json!({"saturation": 0.8})],
    ];
    for (k, nodes) in make.iter().enumerate() {
        for n in nodes {
            node(k, n.clone())
        }
        let f = r.dir.join(format!("{k}.cdl"));
        let o = r.ok("grade", json!({"op": "cdl_export", "clips": [r.clip(k)], "path": f}));
        assert!(o["warnings"].is_null(), "{o}");
        assert_eq!(o["taken"][0]["node"].as_str().unwrap().split(", ").count(), nodes.len(), "{o}");
        r.ok("param_set", json!({"target": r.clip(k + 2), "values": {"name": format!("shot {k}")}}));
        r.ok("grade", json!({"op": "cdl_import", "path": f, "clips": [r.clip(k + 2)]}));
        let (a, b) = (r.picture(k), r.picture(k + 2));
        let far = a.px.iter().zip(&b.px).flat_map(|(x, y)| (0..3).map(move |c| (x[c] - y[c]).abs())).fold(0f32, f32::max);
        let does = a.px.iter().zip(&r.picture(3 - k).px).flat_map(|(x, y)| (0..3).map(move |c| (x[c] - y[c]).abs())).fold(0f32, f32::max);
        assert!(far < 3e-3 && does > 0.02, "{k}: {far} {does}");
    }
}
/// What is more than a CDL is said, and the file has what its first corrector says; a power in front of another node is more, and so is an offset or a contrast behind one.
#[test]
fn what_is_more_than_a_cdl_is_said() {
    for (what, nodes) in [
        ("other nodes", vec![json!({"gain": [1.1, 1.0, 1.0, 1.0], "gamma": [1.1, 1.0, 1.0, 1.0]}), json!({"gain": [1.1, 1.0, 1.0, 1.0]})]),
        ("other nodes", vec![json!({"saturation": 0.5}), json!({"gain": [1.1, 1.0, 1.0, 1.0]})]),
        ("offset wheel beside gamma", vec![json!({"gamma": [1.1, 1.0, 1.0, 1.0], "offset": [0.1, 0.0, 0.0, 0.0]})]),
        ("Contrast", vec![json!({"gamma": [1.1, 1.0, 1.0, 1.0], "contrast": 1.2})]),
        ("Exposure", vec![json!({"exposure": 0.5})]),
    ] {
        let r = Rig::new("more", 1);
        for n in &nodes {
            let id = r.ok("grade_node", json!({"op": "add", "clip": r.clip(0)}))["node"].clone();
            r.ok("param_set", json!({"target": format!("node:{}/{id}", r.clips[0]), "values": n}));
        }
        let o = r.ok("grade", json!({"op": "cdl_export", "clips": [r.clip(0)], "path": r.dir.join("x.cdl")}));
        let said = o["warnings"].to_string();
        assert!(said.contains(what), "{what}: {o}");
    }
    // a window, a qualifier, a LUT, a curve: what the wheels say is not all of it
    for more in ["window", "qualifier", "lut", "curve"] {
        let r = Rig::new("more", 1);
        let id = r.ok("grade_node", json!({"op": "add", "clip": r.clip(0)}))["node"].clone();
        let node = format!("node:{}/{id}", r.clips[0]);
        r.ok("param_set", json!({"target": node, "values": {"gain": [1.1, 1.0, 1.0, 1.0]}}));
        match more {
            "window" => drop(r.ok("grade_node", json!({"op": "window_add", "node": node, "shape": "circle"}))),
            "qualifier" => drop(r.ok("param_set", json!({"target": node, "values": {"qual_on": true, "qual_lum": [0.2, 0.6, 0.0, 0.0]}}))),
            "lut" => drop(r.ok("grade_node", json!({"op": "set", "node": node, "values": {"lut": "builtin:teal_orange"}}))),
            _ => drop(r.ok("grade", json!({"op": "set_curve", "targets": [node], "curve": "y", "points": [[0, 0], [0.5, 0.7], [1, 1]]}))),
        }
        let o = r.ok("grade", json!({"op": "cdl_export", "clips": [r.clip(0)], "path": r.dir.join("x.cdl")}));
        assert!(o["warnings"].as_array().is_some_and(|w| !w.is_empty()), "{more}: {o}");
    }
}
