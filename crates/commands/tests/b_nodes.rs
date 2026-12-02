//! Commands of nodes: a key as the transparency of its clip (`grade_node op=alpha_out`), and what a node works on (parameters).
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
const H: u32 = 36;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    clip: Id,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// A grey picture over a blue one.
    fn new(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("pounce-b-nodes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = Rig { app: App::new(Engine::new()), dir, clip: 0 };
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        let still = |n: &str, c: [f32; 3]| {
            let path = r.dir.join(format!("{n}.png"));
            pn_media::save_image(&path, &Image { w: W, h: H, px: vec![[c[0], c[1], c[2], 1.0]; (W * H) as usize], color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
            r.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].clone()
        };
        let (below, above) = (still("below", [0.0, 0.0, 1.0]), still("above", [0.5; 3]));
        r.ok("place", json!({"source": {"media": below, "duration": "2s"}, "mode": "append"}));
        let o = r.ok("place", json!({"source": {"media": above, "duration": "2s"}, "mode": "on_top", "at": "0s"}));
        r.clip = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
        r
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn no(&self, tool: &str, v: Value) -> String {
        match self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v.clone()) {
            Ok(o) => panic!("{tool} {v}: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn at(&self, x: u32, y: u32) -> [f32; 4] {
        let q = self.app.engine.active().unwrap();
        let i = self.app.engine.render_frame(&q, Time::SECOND, &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) }).unwrap();
        i.px[(y * W + x) as usize]
    }
    fn saved(&self) -> Vec<u8> {
        serde_json::to_vec(&*self.app.project()).unwrap()
    }
}
/// The last node that has a key, or the one that is named; on and off in one step each; what has no key is said, what has no grade is refused.
#[test]
fn a_key_becomes_the_transparency_of_its_clip() {
    let r = Rig::new("alpha");
    let clip = format!("clip:{}", r.clip);
    assert!(r.no("grade_node", json!({"op": "alpha_out", "clip": clip})).contains("has no grade"));
    let first = r.ok("grade_node", json!({"op": "add", "clip": clip}))["node"].clone();
    assert!(r.no("grade_node", json!({"op": "alpha_out", "clip": clip})).contains("has a key: a qualifier"));
    r.ok("grade_node", json!({"op": "window_add", "clip": clip, "node": first, "shape": "circle", "values": {"center": [0.5, 0.5], "size": [0.2, 0.2], "softness": [0.01, 0.01, 0.01, 0.01]}}));
    let second = r.ok("grade_node", json!({"op": "add", "clip": clip}))["node"].clone();
    r.ok("param_set", json!({"target": format!("node:{}/{second}", r.clip), "values": {"gain": [0.9, 1.0, 1.0, 1.0]}}));
    let blue = |c: [f32; 4]| c[2] > 0.9 && c[0] < 0.1;
    assert!(!blue(r.at(2, 2)));
    let before = r.saved();
    // (the node with the key, not the last one)
    let o = r.ok("grade_node", json!({"op": "alpha_out", "clip": clip}));
    assert_eq!((&o["node"], &o["alpha_out"]), (&json!(format!("node:{}/{first}", r.clip)), &json!(true)), "{o}");
    assert!(blue(r.at(2, 2)) && !blue(r.at(W / 2, H / 2)), "{:?} {:?}", r.at(2, 2), r.at(W / 2, H / 2));
    r.ok("history", json!({"op": "undo"}));
    assert!(r.saved() == before);
    r.ok("history", json!({"op": "redo"}));
    // the same as the parameter, read and set
    assert_eq!(r.ok("param_get", json!({"target": format!("node:{}/{first}", r.clip)}))["values"]["alpha_out"], json!(true));
    let o = r.ok("grade_node", json!({"op": "alpha_out", "clip": clip, "on": false}));
    assert_eq!(o["node"], json!(format!("node:{}/{first}", r.clip)));
    assert!(!blue(r.at(2, 2)) && r.saved() == before);
    assert!(r.no("grade_node", json!({"op": "alpha_out", "clip": clip, "on": false})).contains("is its transparency"));
    // a node without a key, by name: it is done, and said that all of the clip is there
    let o = r.ok("grade_node", json!({"op": "alpha_out", "node": format!("node:{}/{second}", r.clip)}));
    assert!(o["warnings"].to_string().contains("no key yet"), "{o}");
    assert!(!blue(r.at(2, 2)));
    r.ok("param_set", json!({"target": format!("node:{}/{first}", r.clip), "values": {"alpha_out": true}}));
    assert!(blue(r.at(2, 2)));
    let t = r.app.project().active().unwrap().id;
    assert!(r.no("grade_node", json!({"op": "alpha_out", "clip": format!("timeline:{t}")})).contains("a timeline and a group have none"));
}
/// What a node works on is a parameter: a space or lab, and its channels. It is in the picture, animates with nothing, resets, is copied with the node.
#[test]
fn a_node_has_a_space_and_channels() {
    let r = Rig::new("space");
    let clip = format!("clip:{}", r.clip);
    let n = r.ok("grade_node", json!({"op": "add", "clip": clip}))["node"].clone();
    let target = format!("node:{}/{n}", r.clip);
    let plain = r.at(8, 8);
    r.ok("param_set", json!({"target": target, "values": {"gain": [1.2, 1.2, 1.2, 1.0]}}));
    let all = r.at(8, 8);
    r.ok("param_set", json!({"target": target, "values": {"channel_2": false, "channel_3": false}}));
    let red = r.at(8, 8);
    // (the red of the working space lies outside of Rec.709: more of it takes green and blue away there)
    assert!(all[1] > plain[1] + 0.03 && red[0] > plain[0] + 0.1 && red[1] < plain[1] + 0.005 && red[2] < plain[2] + 0.005, "{plain:?} {all:?} {red:?}");
    // lightness alone: grey stays grey
    r.ok("param_set", json!({"target": target, "values": {"node_space": "lab"}}));
    let l = r.at(8, 8);
    assert!(l[1] > plain[1] + 0.03 && (l[0] - l[1]).abs() < 4e-3 && (l[2] - l[1]).abs() < 4e-3, "{l:?}");
    assert_eq!(r.ok("param_get", json!({"target": target}))["values"]["node_space"], json!("lab"));
    // a space that is not known has no effect, and is named as every other one is
    r.ok("param_set", json!({"target": target, "values": {"node_space": "acescct"}}));
    assert!(pn_model::colour_ids::unknown(&r.app.project()).is_empty());
    r.ok("param_set", json!({"target": target, "values": {"node_space": null, "channel_2": null, "channel_3": null, "gain": null}}));
    let back = r.at(8, 8);
    assert!((0..3).all(|c| (back[c] - plain[c]).abs() < 1e-3), "{back:?} {plain:?}");
    // seven slices are parameters too
    r.ok("param_set", json!({"target": target, "values": {"slice_red": [50, 20, 0, 0], "slice_red_soft": 40}}));
    let v = r.ok("param_get", json!({"target": target}));
    assert_eq!((&v["values"]["slice_red"], &v["values"]["slice_red_soft"]), (&json!([50, 20, 0, 0]), &json!(40)), "{v}");
}
