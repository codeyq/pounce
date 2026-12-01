//! Animated GIF, PNG and WebP from import to picture: they are clips with a length, in any speed and direction; what was a still stays one.
mod common;
use common::*;
use pn_base::*;
use pn_media::{Animation, AnimationKind, AnimationSettings};
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::Path;

const W: u32 = 32;
const H: u32 = 18;
/// The grey of a picture: each has its own.
fn grey(k: usize) -> u8 {
    40 + k as u8 * 16
}
fn flat(k: usize) -> Vec<u8> {
    let g = grey(k);
    [g, g, g, 255].repeat((W * H) as usize)
}
fn made(p: &Path, format: AnimationKind, rate: FrameRate, n: usize) {
    let s = AnimationSettings {
        format,
        width: W,
        height: H,
        rate,
        plays: 0,
        alpha: false,
        colors: 256,
        dither: 2,
        quality: 1.0,
        replace: true,
        only: None,
    };
    let mut a = Animation::create(p, &s).unwrap();
    (0..n).for_each(|k| a.add(&flat(k)).unwrap());
    a.finish().unwrap();
}
/// Which picture a frame of the active timeline shows.
fn shown(k: &Kit, frame: i64) -> usize {
    let p = k.p();
    let s = p.active().unwrap().clone();
    let o = RenderOpts { exact: true, ..RenderOpts::new(s.width, s.height) };
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(frame), &o)).unwrap();
    let c = i.px[(H / 2 * W + W / 2) as usize];
    // the picture as a still in the same project: what its grey becomes in the output
    nearest(k, c)
}
fn nearest(k: &Kit, c: [f32; 4]) -> usize {
    let p = k.p();
    let of = |n: usize| {
        let id = p.sequences.values().find(|s| s.name == "Greys").unwrap().id;
        let s = p.seq(id).unwrap().clone();
        let o = RenderOpts { exact: true, ..RenderOpts::new(s.width, s.height) };
        pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(n as i64), &o)).unwrap().px[(H / 2 * W + W / 2) as usize][0]
    };
    let best = (0..12).min_by(|a, b| (of(*a) - c[0]).abs().total_cmp(&(of(*b) - c[0]).abs())).unwrap();
    assert!((of(best) - c[0]).abs() < 0.004 && (c[0] - c[1]).abs() < 0.004, "{c:?} is none of the pictures (nearest {best}: {})", of(best));
    best
}
/// A project with a timeline at 24 and one that shows the twelve greys one after the other, as stills.
fn kit(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "A", "rate": "24", "size": [W, H]}));
    let mut paths = vec![];
    for n in 0..12 {
        let v = grey(n) as f32 / 255.0;
        let p = k.dir.join(format!("grey-{}.png", (b'a' + n as u8) as char));
        let i = pn_media::Image { w: W, h: H, px: vec![[v, v, v, 1.0]; (W * H) as usize], color_space: "srgb".into() };
        pn_media::save_image(&p, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
        paths.push(p);
    }
    let r = k.ok("media_import", json!({"paths": paths}));
    let mut ids: Vec<(String, String)> =
        r["imported"].as_array().unwrap().iter().map(|x| (x["name"].as_str().unwrap().into(), x["id"].as_str().unwrap().into())).collect();
    ids.sort();
    assert_eq!(ids.len(), 12, "{r}");
    k.ok("timeline", json!({"op": "create", "name": "Greys", "rate": "24", "size": [W, H]}));
    for (_, id) in &ids {
        k.ok("place", json!({"source": {"media": id, "duration": "1f"}, "mode": "append"}));
    }
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "24", "size": [W, H]}));
    k
}
fn import(k: &Kit, p: &Path) -> String {
    let r = k.ok("media_import", json!({"paths": [p]}));
    r["imported"][0]["id"].as_str().unwrap_or_else(|| panic!("{r}")).to_string()
}
fn first(k: &Kit) -> Clip {
    (**k.p().active().unwrap().video[0].clips.last().unwrap()).clone()
}
#[test]
fn animations_are_clips() {
    let k = kit("animated");
    for (format, name) in
        [(AnimationKind::Gif, "a.gif"), (AnimationKind::Apng, "b.png"), (AnimationKind::Apng, "c.apng"), (AnimationKind::Webp, "d.webp")]
    {
        let p = k.dir.join(name);
        // half the rate of the timeline: every picture stands for two frames
        made(&p, format, FrameRate::new(12, 1), 12);
        let id = import(&k, &p);
        let m = k.ok("media_get", json!({"ids": [id], "fields": ["basic", "streams"]}));
        assert!(m["items"][0].to_string().contains("12"), "{m}");
        let item = k.p().media.values().find(|m| Path::new(&m.path).file_name().is_some_and(|f| f == name)).unwrap().clone();
        assert!(!item.info.is_still() && item.info.duration == Time::SECOND, "{name}: {:?}", item.info);
        // whole, as long as it is
        k.ok("place", json!({"source": {"media": id}, "mode": "append"}));
        let c = first(&k);
        assert_eq!((c.dur, c.kind), (Time::SECOND, ClipKind::Media), "{name}");
        let at = k.p().active().unwrap().rate.to_frame_round(c.start);
        let seen = |k: &Kit| (0..24).map(|f| shown(k, at + f)).collect::<Vec<_>>();
        assert_eq!(seen(&k), (0..24).map(|f| f / 2).collect::<Vec<_>>(), "{name}");
        let addr = format!("clip:{}", c.id);
        k.ok("speed", json!({"op": "set", "clips": [addr], "speed": 0.5, "ripple": true}));
        assert_eq!(
            (0..48).map(|f| shown(&k, at + f)).collect::<Vec<_>>(),
            (0..48).map(|f| f / 4).collect::<Vec<_>>(),
            "{name} at half speed"
        );
        k.ok("history", json!({"op": "undo"}));
        k.ok("speed", json!({"op": "set", "clips": [addr], "reverse": true}));
        assert_eq!(seen(&k), (0..24).map(|f| 11 - f / 2).collect::<Vec<_>>(), "{name} backwards");
        k.ok("history", json!({"op": "undo"}));
        // it ends: no longer than it is, and a part of it is a part
        k.ok("trim", json!({"op": "ripple", "clip": addr, "edge": "head", "delta": "6f"}));
        assert_eq!((0..18).map(|f| shown(&k, at + f)).collect::<Vec<_>>(), (6..24).map(|f| f / 2).collect::<Vec<_>>(), "{name} trimmed");
        k.ok("history", json!({"op": "undo"}));
    }
}
/// Pictures that stand for different times do so on the timeline.
#[test]
fn every_picture_stands_its_own_time() {
    use pn_image::{gif, palette};
    let k = kit("animated-times");
    let cs = [10u16, 50, 5, 100, 20];
    let mut g = gif::Encoder::new(vec![], W as u16, H as u16, false, gif::Options { colors: 256, dither: palette::Dither::None, plays: 0 })
        .unwrap();
    for (n, c) in cs.iter().enumerate() {
        g.add(&flat(n), *c).unwrap();
    }
    let p = k.dir.join("t.gif");
    std::fs::write(&p, g.finish().unwrap()).unwrap();
    let id = import(&k, &p);
    k.ok("place", json!({"source": {"media": id}, "mode": "append"}));
    let n = k.p().active().unwrap().rate.to_frame(first(&k).dur);
    // the picture of a frame is the one that is shown in its middle
    let want = |f: i64| {
        let t = (f as f64 + 0.5) / 24.0;
        let mut end = 0.0;
        cs.iter().position(|c| {
            end += *c as f64 / 100.0;
            t < end
        })
    };
    let got: Vec<usize> = (0..n).map(|f| shown(&k, f)).collect();
    for (f, g) in got.iter().enumerate() {
        // where a change falls between the start and the middle of a frame either is right
        let t = f as f64 / 24.0;
        let mut end = 0.0;
        let start = cs.iter().position(|c| {
            end += *c as f64 / 100.0;
            t < end - 1e-9
        });
        assert!(Some(*g) == want(f as i64) || Some(*g) == start, "frame {f}: {g}, {:?} or {start:?}: {got:?}", want(f as i64));
    }
    assert_eq!((got[0], *got.last().unwrap()), (0, 4));
}
/// A project of an earlier version knows a GIF as a still of any length: it stays what it is until the media are looked at again.
#[test]
fn what_was_a_still_stays_one() {
    let k = kit("animated-old");
    let p = k.dir.join("old.gif");
    made(&p, AnimationKind::Gif, FrameRate::new(12, 1), 6);
    let id = import(&k, &p);
    let n: Id = pn_commands::id_of(&Value::String(id.clone())).unwrap();
    k.app
        .engine
        .doc
        .edit("as it was", "", |p| {
            let m = p.media_mut(n)?;
            m.info.container = "image".into();
            m.info.duration = Time::SECOND * 86_400;
            (m.info.video[0].frames, m.info.video[0].duration) = (1, Time::SECOND * 86_400);
            Ok(())
        })
        .unwrap();
    k.ok("place", json!({"source": {"media": id, "duration": "48f"}, "mode": "append"}));
    assert_eq!([0, 7, 20, 47].map(|f| shown(&k, f)), [0; 4]);
}
