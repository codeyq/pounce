//! A cut of three linked pairs of footage that is not there (25 frames per second), and what every command on it answers for: a rehearsal says the same,
//! one step takes it back byte for byte, a refusal changes nothing.
#![allow(dead_code)]
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::project_bytes;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const R: FrameRate = FrameRate::new(25, 1);
pub fn f(n: i64) -> Time {
    R.from_frame(n)
}
pub fn footage(p: &mut Project, name: &str, rate: FrameRate, frames: i64) -> Id {
    let d = rate.from_frame(frames);
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream { codec: "h264".into(), rate, duration: d, width: 1920, height: 1080, frames, par: 1.0, ..Default::default() }],
        audio: vec![AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
        start_tc: Some(90_000),
        tc_rate: Some(rate),
        ..Default::default()
    };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
}
/// V1 and A1: a [0, 50) b [50, 100) gap c [125, 175), linked pairs with media on both sides.
pub struct Kit {
    pub app: Arc<App>,
    pub s: Id,
    pub m: [Id; 3],
    pub v: [Id; 3],
    pub a: [Id; 3],
}
pub fn kit() -> Kit {
    let mut p = Project::default();
    let m = [footage(&mut p, "clip 10.mov", R, 1000), footage(&mut p, "clip 2.mov", R, 600), footage(&mut p, "slow.mov", FrameRate::new(100, 1), 2000)];
    let (mut v, mut a) = ([0; 3], [0; 3]);
    let (mut cv, mut ca) = (vec![], vec![]);
    for (i, (at, src)) in [(0, 100), (50, 300), (125, 500)].into_iter().enumerate() {
        let link = p.new_id();
        let one = |p: &mut Project| Clip { id: p.new_id(), link, media: m[0], name: format!("c{i}"), start: f(at), dur: f(50), src_in: f(src), ..Default::default() };
        let (x, y) = (one(&mut p), one(&mut p));
        (v[i], a[i]) = (x.id, y.id);
        cv.push(Arc::new(x));
        ca.push(Arc::new(y));
    }
    let (t1, t2) = (p.new_id(), p.new_id());
    let s = p.add_sequence(Sequence {
        name: "EP01".into(),
        rate: R,
        width: 1920,
        height: 1080,
        video: vec![Arc::new(Track { id: t1, clips: cv, ..Default::default() })],
        audio: vec![Arc::new(Track { id: t2, kind: TrackKind::Audio, clips: ca, ..Default::default() })],
        ..Default::default()
    });
    p.active_sequence = s;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, s, m, v, a }
}
impl Kit {
    pub fn call(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    pub fn no(&self, tool: &str, v: Value) -> String {
        let before = self.app.project();
        let e = match self.app.call(&Ctx::none(), tool, v.clone()) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{tool} {v} went through: {}", o.json),
        };
        assert!(*self.app.project() == *before, "{tool} {v}: a refusal changed the project");
        e
    }
    /// Rehearsed, done, taken back: the same words, one step, the same bytes.
    pub fn once(&self, tool: &str, v: Value) -> Value {
        let before = self.app.project();
        let bytes = project_bytes(&before, None).unwrap();
        let mut d = v.clone();
        d["dry_run"] = json!(true);
        let dry = self.call(tool, d);
        assert!(*self.app.project() == *before, "{tool} {v}: the rehearsal changed the project");
        let o = self.call(tool, v.clone());
        assert_eq!(dry["diff"], o["diff"], "{tool} {v}: the rehearsal says something else");
        let after = self.app.project();
        let errors = pn_model::validate::validate(&after);
        assert!(errors.is_empty(), "{tool} {v}: {errors:?}");
        if *after == *before {
            return o;
        }
        assert!(o["diff"].as_object().is_some_and(|d| !d.is_empty()), "{tool} {v}: no words for it: {o}");
        // one step of it takes everything back
        self.app.engine.doc.undo();
        assert!(project_bytes(&self.app.project(), None).unwrap() == bytes, "{tool} {v}: undo");
        self.app.engine.doc.redo();
        assert!(*self.app.project() == *after, "{tool} {v}: redo");
        o
    }
    pub fn undo(&self) {
        self.app.engine.doc.undo();
    }
    pub fn seq(&self) -> SequenceRef {
        self.app.project().seq(self.s).cloned().unwrap()
    }
    pub fn clip(&self, id: Id) -> Clip {
        (**self.seq().clip(id).unwrap_or_else(|| panic!("clip {id} is gone"))).clone()
    }
    pub fn at(&self, id: Id) -> (i64, i64) {
        let c = self.clip(id);
        (R.to_frame_round(c.start), R.to_frame_round(c.end()))
    }
}
pub fn c(id: Id) -> String {
    format!("clip:{id}")
}
/// A film of pictures that are there: each frame a PNG of `px(frame, x, y)` (code values), on a timeline of `size`; the clip.
pub struct Film {
    pub app: Arc<App>,
    pub dir: std::path::PathBuf,
    pub clip: String,
    pub media: Value,
    _home: Home,
}
pub fn picture_film(name: &str, frames: usize, (w, h): (usize, usize), size: (u32, u32), px: impl Fn(usize, f32, f32) -> [f32; 3]) -> Film {
    let home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..frames {
        let p = (0..w * h).map(|k| px(i, (k % w) as f32 + 0.5, (k / w) as f32 + 0.5)).map(|c| [c[0], c[1], c[2], 1.0]).collect();
        pn_media::save_image(&dir.join(format!("s_{i:04}.png")), &pn_media::Image { w: w as u32, h: h as u32, px: p, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    }
    let app: Arc<App> = App::new(Engine::new());
    let mut f = Film { app, dir, clip: String::new(), media: Value::Null, _home: home };
    f.call("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [size.0, size.1]}));
    f.media = f.call("media_import", json!({"paths": [f.dir.join("s_0000.png")], "as_sequence": frames > 1, "rate": "25"}))["imported"][0]["id"].clone();
    f.clip = f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    f
}
impl Film {
    #[track_caller]
    pub fn call(&self, tool: &str, v: Value) -> Value {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    #[track_caller]
    pub fn no(&self, tool: &str, v: Value) -> String {
        let before = self.app.project();
        let e = match pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, v.clone())) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{tool} {v} went through: {}", o.json),
        };
        assert!(*self.app.project() == *before, "{tool} {v}: a refusal changed the project");
        e
    }
    pub fn clip(&self) -> Clip {
        let id = pn_commands::id_of(&json!(self.clip)).unwrap();
        (**self.app.project().active().unwrap().clip(id).unwrap()).clone()
    }
    /// The picture of a frame as code values, without any conversion of colour.
    pub fn picture(&self, frame: i64) -> Vec<[f32; 4]> {
        let p = self.app.project();
        let s = p.active().unwrap().clone();
        pn_gpu::autorelease(|| self.app.engine.render_frame(&s, s.rate.from_frame(frame), &pn_render::RenderOpts { raw: true, ..pn_render::RenderOpts::new(s.width, s.height) }).unwrap().px)
    }
    pub fn undo(&self) {
        self.app.engine.doc.undo();
    }
}
impl Drop for Film {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
