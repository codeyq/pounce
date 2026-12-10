//! CinemaDNG (fmt-cinemadng): films of a sensor whose light is known, uncompressed and of lossless JPEG: the chart comes out within ΔE 2 through import, timeline
//! and renderer; the RAW settings of project, medium and clip; what is kept for playback.
#![allow(dead_code)]
mod common;
#[path = "../../media/tests/common/cdng.rs"]
mod cdng;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
use cdng::{Form, PLAIN};
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::Path;

const W: u32 = 512;
const H: u32 = 320;
struct Film { k: Kit, media: String, clips: Vec<String> }
fn film(name: &str, form: &Form, n: usize) -> Film {
    film_of(name, form, n, 10)
}
fn film_of(name: &str, form: &Form, n: usize, frames: u32) -> Film {
    let k = empty(name);
    let first = cdng::film(&k.dir.join("A001_C001"), "A001_C001", form, W, H, frames, |_, x, y| dng::chart(x, y, W, H));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "24", "size": [W, H]}));
    let r = k.ok("media_import", json!({"paths": [first.parent().unwrap()]}));
    let list = r["imported"].as_array().unwrap();
    assert_eq!(list.len(), 1, "one film: {r}");
    let media = list[0]["id"].as_str().unwrap().to_string();
    let clips = (0..n).map(|_| k.ok("place", json!({"source": {"media": media, "duration": "10f"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    Film { k, media, clips }
}
fn lab(v: [f64; 3]) -> [f64; 3] {
    let xyz = pn_color::Gamut::Rec2020.to_xyz().apply(v);
    let white = pn_color::Gamut::Rec2020.to_xyz().apply([1.0; 3]);
    let f = |i: usize| {
        let t: f64 = xyz[i] / white[i];
        if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 }
    };
    [116.0 * f(1) - 16.0, 500.0 * (f(0) - f(1)), 200.0 * (f(1) - f(2))]
}
impl Film {
    /// Linear Rec.2020 in the middle of every patch, as the renderer has the clip before any grade.
    fn light(&self, clip: usize) -> Vec<[f64; 3]> {
        let p = self.k.app.project();
        let id: Id = self.clips[clip].strip_prefix("clip:").unwrap().parse().unwrap();
        let c = p.active().unwrap().clip(id).unwrap().clone();
        let m = p.read_by(&c).unwrap();
        let q = self.k.app.engine.active().unwrap();
        let t = c.start + Time::from_secs(0.2);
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
    #[track_caller]
    fn exact(&self, clip: usize, name: &str) -> f64 {
        let to = pn_color::Gamut::Rec709.to(pn_color::Gamut::Rec2020);
        let mut worst = 0.0f64;
        for (k, g) in self.light(clip).iter().enumerate() {
            let want = to.apply(dng::CHART[k]);
            let (a, b) = (lab(*g), lab(want));
            let d = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
            assert!(d < 2.0, "{name}, patch {k}: {g:?} instead of {want:?}, ΔE {d:.2}");
            worst = worst.max(d);
        }
        worst
    }
    #[track_caller]
    fn stops(&self, clip: usize, want: f64) {
        let l = self.light(clip);
        let to = pn_color::Gamut::Rec709.to(pn_color::Gamut::Rec2020);
        for k in [0usize, 2, 3, 4, 7] {
            let w = to.apply(dng::CHART[k]);
            let got = (l[k][1] / w[1]).log2();
            assert!((got - want).abs() < 0.06, "clip {clip}, patch {k}: {got:.3} stops instead of {want}");
        }
    }
    fn set(&self, target: &str, v: Value) {
        drop(self.k.ok("param_set", json!({"target": target, "values": v})))
    }
}
/// The chart, in every way that a sensor is written.
#[test]
fn the_chart_is_within_two() {
    let mut told = vec![];
    for (name, f) in [
        ("16", PLAIN),
        ("10", Form { bits: 10, black: [32; 4], ..PLAIN }),
        ("12", Form { bits: 12, black: [128; 4], strip: 64, ..PLAIN }),
        ("14-big", Form { bits: 14, big: true, black: [300, 310, 320, 330], ..PLAIN }),
        ("12-lossless", Form { bits: 12, black: [128; 4], jpeg: 1, ..PLAIN }),
        ("12-lossless-tiles", Form { bits: 12, black: [128; 4], jpeg: 1, shape: 1, tile: Some((256, 160)), ..PLAIN }),
        ("14-lossless-rows", Form { bits: 14, jpeg: 6, shape: 2, ..PLAIN }),
        ("12-curve", Form { bits: 12, black: [256; 4], curve: true, jpeg: 1, shape: 1, ..PLAIN }),
        ("grbg-forward", Form { pattern: [1, 0, 2, 1], forward: true, ..PLAIN }),
        ("bggr-two-mask", Form { pattern: [2, 1, 1, 0], two: true, mask: [16, 8, 4, 2], ..PLAIN }),
    ] {
        let x = film(&format!("b-cdng-{name}"), &f, 1);
        told.push(format!("{name}: {:.2}", x.exact(0, name)));
    }
    println!("ΔE at most: {}", told.join(", "));
}
/// The files are what another reader takes them for: one frame alone is a photograph, which the system develops.
#[test]
fn another_reader_says_the_same() {
    for (name, f) in [
        ("12", Form { bits: 12, black: [128; 4], strip: 64, ..PLAIN }),
        ("14-big", Form { bits: 14, big: true, ..PLAIN }),
        ("12-lossless", Form { bits: 12, black: [128; 4], jpeg: 1, ..PLAIN }),
        ("12-lossless-tiles", Form { bits: 12, black: [128; 4], jpeg: 1, shape: 1, tile: Some((256, 160)), ..PLAIN }),
        ("14-lossless-6", Form { bits: 14, jpeg: 6, ..PLAIN }),
        ("16-lossless-4", Form { bits: 16, jpeg: 4, ..PLAIN }),
        ("forward-two", Form { forward: true, two: true, ..PLAIN }),
    ] {
        let x = film_of(&format!("b-cdng-alone-{name}"), &f, 1, 1);
        x.set(&x.media, json!({"raw_noise": 0, "raw_sharpness": 0}));
        assert!(x.k.p().media.values().all(|m| m.is_raw_photo()));
        x.exact(0, name);
    }
}
/// What the film says of itself, and that its frames are numbered, timed and found.
#[test]
fn a_film_is_one_item() {
    let x = film("b-cdng-item", &Form { bits: 12, jpeg: 1, black: [128; 4], rate: (24000, 1001), ..PLAIN }, 1);
    let g = x.k.ok("media_get", json!({"ids": [x.media], "fields": ["streams", "meta"]}));
    let m = x.k.p().media.values().next().unwrap().clone();
    let v = &m.info.video[0];
    assert_eq!((v.codec.as_str(), v.width, v.height, v.frames, v.rate, v.bit_depth, v.raw), ("cinemadng", W, H, 10, FrameRate::new(24000, 1001), 12, true), "{g}");
    assert_eq!((m.info.start_tc, m.info.drop_frame), (Some(10 * 3600 * 24), false), "{g}");
    assert_eq!((m.info.meta["reel"].as_str(), m.info.meta["iso"].as_str(), m.info.meta["raw.compression"].as_str()), ("A001", "800", "lossless"));
    assert!(m.is_raw_movie() && !m.info.is_still());
    // it has small pictures, bright where the chart is
    let (w, h, px) = pn_media::thumbnail_as(Path::new(&m.path), 0, Time::ZERO, 160, 100, true, &m.source()).unwrap();
    let at = |k: u32| px[(((k / 4 * 2 + 1) * h / 4 * w + (k % 4 * 2 + 1) * w / 8) * 4) as usize..][..3].iter().map(|v| *v as u32).sum::<u32>();
    assert!((w, h) == (160, 100) && at(1) > at(7) && at(7) > at(0) && at(0) > at(6), "{:?}", (0..8).map(at).collect::<Vec<_>>());
    let (p, item) = (x.k.p(), x.k.p().media.values().next().unwrap().clone());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let tex = loop {
        let t = x.k.app.engine.thumbs.media(&p, &item, None, Time::ZERO, 72, pn_engine::thumbs::Prio::Pointer);
        let s = x.k.app.engine.thumbs.stats();
        if let Some(t) = t.filter(|_| s.waiting + s.running == 0) {
            break t;
        }
        assert!(std::time::Instant::now() < until, "no small picture");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let i = pn_render::output::read_image(&pn_gpu::gpu().background, &tex, "srgb").unwrap();
    let at = |k: u32| i.px[((k / 4 * 2 + 1) * i.h / 4 * i.w + (k % 4 * 2 + 1) * i.w / 8) as usize][1];
    assert!(at(1) > at(7) && at(7) > at(0) && at(0) > at(6), "{:?}", (0..8).map(at).collect::<Vec<_>>());
    // one that is gone, and one that is hurt: the neighbour stands in, and it is told
    let dir = x.k.dir.join("A001_C001");
    let d = std::fs::read(dir.join("A001_C001_000004.dng")).unwrap();
    std::fs::write(dir.join("A001_C001_000004.dng"), &d[..d.len() / 2]).unwrap();
    let s = pn_media::open_video(Path::new(&m.path), 0, pn_media::OpenOptions { decode: m.source(), ..Default::default() }).unwrap();
    let f = s.get(4).unwrap();
    assert!(f.concealed && s.damage().iter().any(|b| b.from == 4), "{:?}", s.damage());
    let f = s.get(5).unwrap();
    assert!(!f.concealed && matches!(f.layout, pn_media::Layout::Bayer { pattern: 0 }));
    // what was read is kept: it is there without the file
    std::fs::remove_file(dir.join("A001_C001_000005.dng")).unwrap();
    assert!(s.try_get(5).is_some());
}
/// The RAW settings, per project, medium and clip.
#[test]
fn raw_settings() {
    let x = film("b-cdng-settings", &Form { bits: 14, jpeg: 1, ..PLAIN }, 3);
    (0..3).for_each(|k| x.stops(k, 0.0));
    x.set("project", json!({"raw_exposure": -1}));
    x.stops(0, -1.0);
    x.set(&x.media, json!({"raw_exposure": 0.5}));
    x.set(&x.clips[1], json!({"raw_exposure": 1, "raw_demosaic": "fast"}));
    (x.stops(0, 0.5), x.stops(1, 1.0), x.stops(2, 0.5));
    // as if it had been shot with twice the sensitivity
    x.set(&x.clips[2], json!({"raw_exposure": 0, "raw_iso": 1600}));
    x.stops(2, 1.0);
    x.set(&x.clips[2], json!({"raw_exposure": null, "raw_iso": null}));
    x.set(&x.media, json!({"raw_exposure": null}));
    x.set("project", json!({"raw_exposure": 0}));
    // a warmer light is taken out: the picture becomes bluer
    let before = x.light(0)[0];
    x.set(&x.clips[0], json!({"raw_temperature": 4000}));
    let after = x.light(0)[0];
    assert!(after[2] / after[0] > before[2] / before[0] * 1.2, "{before:?} {after:?}");
    x.set(&x.clips[0], json!({"raw_temperature": null, "raw_tint": null}));
    // every space that it can be developed into holds the same light
    for s in ["nlog", "slog3", "acescct", "linear", "intermediate"] {
        x.set(&x.clips[0], json!({"raw_space": s}));
        x.exact(0, s);
    }
    x.set(&x.clips[0], json!({"raw_space": "slog3", "raw_gamut": "p3_d65"}));
    x.exact(0, "slog3 in P3");
    // what only photographs have
    for (id, v) in [("raw_noise", json!(50)), ("raw_sharpness", json!(50)), ("raw_lens", json!("on")), ("raw_size", json!("half"))] {
        let why = x.k.no("param_set", json!({"target": x.media, "values": {id: v}}));
        assert!(why.contains(id) && why.contains("does not apply"), "{id}: {why}");
    }
}
/// Pictures of it are kept for playback, and found there.
#[test]
fn playback_is_kept() {
    let x = film("b-cdng-cache", &Form { bits: 12, jpeg: 1, black: [128; 4], ..PLAIN }, 1);
    std::fs::create_dir_all(x.k.dir.join("kept")).unwrap();
    // (settings of this test alone: what is set by the command is kept, for whoever comes next)
    let kept = x.k.dir.join("kept");
    x.k.app.engine.cache.pretend(|s| {
        s.mode = pn_engine::cache::Mode::Manual;
        s.scale = pn_engine::cache::settings::Scale::Full;
        s.folder = kept.to_string_lossy().into_owned();
    });
    let o = x.k.ok("cache", json!({"op": "render", "from": "0f", "to": "10f", "timeout": 25}));
    // (one may have been kept when it was shown)
    assert!(o["rendered"].as_i64().unwrap() + o["were_there"].as_i64().unwrap() == 10 && o["failed"] == 0 && o["left"] == 0, "{o}");
    // they are what would be shown, and are there a second time
    let v = x.k.ok("cache", json!({"op": "verify", "from": "0f", "to": "10f", "samples": 10}));
    assert_eq!((v["compared"].as_i64(), v["equal"].as_i64()), (Some(10), Some(10)), "{v}");
    assert_eq!(x.k.ok("cache", json!({"op": "render", "from": "0f", "to": "10f", "timeout": 25}))["were_there"], 10);
    // a setting of the development makes them anew
    x.set(&x.clips[0], json!({"raw_exposure": 1}));
    assert_eq!(x.k.ok("cache", json!({"op": "render", "from": "0f", "to": "10f", "timeout": 25}))["rendered"], 10);
    // half of the detail while it plays, as with other mosaics
    assert_eq!(x.k.ok("playback", json!({"op": "get"}))["media_that_can"], 1);
}
