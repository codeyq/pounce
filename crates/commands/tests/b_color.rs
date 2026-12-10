//! Tier B of color as commands: a LUT that is exported is the grade, the library of grades across projects, a window that is copied keeps its track.
use pn_base::*;
use pn_commands::difference::{Lab, de2000};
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
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// A timeline of W×H with this picture on it for two seconds, as `clip:` and its number.
    fn new(name: &str, space: &str, px: impl Fn(u32, u32) -> [f32; 3]) -> (Rig, Id) {
        let dir = std::env::temp_dir().join(format!("pounce-b-color-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let r = Rig { app: App::new(Engine::new()), dir };
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        let id = r.still("picture", space, px);
        (r, id)
    }
    fn still(&self, name: &str, space: &str, f: impl Fn(u32, u32) -> [f32; 3]) -> Id {
        let px = (0..W * H).map(|i| f(i % W, i / W)).map(|c| [c[0], c[1], c[2], 1.0]).collect();
        let path = self.dir.join(format!("{name}.png"));
        pn_media::save_image(&path, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        let m = self.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].clone();
        self.ok("color_manage", json!({"op": "input", "ids": [m], "space": space}));
        let o = self.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}));
        o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap()
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn picture(&self, secs: f64) -> Image {
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame(&q, Time::from_secs(secs), &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) }).unwrap()
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.app.project().active().unwrap().clip(id).unwrap().clone()
    }
}
fn random(seed: u32) -> impl Fn(u32, u32) -> [f32; 3] {
    move |x, y| {
        let h = |k: u32| {
            let mut v = (x * 7919 + y * 104_729 + k * 1_299_709 + seed).wrapping_mul(2_654_435_761);
            v ^= v >> 15;
            v = v.wrapping_mul(2_246_822_519);
            v ^= v >> 13;
            (v >> 8) as f32 / 16_777_216.0
        };
        // (four pixels of a colour: what is measured is none of its neighbours)
        [0, 1, 2].map(h)
    }
}
/// color-lut-export, criterion: a LUT against the grade on random colours, in CIEDE2000: no colour by more than 1 at 65 points (what is written when no size is
/// said), and none at 33 with curves in front of it. A table of 33 points by itself is within 1 for 99 of 100 colours, one of 17 for 94 of 100 (19 of 20 as `pounce` renders), with curves or
/// without: the rendering has an edge where a highlight rolls off into white, which a point every half stop does not meet.
#[test]
fn a_lut_is_its_grade_on_random_colours() {
    let spaces = [("slog3-sgamut3cine", "rec709"), ("dlog-dgamut", "rec709"), ("rec709", "rec709")];
    for (drt, (space, output)) in ["pounce2", "pounce"].into_iter().flat_map(|d| spaces.map(|s| (d, s))) {
        let (r, id) = Rig::new(&format!("lut-{drt}-{space}"), space, |x, y| random(11)(x / 2, y / 2).map(|v| 0.05 + 0.75 * v));
        r.ok("color_manage", json!({"op": "set", "values": {"output": output, "drt": drt}}));
        let (share, most) = if drt == "pounce" { (0.95, 2.4) } else { (0.94, 2.8) };
        let first = r.ok("grade_node", json!({"op": "add", "clip": format!("clip:{id}")}))["node"].clone();
        r.ok("param_set", json!({"target": format!("node:{id}/{first}"), "values": {"exposure": 0.35, "contrast": 12, "temp": 18, "saturation": 15, "lift": [0.01, 0.0, -0.01, 0.0], "gamma": [1.02, 1.0, 0.97, 1.0]}}));
        r.ok("grade", json!({"op": "set_curve", "clip": format!("clip:{id}"), "curve": "y", "points": [[0, 0.02], [0.4, 0.42], [1, 0.98]]}));
        let shown = r.picture(1.0);
        let lab = Lab::of(output);
        for (size, shaper) in [(None, false), (Some(33u32), true), (Some(33), false), (Some(17), true), (Some(17), false)] {
            let f = r.dir.join(format!("{}{shaper}.cube", size.unwrap_or(65)));
            let mut a = json!({"op": "export", "clip": format!("clip:{id}"), "path": f, "shaper": shaper});
            if let Some(n) = size {
                a["size"] = json!(n);
            }
            let o = r.ok("lut", a);
            let size = size.unwrap_or(65);
            assert_eq!((o["size"].clone(), o["shaper"].clone()), (json!(size), json!(shaper)), "{o}");
            let l = pn_color::Lut::load(&f).unwrap();
            assert_eq!((l.n as u32, !l.shaper.is_empty()), (size, shaper));
            let (mut worst, mut all) = ((0.0f64, [0.0f32; 3]), vec![]);
            for y in (1..H).step_by(2) {
                for x in (1..W).step_by(2) {
                    let code = random(11)(x / 2, y / 2).map(|v| 0.05 + 0.75 * v).map(|v| (v * 65535.0).round() / 65535.0);
                    let by = l.sample(code);
                    let p = shown.px[(y * W + x) as usize];
                    let d = de2000(lab.at([p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0), p[2].clamp(0.0, 1.0), 1.0]), lab.at([by[0].clamp(0.0, 1.0), by[1].clamp(0.0, 1.0), by[2].clamp(0.0, 1.0), 1.0]));
                    all.push(d);
                    if d > worst.0 {
                        worst = (d, code);
                    }
                }
            }
            all.sort_by(f64::total_cmp);
            let of = |share: f64| all[((all.len() - 1) as f64 * share) as usize];
            let mean = all.iter().sum::<f64>() / all.len() as f64;
            let what = format!("{drt} {space} {size} {shaper}: mean {:.3}, 19 of 20 {:.3}, 99 of 100 {:.3}, worst {:.3} at {:?}", mean, of(0.95), of(0.99), worst.0, worst.1);
            println!("{what}");
            if worst.0 > 5.0 {
                // which of the two is wrong
                let again = r.picture(1.0);
                let off = |a: &Image, b: &Image| a.px.iter().zip(&b.px).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max)).fold(0.0f32, f32::max);
                let by = |p: &Image| {
                    let mut m = 0.0f32;
                    for y in (1..H).step_by(2) {
                        for x in (1..W).step_by(2) {
                            let code = random(11)(x / 2, y / 2).map(|v| 0.05 + 0.75 * v);
                            let l = l.sample(code);
                            m = (0..3).map(|k| (l[k] - p.px[(y * W + x) as usize][k]).abs()).fold(m, f32::max)
                        }
                    }
                    m
                };
                println!("again: the picture differs from before by {}, the LUT from the new picture by {}; first pixels {:?} now {:?}, LUT {:?}", off(&shown, &again), by(&again), &shown.px[..3], &again.px[..3], l.sample(random(11)(0, 0).map(|v| 0.05 + 0.75 * v)));
                let d = std::env::temp_dir().join("b-color-wrong");
                let _ = std::fs::create_dir_all(&d);
                for (n, i) in [("shown", &shown), ("again", &again)] {
                    let _ = pn_media::save_image(&d.join(format!("{n}.png")), i, ImageFormat::Png16, 1.0);
                }
                let _ = std::fs::copy(&f, d.join("lut.cube"));
            }
            assert!(match (size, shaper) { (65, _) | (33, true) => worst.0 <= 1.0, (33, _) => of(0.99) <= 1.0 && worst.0 <= 1.1, _ => of(share) <= 1.0 && worst.0 <= most }, "{what}");
        }
    }
}
/// The table of every camera is the published curve and gamut of that camera and of no other, also of two that are near each other; it follows the clip when
/// that is read another way.
#[test]
fn a_lut_is_of_the_camera_that_the_clip_is_read_as() {
    type Log = ([f64; 7], [(f64, f64); 3]);
    // a, b, c, d of c log10(a x + b) + d, then e x + f below the cut
    let cameras: [(&str, Log); 3] = [
        ("slog3-sgamut3cine", ([1.0 / 0.19, 0.01 / 0.19, 261.5 / 1023.0, 420.0 / 1023.0, (171.2102946929 - 95.0) / 0.01125 / 1023.0, 95.0 / 1023.0, 0.01125], [(0.766, 0.275), (0.225, 0.800), (0.089, -0.087)])),
        ("dlog-dgamut", ([0.9892, 0.0108, 0.256663, 0.584555, 6.025, 0.0929, 0.0078], [(0.71, 0.31), (0.21, 0.88), (0.09, -0.08)])),
        ("vlog-vgamut", ([1.0, 0.00873, 0.241514, 0.598206, 5.6, 0.125, 0.01], [(0.730, 0.280), (0.165, 0.840), (0.100, -0.030)])),
    ];
    let white = (0.3127, 0.3290);
    let to_xyz = |p: [(f64, f64); 3]| pn_color::rgb_to_xyz(p[0], p[1], p[2], white);
    let to_709 = to_xyz([(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)]).inverse();
    let (r, id) = Rig::new("lut-camera", cameras[0].0, random(11));
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709-g24", "drt": "none"}}));
    let media = r.clip(id).media;
    for (space, (k, p)) in cameras {
        r.ok("color_manage", json!({"op": "input", "ids": [format!("media:{media}")], "space": space}));
        let f = r.dir.join("camera.cube");
        let o = r.ok("lut", json!({"op": "export", "clip": format!("clip:{id}"), "path": f, "size": 17, "overwrite": true}));
        assert_eq!(o["input"], space, "{o}");
        let l = pn_color::Lut::load(&f).unwrap();
        let m = to_709.mul(&to_xyz(p));
        let (mut seen, mut worst) = (0, 0.0f64);
        for (i, got) in l.table.iter().enumerate() {
            let code = [i % 17, i / 17 % 17, i / 289].map(|v| v as f64 / 16.0);
            let light = code.map(|y| if y >= k[4] * k[6] + k[5] { (10f64.powf((y - k[3]) / k[2]) - k[1]) / k[0] } else { (y - k[5]) / k[4] });
            let x = m.apply(light);
            if x.iter().all(|v| (0.002..0.98).contains(v)) {
                seen += 1;
                worst = (0..3).map(|c| (x[c].powf(1.0 / 2.4) - got[c] as f64).abs()).fold(worst, f64::max);
            }
        }
        assert!(seen > 80 && worst < 1e-3, "{space}: {worst} over {seen}");
    }
}
/// color-lut-export, "for log or display monitoring": space=log gives the codes the clip is read in. Without a grade that is every code as it was; with one,
/// the light is the graded light, with no rendering of it for a display. A space by name is that space; a clip for a display has no log.
#[test]
fn a_lut_for_log_monitoring_is_graded_log() {
    let (r, id) = Rig::new("lut-log", "slog3-sgamut3cine", random(11));
    let clip = format!("clip:{id}");
    let first = r.ok("grade_node", json!({"op": "add", "clip": clip}))["node"].clone();
    let export = |r: &Rig, more: Value| {
        let f = r.dir.join("log.cube");
        let mut a = json!({"op": "export", "clip": clip, "path": f, "size": 33, "overwrite": true});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let o = r.ok("lut", a);
        (pn_color::Lut::load(&f).unwrap(), o)
    };
    // what a camera can have: no light below its black, nothing beyond its gamut's white in a channel alone
    let codes = |i: usize| [i % 33, i / 33 % 33, i / 1089].map(|v| v as f32 / 32.0);
    let inside = |c: &[f32; 3]| c.iter().all(|v| (0.12..0.9).contains(v)) && c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]) < 0.2;
    let (plain, o) = export(&r, json!({"space": "log"}));
    assert_eq!((o["input"].as_str(), o["output"].as_str()), (Some("slog3-sgamut3cine"), Some("slog3-sgamut3cine")));
    let mut seen = 0;
    for (i, got) in plain.table.iter().enumerate() {
        let c = codes(i);
        if inside(&c) {
            seen += 1;
            assert!((0..3).all(|k| (got[k] - c[k]).abs() < 1.5e-3), "{c:?} became {got:?}");
        }
    }
    assert!(seen > 2000, "{seen}");
    // a stop more is twice the light of every code, and no rendering for a display touches it
    r.ok("param_set", json!({"target": format!("node:{id}/{first}"), "values": {"exposure": 1}}));
    let sp = pn_color::space("slog3-sgamut3cine");
    let (one, _) = export(&r, json!({"space": "log"}));
    for (i, got) in one.table.iter().enumerate() {
        let c = codes(i);
        if inside(&c) {
            let want = c.map(|v| sp.tf.encode(sp.tf.decode(v as f64) * 2.0));
            assert!((0..3).all(|k| (got[k] as f64 - want[k]).abs() < 4e-3), "{c:?} became {got:?}, not {want:?}");
        }
    }
    // a space by name, and the display as it was
    let (by_name, o) = export(&r, json!({"space": "vlog-vgamut"}));
    assert_eq!(o["output"], "vlog-vgamut");
    let (v, m) = (pn_color::space("vlog-vgamut"), sp.gamut.to(pn_color::space("vlog-vgamut").gamut));
    for (i, got) in by_name.table.iter().enumerate() {
        let c = codes(i);
        if inside(&c) {
            let want = m.apply(c.map(|x| sp.tf.decode(x as f64) * 2.0)).map(|x| v.tf.encode(x));
            assert!((0..3).all(|k| (got[k] as f64 - want[k]).abs() < 5e-3), "{c:?} became {got:?}, not {want:?}");
        }
    }
    let (display, o) = export(&r, json!({"space": "display"}));
    let (same, _) = export(&r, json!({}));
    assert!(display.table == same.table && o["output"] == r.app.project().color.output.as_str());
    let far = display.table.iter().zip(&one.table).filter(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 0.1)).count();
    assert!(far > display.table.len() / 3, "{far}");
    // there is no log of what is made for a display
    let (q, other) = Rig::new("lut-no-log", "rec709", random(11));
    let no = |v: Value| format!("{:#}", q.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "lut", v).err().unwrap());
    let f = q.dir.join("no.cube");
    assert!(no(json!({"op": "export", "clip": format!("clip:{other}"), "path": f, "space": "log"})).contains("no log"));
    let e = no(json!({"op": "export", "clip": format!("clip:{other}"), "path": f, "space": "slog3-sgamut9"}));
    assert!(e.contains("slog3-sgamut3") && e.contains("display, log"), "{e}");
    assert!(!f.exists());
}
/// A timeline with an output of its own has LUTs for that output, not for the project's: what the answer says, what the picture is.
#[test]
fn a_lut_is_for_the_output_of_its_timeline() {
    // (codes that are points of the table: nothing between them is measured here)
    let code = |x: u32, y: u32| random(11)(x / 2, y / 2).map(|v| ((0.05 + 0.75 * v) * 64.0).round() / 64.0);
    let (r, id) = Rig::new("lut-output", "slog3-sgamut3cine", code);
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709-g24"}}));
    let before = r.dir.join("project.cube");
    r.ok("lut", json!({"op": "export", "clip": format!("clip:{id}"), "path": before, "size": 65}));
    let seq = r.app.project().active_sequence;
    r.ok("timeline", json!({"op": "settings", "timeline": format!("timeline:{seq}"), "values": {"output": "pq"}}));
    let f = r.dir.join("own.cube");
    let o = r.ok("lut", json!({"op": "export", "clip": format!("clip:{id}"), "path": f, "size": 65}));
    assert_eq!(o["output"], "pq", "{o}");
    let (shown, l, old) = (r.picture(1.0), pn_color::Lut::load(&f).unwrap(), pn_color::Lut::load(&before).unwrap());
    let (mut worst, mut other) = (0.0f32, 0.0f32);
    for y in (1..H).step_by(2) {
        for x in (1..W).step_by(2) {
            let (code, p) = (code(x, y), shown.px[(y * W + x) as usize]);
            let apart = |q: [f32; 3]| (0..3).map(|c| (p[c] - q[c]).abs()).fold(0.0, f32::max);
            (worst, other) = (worst.max(apart(l.sample(code))), other.max(apart(old.sample(code))));
        }
    }
    assert!(worst < 2e-3 && other > 0.1, "{worst} from its own, {other} from the project's");
}
/// color-rgb-mixer, "swap buttons": two outputs exchange their rows with their keyframes and what of them is off; on a mixer that was not touched the channels
/// of the picture; twice is nothing.
#[test]
fn two_outputs_of_the_mixer_exchange_their_rows() {
    let (r, id) = Rig::new("swap", "rec709-g24", |x, y| random(3)(x / 4, y / 4));
    r.ok("color_manage", json!({"op": "set", "values": {"drt": "none", "working": "rec709-g24", "output": "rec709-g24"}}));
    let n = r.ok("grade_node", json!({"op": "add", "clip": format!("clip:{id}")}))["node"].clone();
    let at = format!("node:{id}/{n}");
    let own = |r: &Rig| r.clip(id).grade.as_ref().unwrap().node(n.as_u64().unwrap()).unwrap().params.clone();
    let plain = r.picture(0.0);
    for (which, order) in [("rg", [1usize, 0, 2]), ("gb", [0, 2, 1]), ("rb", [2, 1, 0])] {
        r.ok("grade_node", json!({"op": "swap_channels", "node": at, "channels": which}));
        let now = r.picture(0.0);
        for (p, q) in plain.px.iter().zip(&now.px) {
            assert!((0..3).all(|c| (p[order[c]] - q[c]).abs() < 2e-3), "{which}: {p:?} became {q:?}");
        }
        r.ok("grade_node", json!({"op": "swap_channels", "targets": [at], "channels": which}));
        assert!(own(&r).is_empty(), "{which} twice");
    }
    // values, keyframes, what is off
    r.ok("param_set", json!({"target": at, "values": {"mix_r": [0.7, 0.2, 0.1]}}));
    r.ok("param_set", json!({"target": at, "values": {"mix_g": {"keys": [{"t": 0, "v": [0, 1, 0]}, {"t": 1, "v": [0.5, 0.5, 0]}]}}}));
    r.ok("param_set", json!({"target": at, "values": {"mix_r": {"enabled": false}}}));
    let steps = r.app.engine.doc.position().0;
    r.ok("grade_node", json!({"op": "swap_channels", "node": at, "channels": "rg"}));
    let p = own(&r);
    assert_eq!(r.app.engine.doc.position().0, steps + 1, "one step");
    assert_eq!((p.keys("mix_r").unwrap().len(), p.keys("mix_g").is_none()), (2, true));
    assert_eq!((p.value(schemas::node(), "mix_r", Time::SECOND)[..3].to_vec(), p.find("mix_g").unwrap().v[..3].to_vec()), (vec![0.5, 0.5, 0.0], vec![0.7, 0.2, 0.1]));
    assert_eq!((p.is_off("mix_r"), p.is_off("mix_g")), (false, true));
    // not where nothing would be seen of it, and said so
    let no = |v: Value| format!("{:#}", r.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "grade_node", v.clone()).err().unwrap_or_else(|| panic!("{v}")));
    r.ok("param_set", json!({"target": at, "values": {"mix_mono": true}}));
    assert!(no(json!({"op": "swap_channels", "node": at, "channels": "gb"})).contains("black and white"));
    r.ok("param_set", json!({"target": at, "values": {"mix_mono": false}}));
    let layer = r.ok("grade_node", json!({"op": "add", "clip": format!("clip:{id}"), "kind": "layer"}))["node"].clone();
    assert!(no(json!({"op": "swap_channels", "node": format!("node:{id}/{layer}"), "channels": "gb"})).contains("no RGB mixer"));
    assert!(no(json!({"op": "swap_channels", "node": at})).contains("channels"));
}
/// color-parallel-layer: a parallel mixer has no composite mode and says so, a layer mixer has those that something can be seen of (no stencils).
#[test]
fn modes_are_of_layer_mixers_and_no_stencils() {
    let (r, id) = Rig::new("modes", "rec709", |_, _| [0.4; 3]);
    let no = |v: Value| format!("{:#}", r.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "param_set", v.clone()).err().unwrap_or_else(|| panic!("{v}")));
    for kind in ["parallel", "layer"] {
        let n = r.ok("grade_node", json!({"op": "add", "clip": format!("clip:{id}"), "kind": kind}))["node"].clone();
        let at = format!("node:{id}/{n}");
        if kind == "parallel" {
            assert!(no(json!({"target": at, "values": {"blend": "screen"}})).contains("layer mixer"));
            r.ok("param_set", json!({"target": at, "values": {"opacity": 0.5}}));
        } else {
            r.ok("param_set", json!({"target": at, "values": {"blend": "screen", "opacity": 0.5}}));
            let e = no(json!({"target": at, "values": {"blend": "stencil_alpha"}}));
            assert!(e.contains("screen") && !e.replace("'stencil_alpha'", "").contains("stencil"), "{e}");
        }
    }
    // a clip has them: it can be transparent
    r.ok("param_set", json!({"target": format!("clip:{id}"), "values": {"blend": "stencil_alpha"}}));
}
/// color-key-mixer, "outside nodes": a node behind one that has a key takes what that key leaves out. With the same change in both, every pixel is changed once.
#[test]
fn an_outside_node_takes_what_the_key_leaves() {
    let (r, id) = Rig::new("outside", "rec709-g24", |x, y| random(3)(x / 4, y / 4).map(|v| 0.1 + 0.3 * v));
    r.ok("color_manage", json!({"op": "set", "values": {"drt": "none", "working": "rec709-g24", "output": "rec709-g24"}}));
    let clip = format!("clip:{id}");
    let plain = r.picture(0.0);
    let n = r.ok("grade_node", json!({"op": "add", "clip": clip}))["node"].as_u64().unwrap();
    let change = json!({"gain": [1.5, 1.5, 1.5, 1.0]});
    r.ok("param_set", json!({"target": format!("node:{id}/{n}"), "values": change}));
    let whole = r.picture(0.0);
    r.ok("param_set", json!({"target": format!("node:{id}/{n}"), "values": {"qual_on": true, "qual_mode": "luma", "qual_lum": [0.25, 1.0, 0.1, 0.0]}}));
    let inside = r.picture(0.0);
    let steps = r.app.engine.doc.position().0;
    let o = r.ok("grade_node", json!({"op": "add", "clip": clip, "after": n, "connect": "outside"}));
    let out = o["node"].as_u64().unwrap();
    assert_eq!(r.app.engine.doc.position().0, steps + 1, "one step");
    let g = r.clip(id).grade.clone().unwrap();
    let x = g.node(out).unwrap();
    assert_eq!((x.key_in, x.inputs.clone(), g.output, x.params.float(schemas::node(), "key_invert", Time::ZERO)), (n, vec![n], out, 1.0));
    assert!(r.picture(0.0).px == inside.px, "it changes nothing yet");
    r.ok("param_set", json!({"target": format!("node:{id}/{out}"), "values": change}));
    let both = r.picture(0.0);
    // where the key is 1 or 0 each did its part; in between a share of both
    let (mut in_, mut out_) = (0, 0);
    for (((p, w), i), b) in plain.px.iter().zip(&whole.px).zip(&inside.px).zip(&both.px) {
        let key = (i[1] - p[1]) / (w[1] - p[1]);
        if !(0.02..=0.98).contains(&key) {
            (in_, out_) = (in_ + (key > 0.5) as u32, out_ + (key < 0.5) as u32);
            assert!((0..3).all(|c| (b[c] - w[c]).abs() < 0.02), "{p:?}: {b:?}, not {w:?}");
        }
    }
    assert!(in_ > 100 && out_ > 100, "{in_} inside, {out_} outside");
    let no = |v: Value| format!("{:#}", r.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "grade_node", v.clone()).err().unwrap_or_else(|| panic!("{v}")));
    assert!(no(json!({"op": "add", "clip": clip, "kind": "layer", "connect": "outside"})).contains("corrector"));
    assert!(no(json!({"op": "add", "clip": clip, "after": 0, "connect": "outside"})).contains("after"));
}
/// scope-gamut for agents: a frame with its limits flagged tells how many pixels of each there are: as many as there are in it, and as scope_read counts; the
/// numbers that come with it are of the picture, not of the flags.
#[test]
fn a_frame_tells_how_many_pixels_are_flagged() {
    let (r, _) = Rig::new("flags", "rec709-g24", |x, y| {
        let v = random(7)(x / 2, y / 2);
        match (x / 2 + y / 2) % 4 {
            0 => [0.0; 3],
            1 => [1.0; 3],
            _ => v.map(|v| v * 1.4 - 0.2).map(|v: f32| v.clamp(0.0, 1.0)),
        }
    });
    r.ok("color_manage", json!({"op": "set", "values": {"drt": "none", "working": "rec709-g24", "output": "rec709-g24"}}));
    let img = r.picture(1.0);
    let most = |p: &[f32; 4]| p[0].max(p[1]).max(p[2]);
    let (crushed, clipped) = (img.px.iter().filter(|p| most(p) <= 0.0015).count(), img.px.iter().filter(|p| most(p) >= 0.9985).count());
    let get = |overlays: Value| r.ok("frame_get", json!({"op": "frame", "at": ["1s"], "width": W, "stats": true, "overlays": overlays}));
    let o = get(json!(["crushed", "clipped", "illegal", "gamut_rec709"]));
    let near = |v: &Value, want: usize| (v.as_i64().unwrap() - want as i64).abs() <= (W * H / 200) as i64;
    assert!(crushed > 500 && clipped > 500 && near(&o["flagged_px"]["crushed"], crushed) && near(&o["flagged_px"]["clipped"], clipped), "{crushed} {clipped} {}", o["flagged_px"]);
    assert_eq!((o["flagged_px"]["illegal"].as_i64(), o["flagged_px"]["gamut_rec709"].as_i64()), (Some(0), Some(0)), "{}", o["flagged_px"]);
    let share = |v: &Value| (v.as_f64().unwrap() / 100.0 * (W * H) as f64).round() as i64;
    let s = &r.ok("scope_read", json!({"at": ["1s"]}))["frames"][0]["stats"];
    assert!((share(&s["crushed_pct"]) - crushed as i64).abs() <= (W * H / 200) as i64 && (share(&s["clipped_pct"]) - clipped as i64).abs() <= (W * H / 200) as i64, "{s}");
    let plain = get(json!(["center"]));
    assert_eq!(o["stats"], plain["stats"], "numbers of the picture");
    assert!(plain["flagged_px"].is_null());
    let one = get(json!(["clipped"]));
    assert_eq!(one["flagged_px"], json!({"clipped": o["flagged_px"]["clipped"]}));
}
/// color-window-combine, "convert to curve": a circle, a rectangle and a polygon become curves that cover the same (turned, with a soft edge), and go on with their
/// track; what has no outline is refused, keyframes of the place are told of.
#[test]
fn a_window_becomes_a_curve_of_the_same_outline() {
    let (r, id) = Rig::new("curve", "rec709-g24", |_, _| [0.4; 3]);
    r.ok("color_manage", json!({"op": "set", "values": {"drt": "none", "working": "rec709-g24", "output": "rec709-g24"}}));
    let n = r.ok("grade_node", json!({"op": "add", "clip": format!("clip:{id}")}))["node"].as_u64().unwrap();
    let at = format!("node:{id}/{n}");
    r.ok("param_set", json!({"target": at, "values": {"gain": [2.0, 2.0, 2.0, 1.0]}}));
    let no = |v: Value| format!("{:#}", r.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "grade_node", v.clone()).err().unwrap_or_else(|| panic!("{v}")));
    let shapes = [
        ("circle", json!({"center": [0.45, 0.5], "size": [0.22, 0.3], "rotation": 25, "softness": [0.1, 0.1, 0.1, 0.1]}), Value::Null),
        ("linear", json!({"center": [0.55, 0.45], "size": [0.2, 0.25], "rotation": -20, "softness": [0.02, 0.02, 0.02, 0.02]}), Value::Null),
        ("polygon", json!({"softness": [0.05, 0.02, 0, 0]}), json!([[0.2, 0.2], [0.7, 0.3], [0.8, 0.75], [0.3, 0.6]])),
    ];
    for (shape, values, points) in shapes {
        let mut a = json!({"op": "window_add", "node": at, "shape": shape, "values": values});
        if !points.is_null() {
            a["points"] = points;
        }
        let w = r.ok("grade_node", a)["window"].as_str().unwrap().to_string();
        // a track that moves, turns and grows it
        r.ok("param_set", json!({"target": w, "values": {
            "track_pos": {"keys": [{"t": 0, "v": [0, 0]}, {"t": 1, "v": [0.1, -0.06]}]},
            "track_scale": {"keys": [{"t": 0, "v": 1}, {"t": 1, "v": 1.2}]},
            "track_rotation": {"keys": [{"t": 0, "v": 0}, {"t": 1, "v": 30}]},
        }}));
        let was = [0.0, 0.5, 1.0].map(|t| r.picture(t));
        let steps = r.app.engine.doc.position().0;
        r.ok("grade_node", json!({"op": "window_convert", "window": w, "at": "0s"}));
        assert_eq!(r.app.engine.doc.position().0, steps + 1, "{shape}: one step");
        let x = r.clip(id).grade.as_ref().unwrap().node(n).unwrap().windows[0].clone();
        assert!(x.kind == WindowType::Bezier && x.points.len() == 12 && x.params.animated("track_pos"), "{shape}: {:?} {}", x.kind, x.points.len());
        for (t, was) in [0.0, 0.5, 1.0].iter().zip(&was) {
            let now = r.picture(*t);
            let apart: Vec<f32> = was.px.iter().zip(&now.px).map(|(a, b)| (a[1] - b[1]).abs()).collect();
            let (mean, far) = (apart.iter().sum::<f32>() / apart.len() as f32, apart.iter().filter(|d| **d > 0.08).count());
            let inside = was.px.iter().filter(|p| p[1] > 0.6).count();
            assert!(mean < 0.004 && far * 100 < apart.len() && inside > 200, "{shape} at {t}: {mean} on average, {far} pixels far off, {inside} inside");
        }
        assert!(no(json!({"op": "window_convert", "window": w})).contains("is a curve"));
        r.ok("grade_node", json!({"op": "window_remove", "window": w}));
    }
    let w = r.ok("grade_node", json!({"op": "window_add", "node": at, "shape": "gradient"}))["window"].clone();
    assert!(no(json!({"op": "window_convert", "window": w})).contains("no outline"));
    // keyframes of the place: the outline of that time, and it is said
    let w = r.ok("grade_node", json!({"op": "window_add", "node": at, "shape": "circle", "values": {"center": {"keys": [{"t": 0, "v": [0.3, 0.5]}, {"t": 1, "v": [0.7, 0.5]}]}}}))["window"].clone();
    let o = r.ok("grade_node", json!({"op": "window_convert", "window": w, "at": "0.5s"}));
    assert!(o["warnings"].to_string().contains("center"), "{o}");
    let x = r.clip(id).grade.as_ref().unwrap().node(n).unwrap().windows.last().unwrap().clone();
    let mid = x.points.chunks(3).map(|p| p[1][0]).sum::<f32>() / 4.0;
    assert!((mid - 0.5).abs() < 0.02, "{mid}");
}
/// color-shared-library: what is saved in one project is in the list of another one, under its album, with a picture of the graded frame; applied there it is the
/// same grade and the same picture.
#[test]
fn a_saved_grade_is_there_in_another_project() {
    let _home = Home::new();
    let (a, id) = Rig::new("library-a", "slog3-sgamut3cine", |x, y| random(5)(x / 8, y / 8).map(|v| 0.1 + 0.6 * v));
    a.ok("param_set", json!({"target": format!("node:{id}/1"), "values": {"exposure": 1.1, "saturation": 30, "temp": -20}}));
    a.ok("grade_node", json!({"op": "window_add", "node": format!("node:{id}/1"), "shape": "circle"}));
    let s = a.ok("grade", json!({"op": "save", "clip": format!("clip:{id}"), "name": "Dusk", "album": "Sea"}));
    let want = a.picture(1.0);
    let (b, other) = Rig::new("library-b", "slog3-sgamut3cine", |x, y| random(5)(x / 8, y / 8).map(|v| 0.1 + 0.6 * v));
    let l = b.ok("grade", json!({"op": "saved"}));
    let all = l["saved"].as_array().or(l["grades"].as_array()).unwrap_or_else(|| panic!("{l}"));
    let one = all.iter().find(|g| g["name"] == "Dusk").unwrap_or_else(|| panic!("{l}"));
    assert_eq!((one["album"].as_str(), one["path"].as_str()), (Some("Sea"), s["path"].as_str()), "{one}");
    // its picture is the graded frame, not the one without the grade
    let plain = b.picture(1.0);
    let shot = pn_media::load_image(std::path::Path::new(one["image"].as_str().unwrap())).unwrap();
    let apart = |of: &Image| {
        let (mut sum, mut n) = (0.0, 0.0);
        for y in 0..shot.h {
            for x in 0..shot.w {
                let (p, q) = (shot.px[(y * shot.w + x) as usize], of.px[((y * H / shot.h) * W + x * W / shot.w) as usize]);
                sum += (0..3).map(|k| (p[k] - q[k].clamp(0.0, 1.0)).abs()).sum::<f32>();
                n += 3.0;
            }
        }
        sum / n
    };
    assert!(apart(&want) < 0.05 && apart(&want) * 2.0 < apart(&plain), "{} from the graded one, {} from the other", apart(&want), apart(&plain));
    b.ok("grade", json!({"op": "load", "path": one["path"], "clips": [format!("clip:{other}")]}));
    assert!(b.picture(1.0).px == want.px && plain.px != want.px, "the same picture");
    let (x, y) = (a.clip(id).grade.clone().unwrap(), b.clip(other).grade.clone().unwrap());
    assert!(x.nodes.len() == y.nodes.len() && x.nodes[0].params == y.nodes[0].params && x.nodes[0].windows.len() == y.nodes[0].windows.len());
}
/// cm-drt: the rendering is a choice; `hue` has the brightness of the default and another hue where the default turns it; what is none of them says which there are.
#[test]
fn the_rendering_that_keeps_the_hue_is_a_choice() {
    let (r, _) = Rig::new("drt", "davinci-intermediate", |x, _| if x < W / 2 { [0.62, 0.2, 0.18] } else { [0.4; 3] });
    let of = |drt: &str| {
        r.ok("color_manage", json!({"op": "set", "values": {"drt": drt}}));
        assert_eq!(r.ok("color_manage", json!({"op": "get"}))["settings"]["drt"], drt);
        let p = r.picture(1.0);
        (p.px[(H / 2 * W + W / 4) as usize], p.px[(H / 2 * W + 3 * W / 4) as usize])
    };
    let (kept, default) = (of("hue"), of("pounce"));
    assert!((0..3).any(|k| (kept.0[k] - default.0[k]).abs() > 0.02), "{:?} {:?}", kept.0, default.0);
    assert!((0..3).all(|k| (kept.1[k] - default.1[k]).abs() < 1e-3), "a grey is a grey: {:?} {:?}", kept.1, default.1);
    let no = match r.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "color_manage", json!({"op": "set", "values": {"drt": "true_hue"}})) {
        Ok(o) => panic!("{}", o.json),
        Err(e) => format!("{e:#}"),
    };
    assert!(["pounce", "filmic", "aces", "hue", "none"].iter().all(|d| no.contains(d)), "{no}");
}
/// cm-drt, contrast controls: the contrast of the rendering is a setting; grey keeps its place, what is lighter and darker moves apart, and what is none says so.
#[test]
fn the_contrast_of_the_rendering_is_a_setting() {
    let (r, _) = Rig::new("contrast", "davinci-intermediate", |x, _| [[0.336; 3], [0.2; 3], [0.5; 3], [0.45; 3]][(x * 4 / W) as usize]);
    let of = |k: f64| {
        r.ok("color_manage", json!({"op": "set", "values": {"contrast": k}}));
        let p = r.picture(1.0);
        [0, 1, 2].map(|i| p.px[(H / 2 * W + W / 8 + i * W / 4) as usize][1])
    };
    let (was, more, less) = (of(1.0), of(1.3), of(0.8));
    assert!((was[0] - more[0]).abs() < 0.004 && (was[0] - less[0]).abs() < 0.004, "grey: {was:?} {more:?} {less:?}");
    assert!(more[1] < was[1] - 0.01 && was[1] < less[1] - 0.01 && more[2] > was[2] + 0.01 && was[2] > less[2] + 0.01, "{was:?} {more:?} {less:?}");
    for k in [json!(0.1), json!(3), json!("much")] {
        assert!(r.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "color_manage", json!({"op": "set", "values": {"contrast": k}})).is_err(), "{k}");
    }
    assert_eq!(of(1.0), was);
    // a project without it is written as it ever was
    assert!(!serde_json::to_string(&r.app.project().color).unwrap().contains("contrast"));
    r.ok("param_set", json!({"target": "project", "values": {"drt_contrast": 1.3}}));
    assert_eq!(r.ok("color_manage", json!({"op": "get"}))["settings"]["contrast"].as_f64().map(|v| (v * 1e4).round()), Some(13000.0));
    let p = r.picture(1.0);
    assert!((0..3).all(|i| p.px[(H / 2 * W + W / 8 + i as u32 * W / 4) as usize][1] == more[i]));
}
/// color-shared-library, "quick memory slots": the grade of now goes into one of nine places and comes out of it in another project, the same picture; what was in
/// the place is kept aside, and a place that is empty or none at all says so.
#[test]
fn a_memory_keeps_the_grade_of_now() {
    let _home = Home::new();
    let pic = |x: u32, y: u32| random(5)(x / 8, y / 8).map(|v| 0.1 + 0.6 * v);
    let (a, id) = Rig::new("memory-a", "slog3-sgamut3cine", pic);
    let (clip, node) = (format!("clip:{id}"), format!("node:{id}/1"));
    let no = |r: &Rig, v: Value| match r.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "grade", v.clone()) {
        Ok(o) => panic!("{v}: {}", o.json),
        Err(e) => format!("{e:#}"),
    };
    a.ok("param_set", json!({"target": node, "values": {"exposure": 0.8, "temp": -20}}));
    let first = a.ok("grade", json!({"op": "save", "clip": clip, "memory": 3}));
    let one = a.picture(1.0);
    assert!(first["memory"] == 3 && first["path"].as_str().unwrap().ends_with("Grades/Memories/Memory 3.pgrade") && first.get("kept_aside").is_none(), "{first}");
    // another grade into the same place: the place has that one, the other is kept
    a.ok("param_set", json!({"target": node, "values": {"exposure": -0.5, "saturation": 60}}));
    let second = a.ok("grade", json!({"op": "save", "clip": clip, "memory": 3}));
    let two = a.picture(1.0);
    assert!(second["path"] == first["path"] && one.px != two.px, "{second}");
    let l = a.ok("grade", json!({"op": "saved"}));
    let of: Vec<&Value> = l["saved"].as_array().unwrap().iter().collect();
    assert!(of.len() == 1 && of[0]["memory"] == 3 && of[0]["album"] == "Memories" && of[0]["image"].is_string(), "{l}");
    // in another project
    let (b, other) = Rig::new("memory-b", "slog3-sgamut3cine", pic);
    let to = vec![format!("clip:{other}")];
    let plain = b.picture(1.0);
    b.ok("grade", json!({"op": "load", "memory": 3, "clips": to}));
    assert!(b.picture(1.0).px == two.px && plain.px != two.px, "the same picture");
    b.ok("grade", json!({"op": "load", "path": second["kept_aside"], "clips": to}));
    assert!(b.picture(1.0).px == one.px, "what was in it");
    let was = b.clip(other).grade.clone();
    assert!(no(&b, json!({"op": "load", "memory": 5, "clips": to})).contains("memory 5 is empty"));
    for n in [json!(0), json!(10), json!(2.5), json!(-1)] {
        assert!(no(&b, json!({"op": "save", "clip": to[0], "memory": n})).contains("1 to 9"), "{n}");
    }
    assert!(no(&b, json!({"op": "load", "memory": 3, "path": first["path"], "clips": to})).contains("path or memory"));
    assert!(no(&b, json!({"op": "save", "memory": 3, "name": "Dusk", "clip": to[0]})).contains("memory"));
    assert!(b.clip(other).grade == was && b.ok("grade", json!({"op": "saved"})) == l, "nothing has changed");
}
/// color-window-combine, criterion: a window that is pasted keeps its track, counted from the head of its clip, also where the keys of the other clip are counted
/// from another place.
#[test]
fn a_pasted_window_keeps_its_track() {
    let (r, a) = Rig::new("window", "rec709", |x, y| random(3)(x / 4, y / 4));
    let b = r.still("second", "rec709", |x, y| random(4)(x / 4, y / 4));
    let c = r.still("third", "rec709", |x, y| random(6)(x / 4, y / 4));
    // clips whose keys are counted from another moment, as the right half of a cut is
    r.app.engine.doc.edit("t", "", |p: &mut Project| -> Result<()> {
        let s = p.active_sequence;
        for (id, secs) in [(a, 3.0), (c, 7.5)] {
            p.seq_mut(s).unwrap().clip_mut(id).unwrap().key_origin = Time::from_secs(secs);
        }
        Ok(())
    }).unwrap();
    let w = r.ok("grade_node", json!({"op": "window_add", "node": format!("node:{a}/1"), "shape": "circle", "values": {"size": [0.2, 0.2], "softness": [0.02, 0.02, 0.02, 0.02]}}))["window"].as_str().unwrap().to_string();
    let start = |id: Id| r.clip(id).start;
    for (secs, pos) in [(0.2, [-0.3, 0.1]), (1.0, [0.0, 0.0]), (1.8, [0.3, -0.15])] {
        r.ok("keyframe", json!({"op": "add", "target": w, "param": "track_pos", "at": format!("{}s", start(a).secs() + secs), "value": pos}));
    }
    r.ok("param_set", json!({"target": format!("node:{a}/1"), "values": {"exposure": -2}}));
    r.ok("grade_node", json!({"op": "copy", "windows": [w]}));
    for to in [b, c, a] {
        let o = r.ok("grade_node", json!({"op": "paste", "node": format!("node:{to}/1")}));
        let new: Id = o["windows"][0].as_str().unwrap().trim_start_matches("window:").parse().unwrap();
        let at = |id: Id, w: Id, dt: f64| {
            let c = r.clip(id);
            let g = c.grade.clone().unwrap();
            let x = g.nodes.iter().flat_map(|n| &n.windows).find(|x| x.id == w).unwrap().clone();
            x.params.value(schemas::window(), "track_pos", c.key_origin + Time::from_secs(dt))
        };
        let old: Id = w.trim_start_matches("window:").parse().unwrap();
        for dt in [0.0, 0.2, 0.6, 1.0, 1.5, 1.8, 1.96] {
            assert_eq!(at(a, old, dt), at(to, new, dt), "{to} at {dt}");
        }
        assert!(at(to, new, 0.2) != at(to, new, 1.8));
    }
}
/// color-match, criterion: a picture of the same colours that was taken darker, warmer, cooler, or both comes back to the reference by `grade(op=match)`: its
/// patches are within 2 of CIEDE2000 in the mean, and what was found stands on the first corrector, to be changed, as one step.
#[test]
fn a_perturbed_picture_is_matched() {
    // 48 patches of 8×8: greys and colours of a place
    let patch = |x: u32, y: u32| -> [f32; 3] {
        let k = y / 8 * 8 + x / 8;
        let l = 0.04 + 0.6 * ((k * 7 % 48) as f32 / 47.0);
        let a = k as f32 * 2.399;
        let s = if k % 3 == 0 { 0.0 } else { 0.28 };
        [l * (1.0 + s * a.cos()), l * (1.0 + s * (a + 2.1).cos()), l * (1.0 + s * (a + 4.2).cos())]
    };
    let code = |l: [f32; 3]| l.map(|v| v.clamp(0.0, 1.0).powf(1.0 / 2.4));
    let mut said = vec![];
    for (name, gain) in [("darker", [0.6f32, 0.6, 0.6]), ("lighter", [1.25, 1.25, 1.25]), ("warmer", [1.15, 1.0, 0.82]), ("cooler", [0.88, 1.0, 1.16]), ("darker and warmer", [0.75, 0.66, 0.55])] {
        let (r, a) = Rig::new(&format!("match-{}", name.replace(' ', "-")), "rec709", |x, y| code(patch(x, y)));
        let b = r.still("other", "rec709", |x, y| code([0, 1, 2].map(|k| patch(x, y)[k] * gain[k])));
        let lab = Lab::of(&r.app.project().color.output);
        let apart = |p: &Image, q: &Image| -> f64 {
            let v: Vec<f64> = (0..48u32).map(|k| ((k / 8 * 8 + 4) * W + k % 8 * 8 + 4) as usize).map(|i| de2000(lab.at(p.px[i]), lab.at(q.px[i]))).collect();
            v.iter().sum::<f64>() / v.len() as f64
        };
        let (want, before) = (r.picture(1.0), r.picture(3.0));
        let pos = r.app.engine.doc.position().0;
        let o = r.ok("grade", json!({"op": "match", "clips": [format!("clip:{b}")], "reference": format!("clip:{a}")}));
        assert_eq!(r.app.engine.doc.position().0, pos + 1, "one step");
        let (was, is) = (apart(&before, &want), apart(&r.picture(3.0), &want));
        let g = r.clip(b).grade.clone().unwrap();
        for k in ["exposure", "temp", "tint", "contrast", "saturation"] {
            let v = g.nodes[0].params.value(schemas::node(), k, Time::ZERO)[0] as f64;
            // (contrast and saturation are said as how much more of them there is, to a tenth: G-52a)
            let said = pn_model::spoken::of("node", k).keep(o["matched"][0][k].as_f64().unwrap());
            assert!((v - said).abs() < 2e-3, "{k} of the node is what the answer says: {v}, {o}");
        }
        println!("{name}: {was:.2} before, {is:.2} after; {}", o["matched"][0]);
        said.push((name, was, is));
    }
    assert!(said.iter().all(|s| s.1 > 2.5 && s.2 <= 2.0), "{said:?}");
}
/// color-match, "contrast": the same picture with four fifths and six fifths of its contrast about grey is matched within 2, and by its contrast.
#[test]
fn a_flatter_and_a_harder_picture_are_matched() {
    let patch = |x: u32, y: u32| -> [f32; 3] {
        let k = y / 8 * 8 + x / 8;
        let l = 0.04 + 0.4 * ((k * 7 % 48) as f32 / 47.0);
        let a = k as f32 * 2.399;
        let s = if k % 3 == 0 { 0.0 } else { 0.2 };
        [l * (1.0 + s * a.cos()), l * (1.0 + s * (a + 2.1).cos()), l * (1.0 + s * (a + 4.2).cos())]
    };
    let code = |l: [f32; 3]| l.map(|v| v.clamp(0.0, 1.0).powf(1.0 / 2.4));
    let mut said = vec![];
    for (name, slope) in [("flatter", 0.8f32), ("harder", 1.2)] {
        let (r, a) = Rig::new(&format!("contrast-{name}"), "rec709", |x, y| code(patch(x, y)));
        let b = r.still("other", "rec709", |x, y| code(patch(x, y).map(|v| 0.18 * (v / 0.18).powf(slope))));
        let lab = Lab::of(&r.app.project().color.output);
        let apart = |p: &Image, q: &Image| -> f64 {
            let v: Vec<f64> = (0..48u32).map(|k| ((k / 8 * 8 + 4) * W + k % 8 * 8 + 4) as usize).map(|i| de2000(lab.at(p.px[i]), lab.at(q.px[i]))).collect();
            v.iter().sum::<f64>() / v.len() as f64
        };
        let (want, before) = (r.picture(1.0), r.picture(3.0));
        let o = r.ok("grade", json!({"op": "match", "clips": [format!("clip:{b}")], "reference": format!("clip:{a}")}));
        let (was, is) = (apart(&before, &want), apart(&r.picture(3.0), &want));
        let c = o["matched"][0]["contrast"].as_f64().unwrap();
        println!("{name}: {was:.2} before, {is:.2} after, contrast {c}");
        said.push((name, was, is, c, 1.0 / slope as f64));
    }
    // (contrast as it is said, 0 = as it is: G-52a)
    assert!(said.iter().all(|s| s.1 > 2.0 && s.2 <= 1.0 && (s.3 > 0.0) == (s.4 > 1.0) && s.3.abs() > 5.0), "{said:?}");
}
/// color-match, "palette": a reference whose hues were turned, taken out and lifted by hue, which no exposure or white can follow, is matched within 2 of
/// CIEDE2000 by hue curves in a node of its own, which a second match takes the place of. "Statistics in working space": of a log clip against another, in the codes
/// of the space that the nodes work in; what is said is that space.
#[test]
fn a_palette_is_matched_in_the_working_space() {
    let patch = |x: u32, y: u32| -> [f32; 3] {
        // skin, leaves, sky, brick, sand and grey, each in eight tones: what a place has
        let k = y / 8 * 8 + x / 8;
        let l = 0.08 + 0.35 * ((k / 6) as f32 / 7.0);
        let (hue, s) = [(0.06f32, 0.35f32), (0.30, 0.5), (0.58, 0.5), (0.0, 0.6), (0.12, 0.45), (0.0, 0.0)][(k % 6) as usize];
        let a = (hue + 0.01 * ((k / 6) as f32 - 3.5) / 3.5) * std::f32::consts::TAU;
        [l * (1.0 + s * a.cos()), l * (1.0 + s * (a - 2.094).cos()), l * (1.0 + s * (a + 2.094).cos())]
    };
    let code = |l: [f32; 3]| l.map(|v| v.clamp(0.0, 1.0).powf(1.0 / 2.4));
    let mut said = vec![];
    for (name, values) in [
        ("hues", json!([["hue_hue", [[0.05, 0.62], [0.3, 0.36], [0.58, 0.64]]]])),
        ("saturation", json!([["hue_sat", [[0.05, 0.3], [0.3, 0.75], [0.58, 0.3]]]])),
        ("all", json!([["hue_hue", [[0.05, 0.6], [0.3, 0.4], [0.58, 0.55]]], ["hue_sat", [[0.05, 0.4], [0.3, 0.65], [0.58, 0.4]]], ["hue_lum", [[0.05, 0.53], [0.3, 0.5], [0.58, 0.45]]]])),
    ] {
        let (r, a) = Rig::new(&format!("palette-{name}"), "rec709", |x, y| code(patch(x, y)));
        let b = r.still("other", "rec709", |x, y| code(patch(x, y)));
        r.ok("grade_node", json!({"op": "add", "clip": format!("clip:{a}")}));
        for c in values.as_array().unwrap() {
            r.ok("grade", json!({"op": "set_curve", "clip": format!("clip:{a}"), "curve": c[0], "points": c[1]}));
        }
        let lab = Lab::of(&r.app.project().color.output);
        let apart = |p: &Image, q: &Image| -> f64 {
            let v: Vec<f64> = (0..48u32).map(|k| ((k / 8 * 8 + 4) * W + k % 8 * 8 + 4) as usize).map(|i| de2000(lab.at(p.px[i]), lab.at(q.px[i]))).collect();
            v.iter().sum::<f64>() / v.len() as f64
        };
        let (want, before) = (r.picture(1.0), apart(&r.picture(3.0), &r.picture(1.0)));
        // without the palette it stays apart
        r.ok("grade", json!({"op": "match", "clips": [format!("clip:{b}")], "reference": format!("clip:{a}")}));
        let basic = apart(&r.picture(3.0), &want);
        r.ok("history", json!({"op": "undo"}));
        let pos = r.app.engine.doc.position().0;
        let o = r.ok("grade", json!({"op": "match", "clips": [format!("clip:{b}")], "reference": format!("clip:{a}"), "method": "palette"}));
        assert_eq!(r.app.engine.doc.position().0, pos + 1, "one step");
        let is = apart(&r.picture(3.0), &want);
        // what is set can be edited: curves of a node with a name; a second match takes its place
        let nodes = |r: &Rig| r.clip(b).grade.clone().unwrap().nodes.iter().filter(|n| n.label == "Palette match").cloned().collect::<Vec<_>>();
        assert!(nodes(&r).len() == 1 && nodes(&r)[0].curves != Curves::default() && o["matched"][0]["palette"]["families"].as_u64().unwrap() >= 3, "{o}");
        assert!(o["taken"].as_str().unwrap().contains("working space (davinci-intermediate)"), "{o}");
        r.ok("grade", json!({"op": "match", "clips": [format!("clip:{b}")], "reference": format!("clip:{a}"), "method": "palette"}));
        assert_eq!(nodes(&r).len(), 1);
        println!("{name}: {before:.2} before, {basic:.2} without the palette, {is:.2} with it; {}", o["matched"][0]);
        said.push((name, before, basic, is));
    }
    assert!(said.iter().all(|s| s.1 > 2.0 && s.3 <= 2.0 && s.3 < s.2 * 0.6), "{said:?}");
}
/// The same two log pictures against each other: by the numbers of the working space, which the answer says, and by those of the display when that is asked.
#[test]
fn a_match_says_whose_numbers_it_took() {
    let log = |x: u32, y: u32, gain: f32| random(5)(x / 8, y / 8).map(|v| pn_color::space("slog3-sgamut3cine").tf.encode((0.02 + 0.6 * v as f64) * gain as f64) as f32);
    let (r, a) = Rig::new("match-log", "slog3-sgamut3cine", |x, y| log(x, y, 1.0));
    let b = r.still("other", "slog3-sgamut3cine", |x, y| log(x, y, 0.5));
    let call = |v: Value| r.ok("grade", json!({"op": "match", "clips": [format!("clip:{b}")], "reference": format!("clip:{a}"), "space": v}));
    let e = |r: &Rig| r.clip(b).grade.as_ref().unwrap().nodes[0].params.value(schemas::node(), "exposure", Time::ZERO)[0];
    let o = call(json!("working"));
    assert!(o["taken"].as_str().unwrap().contains("in the working space (davinci-intermediate)") && (e(&r) - 1.0).abs() < 0.05, "a stop of light: {} {o}", e(&r));
    // a stop of light is as far in the codes of that space, and in no other: 0.0733 in DaVinci Intermediate
    let far = |o: &Value| o["matched"][0]["distance_before"].as_f64().unwrap();
    let di = far(&o);
    assert!((0.066..0.082).contains(&di), "{o}");
    r.ok("color_manage", json!({"op": "set", "values": {"working": "acescct"}}));
    let o = call(json!("working"));
    assert!((far(&o) - di).abs() > 0.02, "{di} {o}");
    assert!(o["taken"].as_str().unwrap().contains("in the working space (acescct)") && (e(&r) - 1.0).abs() < 0.05, "{} {o}", e(&r));
    let o = call(json!("shown"));
    assert!(o["taken"].as_str().unwrap().contains("as they are shown"), "{o}");
    let no = r.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "grade", json!({"op": "match", "clips": [format!("clip:{b}")], "reference": format!("clip:{a}"), "space": "shown", "method": "palette"})).map(|o| o.json);
    assert!(no.is_err_and(|e| format!("{e:#}").contains("method=palette is of the working space")));
}
