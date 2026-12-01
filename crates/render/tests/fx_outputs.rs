//! What an effect shows in SDR, PQ and HLG. Light is measured on the display, in Rec.709 primaries, 1 = diffuse white (203 nits in HDR; white of SDR). Clips
//! are log footage of five scenes, so every output shows the same scene through its own rendering.
//! - Effects that give every tone a new one (tint, invert, posterize, edge detect) show the same light in all outputs.
//! - Effects that move, average or dim the light of the scene (mosaic, scanlines, glitch) show the rendering of the same light in all outputs.
//! - What an effect does against the picture without it is printed.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

const W: usize = 480;
const H: usize = 270;
fn hash(i: i32, j: i32, k: i32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x8da6b343) ^ (j as u32).wrapping_mul(0xd8163841) ^ (k as u32).wrapping_mul(0xcb1ab31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1e995);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}
type Light = fn(f32, f32, i32, i32) -> [f32; 3];
fn snow(x: f32, y: f32, i: i32, j: i32) -> [f32; 3] {
    if y < 0.3 + 0.1 * (x * 9.0).sin().abs() {
        return [0.22, 0.33, 0.55];
    }
    let t = 0.85 + 0.3 * hash(i, j, 4);
    if (x * 23.0 + y * 31.0).sin() > 0.1 { [2.2 * t, 2.1 * t, 1.9 * t] } else { [0.3 * t, 0.36 * t, 0.5 * t] }
}
fn night(x: f32, y: f32, i: i32, _j: i32) -> [f32; 3] {
    let mut c = [0.02 + 0.02 * hash(i / 8, 3, 2), 0.02, 0.028];
    for k in 0..30 {
        let (lx, ly, r) = (1.75 * hash(k, 5, 301), 0.1 + 0.7 * hash(k, 6, 301), 0.008 + 0.014 * hash(k, 7, 301));
        if (x - lx).hypot(y - ly) < r {
            let i = 0.6 + 2.0 * hash(k, 8, 301);
            let col = [[1.0, 0.8, 0.5], [1.0, 0.35, 0.3], [0.35, 0.9, 1.0], [0.8, 0.5, 1.0]][(k % 4) as usize];
            c = std::array::from_fn(|n| col[n] * i)
        }
    }
    c
}
fn skin(x: f32, y: f32, i: i32, j: i32) -> [f32; 3] {
    let t = 0.8 + 0.5 * (1.0 - ((x - 0.9) / 0.4).powi(2) - ((y - 0.5) / 0.4).powi(2)).max(0.0) * 0.8 + 0.05 * hash(i, j, 9);
    let c = if y > 0.7 { [0.05, 0.055, 0.06] } else { [0.42, 0.30, 0.22] };
    std::array::from_fn(|k| c[k] * t)
}
fn sunset(x: f32, y: f32, i: i32, j: i32) -> [f32; 3] {
    let d = (x - 0.85).hypot(y - 0.35);
    if d < 0.02 {
        return [18.0, 14.0, 9.0];
    }
    if y < 0.55 {
        let s = 0.15 + 0.35 * (1.0 - y).powi(2);
        return [s * 1.5, s, s * 0.6];
    }
    let g = 0.05 + 0.06 * hash(i / 5, j / 2, 1);
    if (x - 0.85).abs() < 0.2 && hash(i / 2, j, 2) > 0.95 { [2.5, 2.1, 1.4] } else { [g * 1.2, g, g * 0.8] }
}
fn flat(x: f32, _y: f32, _i: i32, _j: i32) -> [f32; 3] {
    let c = [
        [0.18, 0.18, 0.18],
        [0.55, 0.12, 0.10],
        [0.08, 0.30, 0.10],
        [0.08, 0.12, 0.55],
        [0.6, 0.6, 0.12],
        [0.9, 0.9, 0.9],
        [0.03, 0.03, 0.03],
        [0.4, 0.28, 0.22],
    ];
    c[((x / 1.78 * 8.0) as usize).min(7)]
}
const SCENES: [(&str, Light); 5] = [("snow", snow), ("night", night), ("skin", skin), ("sunset", sunset), ("flat", flat)];
const OUTS: [&str; 3] = ["rec709", "pq", "hlg"];
const HDR: [&str; 2] = ["pq", "hlg"];
const LOG: &str = "slog3-sgamut3cine";

