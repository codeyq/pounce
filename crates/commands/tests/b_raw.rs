//! Development of camera RAW (fmt-raw-controls, fmt-raw-stills): every setting in the picture, per project, per medium and per clip; copied, kept in
//! versions, taken back. From DNG files whose scene light is known.
#![allow(dead_code)]
mod common;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};

const W: u32 = 512;
const H: u32 = 320;
/// A timeline that shows linear light, and how many clips of a photograph.
struct Film { k: Kit, media: String, clips: Vec<String> }
fn film(name: &str, n: usize) -> Film {
    let k = empty(name);
    let f = k.dir.join("DSC_1.DNG");
    dng::write(&f, W, H, "2026:09:03 06:45:12", |x, y| dng::chart(x, y, W, H));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
    let media = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    // nothing that depends on neighbours
    k.ok("media_set", json!({"op": "set", "ids": [media], "values": {"raw_noise": 0, "raw_sharpness": 0}}));
    let clips = (0..n).map(|_| k.ok("place", json!({"source": {"media": media, "duration": "1s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    Film { k, media, clips }
}
impl Film {
    /// What the medium of a clip gives, as that clip reads it: linear Rec.2020 in the middle of every patch.
    fn light(&self, clip: usize) -> Vec<[f64; 3]> {
        let p = self.k.app.project();
        let id: Id = self.clips[clip].strip_prefix("clip:").unwrap().parse().unwrap();
        let c = p.active().unwrap().clip(id).unwrap().clone();
        let m = p.read_by(&c).unwrap();
        // through the renderer, as it is shown
        let q = self.k.app.engine.active().unwrap();
        let t = c.start + Time::from_secs(0.5);
        let i = pn_gpu::autorelease(|| self.k.app.engine.render_frame(&q, t, &RenderOpts { quality: Quality::High, raw: true, ..RenderOpts::new(W, H) }).unwrap());
        let space = pn_color::space(&m.info.color_space);
        let to = space.gamut.to(pn_color::Gamut::Rec2020);
        (0..8u32)
            .map(|k| {
                let (cx, cy) = ((k % 4 * 2 + 1) * i.w / 8, (k / 4 * 2 + 1) * i.h / 4);
                let mut m = [0.0; 3];
                for y in cy - 4..cy + 4 {
                    for x in cx - 4..cx + 4 {
                        let p = i.px[(y * i.w + x) as usize];
                        let l = to.apply([0, 1, 2].map(|c| space.tf.decode(p[c] as f64)));
                        (0..3).for_each(|c| m[c] += l[c] / 64.0);
                    }
                }
                m
            })
            .collect()
    }
    /// How much lighter a clip is than the chart.
    #[track_caller]
    fn stops(&self, clip: usize, want: f64) {
        let l = self.light(clip);
        let to = pn_color::Gamut::Rec709.to(pn_color::Gamut::Rec2020);
        for k in [0usize, 2, 3, 4, 6, 7] {
            let w = to.apply(dng::CHART[k]);
            let got = (l[k][1] / w[1]).log2();
            assert!((got - want).abs() < 0.06, "clip {clip}, patch {k}: {got:.3} stops instead of {want}");
        }
    }
    fn set(&self, target: &str, v: Value) {
        drop(self.k.ok("param_set", json!({"target": target, "values": v})))
    }
    fn get(&self, target: &str, id: &str) -> Value {
        let v = self.k.ok("param_get", json!({"target": target, "params": [id]}));
        v["params"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap_or_else(|| panic!("{target} has no {id}: {v}"))["value"].clone()
    }
}
/// The project says it for everything, a medium over it, a clip over both; each back again.
#[test]
fn project_medium_and_clip() {
    let f = film("b-raw-scopes", 3);
    (0..3).for_each(|k| f.stops(k, 0.0));
    // (the medium has settings of its own by now: the project's are for the others)
    f.set("project", json!({"raw_exposure": -2}));
    assert_eq!(f.get(&f.media, "raw_exposure").as_f64(), Some(0.0));
    f.set(&f.media, json!({"raw_exposure": 1}));
    (0..3).for_each(|k| f.stops(k, 1.0));
    f.set(&f.clips[1], json!({"raw_exposure": 2}));
    (f.stops(0, 1.0), f.stops(1, 2.0), f.stops(2, 1.0));
    assert_eq!([0, 1].map(|k| f.get(&f.clips[k], "raw_exposure").as_f64()), [Some(1.0), Some(2.0)]);
    // the medium changes: what has nothing of its own goes along
    f.set(&f.media, json!({"raw_exposure": -1}));
    (f.stops(0, -1.0), f.stops(1, 2.0));
    // back: a clip to its medium, a medium to the project
    f.set(&f.clips[1], json!({"raw_exposure": null}));
    f.stops(1, -1.0);
    let p = f.k.app.project();
    assert!(p.active().unwrap().video[0].clips.iter().all(|c| c.input.raw.is_none()), "nothing is kept that is the medium's");
    f.set(&f.media, json!({"raw_exposure": null, "raw_noise": null, "raw_sharpness": null}));
    f.stops(0, -2.0);
    // and follows it again
    f.set("project", json!({"raw_exposure": -0.5}));
    f.stops(0, -0.5);
    // new ones begin with it
    let g = f.k.dir.join("DSC_2.DNG");
    dng::write(&g, W, H, "2026:09:03 06:45:13", |x, y| dng::chart(x, y, W, H));
    let m = f.k.ok("media_import", json!({"paths": [g]}))["imported"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(f.get(&m, "raw_exposure").as_f64(), Some(-0.5));
    // through a file
    let back: Project = serde_json::from_str(&serde_json::to_string(&*f.k.app.project()).unwrap()).unwrap();
    assert_eq!(back.raw.exposure, -50);
    f.k.ok("history", json!({"op": "undo", "count": 2}));
    f.stops(0, -2.0);
    // what is no photograph has none
    let g = f.k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    assert!(f.k.no("param_set", json!({"target": g, "values": {"raw_exposure": 1}})).contains("raw_exposure"));
}
/// Every setting does what it says, of one clip alone.
#[test]
fn every_setting_of_a_clip() {
    let f = film("b-raw-settings", 2);
    let grey = |k: usize| f.light(k)[7];
    let c = &f.clips[1];
    // ISO: the file says 100
    f.set(c, json!({"raw_iso": 800}));
    (f.stops(0, 0.0), f.stops(1, 3.0));
    f.set(c, json!({"raw_iso": 50, "raw_exposure": 0.5}));
    f.stops(1, -0.5);
    f.set(c, json!({"raw_iso": 0, "raw_exposure": 0}));
    f.stops(1, 0.0);
    // white balance
    let neutral = grey(0);
    f.set(c, json!({"raw_temperature": 9000}));
    let warm = grey(1);
    f.set(c, json!({"raw_temperature": 4000}));
    let cold = grey(1);
    assert!(warm[0] / warm[2] > 1.2 && cold[0] / cold[2] < 0.8, "{warm:?} {cold:?}");
    f.set(c, json!({"raw_temperature": 6500, "raw_tint": -40}));
    let green = grey(1);
    f.set(c, json!({"raw_tint": 40}));
    let magenta = grey(1);
    assert!(green[1] / green[0] > magenta[1] / magenta[0] * 1.1, "{green:?} {magenta:?}");
    f.set(c, json!({"raw_temperature": null, "raw_tint": null}));
    assert!((0..3).all(|i| (grey(1)[i] - neutral[i]).abs() < 1e-3), "back");
    // gamut and gamma: the same light out of other code values
    for s in ["nlog", "slog3", "acescct", "linear", "intermediate"] {
        f.set(c, json!({"raw_space": s}));
        f.stops(1, 0.0);
        f.stops(0, 0.0);
    }
    for s in ["nlog", "linear"] {
        for g in ["davinci_wide", "rec2020", "p3_d65", "sgamut3cine", "ap1", "ap0", "auto"] {
            f.set(c, json!({"raw_space": s, "raw_gamut": g}));
            assert_eq!(f.get(c, "raw_gamut"), g);
            f.stops(1, 0.0);
            f.stops(0, 0.0);
        }
    }
    f.set(c, json!({"raw_space": "intermediate"}));
    // of the medium, whose clips follow it; of the project, for what follows that
    f.set(c, json!({"raw_space": null, "raw_gamut": null}));
    f.set(&f.media, json!({"raw_space": "nlog", "raw_gamut": "ap1"}));
    assert_eq!(f.k.app.project().media.values().next().unwrap().color_space(), "nlog+ap1");
    (f.stops(0, 0.0), f.stops(1, 0.0));
    f.set(&f.media, json!({"raw_space": "intermediate", "raw_gamut": "auto"}));
    f.stops(0, 0.0);
    // a proxy was made of the medium as it is: it does not stand for a clip that is developed otherwise
    let proxy = f.k.dir.join("black.png");
    pn_media::save_image(&proxy, &pn_media::Image { w: W, h: H, px: vec![[0.0, 0.0, 0.0, 1.0]; (W * H) as usize], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    f.k.ok("media_set", json!({"op": "set", "ids": [f.media], "values": {"proxy_path": proxy}}));
    f.set(c, json!({"raw_exposure": 1}));
    let q = f.k.app.engine.active().unwrap();
    let seen = |secs: f64| pn_gpu::autorelease(|| f.k.app.engine.render_frame(&q, Time::from_secs(secs), &RenderOpts { quality: Quality::High, proxy: true, raw: true, ..RenderOpts::new(W, H) }).unwrap()).px[(H / 4 * W + W / 8 * 3) as usize][1];
    assert!(seen(0.5) < 0.01 && seen(1.5) > 0.3, "{} {}", seen(0.5), seen(1.5));
    f.set(c, json!({"raw_exposure": 0}));
    // none of it reached the medium
    let m = f.k.app.project();
    let m = m.media.values().next().unwrap();
    assert_eq!(m.decode.raw, Develop { noise: Some(0), sharpness: Some(0), ..Default::default() });
}
/// Copied from clip to clip, kept by versions, undone.
#[test]
fn settings_are_copied_and_kept_in_versions() {
    let f = film("b-raw-copy", 3);
    f.set(&f.clips[0], json!({"raw_exposure": 1.5, "raw_temperature": 5000}));
    f.k.ok("edit", json!({"op": "copy", "clips": [f.clips[0]]}));
    f.k.ok("edit", json!({"op": "paste_attributes", "clips": [f.clips[1]], "what": ["input"]}));
    f.stops(2, 0.0);
    let p = f.k.app.project();
    let raw = |k: usize| p.active().unwrap().video[0].clips[k].input.raw;
    assert!(raw(0).is_some() && raw(0) == raw(1) && raw(2).is_none());
    // a take is another version: each has its own
    f.k.ok("take", json!({"op": "add", "clip": f.clips[2], "media": [f.media]}));
    f.k.ok("take", json!({"op": "select", "clip": f.clips[2], "take": 1}));
    f.set(&f.clips[2], json!({"raw_exposure": -1}));
    f.stops(2, -1.0);
    f.k.ok("take", json!({"op": "select", "clip": f.clips[2], "take": 0}));
    f.stops(2, 0.0);
    f.k.ok("take", json!({"op": "select", "clip": f.clips[2], "take": 1}));
    f.stops(2, -1.0);
}
/// Movies of a sensor (ProRes RAW) have those settings that the renderer develops with, per project, per medium and per clip; a photograph has the others.
/// One that a project holds from before keeps the space it was read in.
#[test]
fn movies_of_a_sensor() {
    let mut p = Project::default();
    let mut item = |name: &str| {
        let v = VideoStream { codec: "prores_raw".into(), raw: true, width: 1920, height: 1080, coded_w: 1920, coded_h: 1080, par: 1.0, rate: FrameRate::new(25, 1), frames: 250, duration: Time::SECOND * 10, bit_depth: 12, ..Default::default() };
        let mut info = MediaInfo { video: vec![v], duration: Time::SECOND * 10, color_space: "linear-rec709".into(), range_hint: -1, ..Default::default() };
        info.meta.insert("iso".into(), "800".into());
        info.meta.insert("raw.kelvin".into(), "5400".into());
        p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}"), info, offline: true, ..Default::default() })
    };
    let (a, b) = (item("a.mov"), item("b.mov"));
    let k = Kit { app: pn_commands::App::new(pn_engine::Engine::with(Document::new(p))), dir: std::env::temp_dir() };
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    let clips: Vec<String> = (0..2).map(|_| k.ok("place", json!({"source": {"media": format!("media:{a}"), "duration": "1s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    let set = |t: &str, v: Value| drop(k.ok("param_set", json!({"target": t, "values": v})));
    let get = |t: &str, id: &str| {
        let v = k.ok("param_get", json!({"target": t, "params": [id]}));
        v["params"].as_array().unwrap().iter().find(|p| p["id"] == id).map(|p| p["value"].clone())
    };
    let of = |m: Id| k.app.project().media[&m].clone();
    let (ma, mb) = (format!("media:{a}"), format!("media:{b}"));
    // the medium
    set(&ma, json!({"raw_exposure": 1, "raw_demosaic": "fine", "raw_iso": 1600, "raw_highlights": false}));
    let d = of(a).decode.raw;
    assert_eq!((d.exposure, d.demosaic, d.iso, d.clip_highlights), (100, pn_model::decode::Demosaic::Fine, 1600, true));
    assert_eq!(of(a).color_space(), "linear-rec709", "what it was read in");
    set(&ma, json!({"raw_space": "nlog"}));
    assert_eq!((of(a).color_space(), of(b).color_space()), ("nlog", "linear-rec709"));
    // a tint is beside the light it was shot in
    set(&mb, json!({"raw_tint": 10}));
    assert_eq!((of(b).decode.raw.kelvin, of(b).decode.raw.tint), (5400, 100));
    set(&mb, json!({"raw_tint": null, "raw_temperature": null}));
    assert_eq!(of(b).decode.raw, Develop::default());
    // a clip
    set(&clips[1], json!({"raw_temperature": 3200, "raw_demosaic": "fast"}));
    let read = |i: usize| {
        let p = k.app.project();
        let c = p.active().unwrap().video[0].clips[i].clone();
        p.read_by(&c).unwrap()
    };
    assert_eq!((read(0).decode.raw.kelvin, read(1).decode.raw.kelvin, read(1).decode.raw.exposure), (0, 3200, 100));
    assert_eq!((read(0).decode.raw.demosaic, read(1).decode.raw.demosaic), (pn_model::decode::Demosaic::Fine, pn_model::decode::Demosaic::Fast));
    assert_eq!((read(1).color_space(), get(&clips[0], "raw_demosaic")), ("nlog", Some(json!("fine"))));
    set(&clips[1], json!({"raw_space": "acescct"}));
    assert_eq!((read(1).color_space(), read(0).color_space()), ("acescct", "nlog"));
    // gamut and gamma apart
    set(&clips[1], json!({"raw_gamut": "p3_d65"}));
    assert_eq!((read(1).color_space(), read(0).color_space()), ("acescct+p3-d65", "nlog"));
    set(&ma, json!({"raw_gamut": "ap1"}));
    assert_eq!((read(1).color_space(), read(0).color_space()), ("acescct+p3-d65", "nlog+ap1"));
    set(&clips[1], json!({"raw_gamut": "auto"}));
    set(&ma, json!({"raw_gamut": null}));
    assert_eq!((read(1).color_space(), read(0).color_space()), ("acescct", "nlog"));
    // what its decoder has not
    for (id, v) in [("raw_noise", json!(50)), ("raw_sharpness", json!(50)), ("raw_lens", json!("on")), ("raw_size", json!("half"))] {
        assert!(k.no("param_get", json!({"target": ma, "params": [id]})).contains(id), "{id} is offered");
        let why = k.no("param_set", json!({"target": ma, "values": {id: v}}));
        assert!(why.contains(id) && why.contains("does not apply"), "{id}: {why}");
    }
    // the project, for what follows it
    set("project", json!({"raw_exposure": -1}));
    assert_eq!((of(a).decode.raw.exposure, of(b).decode.raw.exposure), (100, -100));
    assert_eq!(of(b).color_space(), "linear-rec709");
    set("project", json!({"raw_space": "slog3"}));
    assert_eq!((of(a).color_space(), of(b).color_space()), ("nlog", "slog3-sgamut3cine"));
    let back: Project = serde_json::from_str(&serde_json::to_string(&*k.app.project()).unwrap()).unwrap();
    assert_eq!(back.media[&a].decode.raw, of(a).decode.raw);
    // and a photograph has no mosaic of ours
    let f = film("b-raw-photo", 1);
    assert!(f.k.no("param_set", json!({"target": f.media, "values": {"raw_demosaic": "fine"}})).contains("'raw_demosaic' does not apply"));
}
