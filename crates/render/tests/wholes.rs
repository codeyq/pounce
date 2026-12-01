//! V-6, N1 and N3: a compound clip looks like what it was made of, to a level of 8 bits, and so does what comes out of it again. Random timelines:
//! hidden and solo tracks, blend modes, adjustments, titles, subtitles, effects, fades and transitions. What cannot be kept is refused with its reason.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

const R: FrameRate = FrameRate::new(25, 1);
const LEN: i64 = 60;
const W: u32 = 128;
const H: u32 = 72;
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct Gen(u64);
impl Gen {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let x = self.0;
        ((x ^ (x >> 29)).wrapping_mul(0xBF58476D1CE4E5B9) >> 20) as f64 / (1u64 << 44) as f64
    }
    fn n(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n.max(1) - 1)
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn of<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.n(v.len())]
    }
}
/// A picture of its own for every frame of every media.
#[derive(Default)]
struct Film(Mutex<HashMap<(String, i64), FrameRef>>);
impl Frames for Film {
    fn frame(&self, n: &Need) -> Option<FrameRef> {
        let i = R.to_frame(n.t).max(0) + n.step as i64;
        let mut g = self.0.lock().unwrap();
        Some(g.entry((n.path.clone(), i)).or_insert_with(|| {
            let k = n.path.len() as f32 * 0.7 + i as f32 * 0.11;
            let px = move |x: f32, y: f32| [0.5 + 0.45 * (x * 3.0 + k).sin(), 0.5 + 0.4 * (y * 5.0 - k * 1.7).sin(), 0.5 + 0.45 * ((x + y) * 2.0 + k * 0.6).cos()];
            if n.path.contains("alpha") {
                let p = Pic::from_fn(W as usize, H as usize, |x, y, _, _| { let c = px(x, y); let a = smooth(0.45, 0.2, ((x - 0.8).powi(2) + (y - 0.5).powi(2)).sqrt()); [c[0], c[1], c[2], a] });
                frame_rgba_at(&p, i, R.from_frame(i))
            } else {
                frame_idx(&Pic::from_fn(W as usize, H as usize, |x, y, _, _| { let c = px(x, y); [c[0], c[1], c[2], 1.0] }), i)
            }
        }).clone())
    }
}
fn timeline(seed: u64) -> (Project, Id) {
    let mut g = Gen(seed * 7919 + 13);
    let mut p = Project::default();
    let media: Vec<Id> = ["/plain", "/plain2", "/alpha1"].iter().map(|n| {
        let v = VideoStream { width: W, height: H, coded_w: W, coded_h: H, par: 1.0, rate: R, frames: 130, duration: f(130), bit_depth: 10, chroma: 444, alpha: n.contains("alpha"), ..Default::default() };
        let info = MediaInfo { video: vec![v], duration: f(130), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
        p.add_media(MediaItem { name: n.to_string(), path: n.to_string(), info, ..Default::default() })
    }).collect();
    let tracks = 1 + g.n(4);
    let simple = g.chance(0.4);
    let mut video = vec![];
    for t in 0..tracks {
        let mut clips: Vec<Clip> = vec![];
        let mut at = if g.chance(0.5) { 0 } else { g.n(10) as i64 };
        while at < LEN - 4 {
            let len = (6 + g.n(26) as i64).min(LEN - at);
            let mut c = Clip { id: p.new_id(), start: f(at), dur: f(len), ..Default::default() };
            let kind = if t == 0 || simple { g.n(6) } else { g.n(12) };
            match kind {
                0..=5 => {
                    c.media = media[if t == 0 { g.n(2) } else { g.n(3) }];
                    c.src_in = f(if g.chance(0.15) { 0 } else { 5 + g.n(60) as i64 })
                }
                6 | 7 => {
                    c.kind = ClipKind::Title;
                    c.gen_params.set_text("text", "Wholes");
                    let s = schemas::title();
                    c.gen_params.set_f(s, "size", 260.0).unwrap();
                    if g.chance(0.4) {
                        c.gen_params.set_f(s, "anim_in", g.n(4) as f32).unwrap()
                    }
                }
                8 | 9 => {
                    c.kind = ClipKind::Generator;
                    c.generator = g.of(&["solid", "noise", "timecode", "countdown", "gradient"]).into()
                }
                _ => {
                    c.kind = ClipKind::Adjustment;
                    let mut n = Node { id: p.new_id(), ..Default::default() };
                    n.params.set_f(schemas::node(), "exposure", -0.8).unwrap();
                    c.grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }))
                }
            }
            let s = clip_video();
            let mut set = |c: &mut Clip, k: &str, v: serde_json::Value| c.video.set_json(s, k, &v, None).unwrap();
            if t > 0 && g.chance(0.5) {
                set(&mut c, "zoom", json!([0.3 + g.unit() * 0.7, 0.3 + g.unit() * 0.7]));
                set(&mut c, "position", json!([g.unit() * 60.0 - 30.0, g.unit() * 30.0 - 15.0]))
            }
            if g.chance(if t == 0 { 0.1 } else { 0.35 }) {
                set(&mut c, "opacity", json!(30.0 + g.unit() * 70.0))
            }
            if !simple && g.chance(0.12) {
                set(&mut c, "blend", json!(g.of(&["add", "multiply", "screen", "overlay", "difference"])))
            }
            if g.chance(0.15) {
                c.fx.push(Effect::new(p.new_id(), g.of(&["gaussian_blur", "film_grain", "vignette", "noise_reduction"])))
            }
            if g.chance(0.12) {
                c.fade_in = f(1 + g.n(4) as i64)
            }
            if g.chance(0.12) {
                c.fade_out = f((1 + g.n(4) as i64).min(len - 1 - R.to_frame(c.fade_in)).max(0))
            }
            c.enabled = !g.chance(0.06);
            let kind = g.of(&["cross_dissolve", "dip_to_color", "wipe", "push", "cross_dissolve", "glitch", "film_burn"]);
            let tr = Transition { kind: kind.into(), dur: f((2 + g.n(6) as i64).min(len / 3).max(2)), align: g.of(&[0.0, 0.5, 1.0]), off: g.chance(0.1), ..Default::default() };
            if g.chance(0.35) {
                let room = clips.last().filter(|p| p.end() == c.start).map_or(Time::MAX, |p| p.dur.mul_f64(0.3));
                c.head = Some(tr.clone()).filter(|h| h.dur <= room)
            }
            if g.chance(0.2) {
                c.tail = Some(tr)
            }
            clips.push(c);
            at += len + if g.chance(0.6) { 0 } else { g.n(12) as i64 };
        }
        video.push(Arc::new(Track { id: p.new_id(), name: format!("V{}", t + 1), clips: clips.into_iter().map(Arc::new).collect(), muted: g.chance(0.12), solo: g.chance(0.08), ..Default::default() }));
    }
    let s = p.add_sequence(Sequence { width: W, height: H, rate: R, video, ..Default::default() });
    if g.chance(0.4) {
        for k in 0..1 + g.n(2) {
            let (a, n) = (g.n(30) as i64, 8 + g.n(20) as i64);
            let id = p.new_id();
            p.seq_mut(s).unwrap().subs.push(Arc::new(Track { id, kind: TrackKind::Subtitle, muted: g.chance(0.15), ..Default::default() }));
            add_subtitle(&mut p, s, Some(id), f(a), f(n), ["One line", "Another"][k]).unwrap();
            let q = p.seq_mut(s).unwrap();
            let t = q.subs.iter_mut().find(|t| t.id == id).unwrap();
            Arc::make_mut(t).style.set_f(schemas::title(), "size", 200.0 + k as f32 * 60.0).unwrap();
        }
    }
    if g.chance(0.15) {
        let mut n = Node { id: p.new_id(), ..Default::default() };
        n.params.set_f(schemas::node(), "exposure", 0.5).unwrap();
        p.seq_mut(s).unwrap().grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
    }
    (p, s)
}
use schemas::clip_video;
fn selection(g: &mut Gen, s: &Sequence) -> (&'static str, Vec<Id>) {
    let all = |s: &Sequence| s.tracks().flat_map(|t| &t.clips).map(|c| c.id).collect::<Vec<_>>();
    let (what, v): (_, Vec<Id>) = match g.n(5) {
        0 => ("all", all(s)),
        1 => ("some tracks", s.tracks().filter(|_| g.chance(0.6)).flat_map(|t| &t.clips).map(|c| c.id).collect()),
        2 => {
            let (a, b) = (f(g.n(30) as i64), f(30 + g.n(30) as i64));
            ("a range", s.tracks().flat_map(|t| &t.clips).filter(|c| c.start < b && c.end() > a).map(|c| c.id).collect())
        }
        3 => {
            let t = &s.video[g.n(s.video.len())];
            ("part of a track", t.clips.iter().filter(|_| g.chance(0.5)).map(|c| c.id).collect())
        }
        _ => ("here and there", s.tracks().flat_map(|t| &t.clips).filter(|_| g.chance(0.4)).map(|c| c.id).collect()),
    };
    if v.is_empty() { ("all", all(s)) } else { (what, v) }
}
fn shots(p: &Project, s: Id, at: &[i64], film: &Film) -> Vec<Pic> {
    let p = Arc::new(p.clone());
    let q = p.seq(s).unwrap().clone();
    pn_gpu::autorelease(|| at.iter().map(|n| render_plan(&Plan::build(&p, &q, f(*n), &opts(W, H)), film)).collect())
}
/// Largest difference in levels of 8 bits, and where.
fn difference(at: &[i64], a: &[Pic], b: &[Pic]) -> (f32, i64) {
    let clip = |p: &Pic| Pic { px: p.px.iter().map(|v| v.map(|x| x.clamp(0.0, 1.0))).collect(), ..p.clone() };
    at.iter().zip(a.iter().zip(b)).map(|(n, (a, b))| (max_diff(&clip(a), &clip(b)) * 255.0, *n)).fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m })
}
fn show(was: &Project, now: &Project, s: Id, inner: Id) {
    if std::env::var_os("SHOW").is_none() {
        return;
    }
    let fr = |t: Time| R.to_frame(t);
    for (n, q) in [("before", was.seq(s).unwrap()), ("after", now.seq(s).unwrap()), ("inside", now.seq(inner).unwrap())] {
        for t in q.tracks() {
            println!("{n} {} m{} s{}", q.track_label(t.id), t.muted as u8, t.solo as u8);
            for c in &t.clips {
                let tr = |t: &Option<Transition>| t.as_ref().map(|h| (h.kind.clone(), fr(h.dur), h.align, h.off));
                println!("    {}{} {:?} {} {}-{} @{} {:?} {:?} {} {} {:?} {:?}", c.id, if c.enabled { "" } else { " off" }, c.kind, c.generator, fr(c.start), fr(c.end()), fr(c.src_in), tr(&c.head), tr(&c.tail), fr(c.fade_in), fr(c.fade_out), c.video.iter().map(|v| (v.id.to_string(), v.v[0])).collect::<Vec<_>>(), c.fx.iter().map(|f| &f.kind).collect::<Vec<_>>());
            }
        }
    }
}
#[test]
fn a_compound_clip_looks_the_same() {
    if !pn_gpu::available() {
        return;
    }
    let film = Film::default();
    let mut n: BTreeMap<&str, usize> = BTreeMap::new();
    let mut why: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad: Vec<String> = vec![];
    let digits = |w: &str| w.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
    let one = std::env::var("SEED").ok().and_then(|s| s.parse::<u64>().ok());
    let seeds = std::env::var("SEEDS").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(300);
    for seed in (0..seeds).filter(|s| one.is_none_or(|o| o == *s)) {
        let (mut p, s) = timeline(seed);
        assert!(validate::validate(&p).is_empty(), "seed {seed}: {:?}", validate::validate(&p));
        let mut g = Gen(seed + 4711);
        let (what, sel) = selection(&mut g, p.seq(s).unwrap());
        let was = p.clone();
        let q = was.seq(s).unwrap();
        // where something begins or ends, and here and there
        let mut at: Vec<i64> = q.tracks().flat_map(|t| &t.clips).filter(|c| sel.contains(&c.id)).flat_map(|c| [R.to_frame(c.start) - 1, R.to_frame(c.start), R.to_frame(c.start) + 1, R.to_frame(c.end()) - 2, R.to_frame(c.end())]).collect();
        at.extend((0..3).map(|_| g.n(LEN as usize) as i64));
        at.retain(|n| (0..LEN).contains(n));
        at.sort();
        at.dedup();
        while at.len() > 16 {
            at.remove(g.n(at.len()));
        }
        let x = match make_compound_with(&mut p, s, &sel, "C", false) {
            Ok(x) => x,
            Err(e) => {
                let e = e.to_string();
                assert!(e.contains("look or sound different") && p == was, "seed {seed}: {e}");
                *n.entry("refused").or_default() += 1;
                *why.entry(digits(e.split(": ").skip(1).collect::<Vec<_>>().join(": ").split(';').next().unwrap())).or_default() += 1;
                make_compound_with(&mut p, s, &sel, "C", true).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
                assert!(validate::validate(&p).is_empty(), "seed {seed}: {:?}", validate::validate(&p));
                continue;
            }
        };
        *n.entry("made").or_default() += 1;
        assert!(validate::validate(&p).is_empty(), "seed {seed}: {:?}", validate::validate(&p));
        let before = shots(&was, s, &at, &film);
        let (d, n0) = difference(&at, &before, &shots(&p, s, &at, &film));
        if d > 1.01 {
            show(&was, &p, s, x.timeline);
            bad.push(format!("seed {seed} {what}: {d:.1} levels at frame {n0}"));
            continue;
        }
        let made = p.clone();
        // (what is drawn by chance is drawn by the number of the clip, and its copy has another)
        let chance = was.seq(s).unwrap().tracks().flat_map(|t| &t.clips).any(|c| c.head.iter().chain(&c.tail).any(|t| ["glitch", "film_burn"].contains(&t.kind.as_str())) || c.fx.iter().any(|f| f.kind == "film_grain"));
        match decompose(&mut p, s, x.video) {
            Ok(()) => {
                *n.entry("and back").or_default() += 1;
                assert!(validate::validate(&p).is_empty(), "seed {seed}: {:?}", validate::validate(&p));
                let (d, n0) = difference(&at, &before, &shots(&p, s, &at, &film));
                if d > 1.01 && !chance {
                    show(&was, &p, s, x.timeline);
                    bad.push(format!("seed {seed} {what} and back: {d:.1} levels at frame {n0}"));
                }
            }
            Err(e) => {
                assert!(p == made);
                *n.entry("not back").or_default() += 1;
                *why.entry(format!("back: {}", digits(&e.to_string()))).or_default() += 1;
                println!("seed {seed}: {e}");
                show(&was, &p, s, x.timeline);
            }
        }
    }
    println!("{n:?}\n{}", why.iter().map(|x| format!("{:4} {}", x.1, x.0)).collect::<Vec<_>>().join("\n"));
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
    if one.is_none() {
        assert!(n["made"] * 2 > n["refused"] && n["and back"] * 10 > n["made"] * 7, "{n:?}");
    }
}
