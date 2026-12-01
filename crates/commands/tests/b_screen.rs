//! fx-chroma-key, "screen sampling": the colour of the screen as the key sees it, whatever is shown; through the command and in the key that it makes.
use pn_base::*;
use pn_color::{Gamut, Transfer, find_space};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 320;
const H: u32 = 180;
/// Light of a screen that is lit by 20 % less at its sides, a person before it, and a lamp in the same colour as nothing else.
const GREEN: [f64; 3] = [0.02, 0.30, 0.05];
const BLUE: [f64; 3] = [0.03, 0.06, 0.36];
const SKIN: [f64; 3] = [0.42, 0.26, 0.18];
fn lit(x: f64) -> f64 {
    1.0 - 0.2 * ((x / W as f64 - 0.5) * 2.0).powi(2)
}
fn person(x: i32, y: i32) -> bool {
    (x - 160).pow(2) + (y - 100).pow(2) < 45 * 45 || (y > 100 && (x - 160).abs() < 45)
}
struct Rig {
    app: Arc<App>,
    dir: std::path::PathBuf,
    clip: String,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(name: &str, screen: [f64; 3], space: &str, output: &str) -> Rig {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/screen/{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tf = find_space(space).unwrap().space.tf;
        let px = (0..W * H).map(|i| {
            let (x, y) = ((i % W) as i32, (i / W) as i32);
            let l = if person(x, y) { SKIN } else { screen.map(|v| v * lit(x as f64)) };
            [tf.encode(l[0]) as f32, tf.encode(l[1]) as f32, tf.encode(l[2]) as f32, 1.0]
        });
        let i = pn_media::Image { w: W, h: H, px: px.collect(), color_space: "srgb".into() };
        std::fs::write(dir.join("a.png"), pn_media::encode_image(&i, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        p.color.output = output.into();
        p.color.peak_nits = if output == "rec709" { 100.0 } else { 1000.0 };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: W, height: H, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() })], ..Default::default() });
        let mut r = Rig { app: App::new(Engine::with(Document::new(p))), dir, clip: String::new() };
        let m = r.ok("media_import", json!({"paths": [r.dir.join("a.png")]}))["imported"][0]["id"].clone();
        r.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": space}}));
        r.clip = r.ok("place", json!({"source": {"media": m, "duration": "4"}, "mode": "overwrite", "at": "0", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
        r
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.app.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn key(&self) -> String {
        self.ok("fx", json!({"op": "add", "target": self.clip, "type": "chroma_key"}))["fx"][0].as_str().unwrap().to_string()
    }
    /// The colour that the key has.
    fn colour(&self, fx: &str) -> [f32; 3] {
        let id: Id = fx[3..].parse().unwrap();
        let s = self.app.engine.doc.snapshot().active().unwrap().clone();
        let e = s.video[0].clips[0].fx.iter().find(|e| e.id == id).unwrap().clone();
        let v = e.params.value(schemas::video_fx("chroma_key").unwrap(), "color", Time::ZERO);
        [v[0], v[1], v[2]]
    }
    fn alpha(&self) -> Vec<f32> {
        let o = pn_render::RenderOpts { exact: true, transparent: true, ..pn_render::RenderOpts::new(W, H) };
        let s = self.app.engine.doc.snapshot().active().unwrap().clone();
        self.app.engine.render_frame(&s, Time::SECOND, &o).unwrap().px.iter().map(|p| p[3]).collect()
    }
}
/// The swatch of a light.
fn swatch(space: &str, l: [f64; 3]) -> [f32; 3] {
    find_space(space).unwrap().space.gamut.to(Gamut::Rec709).apply(l).map(|v| Transfer::Srgb.encode(v.clamp(0.0, 1.0)) as f32)
}
fn near(a: [f32; 3], b: [f32; 3], by: f32) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < by)
}
/// Without a word about where: the green or blue along the edges, in the light that the key works in, whatever the timeline shows and while the key is on.
#[test]
fn the_screen_is_sampled_as_the_key_sees_it() {
    for space in ["rec709", "slog3-sgamut3cine"] {
        for (name, screen) in [("green", GREEN), ("blue", BLUE)] {
            for output in ["rec709", "pq", "hlg"] {
                let r = Rig::new(&format!("{space}-{name}-{output}"), screen, space, output);
                let f = r.key();
                let o = r.ok("fx", json!({"op": "sample", "fx": f}));
                // the edges are lit at 0.8 to 1 of the middle: their median lies between
                let (a, b) = (swatch(space, screen.map(|v| v * 0.8)), swatch(space, screen));
                let c = r.colour(&f);
                assert!((0..3).all(|k| c[k] > a[k].min(b[k]) - 0.012 && c[k] < a[k].max(b[k]) + 0.012), "{space} {name} {output}: {c:?} not in {a:?}..{b:?}: {o}");
                // the key that is on does not show the next sample its own hole
                r.ok("fx", json!({"op": "sample", "fx": f}));
                assert!(near(r.colour(&f), c, 2e-3), "{:?} {c:?}", r.colour(&f));
            }
        }
    }
}
/// A place, a field; what is graded is sampled as it is graded.
#[test]
fn a_place_is_sampled_where_it_is_said() {
    let r = Rig::new("place", GREEN, "rec709", "rec709");
    let f = r.key();
    r.ok("fx", json!({"op": "sample", "fx": f, "points": [[0.5, 0.06]]}));
    assert!(near(r.colour(&f), swatch("rec709", GREEN), 0.012), "{:?}", r.colour(&f));
    r.ok("fx", json!({"op": "sample", "fx": f, "points": [[0.5, 0.55]]}));
    assert!(near(r.colour(&f), swatch("rec709", SKIN), 0.012), "{:?}", r.colour(&f));
    r.ok("fx", json!({"op": "sample", "fx": f, "points": [[0.0, 0.9], [0.03, 0.2]]}));
    assert!(near(r.colour(&f), swatch("rec709", GREEN.map(|v| v * lit(5.0))), 0.015), "{:?}", r.colour(&f));
    // one step back is the colour of before
    r.ok("history", json!({"op": "undo"}));
    assert!(near(r.colour(&f), swatch("rec709", SKIN), 0.012));
    let node = r.ok("grade_node", json!({"op": "add", "clip": r.clip}))["node"].clone();
    let node = node.as_str().map(str::to_string).unwrap_or_else(|| format!("node:{}/{node}", &r.clip[5..]));
    r.ok("grade_node", json!({"op": "set", "node": node, "values": {"exposure": -1.0}}));
    r.ok("fx", json!({"op": "sample", "fx": f, "points": [[0.5, 0.06]]}));
    let half = r.colour(&f);
    assert!(half[1] < 0.8 * swatch("rec709", GREEN)[1] && half[1] > 0.5 * swatch("rec709", GREEN)[1], "{half:?}");
    // keyframes of the colour give way to the one that was sampled
    r.ok("param_set", json!({"target": f, "values": {"color": {"keys": [{"t": 0, "v": [0.1, 0.7, 0.2, 1]}, {"t": 1, "v": [0.2, 0.7, 0.2, 1]}]}}}));
    r.ok("fx", json!({"op": "sample", "fx": f, "points": [[0.5, 0.06]]}));
    assert!(near(r.colour(&f), half, 2e-3));
}
/// The key that it makes: a blue screen that the key of a new effect does not take at all goes whole, the person stays whole.
#[test]
fn the_sampled_key_takes_the_screen_and_leaves_the_person() {
    for (name, screen, space) in [("blue", BLUE, "rec709"), ("log", BLUE, "slog3-sgamut3cine"), ("green", GREEN, "slog3-sgamut3cine")] {
        let r = Rig::new(&format!("key-{name}"), screen, space, "rec709");
        let f = r.key();
        // where it is clear what it is: away from the edge of the person
        let of = |inside: bool| -> f64 {
            let a = r.alpha();
            let at: Vec<f64> = (0..W * H)
                .filter(|i| {
                    let (x, y) = ((i % W) as i32, (i / W) as i32);
                    let all = [-6, 0, 6].iter().all(|u| [-6, 0, 6].iter().all(|v| person(x + u, y + v) == inside));
                    all && person(x, y) == inside
                })
                .map(|i| a[i as usize] as f64)
                .collect();
            at.iter().sum::<f64>() / at.len() as f64
        };
        let before = of(false);
        r.ok("fx", json!({"op": "sample", "fx": f}));
        let (screen_, person_) = (of(false), of(true));
        println!("KEY {name}: the screen {before:.3} before, {screen_:.4} sampled, the person {person_:.4}");
        assert!(screen_ < 0.02 && person_ > 0.98, "{name}: {screen_} {person_}");
        assert!(name == "green" || before > 0.5, "{name}: {before}");
    }
}
#[test]
fn what_is_no_screen_is_said() {
    let r = Rig::new("none", [0.3, 0.3, 0.3], "rec709", "rec709");
    let f = r.key();
    assert!(r.no("fx", json!({"op": "sample", "fx": f})).contains("neither a green nor a blue screen"));
    assert!(r.no("fx", json!({"op": "sample", "fx": f, "points": [[1.2, 0.5]]})).contains("points:"));
    assert!(r.no("fx", json!({"op": "sample", "fx": f, "points": [[0.1, 0.1], [0.2, 0.2], [0.3, 0.3]]})).contains("points:"));
    let b = r.ok("fx", json!({"op": "add", "target": r.clip, "type": "gaussian_blur"}))["fx"][0].as_str().unwrap().to_string();
    assert!(r.no("fx", json!({"op": "sample", "fx": b})).contains("gaussian_blur"));
    // a place where the clip is not
    r.ok("param_set", json!({"target": r.clip, "values": {"zoom": [0.3, 0.3]}}));
    assert!(r.no("fx", json!({"op": "sample", "fx": f, "points": [[0.05, 0.05]]})).contains("transparent"));
}