fn clip_of(f: &(dyn Fn(f32, f32, i32, i32) -> [f32; 3] + Sync), source: &str) -> pn_media::FrameRef {
    let cs = pn_color::find_space(source).unwrap().space;
    frame_rgba(&Pic::from_fn(W, H, |x, y, i, j| {
        let l = f(x, y, i, j).map(|v| cs.tf.encode(v as f64).min(1.0) as f32);
        [l[0], l[1], l[2], 1.0]
    }))
}
fn clip(f: Light) -> pn_media::FrameRef {
    clip_of(&f, LOG)
}
fn setup(source: &str, out: &str, fx: Vec<Effect>) -> Setup {
    let mut s = Setup::space(W as u32, H as u32, source);
    s.p.color.output = out.into();
    s.p.color.peak_nits = if out == "rec709" { 100.0 } else { 1000.0 };
    s.clip.fx = fx;
    s
}
fn shown(s: Setup, f: &pn_media::FrameRef) -> Pic {
    let (p, q) = s.build();
    let f = f.clone();
    render_at(&p, &q, Time::SECOND, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
}
/// Codes of an output -> light of the display relative to white, Rec.709 primaries.
fn decoded(out: &str, pic: &Pic) -> Pic {
    let cs = pn_color::find_space(out).unwrap().space;
    let to709 = cs.gamut.to(pn_color::Gamut::Rec709);
    Pic::from_fn(W, H, |_, _, x, y| {
        let c = pic.at(x as usize, y as usize);
        let l: [f64; 3] = std::array::from_fn(|k| cs.tf.decode(c[k] as f64));
        // nits of HLG's nominal display
        let v = if out == "hlg" { pn_color::hlg_light(l, cs.gamut.luma()).map(|x| x / 203.0) } else { l };
        let v = to709.apply(v);
        [v[0] as f32, v[1] as f32, v[2] as f32, 1.0]
    })
}
fn light(out: &str, f: &pn_media::FrameRef, fx: Option<Effect>) -> Pic {
    decoded(out, &shown(setup(LOG, out, fx.into_iter().collect()), f))
}
fn luma_of(p: &Pic) -> Vec<f32> {
    p.px.iter().map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]).collect()
}
fn at(v: &[f32], share: f32) -> f32 {
    let mut v = v.to_vec();
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * share) as usize]
}
/// Mean spread of the channels (0 grey, 1 pure) where there is light.
fn chroma_of(p: &Pic) -> f32 {
    let lit = p.px.iter().filter(|c| c[0].max(c[1]).max(c[2]) > 0.01);
    let (n, sum) = lit.fold((0.0f32, 0.0f32), |(n, s), c| {
        let (m, l) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]).max(0.0));
        (n + 1.0, s + (m - l) / m)
    });
    sum / n.max(1.0)
}
/// How picture `b` lies to picture `a`: stops of the same pixels (10th, 50th, 90th percentile), the ratio of the 99.9th percentiles of light and of chroma.
struct Change {
    stops: [f32; 3],
    high: f32,
    chroma: f32,
}
fn change(a: &Pic, b: &Pic, from: f32) -> Change {
    /// 0.4 nits of 203: below it there is black.
    const BLACK: f32 = 0.002;
    let (la, lb) = (luma_of(a), luma_of(b));
    let d: Vec<f32> =
        la.iter().zip(&lb).filter(|(x, _)| **x >= from).map(|(x, y)| ((y.max(0.0) + BLACK) / (x.max(0.0) + BLACK)).log2()).collect();
    let (ca, cb) = (chroma_of(a), chroma_of(b));
    // two greys are the same colour
    let chroma = if ca.max(cb) < 0.01 { 1.0 } else { cb / ca.max(1e-3) };
    Change { stops: [0.1, 0.5, 0.9].map(|s| at(&d, s)), high: at(&lb, 0.999) / at(&la, 0.999).max(1e-4), chroma }
}
impl std::fmt::Display for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:+.2} {:+.2} {:+.2} p99.9 x{:.2} chroma x{:.2}", self.stops[0], self.stops[1], self.stops[2], self.high, self.chroma)
    }
}
/// Limits: median, 10th and 90th percentile in stops; 99.9th percentile; chroma.
const MEDIAN: f32 = 0.15;
const ENDS: f32 = 0.3;
const SHARE: f32 = 0.10;
fn misses(c: &Change, high: bool, chroma: bool) -> bool {
    c.stops[1].abs() > MEDIAN
        || c.stops[0].abs().max(c.stops[2].abs()) > ENDS
        || high && (c.high - 1.0).abs() > SHARE
        || chroma && (c.chroma - 1.0).abs() > SHARE
}
/// They give every tone a new one: of the picture's own brightness little is left.
const TONES: [&str; 6] = ["tint", "invert", "posterize", "edge_detect", "split_tone", "threshold"];
/// They move, average or dim the light of the scene.
const MOVES: [&str; 3] = ["mosaic", "scanlines", "glitch"];

