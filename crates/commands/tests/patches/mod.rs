//! 24 patches of known 16-bit codes as files on a timeline, and what the timeline shows of them.
#![allow(dead_code)]
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::ClipRef;
use pn_render::{Plan, Quality, RenderOpts, render_image};
use serde_json::{Value, json};
use std::sync::Arc;

pub fn reference() -> Value {
    serde_json::from_str(include_str!("../reference/input.json")).unwrap()
}
pub type V3 = [f64; 3];
pub fn rows(v: &Value) -> Vec<V3> {
    v.as_array().unwrap().iter().map(|c| std::array::from_fn(|k| c[k].as_f64().unwrap())).collect()
}
/// 24 patches of 40×40.
pub const SIZE: (u32, u32) = (240, 160);
pub fn at(k: usize) -> (u32, u32) {
    (k as u32 % 6 * 40 + 20, k as u32 / 6 * 40 + 20)
}
pub struct Rig {
    pub app: Arc<App>,
    pub media: Vec<Id>,
}
impl Rig {
    /// Files of the same codes, one after the other on the timeline, 2 s each.
    pub fn new(name: &str, files: usize) -> Rig {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input");
        std::fs::create_dir_all(&dir).unwrap();
        let codes = rows(&reference()["codes"]);
        let px = (0..SIZE.0 * SIZE.1)
            .map(|i| {
                let c = codes[(i / SIZE.0 / 40 * 6 + i % SIZE.0 / 40) as usize].map(|v| (v / 65535.0) as f32);
                [c[0], c[1], c[2], 1.0]
            })
            .collect();
        let img = Image { w: SIZE.0, h: SIZE.1, px, color_space: "rec709".into() };
        let r = Rig { app: App::new(Engine::new()), media: vec![] };
        r.ok(
            "color_manage",
            json!({"op": "set", "values": {"working": "davinci-intermediate", "output": "davinci-intermediate", "drt": "none"}}),
        );
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [SIZE.0, SIZE.1]}));
        let mut media = vec![];
        for k in 0..files {
            let path = dir.join(format!("{name}-{k}.png"));
            pn_media::save_image(&path, &img, ImageFormat::Png16, 1.0).unwrap();
            r.ok("media_import", json!({"paths": [path]}));
            let p = r.app.engine.doc.snapshot();
            let id = *p.media.keys().find(|m| !media.contains(*m)).unwrap();
            media.push(id);
            r.ok("place", json!({"source": {"media": format!("media:{id}"), "in": "0", "out": "2"}, "mode": "append"}));
        }
        Rig { media, ..r }
    }
    pub fn ok(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    pub fn err(&self, tool: &str, a: Value) -> String {
        match self.app.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{a} should fail: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    pub fn addr(&self, k: usize) -> String {
        format!("media:{}", self.media[k])
    }
    pub fn clips(&self) -> Vec<ClipRef> {
        self.app.engine.doc.snapshot().active().unwrap().video[0].clips.to_vec()
    }
    pub fn clip(&self, k: usize) -> String {
        format!("clip:{}", self.clips()[k].id)
    }
    /// What clip `k` of the timeline shows: codes of DaVinci Intermediate.
    pub fn shown(&self, k: usize) -> Vec<V3> {
        let p = self.app.engine.doc.snapshot();
        let s = p.active().unwrap().clone();
        let t = s.video[0].clips[k].start + Time::SECOND;
        let plan = Plan::build(&p, &s, t, &RenderOpts { quality: Quality::High, ..RenderOpts::new(SIZE.0, SIZE.1) });
        let set = self.app.engine.frames.collect(&plan);
        let (img, info) = render_image(&pn_gpu::gpu().background, &plan, &self.app.engine.frames.lookup(&set)).unwrap();
        assert!(info.complete && info.lacks.is_empty(), "{:?}", info.lacks);
        (0..24).map(|k| at(k)).map(|(x, y)| img.px[(y * SIZE.0 + x) as usize]).map(|p| [0, 1, 2].map(|c| p[c] as f64)).collect()
    }
    pub fn is(&self, k: usize, want: &[V3], what: &str) {
        let got = self.shown(k);
        for (g, w) in got.iter().zip(want) {
            assert!((0..3).all(|c| (g[c] - w[c]).abs() < 1e-3), "{what}: clip {k} shows {g:.4?} instead of {w:.4?}")
        }
    }
}
/// What tells two lists of patches apart.
pub fn apart(a: &[V3], b: &[V3]) -> f64 {
    a.iter().zip(b).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f64::max)).fold(0.0, f64::max)
}
