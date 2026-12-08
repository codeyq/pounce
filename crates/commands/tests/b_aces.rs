//! ACES as commands (cm-aces): a project that works by it, its outputs by name.
use pn_base::*;
use pn_color::{Drt, DrtParams, Gamut, aces_outputs, space};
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
/// Codes of a camera: 8 by 6 fields of 8 pixels.
fn field(x: u32, y: u32) -> [f32; 3] {
    let (a, b) = (x / 8, y / 8);
    [0.25 + 0.06 * a as f32, 0.28 + 0.05 * b as f32, 0.6 - 0.03 * (a + b) as f32]
}
impl Rig {
    fn new(name: &str, space: &str) -> (Rig, Id) {
        let dir = std::env::temp_dir().join(format!("pounce-b-aces-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let r = Rig { app: App::new(Engine::new()), dir };
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        let px = (0..W * H).map(|i| field(i % W, i / W)).map(|c| [c[0], c[1], c[2], 1.0]).collect();
        let path = r.dir.join("A001C002.png");
        pn_media::save_image(&path, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        let m = r.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].clone();
        r.ok("color_manage", json!({"op": "input", "ids": [m], "space": space}));
        let o = r.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}));
        let id = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
        (r, id)
    }
    fn call(&self, tool: &str, v: Value) -> Result<pn_commands::Out> {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v)
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn no(&self, tool: &str, v: Value) -> String {
        match self.call(tool, v.clone()) {
            Ok(o) => panic!("{tool} {v}: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn set(&self, values: Value) {
        self.ok("color_manage", json!({"op": "set", "values": values}));
    }
    fn color(&self) -> ColorSettings {
        self.app.project().color.clone()
    }
    fn picture(&self) -> Image {
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame(&q, Time::SECOND, &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) }).unwrap()
    }
    fn at(&self, p: &Image, x: u32, y: u32) -> [f64; 3] {
        let c = p.px[(y * W + x) as usize];
        [c[0] as f64, c[1] as f64, c[2] as f64]
    }
    fn saved(&self) -> Vec<u8> {
        serde_json::to_vec(&*self.app.project()).unwrap()
    }
}
/// `science` sets the space of work and the rendering, `aces_output` an output transform of ACES 2.0 by its name; each is one step, and undone whole.
#[test]
fn a_project_works_by_aces() {
    let (r, _) = Rig::new("works", "slog3-sgamut3cine");
    assert_eq!(r.ok("color_manage", json!({"op": "get"}))["aces"], Value::Null);
    let before = r.saved();
    r.set(json!({"science": "aces", "version": "2.0"}));
    assert_eq!((r.color().working.as_str(), r.color().drt.as_str()), ("acescct", "aces2"));
    let o = r.ok("color_manage", json!({"op": "get"}));
    assert_eq!((o["aces"]["version"].as_str(), o["aces"]["output"].as_str()), (Some("2.0"), Some("rec709")), "{o}");
    r.ok("history", json!({"op": "undo"}));
    assert!(r.saved() == before);
    // ACEScc stays where it was chosen; what is said beside it counts
    r.set(json!({"working": "acescc"}));
    r.set(json!({"science": "aces", "output": "pq"}));
    assert_eq!((r.color().working.as_str(), r.color().output.as_str(), r.color().peak_nits), ("acescc", "pq", 1000.0));
    r.set(json!({"version": 2.0}));
    r.set(json!({"science": "pounce"}));
    assert_eq!((r.color().working.as_str(), r.color().drt.as_str()), ("davinci-intermediate", "pounce2"));
    // every output: what it sets is read back as it
    let listed = r.ok("color_manage", json!({"op": "spaces"}))["aces_outputs"].as_array().unwrap().clone();
    assert_eq!(listed.len(), aces_outputs::OUTPUTS.len());
    for x in &listed {
        r.set(json!({"aces_output": x["id"], "science": "aces"}));
        let c = r.color();
        assert_eq!((json!(c.output), json!(c.peak_nits as f64), json!(if c.gamut_limit.is_empty() { "none" } else { &c.gamut_limit })), (x["output"].clone(), json!(x["peak_nits"].as_f64().unwrap()), x["gamut_limit"].clone()), "{x}");
        let o = r.ok("color_manage", json!({"op": "get"}))["aces"].clone();
        assert_eq!(&o["output"], &x["id"]);
        r.set(json!({"science": "pounce"}));
        r.set(json!({"aces_output": x["id"]}));
        assert_eq!(r.color().drt, "aces2");
    }
    r.set(json!({"peak_nits": 777}));
    r.set(json!({"output": "pq", "gamut_limit": "p3", "peak_nits": 777}));
    assert_eq!(r.ok("color_manage", json!({"op": "get"}))["aces"]["output"], Value::Null);
    for (v, why) in [
        (json!({"science": "aces", "version": "1.3"}), "output transforms of ACES 1.3 are not here"),
        (json!({"science": "aces", "version": "3"}), "version: 2.0"),
        (json!({"science": "film"}), "aces|pounce"),
        (json!({"science": "pounce", "version": "2.0"}), "of science aces"),
        (json!({"aces_output": "x"}), "is none of"),
        (json!({"aces_output": 5}), "a name"),
        (json!({"gamut_limit": "x"}), "none|p3|rec709"),
        (json!({"white": 1}), "own|d60|dci"),
        (json!({"sdr_to_hdr": ""}), "direct|expand"),
        (json!({"hdr_to_sdr": "x"}), "render|bt2408"),
        (json!({"gamut_compress": "yes"}), "true or false"),
    ] {
        let e = r.no("color_manage", json!({"op": "set", "values": v}));
        assert!(e.contains(why), "{v}: {e}");
    }
    r.set(json!({"science": "pounce"}));
    assert!(r.no("color_manage", json!({"op": "set", "values": {"version": "2.0"}})).contains("science: aces"));
}
/// The picture is that of the transform: codes of a camera by its input, by the output that was chosen.
#[test]
fn the_picture_is_by_aces() {
    let (r, _) = Rig::new("picture", "slog3-sgamut3cine");
    for id in ["rec709", "pq-1000-p3", "display-p3", "hlg-1000-p3"] {
        r.set(json!({"science": "aces", "aces_output": id}));
        let o = aces_outputs::output(id).unwrap();
        let limit = match o.limit {
            "p3" => Some(Gamut::P3D65),
            _ => None,
        };
        let s = space("slog3-sgamut3cine");
        let p = DrtParams::new(Drt::Aces2, s.gamut, space(o.space), o.peak as f64).limited(limit);
        let img = r.picture();
        for y in (4..H).step_by(8) {
            for x in (4..W).step_by(8) {
                let code = field(x, y).map(|v| (v as f64 * 65535.0).round() / 65535.0);
                let want = p.apply(code.map(|v| s.tf.decode(v)));
                let got = r.at(&img, x, y);
                assert!((0..3).all(|c| (got[c] - want[c]).abs() < 2e-3), "{id} {code:?}: {got:?} want {want:?}");
            }
        }
    }
}
