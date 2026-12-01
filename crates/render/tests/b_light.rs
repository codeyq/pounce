//! Which light an untouched threshold is in: footage, graded or not, what is finished (adjustment and compound clips, what lies behind an effect that
//! paints), in timelines of SDR, PQ, HLG and of scene light.
mod common;
use common::*;
use pn_base::*;
use pn_color::{find_space, hlg_light};
use pn_model::*;
use pn_render::automatic::{At, Automatic, automatic, white};
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

const W: usize = 192;
const H: usize = 108;
const FOOTAGE: [&str; 5] = ["hlg", "pq", "slog3-sgamut3cine", "nlog", "rec709"];
const TIMELINES: [&str; 4] = ["rec709", "pq", "hlg", "acescg"];
const FX: u64 = 77;
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    Plain,
    /// A grade of one node that changes nothing.
    Graded,
    Bypass,
    /// The exposure of the media is a stop up.
    Exposed,
    /// The effect is a node of the grade.
    InNode,
    /// Behind a tint (of nothing), which paints.
    Behind,
    Compound,
    Adjustment,
}
use How::*;
const ALL: [How; 8] = [Plain, Graded, Bypass, Exposed, InNode, Behind, Compound, Adjustment];
/// Their pictures are finished before the effect sees them.
const FINISHED: [How; 3] = [Behind, Compound, Adjustment];