/// The light of the SDR result, its white at diffuse white, is what HDR shows: of every scene, in PQ and in HLG. Light above diffuse white is what SDR shows of
/// it, at most white.
#[test]
fn painted_tones_are_the_same_light_in_every_output() {
    let mut bad = vec![];
    for (name, scene) in SCENES {
        let f = clip(scene);
        for id in TONES {
            let sdr = light("rec709", &f, Some(effect(id, json!({}))));
            for o in HDR {
                let c = change(&sdr, &light(o, &f, Some(effect(id, json!({})))), 0.0);
                let miss = misses(&c, true, true);
                println!("SAME {name:7} {id:12} {o:4} {c}{}", if miss { "  <<<" } else { "" });
                if miss {
                    bad.push(format!("{name} {id} {o}: {c}"))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Every output shows its rendering of one and the same light: that of the effect on a log output (no rendering), rendered here by the formulas of pn-color.
#[test]
fn moved_light_is_rendered_by_every_output() {
    const SCENE: &str = "davinci-intermediate";
    let mut bad = vec![];
    let log = pn_color::find_space(SCENE).unwrap().space;
    let clips = pn_color::find_space(LOG).unwrap().space.tf.sensor_clip();
    for (name, scene) in SCENES {
        let f = clip(scene);
        for id in ["", "mosaic", "scanlines", "glitch"] {
            let fx = || (!id.is_empty()).then(|| effect(id, json!({})));
            // (a neutral grade, so that the effect works in the working space here too)
            let mut s = setup(LOG, SCENE, fx().into_iter().collect());
            s.clip.grade = Some(Arc::new(Grade { output: 5, nodes: vec![Node { id: 5, ..Default::default() }], ..Default::default() }));
            let moved = shown(s, &f);
            for o in OUTS {
                let out = pn_color::find_space(o).unwrap().space;
                let peak = if o == "rec709" { 100.0 } else { 1000.0 };
                let drt = pn_color::DrtParams::new(pn_color::Drt::Pounce, log.gamut, out, peak).clip(clips);
                let rendered = Pic::from_fn(W, H, |_, _, x, y| {
                    let c = moved.at(x as usize, y as usize);
                    let v = drt.apply([0, 1, 2].map(|k| log.tf.decode(c[k] as f64)));
                    [v[0] as f32, v[1] as f32, v[2] as f32, 1.0]
                });
                let c = change(&decoded(o, &rendered), &light(o, &f, fx()), 0.0);
                let miss = misses(&c, true, true);
                println!("REND {name:7} {id:12} {o:6} {c}{}", if miss { "  <<<" } else { "" });
                if miss {
                    bad.push(format!("{name} {id} {o}: {c}"))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// PQ and HLG show the same light. Information: what every effect does against the picture without it, in each output.
#[test]
fn both_hdr_outputs_show_the_same() {
    let mut bad = vec![];
    for (name, scene) in SCENES {
        let f = clip(scene);
        for id in TONES.into_iter().chain(MOVES).chain(["old_film"]) {
            let pics = OUTS.map(|o| light(o, &f, Some(effect(id, json!({})))));
            for (o, p) in OUTS.iter().zip(&pics) {
                println!("DOES {name:7} {id:12} {o:6} {}", change(&light(o, &f, None), p, 0.02));
            }
            let c = change(&pics[1], &pics[2], 0.0);
            if c.stops.iter().any(|s| s.abs() > 0.06) || (c.high - 1.0).abs() > 0.06 || (c.chroma - 1.0).abs() > 0.06 {
                bad.push(format!("{name} {id}: {c}"))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Highlights of HDR keep their light under old film, grain, glitch and shake. (Scratches and dust are white: on low key pictures they are the brightest thing
/// there is, and the few that are there are the 99.9th percentile.) SDR is as it was (see `sdr_pictures`).
#[test]
fn highlights_keep_their_light() {
    let mut bad = vec![];
    for (name, scene) in [("snow", snow as Light), ("night", night), ("sunset", sunset)] {
        let f = clip(scene);
        for o in OUTS {
            let base = at(&luma_of(&light(o, &f, None)), 0.999);
            for (id, least, most) in [("old_film", 0.9, 1.1), ("film_grain", 0.9, 1.12), ("glitch", 0.0, 1.05), ("camera_shake", 0.9, 1.15)]
            {
                let r = at(&luma_of(&light(o, &f, Some(effect(id, json!({}))))), 0.999) / base;
                let miss = o != "rec709" && !(least..=most).contains(&r);
                println!("HIGH {name:7} {o:6} {id:12} x{r:.3}{}", if miss { "  <<<" } else { "" });
                if miss {
                    bad.push(format!("{name} {o} {id}: x{r:.3}"))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// However the effect comes to the picture: on the clip, on an adjustment clip above it, on a compound clip of it, after other effects; footage of a camera, of
/// SDR and of HDR.
#[test]
fn every_way_to_paint_is_the_same_light() {
    let arranged = |way: &str, source: &str, out: &str, fx: &[Effect]| {
        let on = |w: &str| if w == way { fx.to_vec() } else { vec![] };
        let mut s = setup(source, out, on("clip"));
        let long = s.clip.dur;
        let id = s.p.new_id();
        let layer = |kind, fx| Clip { id, kind, media: 0, dur: long, fx, ..Default::default() };
        let track = |p: &mut Project, c: Clip| Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() });
        let mut video = vec![track(&mut s.p, s.clip.clone())];
        let seq = |video: Vec<Arc<Track>>| Sequence { width: W as u32, height: H as u32, rate: s.rate, video, ..Default::default() };
        match way {
            "adjustment" => video.push(track(&mut s.p, layer(ClipKind::Adjustment, on(way)))),
            "compound" => {
                let sequence = s.p.add_sequence(seq(video));
                video = vec![track(&mut s.p, Clip { sequence, ..layer(ClipKind::Compound, on(way)) })]
            }
            _ => {}
        }
        let id = s.p.add_sequence(seq(video));
        let p = Arc::new(s.p);
        let q = p.seq(id).unwrap().clone();
        (p, q)
    };
    let plain = |id: &str| effect(id, json!({}));
    let stacks: [(&str, Vec<Effect>); 9] = [
        ("tint", vec![plain("tint")]),
        ("invert", vec![plain("invert")]),
        ("posterize", vec![plain("posterize")]),
        ("edges", vec![plain("edge_detect")]),
        ("neon", vec![effect("edge_detect", json!({"style": "neon"}))]),
        ("tint, invert", vec![plain("tint"), plain("invert")]),
        ("vignette, posterize", vec![plain("vignette"), plain("posterize")]),
        ("border, invert", vec![plain("border"), plain("invert")]),
        ("half a tint, invert", vec![effect("tint", json!({"amount": 50})), plain("invert")]),
    ];
    let mut bad = vec![];
    for (name, scene) in [("snow", snow as Light), ("night", night)] {
        for source in [LOG, "rec709", "hlg", "pq"] {
            let f = clip_of(&scene, source);
            for way in ["clip", "adjustment", "compound"] {
                for (what, fx) in &stacks {
                    let [sdr, pq] = ["rec709", "pq"].map(|o| {
                        let (p, q) = arranged(way, source, o, fx);
                        let f = f.clone();
                        decoded(o, &render_at(&p, &q, Time::SECOND, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone())))
                    });
                    let c = change(&sdr, &pq, 0.0);
                    let miss = misses(&c, true, true);
                    println!("WAYS {name:5} {source:17} {way:10} {what:20} {c}{}", if miss { "  <<<" } else { "" });
                    if miss {
                        bad.push(format!("{name} {source} {way} {what}: {c}"))
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// An effect in part fades from the HDR picture: no step where it begins.
#[test]
fn painting_in_part_begins_at_the_picture() {
    let f = clip(snow);
    for o in HDR {
        let plain = light(o, &f, None);
        for (id, param) in [("tint", "amount"), ("tint", "mix"), ("invert", "mix"), ("posterize", "mix")] {
            let at = |v: f32| light(o, &f, Some(effect(id, json!({param: v}))));
            let one = change(&plain, &at(1.0), 0.02);
            assert!(one.stops.iter().all(|s| s.abs() < 0.12), "{o} {id} {param} 1 %: {one}");
            // and ends at the whole effect
            let (most, whole) = (change(&plain, &at(99.9), 0.02), change(&plain, &at(100.0), 0.02));
            (0..3).for_each(|k| assert!((most.stops[k] - whole.stops[k]).abs() < 0.12, "{o} {id} {param}: {most}, whole {whole}"));
        }
    }
}
/// Pictures of SDR timelines by every effect, as numbers: printed, to be compared with those of another build.
#[test]
#[ignore = "prints hashes for a comparison of two builds"]
fn sdr_pictures() {
    for (source, bypass) in [(LOG, false), ("rec709", false), ("hlg", false), ("hlg", true), ("pq", false)] {
        let f = clip_of(&snow, source);
        let of = |fx: Vec<Effect>| {
            let mut s = setup(source, "rec709", fx);
            if bypass {
                s.p.media_mut(s.clip.media).unwrap().pipeline.mode = pn_model::PipelineMode::Bypass
            }
            shown(s, &f).px.iter().flatten().fold(0xcbf29ce484222325u64, |h, v| (h ^ v.to_bits() as u64).wrapping_mul(0x100000001b3))
        };
        println!("HASH {source} {bypass} - {:016x}", of(vec![]));
        for s in pn_model::schemas::VIDEO_FX {
            println!("HASH {source} {bypass} {} {:016x}", s.id, of(vec![effect(s.id, json!({}))]));
        }
    }
}
