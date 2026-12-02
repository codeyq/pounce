//! Shapes and callouts as they are placed, in numbers and in stored pictures (title-shapes, title-callouts): by name like any generator, as an effect of clips,
//! with a pen path, at their start, in their middle and at their end.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::graphics::{GRAPHICS, MAGNIFIER};
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 640;
const H: usize = 360;
/// px@1080 -> pixels
const K: f64 = H as f64 / 1080.0;
struct Rig(Arc<App>);
impl Rig {
    /// An empty timeline.
    fn new() -> Rig {
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence {
            name: "T".into(),
            width: W as u32,
            height: H as u32,
            rate: FrameRate::new(25, 1),
            video: vec![Arc::new(Track { id: 5, ..Default::default() })],
            ..Default::default()
        });
        Rig(App::new(Engine::with(Document::new(p))))
    }
    /// With a picture of six seconds.
    fn checkered() -> Rig {
        let r = Rig::new();
        r.ok("place", json!({"source": {"kind": "generator", "generator": "checkerboard", "duration": "6", "params": {"size": 90, "a": "#203040", "b": "#c0b090"}}, "mode": "overwrite", "at": "0"}));
        r
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value> {
        self.0.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.call(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    fn p(&self) -> ProjectRef {
        self.0.engine.doc.snapshot()
    }
    fn seq(&self) -> SequenceRef {
        self.p().active().unwrap().clone()
    }
    fn size(&self, t: f64, w: u32, h: u32) -> Vec<[f32; 4]> {
        let o = pn_render::RenderOpts { exact: true, transparent: true, ..pn_render::RenderOpts::new(w, h) };
        self.0.engine.render_frame(&self.seq(), Time::from_secs(t), &o).unwrap().px
    }
    fn picture(&self, t: f64) -> Vec<[f32; 4]> {
        self.size(t, W as u32, H as u32)
    }
    fn clips(&self) -> Vec<ClipRef> {
        self.seq().video.iter().flat_map(|t| t.clips.clone()).collect()
    }
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(x, y)| (0..4).map(move |k| (x[k] - y[k]).abs())).fold(0.0, f32::max)
}
fn id(v: &Value) -> Id {
    v.as_str().unwrap_or_else(|| panic!("{v}"))[5..].parse().unwrap()
}

// ------------------------------------------------------------------ placed
/// Every graphic that the library has is placed by its name as a generator is, and is the one that `generator` makes; with a name, values and a length; one step.
#[test]
fn graphics_are_placed_like_generators() {
    for g in GRAPHICS.iter().filter(|g| g.id != MAGNIFIER) {
        let r = Rig::new();
        let rev = r.p();
        let o = r.ok("place", json!({"source": {"kind": "generator", "generator": g.id, "name": "Mine"}, "mode": "overwrite", "at": "0"}));
        let c = r.seq().clip(id(&o["video"][0])).unwrap().clone();
        assert_eq!((c.kind, c.dur, c.name.as_str(), c.generator.as_str()), (ClipKind::Comp, Time::SECOND * 5, "Mine", ""), "{}", g.id);
        assert_eq!(r.p().comp(c.comp).unwrap().name, "Mine");
        assert!(validate::validate(&r.p()).is_empty(), "{}: {:?}", g.id, validate::validate(&r.p()));
        let other = Rig::new();
        let (t, v) = match g.id.split_once('/') {
            Some((t, shape)) => (t, json!({"type": shape})),
            None => (g.id, json!({})),
        };
        other.ok("generator", json!({"op": "add", "type": t, "at": "0", "values": v}));
        for at in [0.0, 0.3, 2.5, 4.5] {
            let (a, b) = (r.picture(at), other.picture(at));
            if !g.id.starts_with("shape/") || g.id == "shape/rectangle" {
                assert!(far(&a, &b) < 1e-4, "{} at {at}", g.id);
            }
            assert!(at == 0.0 || a.iter().any(|c| c[3] > 0.2), "{} at {at} shows nothing", g.id);
        }
        r.ok("history", json!({"op": "undo"}));
        assert_eq!(serde_json::to_value(&*r.p()).unwrap()["sequences"], serde_json::to_value(&*rev).unwrap()["sequences"], "{}: one step", g.id);
        assert!(r.p().comps.is_empty());
    }
    // what it is as a shape: the kind that its name says
    for (i, kind) in ["rectangle", "ellipse", "polygon", "star", "line", "arrow"].iter().enumerate() {
        let r = Rig::new();
        let o = r.ok("place", json!({"source": {"kind": "generator", "generator": format!("shape/{kind}")}, "mode": "overwrite", "at": "0"}));
        let c = r.seq().clip(id(&o["video"][0])).unwrap().clone();
        let told = r.ok("param_get", json!({"target": format!("generator:{}", c.id), "all": true}));
        assert!(told["params"].as_array().unwrap().iter().any(|p| p["id"] == "type" && p["value"] == json!(kind)), "{i} {kind}: {told}");
    }
    // values and a length of its own; into a gap; over a clip
    let r = Rig::checkered();
    let o = r.ok("place", json!({"source": {"kind": "generator", "generator": "callout.arrow", "duration": "2", "params": {"center": [0.25, 0.5], "color": "#00ff00"}}, "mode": "on_top", "at": "1"}));
    let c = r.seq().clip(id(&o["video"][0])).unwrap().clone();
    assert_eq!((c.start, c.dur), (Time::SECOND, Time::SECOND * 2));
    let (a, b) = (r.picture(2.0), Rig::checkered().picture(2.0));
    let changed: Vec<usize> = (0..W * H).filter(|i| (0..3).any(|k| (a[*i][k] - b[*i][k]).abs() > 0.05)).collect();
    assert!(changed.len() > 100 && changed.iter().all(|i| i % W < W / 2), "in the left half");
    assert!(changed.iter().filter(|i| a[**i][1] > 0.9 && a[**i][0] < 0.1).count() * 2 > changed.len(), "in green");
    let old = r.seq().video[0].clips[0].id;
    r.ok("edit", json!({"op": "delete", "clips": [cid(old)]}));
    r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "overwrite", "at": "8"}));
    r.ok("gap", json!({"op": "fill", "gaps": ["V1@30f"], "source": {"kind": "generator", "generator": "shape/star"}}));
    let star = r.clips().into_iter().find(|c| c.kind == ClipKind::Comp && c.start < Time::SECOND * 8 && r.p().comp(c.comp).is_some_and(|g| g.name == "Star shape"));
    assert!(star.is_some(), "{:?}", r.clips().iter().map(|c| (c.start, c.kind)).collect::<Vec<_>>());
    // what is none, and what is no clip
    assert!(r.no("place", json!({"source": {"kind": "generator", "generator": "shape/heart"}, "mode": "append"})).contains("shape/star"));
    assert!(r.no("place", json!({"source": {"kind": "generator", "generator": MAGNIFIER}, "mode": "append"})).contains("effect of a clip"));
    assert!(r.no("place", json!({"source": {"kind": "generator", "generator": "callout.box", "params": {"nothing": 1}}, "mode": "append"})).contains("nothing"));
}
fn cid(i: Id) -> String {
    format!("clip:{i}")
}
/// A magnifier is an effect like others: on every clip that is named, with values; not of a track.
#[test]
fn a_magnifier_is_an_effect_of_clips() {
    let r = Rig::checkered();
    r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
    let v: Vec<String> = r.clips().iter().map(|c| cid(c.id)).collect();
    let bare = r.picture(3.0);
    let o = r.ok("fx", json!({"op": "add", "clips": v, "type": MAGNIFIER, "values": {"center": [0.5, 0.5], "enlargement": [3, 3]}}));
    assert_eq!(o["fx"].as_array().unwrap().len(), 2, "{o}");
    assert!(r.clips().iter().all(|c| c.fx.len() == 1 && c.fx[0].kind == "comp" && c.fx[0].comp != 0));
    let comps: Vec<Id> = r.clips().iter().map(|c| c.fx[0].comp).collect();
    assert_ne!(comps[0], comps[1], "each has its own");
    assert!(far(&bare, &r.picture(3.0)) > 0.1);
    r.ok("history", json!({"op": "undo"}));
    assert!(r.clips().iter().all(|c| c.fx.is_empty()) && r.p().comps.is_empty() && far(&bare, &r.picture(3.0)) == 0.0);
    assert!(r.no("fx", json!({"op": "add", "target": "track:V1", "type": MAGNIFIER})).contains("effect of clips"));
    assert!(r.no("fx", json!({"op": "add", "target": v[0], "type": MAGNIFIER, "values": {"nothing": 1}})).contains("looks_at"));
}
/// Everything that is published has a name in both languages.
#[test]
fn settings_of_graphics_are_called_something_in_both_languages() {
    let o = Rig::new().ok("generator", json!({"op": "list"}));
    let mut n = 0;
    for t in o["types"].as_array().unwrap() {
        for p in t["params"].as_array().unwrap() {
            let (en, zh) = (p["name"].as_str().unwrap_or(""), p["name_zh"].as_str().unwrap_or(""));
            assert!(!en.is_empty() && en.is_ascii() && zh.chars().any(|c| c as u32 > 0x2e80), "{} {p}", t["type"]);
            n += 1
        }
    }
    assert!(n > 50, "{n}");
}

