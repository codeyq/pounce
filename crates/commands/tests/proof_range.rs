//! out-range: the whole timeline, its in and out, selected clips, the span between two markers. What is written is exactly those frames, the first
//! and the last are the ones that are there . PNG pictures and WAV: no hardware encoder.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Clips of ten frames, each another grey: the picture of a frame says which clip it is in, and the edges between them where it is.
const GREYS: [f32; 8] = [0.05, 0.15, 0.28, 0.4, 0.52, 0.65, 0.78, 0.92];
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn kit(name: &str) -> Kit {
    let dir = std::env::temp_dir().join(format!("pn-range-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rate = FrameRate::new(25, 1);
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let clips = GREYS
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let mut c = Clip { id: 50 + i as Id, kind: ClipKind::Generator, generator: "solid".into(), start: rate.from_frame(i as i64 * 10), dur: rate.from_frame(10), ..Default::default() };
            c.gen_params.set(schemas::generator("solid").unwrap(), "color", [*g, *g, *g, 1.0], None).unwrap();
            Arc::new(c)
        })
        .collect();
    let t = Track { id: 40, clips, ..Default::default() };
    let m = |id: Id, f: i64, name: &str| Marker { id, t: rate.from_frame(f), name: name.into(), ..Default::default() };
    let s = Sequence { name: "T".into(), width: 32, height: 18, rate, video: vec![Arc::new(t)], markers: vec![m(90, 13, "from here"), m(91, 47, "to here")], ..Default::default() };
    p.active_sequence = p.add_sequence(s);
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { app: App::new(e), dir }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    /// Renders and gives the clip (by its grey) of every written frame, in order.
    fn render(&self, mut args: Value) -> Vec<usize> {
        let out = self.dir.join("out");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        args["op"] = "add".into();
        args["path"] = json!(out.join("f.png"));
        args["settings"] = json!({"kind": "image_sequence", "image_format": "png8"});
        let j = self.call("render", args)["job"].clone();
        let v = self.call("job", json!({"op": "wait", "job": j, "timeout": 60}));
        assert_eq!(v["state"], "done", "{v}");
        let mut files: Vec<PathBuf> = std::fs::read_dir(&out).unwrap().map(|f| f.unwrap().path()).collect();
        files.sort();
        files.iter().map(|f| self.which(f)).collect()
    }
    fn which(&self, f: &Path) -> usize {
        let img = pn_media::load_image(f).unwrap();
        let v = img.px[img.px.len() / 2][0];
        let greys = self.greys();
        let k = (0..8).min_by(|a, b| (greys[*a] - v).abs().total_cmp(&(greys[*b] - v).abs())).unwrap();
        assert!((greys[k] - v).abs() < 0.02, "{}: {v} is none of {greys:?}", f.display());
        k
    }
    /// What each clip looks like in the file.
    fn greys(&self) -> Vec<f32> {
        static G: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
        G.get_or_init(|| {
            (0..8)
                .map(|i| {
                    let f = self.dir.join(format!("g{i}.png"));
                    let v = json!({"op": "add", "path": f, "from": format!("{}f", i * 10 + 5), "settings": {"kind": "still", "image_format": "png8"}});
                    let j = self.call("render", v)["job"].clone();
                    assert_eq!(self.call("job", json!({"op": "wait", "job": j, "timeout": 60}))["state"], "done");
                    let img = pn_media::load_image(&f).unwrap();
                    img.px[img.px.len() / 2][0]
                })
                .collect()
        })
        .clone()
    }
}
/// Frames [a, b) of the timeline as the clips they are in.
fn frames(a: usize, b: usize) -> Vec<usize> {
    (a..b).map(|f| f / 10).collect()
}
#[test]
fn every_range_is_exactly_its_frames() {
    let k = kit("all");
    let g = k.greys();
    assert!(g.windows(2).all(|w| w[1] - w[0] > 0.05), "{g:?}");
    assert_eq!(k.render(json!({})), frames(0, 80), "the whole timeline");
    // in and out of the timeline
    k.call("timeline", json!({"op": "set_range", "in": "7f", "out": "33f"}));
    assert_eq!(k.render(json!({})), frames(7, 33), "in to out");
    k.call("timeline", json!({"op": "clear_range"}));
    // selected clips: from the beginning of the first to the end of the last
    assert_eq!(k.render(json!({"from": "clip:52.start", "to": "clip:54.end"})), frames(20, 50), "three clips");
    assert_eq!(k.render(json!({"from": "clip:57.start", "to": "clip:57.end"})), frames(70, 80), "the last one");
    // the span between two markers
    assert_eq!(k.render(json!({"from": "marker:from here", "to": "marker:to here"})), frames(13, 47), "between markers");
    assert_eq!(k.render(json!({"from": "marker:from here", "to": "clip:53.end"})), frames(13, 40), "a marker and a clip");
    // a place between two frames: the next one
    assert_eq!(k.render(json!({"from": "0.41s", "to": "0.81s"})), frames(11, 21), "frames 11 to 20");
}
/// Nothing, and what is not there, is refused with a reason and leaves no job.
#[test]
fn what_is_no_range_is_refused() {
    let k = kit("no");
    for (a, why) in [
        (json!({"from": "40f", "to": "40f"}), "empty"),
        (json!({"from": "40f", "to": "30f"}), "empty"),
        (json!({"from": "marker:nowhere", "to": "30f"}), "nowhere"),
        (json!({"from": "clip:999.start", "to": "30f"}), "999"),
    ] {
        let mut v = a.clone();
        v["op"] = "add".into();
        v["path"] = json!(k.dir.join("x.png"));
        v["settings"] = json!({"kind": "image_sequence", "image_format": "png8"});
        let e = k.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "render", v).err().map(|e| format!("{e:#}")).unwrap_or_default();
        assert!(e.contains(why), "{a}: {e:?}");
    }
    // in and out behind the end of what was taken away since
    k.call("timeline", json!({"op": "set_range", "in": "71f", "out": "78f"}));
    k.call("edit", json!({"op": "delete", "clips": ["clip:56", "clip:57"]}));
    let e = k.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "render", json!({"op": "add", "path": k.dir.join("x.png"), "settings": {"kind": "image_sequence", "image_format": "png8"}})).err().map(|e| format!("{e:#}")).unwrap_or_default();
    assert!(e.contains("the render range is empty"), "{e:?}");
    assert!(k.app.project().queue.is_empty() && k.app.engine.exporter.list().is_empty());
}