/// Discs of rising light on a dark ground, whatever the footage holds of them.
fn footage(id: &str) -> pn_media::FrameRef {
    let cs = find_space(id).unwrap().space;
    let top = if cs.scene_referred() || id == "pq" { cs.tf.decode(1.0).min(8.0) } else { 1.0 };
    frame_rgba(&Pic::from_fn(W, H, |_, _, i, j| {
        let (n, x) = (i / 32, i % 32 - 16);
        let light = if x * x + (j - 54) * (j - 54) < 36 { top * [0.15, 0.3, 0.5, 0.65, 0.8, 1.0][n as usize] } else { 0.02 };
        let v = cs.tf.encode(light) as f32;
        [v, v, v, 1.0]
    }))
}
struct Made {
    p: ProjectRef,
    q: SequenceRef,
    clip: Id,
    at: At,
}
fn made(media: &str, timeline: &str, peak: f32, how: How, fx: &[Effect]) -> Made {
    let mut s = Setup::space(W as u32, H as u32, media);
    s.p.color.output = timeline.into();
    s.p.color.peak_nits = peak;
    let mut fx: Vec<Effect> = fx.to_vec();
    let mut at = At::Effect(FX);
    let node = |kind, name: &str, params| Node { id: 5, kind, fx: name.into(), params, inputs: vec![0], ..Default::default() };
    match how {
        Graded => s.clip.grade = Some(Arc::new(Grade { output: 5, nodes: vec![Node { id: 5, ..Default::default() }], ..Default::default() })),
        Bypass => {
            let pipeline = ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() };
            s.clip.grade = Some(Arc::new(Grade { pipeline, ..Default::default() }))
        }
        Exposed => s.p.media.values_mut().for_each(|m| Arc::make_mut(m).exposure = 1.0),
        InNode => {
            if let Some(f) = fx.pop() {
                let n = node(NodeType::Fx, &f.kind, f.params.clone());
                s.clip.grade = Some(Arc::new(Grade { output: 5, nodes: vec![n], ..Default::default() }));
                at = At::Node(5)
            }
        }
        Behind => fx.insert(0, Effect { id: 76, ..effect("tint", json!({"amount": 0})) }),
        _ => {}
    }
    let (w, h, rate) = (s.w, s.h, s.rate);
    let seq = |p: &mut Project, tracks: Vec<Clip>| {
        let video = tracks.into_iter().map(|c| Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() })).collect();
        p.add_sequence(Sequence { width: w, height: h, rate, video, ..Default::default() })
    };
    let (clip, sid);
    match how {
        Compound => {
            let inner = seq(&mut s.p, vec![s.clip.clone()]);
            clip = s.p.new_id();
            let c = Clip { id: clip, kind: ClipKind::Compound, sequence: inner, dur: Time::SECOND * 10, fx, ..Default::default() };
            sid = seq(&mut s.p, vec![c])
        }
        Adjustment => {
            clip = s.p.new_id();
            let c = Clip { id: clip, kind: ClipKind::Adjustment, dur: Time::SECOND * 10, fx, ..Default::default() };
            sid = seq(&mut s.p, vec![s.clip.clone(), c])
        }
        _ => {
            clip = s.clip.id;
            sid = seq(&mut s.p, vec![Clip { fx, ..s.clip.clone() }])
        }
    }
    let p = Arc::new(s.p);
    let q = p.seq(sid).unwrap().clone();
    Made { p, q, clip, at }
}
impl Made {
    fn picture(&self, media: &str) -> Pic {
        let f = footage(media);
        render_at(&self.p, &self.q, Time::ZERO, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
    }
    fn number(&self, kind: &str, param: &str) -> Automatic {
        let d = schemas::video_fx(kind).unwrap().def(param).unwrap();
        automatic(&self.p, &self.q, self.clip, self.at, d, Time::ZERO).unwrap()
    }
}
fn peak(timeline: &str) -> f32 {
    if matches!(timeline, "pq" | "hlg") { 1000.0 } else { 100.0 }
}
fn glow(v: serde_json::Value) -> Effect {
    let mut f = effect("glow", v);
    f.id = FX;
    f
}

/// Light of footage is what its camera clips at, moved by the exposure of the media, in every timeline, graded or not; what is made for a display holds
/// nothing above white.
#[test]
fn light_of_footage_is_that_of_its_camera_in_every_timeline() {
    let mut wrong = vec![];
    for media in FOOTAGE {
        for timeline in TIMELINES {
            for how in [Plain, Graded, Bypass, Exposed, InNode] {
                let a = made(media, timeline, peak(timeline), how, &[glow(json!({}))]).number("glow", "threshold");
                let gain = if how == Exposed { 2.0 } else { 1.0 };
                let display = (peak(timeline) / 203.0).clamp(1.0, 8.0);
                // PQ that is not rendered is light of the timeline's display
                let coded = matches!(how, Plain | Exposed) && timeline != "rec709";
                let want = match media {
                    // what is bypassed is taken for a picture of the timeline's space
                    _ if how == Bypass && timeline == "rec709" => 1.0,
                    _ if how == Bypass && timeline == "pq" => display,
                    "hlg" => 3.75 * gain,
                    "slog3-sgamut3cine" => 12.0 * gain,
                    "nlog" => 12.5 * gain,
                    "pq" if coded => display,
                    "pq" => 4.9 * gain,
                    _ => 1.0,
                };
                if (a.headroom - want).abs() > 1e-3 || (a.value - 0.7 * white(want)).abs() > 1e-3 {
                    wrong.push(format!("{media} in {timeline}, {how:?}: {} instead of {want}", a.headroom))
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}
/// What is finished holds what the display of the timeline shows, whatever it was made from. In PQ that is the peak over reference white; HLG's own code
/// ends at the same light, told in the units of its signal.
#[test]
fn light_of_finished_pictures_is_that_of_the_timeline() {
    let mut wrong = vec![];
    let hlg = find_space("hlg").unwrap().space;
    for media in FOOTAGE {
        for how in FINISHED {
            for (timeline, peak) in [("rec709", 100.0), ("pq", 1000.0), ("pq", 600.0), ("hlg", 1000.0), ("hlg", 600.0)] {
                let a = made(media, timeline, peak, how, &[glow(json!({}))]).number("glow", "threshold");
                let want = match timeline {
                    "pq" => peak / 203.0,
                    "hlg" => 3.75,
                    _ => 1.0,
                };
                if (a.headroom - want).abs() > 1e-3 {
                    wrong.push(format!("{media} in {timeline} of {peak}, {how:?}: {} instead of {want}", a.headroom))
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
    // no HLG picture is brighter than its code can say, and bright is the same light on both displays
    assert!((hlg.tf.decode(1.0) - 3.75).abs() < 0.03, "{}", hlg.tf.decode(1.0));
    let luma = [0.2627, 0.678, 0.0593];
    let nits = hlg_light([white(3.75) as f64; 3], luma)[0];
    assert!((nits / (white(1000.0 / 203.0) as f64 * 203.0) - 1.0).abs() < 0.02, "{nits}");
}
/// The number that the panel shows is the one in use: typing it changes nothing.
#[test]
fn the_number_shown_is_the_number_in_use() {
    let mut wrong = vec![];
    for media in FOOTAGE {
        // (adjustment clips in scene light are told as pictures of a display and count as light of a scene: not asked here)
        for timeline in ["rec709", "pq", "hlg"] {
            for how in ALL {
                let auto = made(media, timeline, peak(timeline), how, &[glow(json!({}))]);
                let a = auto.number("glow", "threshold");
                let typed = made(media, timeline, peak(timeline), how, &[glow(json!({"threshold": a.value}))]);
                let d = max_diff(&auto.picture(media), &typed.picture(media));
                if d > 2e-3 {
                    wrong.push(format!("{media} in {timeline}, {how:?}: typing {} changes the picture by {d}", a.value))
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}
/// Whatever a picture is, it glows from about the same light of the display on in HLG as in PQ: discs of PQ footage, a nit at a time.
#[test]
fn a_finished_picture_glows_from_the_same_light_on_in_hlg_as_in_pq() {
    let pq = find_space("pq").unwrap().space;
    for how in FINISHED {
        let begins = |timeline: &str| -> f64 {
            let glows = |nits: f64| -> bool {
                let (on, off) = (pq.tf.encode(nits / 203.0) as f32, pq.tf.encode(0.02) as f32);
                let f = frame_rgba(&Pic::from_fn(W, H, |_, _, i, j| {
                    let v = if (i - 96).pow(2) + (j - 54).pow(2) < 144 { on } else { off };
                    [v, v, v, 1.0]
                }));
                let draw = |fx: &[Effect]| {
                    let m = made("pq", timeline, 1000.0, how, fx);
                    let f = f.clone();
                    render_at(&m.p, &m.q, Time::ZERO, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
                };
                let (a, b) = (draw(&[]), draw(&[glow(json!({"knee": 0, "intensity": 100, "radius": 200}))]));
                max_diff(&a.crop(70, 30, 11, 48), &b.crop(70, 30, 11, 48)) > 2e-3
            };
            let (mut lo, mut hi) = (60.0f64, 1000.0f64);
            assert!(glows(hi), "{how:?} in {timeline}: nothing glows");
            assert!(!glows(lo), "{how:?} in {timeline}: {lo} nits glow");
            for _ in 0..9 {
                let m = (lo * hi).sqrt();
                if glows(m) { hi = m } else { lo = m }
            }
            hi
        };
        let (a, b) = (begins("pq"), begins("hlg"));
        println!("GLOWS {how:?}: from {a:.0} nits on in PQ, from {b:.0} in HLG");
        assert!((b / a - 1.0).abs() < 0.12, "{how:?}: from {a:.0} nits on in PQ, from {b:.0} in HLG");
    }
}
/// Prints what every picture is, to compare two commits: `cargo test --test b_light hashes -- --ignored --nocapture`.
#[test]
#[ignore = "prints hashes of pictures, to compare two commits"]
fn hashes() {
    for media in FOOTAGE {
        for timeline in TIMELINES {
            for how in ALL {
                for (id, v) in [
                    ("glow", json!({})),
                    ("glow", json!({"threshold": 1.2})),
                    ("halation", json!({})),
                    ("light_rays", json!({})),
                    ("lens_blur", json!({"radius": 6})),
                    ("film_look", json!({"strength": 0, "grain": 0, "halation": 60})),
                    ("glow", json!({"scene_light": false})),
                ] {
                    let mut f = effect(id, v.clone());
                    f.id = FX;
                    let m = made(media, timeline, peak(timeline), how, &[f]);
                    let mut h = 0xcbf29ce484222325u64;
                    for b in m.picture(media).px.iter().flatten().flat_map(|x| x.to_bits().to_le_bytes()) {
                        h = (h ^ b as u64).wrapping_mul(0x100000001b3)
                    }
                    let d = schemas::video_fx(id).unwrap();
                    let p = d.def("threshold").or(d.def("halation_threshold")).unwrap().id;
                    let a = m.number(id, p);
                    println!("HASH {media} {timeline} {how:?} {id}{v} {h:016x} number {:08x} {:08x}", a.value.to_bits(), a.headroom.to_bits());
                }
            }
        }
    }
}
