//! vr-immersive, its fallback ("OS immersive-media APIs for playback and packaging where available; unverified without hardware"): movies of everything around and of both eyes are read by macOS
//! as what they are (`immersive op=author`). Movies are coded by the processor (AV1); the hardware encoder is not used.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        // (the folder that it made, by its name)
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(name: &str) -> Rig {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b_raw7_immersive/{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _home = Home::new();
        Rig { app: App::new(Engine::new()), dir: dir.canonicalize().unwrap(), _home }
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    fn timeline(&self, size: [u32; 2], values: Value) {
        self.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": size}));
        if values.as_object().is_some_and(|v| !v.is_empty()) {
            // (VR180 is of everything around, as wide as high)
            let mut v = values;
            if v["vr180"] == true {
                v.as_object_mut().unwrap().remove("sphere");
            }
            self.ok("timeline", json!({"op": "settings", "values": v}));
        }
        self.ok("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": 0.2}, "mode": "append"}));
    }
    /// (both eyes in one picture: one that is twice as large)
    fn movie(&self, name: &str, eyes: &str, size: [u32; 2]) -> PathBuf {
        let f = self.dir.join(name);
        let (w, h) = (size[0] << (eyes == "side_by_side") as u32, size[1] << (eyes == "top_bottom") as u32);
        let j = self.ok("render", json!({"op": "add", "path": f, "settings": {"codec": "av1", "audio": "none", "eyes": eyes, "bitrate_mbps": 2, "width": w, "height": h}}));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            let r = self.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 20}));
            if !matches!(r["state"].as_str(), Some("queued" | "running")) {
                assert_eq!(r["state"], "done", "{r}");
                return f;
            }
            assert!(std::time::Instant::now() < end, "{r}")
        }
    }
}
#[test]
fn macos_reads_what_a_movie_is_for_a_headset() {
    let r = Rig::new("movies");
    for (size, values, eyes, projection, read) in [
        ([256, 256], json!({"sphere": true, "vr180": true}), "shown", "vr180", "one"),
        ([256, 256], json!({"sphere": true, "vr180": true, "stereo": true}), "side_by_side", "vr180", "side_by_side"),
        ([256, 256], json!({"sphere": true, "vr180": true, "stereo": true}), "top_bottom", "vr180", "top_bottom"),
        ([512, 256], json!({"sphere": true}), "shown", "360", "one"),
        ([512, 256], json!({"sphere": true, "stereo": true}), "top_bottom", "360", "top_bottom"),
        ([320, 180], json!({}), "shown", "flat", "one"),
    ] {
        r.timeline(size, values.clone());
        let o = r.ok("immersive", json!({"op": "author"}));
        assert_eq!((&o["projection"], &o["eyes"], &o["verified"]), (&json!(projection), &json!(if values["stereo"] == true { "both" } else { "one" }), &json!(false)), "{o}");
        assert_eq!(o["missing"].as_array().map(Vec::len), Some((projection == "flat") as usize), "{o}");
        let f = r.movie(&format!("{projection}-{eyes}-{}.mp4", size[0]), eyes, size);
        let o = r.ok("immersive", json!({"op": "author", "path": f}));
        assert_eq!((&o["projection"], &o["eyes"], &o["verified"]), (&json!(projection), &json!(read), &json!(false)), "{o}");
        assert!(o["note"].as_str().is_some_and(|n| n.contains("not verified")));
        // and Pounce itself reads it again as what it was
        let v = pn_media::probe(&f).unwrap().video[0].clone();
        let s = pn_model::around::Sphere::parse(&v.projection);
        assert_eq!((s.as_ref().map(|s| s.degrees()).unwrap_or(0.0), v.spatial), (match projection { "vr180" => 180.0, "360" => 360.0, _ => 0.0 }, false), "{:?}", v.projection);
    }
}
#[test]
fn what_is_missing_is_said() {
    let r = Rig::new("missing");
    r.timeline([320, 180], json!({}));
    let o = r.ok("immersive", json!({"op": "author"}));
    assert!(o["missing"][0].as_str().is_some_and(|m| m.contains("a flat timeline of one eye")) && o["render_settings"] == json!([{"codec": "hevc10"}]), "{o}");
    let e = r.call("immersive", json!({"op": "author", "path": r.dir.join("none.mp4")})).unwrap_err();
    assert!(e.contains("is not there"), "{e}");
    std::fs::write(r.dir.join("no.mp4"), b"no movie").unwrap();
    let e = r.call("immersive", json!({"op": "author", "path": r.dir.join("no.mp4")})).unwrap_err();
    assert!(e.contains("macOS finds no pictures in it"), "{e}");
}