// ------------------------------------------------------------------ the pen
/// A pen path comes with the graphic: its points, closed or open, straight or smooth, against geometry worked out here; what is none is refused.
#[test]
fn a_pen_path_comes_with_its_points() {
    let add = |r: &Rig, pts: Value, more: Value, v: Value| {
        let mut a = json!({"op": "add", "type": "shape", "at": "0", "points": pts, "values": v});
        more.as_object().unwrap().iter().for_each(|(k, x)| a[k] = x.clone());
        r.call("generator", a)
    };
    let coverage = |px: &[[f32; 4]], inside: &dyn Fn(f64, f64) -> bool| {
        let (mut off, mut on) = (0.0, 0.0);
        for y in 0..H {
            for x in 0..W {
                let n = (0..16).filter(|s| inside(x as f64 + ((s % 4) as f64 + 0.5) / 4.0, y as f64 + ((s / 4) as f64 + 0.5) / 4.0)).count() as f64 / 16.0;
                off += (px[y * W + x][3] as f64 - n).abs();
                on += n
            }
        }
        off / on
    };
    let tri = [[0.2, 0.8], [0.5, 0.15], [0.85, 0.7]].map(|p: [f64; 2]| [p[0] * W as f64, p[1] * H as f64]);
    let side = |a: [f64; 2], b: [f64; 2], x: f64, y: f64| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
    let r = Rig::new();
    add(&r, json!([[0.2, 0.8], [0.5, 0.15], [0.85, 0.7]]), json!({}), json!({"type": "path"})).unwrap();
    let f = coverage(&r.picture(1.0), &|x, y| (0..3).all(|i| side(tri[i], tri[(i + 1) % 3], x, y) > 0.0));
    assert!(f < 0.01, "a triangle: {f}");
    // an open one is a line of its width
    let r = Rig::new();
    add(&r, json!([[0.2, 0.8], [0.5, 0.15], [0.85, 0.7]]), json!({"open": true}), json!({"type": "path", "fill": false, "stroke": true, "stroke_width": 36, "join": "round", "cap": "round"})).unwrap();
    let near = |a: [f64; 2], b: [f64; 2], x: f64, y: f64| {
        let (d, q) = ([b[0] - a[0], b[1] - a[1]], [x - a[0], y - a[1]]);
        let t = ((d[0] * q[0] + d[1] * q[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0.0, 1.0);
        (q[0] - d[0] * t).hypot(q[1] - d[1] * t)
    };
    let f = coverage(&r.picture(1.0), &|x, y| near(tri[0], tri[1], x, y).min(near(tri[1], tri[2], x, y)) < 18.0 * K);
    assert!(f < 0.02, "an open path: {f}");
    // a smooth one goes through its points and not straight between them
    let r = Rig::new();
    let round = json!([[0.5, 0.1], [0.5 + 0.4 * 9.0 / 16.0, 0.5], [0.5, 0.9], [0.5 - 0.4 * 9.0 / 16.0, 0.5]]);
    add(&r, round.clone(), json!({"smooth": true}), json!({"type": "path"})).unwrap();
    let area = |r: &Rig| r.picture(1.0).iter().map(|c| c[3] as f64).sum::<f64>();
    let (smooth, straight) = (area(&r), {
        let r = Rig::new();
        add(&r, round, json!({}), json!({"type": "path"})).unwrap();
        area(&r)
    });
    let radius = 0.4 * H as f64;
    assert!((straight / (2.0 * radius * radius) - 1.0).abs() < 0.01 && smooth > 1.25 * straight && smooth < 1.7 * straight, "{straight} {smooth}");
    // refused
    let r = Rig::new();
    assert!(format!("{:#}", add(&r, json!([[0, 0], [1, 0], [1, 1]]), json!({}), json!({})).unwrap_err()).contains("type=path"));
    assert!(format!("{:#}", add(&r, json!([[0, 0], [1, 1]]), json!({}), json!({"type": "path"})).unwrap_err()).contains("3"));
    assert!(r.no("generator", json!({"op": "add", "type": "shape", "open": true})).contains("points"));
    assert!(r.p().comps.is_empty());
}

// ------------------------------------------------------------------ stored pictures
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
const CW: usize = 160;
const CH: usize = 90;
/// Start, on its way, middle, on its way out, end: seconds of a clip of six.
const TIMES: [f64; 5] = [0.0, 0.24, 3.0, 5.6, 5.96];
const ANIMS: [&str; 4] = ["draw", "fade", "pop", "none"];
fn system() -> String {
    String::from_utf8_lossy(&std::process::Command::new("/usr/bin/sw_vers").arg("-buildVersion").output().unwrap().stdout).trim().to_string()
}
/// Each callout in each way at its start, on its way in, in its middle, on its way out and at its end, beside the stored pictures (8 bits): 4 rows, 5 columns.
/// POUNCE_BLESS=1 makes them again; then somebody looks at them.
#[test]
fn callouts_are_the_stored_pictures() {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    std::fs::create_dir_all(DIR).unwrap();
    let mut all: Vec<(String, Vec<[f32; 4]>)> = vec![];
    for g in GRAPHICS.iter().filter(|g| g.moves()) {
        let (w, h) = (CW * TIMES.len(), CH * ANIMS.len());
        let mut px = vec![[0.0f32; 4]; w * h];
        for (row, anim) in ANIMS.iter().enumerate() {
            let r = if g.id == MAGNIFIER { Rig::checkered() } else { Rig::new() };
            if g.id != MAGNIFIER {
                r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "6", "params": {"color": "#203040"}}, "mode": "overwrite", "at": "0"}));
            }
            let (mut a, mut v) = (json!({"op": "add", "type": g.id}), json!({"anim": anim}));
            match g.id {
                MAGNIFIER => a["clip"] = json!(cid(r.clips()[0].id)),
                _ => {
                    a["at"] = json!("0");
                    a["dur"] = json!("6");
                }
            }
            if matches!(g.id, "callout.counter" | "callout.progress") {
                v["font"] = json!("Helvetica");
                v["to"] = json!(1284);
            }
            if g.id == "callout.progress" {
                v["to"] = json!(64);
            }
            a["values"] = v;
            r.ok("generator", a);
            for (col, t) in TIMES.iter().enumerate() {
                let p = r.size(*t, CW as u32, CH as u32);
                for (i, c) in p.iter().enumerate() {
                    px[(row * CH + i / CW) * w + col * CW + i % CW] = [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]
                }
            }
        }
        all.push((g.id.replace('.', "-"), px));
    }
    // what is not there yet, and what has left, is not seen: of every callout that comes in some way, at the first frame and at the last one
    for (name, px) in &all {
        let w = CW * TIMES.len();
        let cell = |row: usize, col: usize| -> Vec<[f32; 4]> { (0..CW * CH).map(|i| px[(row * CH + i / CW) * w + col * CW + i % CW]).collect() };
        let (bare, seen) = (cell(1, 0), cell(1, 2));
        assert!(far(&bare, &seen) > 0.2, "{name}");
        for (row, anim) in ANIMS.iter().enumerate().take(3) {
            let came = if matches!(name.as_str(), "callout-counter" | "callout-progress" | "callout-arrow") && *anim == "draw" { bare.clone() } else { cell(row, 0) };
            assert!(far(&bare, &came) < 1.5 / 255.0 && far(&bare, &cell(row, 4)) < 1.5 / 255.0, "{name} {anim}: at its start {} and its end {}", far(&bare, &came), far(&bare, &cell(row, 4)));
            assert!(far(&seen, &cell(row, 2)) < 1.5 / 255.0, "{name} {anim}: the same in its middle");
        }
    }
    for (name, px) in &all {
        let file = std::path::Path::new(DIR).join(format!("{name}.png"));
        let (w, h) = ((CW * TIMES.len()) as u32, (CH * ANIMS.len()) as u32);
        if bless {
            let i = pn_media::Image { w, h, px: px.clone(), color_space: "srgb".into() };
            pn_media::save_image(&file, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
        }
        let want = pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
        assert_eq!((want.w, want.h), (w, h), "{name}");
        // digits are those of the fonts of one macOS
        if matches!(name.as_str(), "callout-counter" | "callout-progress") && include_str!("stored/system.txt").trim() != system() && !bless {
            eprintln!("{name}: letters of another macOS, not compared");
            continue;
        }
        // one code of eight bits: the half that is lost in the file, and the other half for another processor
        let worst = px.iter().zip(&want.px).flat_map(|(a, b)| (0..3).map(move |k| (a[k] - b[k]).abs())).fold(0.0f32, f32::max);
        assert!(worst <= 1.01 / 255.0, "{name}: {:.2} codes off", worst * 255.0);
        for (other, o) in all.iter().filter(|o| o.0 != *name) {
            let n = px.iter().zip(o).filter(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 0.1)).count();
            assert!(n > 300, "{name} looks like {other}");
        }
    }
    // none is left behind by a callout that is gone
    let stored = std::fs::read_dir(DIR).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.starts_with("callout-")).count();
    assert_eq!(stored, all.len());
}
/// What is drawn of a counter is its number, letter by letter: the picture of a text node that says it.
#[test]
fn the_number_that_is_drawn_is_the_one_that_it_is() {
    let r = Rig::new();
    let o = r.ok("generator", json!({"op": "add", "type": "callout.counter", "at": "0", "dur": "5", "values": {"anim": "none", "from": 10, "to": 25000, "after": " km", "decimals": 1}}));
    let comp: Id = o["comp"].as_str().unwrap()[5..].parse().unwrap();
    let p = r.p();
    let control = p.comp(comp).unwrap().nodes.iter().find(|n| n.kind == "control").unwrap().clone();
    for f in [0i64, 7, 13, 20, 60] {
        let k = control.params.value(control.schema().unwrap(), "a", FrameRate::new(25, 1).from_frame(f))[0] as f64;
        let x = 10.0 + (25000.0 - 10.0) * k;
        let whole = format!("{:.1}", x);
        let (a, b) = whole.split_once('.').unwrap();
        let grouped: String = a.chars().rev().enumerate().flat_map(|(i, c)| if i > 0 && i % 3 == 0 { vec![',', c] } else { vec![c] }).collect::<Vec<_>>().into_iter().rev().collect();
        let t = Rig::new();
        let c = t.ok("comp", json!({"op": "create", "name": "Text"}))["comp"].as_str().unwrap().to_string();
        let n = t.ok("comp", json!({"op": "add", "comp": c, "kind": "text", "to": 0, "values": {"text": format!("{grouped}.{b} km"), "size": 140, "position": [0.5, 0.5]}}));
        assert!(n["node"].is_string());
        t.ok("place", json!({"source": {"kind": "comp", "comp": c, "duration": "5"}, "mode": "overwrite", "at": "0"}));
        let at = f as f64 / 25.0;
        let d = far(&r.picture(at), &t.picture(at));
        assert!(d < 0.02, "frame {f}: '{grouped}.{b} km' is not what is drawn ({d})");
    }
}
