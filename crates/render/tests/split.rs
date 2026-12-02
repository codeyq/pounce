//! A cut is no edit of what is seen: wherever a clip is divided, in a fade, in a transition, twice, backwards, every frame stays what it was, and
//! joined again it is the clip that it was. What carves (lift, overwrite, extract, an insert in the middle) changes nothing outside of what it carves.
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
const LEN: i64 = 96;
const W: u32 = 64;
const H: u32 = 36;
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
            let k = n.path.len() as f32 * 0.7 + i as f32 * 0.13;
            frame_idx(&Pic::from_fn(W as usize, H as usize, |x, y, _, _| [0.5 + 0.45 * (x * 3.0 + k).sin(), 0.5 + 0.4 * (y * 5.0 - k * 1.7).sin(), 0.5 + 0.45 * ((x + y) * 2.0 + k * 0.6).cos(), 1.0]), i)
        }).clone())
    }
}
/// Clips that touch or not on one track, over a plain one; with fades and their curves, transitions, keyed parameters, speeds, ramps.
fn timeline(g: &mut Gen) -> (Project, Id, Id) {
    let mut p = Project::default();
    let media: Vec<Id> = ["/one", "/three"].iter().map(|n| {
        let v = VideoStream { width: W, height: H, coded_w: W, coded_h: H, par: 1.0, rate: R, frames: 260, duration: f(260), bit_depth: 10, chroma: 444, ..Default::default() };
        let info = MediaInfo { video: vec![v], duration: f(260), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
        p.add_media(MediaItem { name: n.to_string(), path: n.to_string(), info, ..Default::default() })
    }).collect();
    let mut below = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "gradient".into(), dur: f(LEN + 80), ..Default::default() };
    below.video.set_json(schemas::clip_video(), "opacity", &json!(70), None).unwrap();
    let mut clips: Vec<Clip> = vec![];
    let mut at = g.n(8) as i64;
    while at < LEN - 12 {
        let len = (14 + g.n(40) as i64).min(LEN - at);
        let mut c = Clip { id: p.new_id(), media: media[g.n(2)], src_in: f(40 + g.n(60) as i64), start: f(at), dur: f(len), name: format!("c{at}"), ..Default::default() };
        let s = schemas::clip_video();
        match g.n(10) {
            0 => (c.speed, c.retime) = (g.of(&[0.5, 2.0, 1.5, 0.3]), g.of(&[RetimeMode::Nearest, RetimeMode::Blend])),
            1 => c.reverse = true,
            2 => (c.reverse, c.speed) = (true, 2.0),
            3 => c.remap = vec![RemapPoint { t: Time::ZERO, src: f(60), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: f(len / 2), src: f(70), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: f(len), src: f(70 + len), interp: Interp::Linear, ..Default::default() }],
            4 => {
                c.kind = ClipKind::Generator;
                c.generator = g.of(&["noise", "timecode", "countdown", "timer", "gradient"]).into();
                (c.media, c.src_in) = (0, Time::ZERO)
            }
            5 => {
                // animations in and out, or a roll
                c.kind = ClipKind::Title;
                (c.media, c.src_in) = (0, Time::ZERO);
                let t = schemas::title();
                let all = schemas::TITLE_ANIMS.len();
                let set = |c: &mut Clip, id: &str, v: f32| c.gen_params.set_f(t, id, v).unwrap();
                c.gen_params.set_text("text", "One two\nthree");
                set(&mut c, "size", 260.0);
                if g.chance(0.2) {
                    set(&mut c, "roll", 1.0 + g.n(2) as f32)
                } else {
                    set(&mut c, "anim_in", g.n(all) as f32);
                    set(&mut c, "anim_out", g.n(all) as f32);
                    set(&mut c, "anim_in_dur", 0.3 + g.unit() as f32);
                    set(&mut c, "anim_out_dur", 0.3 + g.unit() as f32);
                }
            }
            _ => {}
        }
        if c.remap.len() > 1 {
            c.src_in = c.source_range().0
        } else if c.has_source() && g.chance(0.25) {
            // no media, or little, behind it or before it: transitions show something instead
            let need = c.source_span();
            c.src_in = if g.chance(0.5) { f(g.n(4) as i64) } else { (f(260 - g.n(4) as i64) - need).max(Time::ZERO) };
        }
        if g.chance(0.4) {
            let k = |t: i64, v: f32| Keyframe { interp: Interp::Bezier, ..Keyframe::new(f(t), v) };
            c.video.set_keys(s, "opacity", vec![k(0, 30.0 + g.n(60) as f32), k(len / 3, 100.0), k(len - 1, 20.0 + g.n(80) as f32)]).unwrap()
        }
        if g.chance(0.3) {
            c.video.set_keys(s, "position", vec![Keyframe::vec(Time::ZERO, [-20.0, 0.0, 0.0, 0.0]), Keyframe::vec(f(len), [15.0, 8.0, 0.0, 0.0])]).unwrap()
        }
        if g.chance(0.55) {
            c.fade_in = f(1 + g.n(len as usize / 2) as i64)
        }
        if g.chance(0.55) {
            c.fade_out = f((1 + g.n(len as usize / 2) as i64).min(len - R.to_frame(c.fade_in)).max(0))
        }
        c.video.set_json(s, "fade_curve", &json!(g.n(3)), None).unwrap();
        let kind = g.of(&["cross_dissolve", "dip_to_color", "wipe", "push", "cross_dissolve", "zoom"]);
        let tr = |g: &mut Gen, most: i64| Transition { kind: kind.into(), dur: f((3 + g.n(16) as i64).min(most).max(2)), align: g.of(&[0.0, 0.5, 1.0, 0.3]), off: g.chance(0.08), ..Default::default() };
        let tr = |g: &mut Gen, most: i64| {
            let mut t = tr(g, most);
            let instead = g.n(3) as f32;
            if let Some(s) = schemas::transition(kind).filter(|s| s.find("missing").is_some()) {
                t.params.set(s, "missing", [instead, 0.0, 0.0, 0.0], None).unwrap()
            }
            t
        };
        if schemas::transition(kind).is_some() && g.chance(0.6) {
            let prev = clips.last().filter(|p| p.end() == c.start).map(|p| R.to_frame(p.dur));
            c.head = Some(tr(g, (len / 2).min(prev.unwrap_or(len) / 2)))
        }
        if schemas::transition(kind).is_some() && g.chance(0.3) {
            c.tail = Some(tr(g, len / 2))
        }
        clips.push(c);
        at += len + if g.chance(0.7) { 0 } else { g.n(10) as i64 };
    }
    let (v1, v2) = (p.new_id(), p.new_id());
    let t = |id: Id, clips: Vec<Clip>| Arc::new(Track { id, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
    let s = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![t(v1, vec![below]), t(v2, clips)], ..Default::default() });
    (p, s, v2)
}
fn shots(p: &Project, s: Id, at: &[i64], film: &Film) -> Vec<Pic> {
    let p = Arc::new(p.clone());
    let q = p.seq(s).unwrap().clone();
    pn_gpu::autorelease(|| at.iter().map(|n| render_plan(&Plan::build(&p, &q, f(*n), &opts(W, H)), film)).collect())
}
fn show(p: &Project, s: Id) -> String {
    let fr = |t: Time| R.to_frame(t);
    let mut out = String::new();
    for c in &p.seq(s).unwrap().video[1].clips {
        let tr = |t: &Option<Transition>| t.as_ref().map(|h| format!("{} {}f at {}{}", h.kind, fr(h.dur), h.align, if h.off { " off" } else { "" })).unwrap_or_default();
        out += &format!("    {} {:?}{} {}-{} @{} x{}{} ramp {} fades {}/{} in [{}] out [{}]\n", c.id, c.kind, c.generator, fr(c.start), fr(c.end()), fr(c.src_in), c.speed, if c.reverse { "r" } else { "" }, c.remap.len(), fr(c.fade_in), fr(c.fade_out), tr(&c.head), tr(&c.tail));
    }
    out
}
/// The frames in which a transition is seen, on the track of the clips.
fn windows(p: &Project, s: Id) -> Vec<(i64, i64)> {
    let t = &p.seq(s).unwrap().video[1];
    let mut v = vec![];
    for (i, c) in t.clips.iter().enumerate() {
        if let Some(h) = &c.head {
            let a = if t.adjacent_prev(i).is_some() { Time((h.dur.0 as f64 * h.align as f64).round() as i64) } else { Time::ZERO };
            v.push((R.to_frame(c.start - a), R.to_frame_round(c.start - a + h.dur) + 1))
        }
        if let Some(x) = &c.tail {
            v.push((R.to_frame(c.end() - x.dur), R.to_frame_round(c.end())))
        }
    }
    v
}
/// Frames of two timelines that are not the same: (frame, largest difference).
fn apart(at: &[i64], a: &[Pic], b: &[Pic]) -> Vec<(i64, f32)> {
    at.iter().zip(a.iter().zip(b)).map(|(n, (a, b))| (*n, max_diff(a, b))).filter(|x| x.1 > 1.0 / 2048.0).collect()
}
fn cases() -> (u64, Option<u64>) {
    let get = |k: &str| std::env::var(k).ok().and_then(|x| x.parse::<u64>().ok());
    (get("POUNCE_SPLITS").unwrap_or(40), get("POUNCE_SPLIT_ONE"))
}
#[test]
fn a_cut_changes_no_frame() {
    if !pn_gpu::available() {
        return;
    }
    let (n, only) = cases();
    let film = Film::default();
    let at: Vec<i64> = (0..LEN + 4).collect();
    let mut found: Vec<String> = vec![];
    let mut tally: BTreeMap<&str, usize> = BTreeMap::new();
    for k in only.map_or(0..n, |k| k..k + 1) {
        let mut g = Gen(k * 7919 + 13);
        let (p, s, v2) = timeline(&mut g);
        assert!(pn_model::validate::validate(&p).is_empty(), "{k}: {:?}\n{}", pn_model::validate::validate(&p), show(&p, s));
        let before = shots(&p, s, &at, &film);
        let mut q = p.clone();
        let mut cuts = vec![];
        for _ in 0..1 + g.n(4) {
            let t = 1 + g.n(LEN as usize - 2) as i64;
            if split(&mut q, s, f(t), &[v2], true).is_ok_and(|v| !v.is_empty()) {
                cuts.push(t);
                *tally.entry(if windows(&p, s).iter().any(|w| w.0 < t && t < w.1) { "in a transition" } else { "elsewhere" }).or_default() += 1;
                if p.seq(s).unwrap().video[1].clips.iter().any(|c| c.start + c.fade_in > f(t) && c.start < f(t) || c.end() - c.fade_out < f(t) && c.end() > f(t)) {
                    *tally.entry("in a fade").or_default() += 1
                }
            }
        }
        let bad = pn_model::validate::validate(&q);
        let off = apart(&at, &before, &shots(&q, s, &at, &film));
        if !off.is_empty() || !bad.is_empty() {
            let worst = off.iter().fold(0f32, |m, x| m.max(x.1));
            found.push(format!("{k}: cuts at {cuts:?}: {} frames differ by up to {worst:.3}: {:?} {bad:?}\n{}  after\n{}", off.len(), off.iter().take(6).collect::<Vec<_>>(), show(&p, s), show(&q, s)));
            continue;
        }
        // through the edits again, in any order, it is what it was
        let mut left: Vec<Id> = cuts.iter().filter_map(|t| q.seq(s).unwrap().video[1].clips.iter().find(|c| c.end() == f(*t)).map(|c| c.id)).collect();
        left.reverse();
        for t in cuts.iter().rev() {
            let Some(l) = q.seq(s).unwrap().video[1].clips.iter().find(|c| c.end() == f(*t)).map(|c| c.id) else { continue };
            if let Err(e) = join_through(&mut q, s, l) {
                // (an edit that was there before is no cut of ours)
                if !p.seq(s).unwrap().video[1].clips.iter().any(|c| c.end() == f(*t)) {
                    found.push(format!("{k}: cuts at {cuts:?}: cannot be joined at {t}: {e:#}\n{}", show(&q, s)))
                }
            }
        }
        let (a, b) = (&p.seq(s).unwrap().video[1].clips, &q.seq(s).unwrap().video[1].clips);
        if a != b {
            found.push(format!("{k}: cuts at {cuts:?}: joined it is another\n{}  after\n{}", show(&p, s), show(&q, s)))
        }
    }
    println!("{tally:?}");
    assert!(found.is_empty(), "{} of {n}\n{}", found.len(), found.iter().take(4).cloned().collect::<Vec<_>>().join("\n"));
    if only.is_none() {
        assert!(["in a transition", "in a fade", "elsewhere"].iter().all(|k| tally.get(k).is_some_and(|x| *x >= 8)), "{tally:?}");
    }
}
/// What carves: outside of what is carved, and of the transitions that lose a side, nothing changes.
#[test]
fn what_carves_changes_nothing_else() {
    if !pn_gpu::available() {
        return;
    }
    let (n, only) = cases();
    let film = Film::default();
    let at: Vec<i64> = (0..LEN + 24).collect();
    let mut found: Vec<String> = vec![];
    for k in only.map_or(0..n, |k| k..k + 1) {
        let mut g = Gen(k * 104729 + 5);
        let (p, s, v2) = timeline(&mut g);
        let before = shots(&p, s, &at, &film);
        let (a, m) = (g.n(LEN as usize - 12) as i64, 1 + g.n(20) as i64);
        let b = a + m;
        let mut q = p.clone();
        // where a frame of the timeline as it was lies afterwards; None: it is gone
        type Goes = Box<dyn Fn(i64) -> Option<i64>>;
        let (what, r, goes): (&str, Result<()>, Goes) = match g.n(4) {
            0 => ("lift", lift(&mut q, s, f(a), f(b), &[v2]), Box::new(move |n| (n < a || n >= b).then_some(n))),
            1 => ("extract", extract(&mut q, s, f(a), f(b), &[v2]), Box::new(move |n| if n < a { Some(n) } else if n >= b { Some(n - m) } else { None })),
            2 => {
                let src = SourceSpec { media: p.media.keys().next().copied().unwrap(), src_in: Some(f(20)), src_out: Some(f(20 + m)), ..Default::default() };
                ("overwrite", place(&mut q, s, &src, PlaceMode::Overwrite, f(a), Some(v2), None, None).map(drop), Box::new(move |n| (n < a || n >= b).then_some(n)))
            }
            _ => {
                let src = SourceSpec { media: p.media.keys().next().copied().unwrap(), src_in: Some(f(20)), src_out: Some(f(20 + m)), ..Default::default() };
                ("insert", place(&mut q, s, &src, PlaceMode::Insert, f(a), Some(v2), None, None).map(drop), Box::new(move |n| Some(if n < a { n } else { n + m })))
            }
        };
        if r.is_err() {
            continue;
        }
        let edge = |w: &(i64, i64)| if what == "insert" { w.0 <= a && a <= w.1 } else { w.0 <= b && a <= w.1 };
        // (a generator that shows the time of the timeline shows another one after it moved)
        let clock = p.seq(s).unwrap().video[1].clips.iter().filter(|c| c.generator == "timecode" && ["insert", "extract"].contains(&what)).map(|c| (R.to_frame(c.start) - 20, R.to_frame(c.end()) + 20));
        // (one that lost its left side begins at the cut: it ends later)
        let cut: Vec<(i64, i64)> = windows(&p, s).into_iter().filter(edge).map(|w| (w.0, w.1 + w.1 - w.0)).chain(clock).collect();
        let keep: Vec<i64> = at.iter().copied().filter(|n| goes(*n).is_some() && !cut.iter().any(|w| w.0 <= *n && *n < w.1)).collect();
        // (what lies below does not move: it is the same everywhere in the middle of it)
        let there: Vec<i64> = keep.iter().map(|n| goes(*n).unwrap()).collect();
        let bad = pn_model::validate::validate(&q);
        let (x, y): (Vec<Pic>, Vec<Pic>) = (keep.iter().map(|n| before[*n as usize].clone()).collect(), shots(&q, s, &there, &film));
        let off = apart(&keep, &x, &y);
        if !off.is_empty() || !bad.is_empty() {
            let worst = off.iter().fold(0f32, |m, x| m.max(x.1));
            found.push(format!("{k}: {what} {a}..{b}: {} frames differ by up to {worst:.3}: {:?} {bad:?}\n{}  after\n{}", off.len(), off.iter().take(6).collect::<Vec<_>>(), show(&p, s), show(&q, s)));
        }
    }
    assert!(found.is_empty(), "{} of {n}\n{}", found.len(), found.iter().take(4).cloned().collect::<Vec<_>>().join("\n"));
}
/// A compound clip that was cut: both parts show on what it showed, and so does what comes out of them.
#[test]
fn the_parts_of_a_compound_come_apart_as_they_are() {
    if !pn_gpu::available() {
        return;
    }
    let (n, only) = cases();
    let film = Film::default();
    let at: Vec<i64> = (0..LEN + 4).collect();
    let (mut found, mut apart_again, mut refused): (Vec<String>, usize, BTreeMap<String, usize>) = Default::default();
    for k in only.map_or(0..n, |k| k..k + 1) {
        let mut g = Gen(k * 15485863 + 7);
        let (p, s, v2) = timeline(&mut g);
        let before = shots(&p, s, &at, &film);
        let mut q = p.clone();
        let all: Vec<Id> = q.seq(s).unwrap().track(v2).unwrap().clips.iter().map(|c| c.id).collect();
        let Ok((_, c)) = make_compound(&mut q, s, &all, "all") else { continue };
        let was = shots(&q, s, &at, &film);
        if !apart(&at, &before, &was).is_empty() {
            // (what making one changes is another test's)
            continue;
        }
        let mut parts = vec![c];
        for _ in 0..1 + g.n(2) {
            parts.extend(split(&mut q, s, f(6 + g.n(LEN as usize - 12) as i64), &[], true).unwrap_or_default());
        }
        // (of the track below nothing is asked)
        parts.retain(|x| q.seq(s).unwrap().clip(*x).is_some_and(|x| x.kind == ClipKind::Compound));
        let off = apart(&at, &was, &shots(&q, s, &at, &film));
        if !off.is_empty() {
            found.push(format!("{k}: cut: {off:?}\n{}", show(&p, s)));
            continue;
        }
        for x in parts {
            match decompose(&mut q, s, x) {
                Ok(()) => apart_again += 1,
                Err(e) => *refused.entry(e.to_string().split(" has ").last().unwrap_or("").into()).or_default() += 1,
            }
        }
        let off = apart(&at, &was, &shots(&q, s, &at, &film));
        if !off.is_empty() {
            found.push(format!("{k}: apart: {} frames: {:?}\n{}  after\n{}", off.len(), off.iter().take(6).collect::<Vec<_>>(), show(&p, s), show(&q, s)));
        }
    }
    println!("{apart_again} came apart, refused: {refused:?}");
    assert!(found.is_empty(), "{} of {n}\n{}", found.len(), found.iter().take(4).cloned().collect::<Vec<_>>().join("\n"));
    assert!(only.is_some() || apart_again >= 12, "{apart_again}");
}
/// Every animation of titles, in and out, the rolls, the countdown and the timer, cut near the beginning, in the middle and near the end.
#[test]
fn what_counts_goes_on_over_a_cut() {
    if !pn_gpu::available() {
        return;
    }
    let film = Film::default();
    let t = schemas::title();
    let mut all: Vec<(String, Clip)> = vec![];
    let title = |set: &[(&str, f32)]| {
        let mut c = Clip { kind: ClipKind::Title, ..Default::default() };
        c.gen_params.set_text("text", "One two\nthree");
        set.iter().for_each(|(k, v)| c.gen_params.set_f(t, k, *v).unwrap());
        c
    };
    for (i, a) in schemas::TITLE_ANIMS.iter().enumerate().skip(1) {
        let n = i as f32;
        all.push((format!("{} in and out", a.id), title(&[("size", 260.0), ("anim_in", n), ("anim_out", n), ("anim_in_dur", 1.0), ("anim_out_dur", 1.0)])));
    }
    all.extend([1.0, 2.0].map(|n| (format!("roll {n}"), title(&[("size", 260.0), ("roll", n)]))));
    for g in ["countdown", "timer"] {
        let mut c = Clip { kind: ClipKind::Generator, generator: g.into(), ..Default::default() };
        if g == "timer" {
            let s = schemas::generator(g).unwrap();
            c.gen_params.set_f(s, "size", 700.0).unwrap();
            c.gen_params.set_json(s, "position", &json!([0.5, 0.5]), None).unwrap()
        }
        all.push((g.into(), c));
    }
    assert_eq!(all.len(), schemas::TITLE_ANIMS.len() - 1 + 4);
    let at: Vec<i64> = [0, 2, 3, 5, 9, 14, 20, 30, 49, 51, 70, 76, 80, 85, 92, 96, 98, 99].into();
    let mut found = vec![];
    for (what, c) in all {
        let mut p = Project::default();
        let (id, v1) = (p.new_id(), p.new_id());
        let c = Clip { id, dur: f(100), ..c };
        let t = Arc::new(Track { id: v1, clips: vec![Arc::new(c)], ..Default::default() });
        let s = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![t], ..Default::default() });
        let before = shots(&p, s, &at, &film);
        // (it does change: what is compared is not black)
        assert!(apart(&at[1..], &before[1..], &vec![before[0].clone(); at.len() - 1]).len() > 2, "{what}: every frame is the same");
        for x in [4, 50, 97] {
            let mut q = p.clone();
            split(&mut q, s, f(x), &[], true).unwrap();
            let off = apart(&at, &before, &shots(&q, s, &at, &film));
            if !off.is_empty() {
                found.push(format!("{what} cut at {x}: {off:?}"));
            }
            join_through(&mut q, s, id).unwrap();
            assert!(q.seq(s).unwrap().video[0].clips == p.seq(s).unwrap().video[0].clips, "{what} cut at {x}");
        }
    }
    assert!(found.is_empty(), "{} {:#?}", found.len(), found.iter().take(6).collect::<Vec<_>>());
}
/// A transition that lacks media shows frames of the clip instead, also those that lie in another part of it.
#[test]
fn what_is_shown_instead_of_media_is_looked_for_in_all_parts() {
    if !pn_gpu::available() {
        return;
    }
    let film = Film::default();
    let at: Vec<i64> = (20..70).collect();
    for (instead, cuts) in [(1.0, [35, 46]), (2.0, [35, 46]), (1.0, [38, 42]), (2.0, [38, 42]), (0.0, [35, 46])] {
        let mut p = Project::default();
        let v = VideoStream { width: W, height: H, coded_w: W, coded_h: H, par: 1.0, rate: R, frames: 60, duration: f(60), bit_depth: 10, chroma: 444, ..Default::default() };
        let info = MediaInfo { video: vec![v], duration: f(60), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
        let m = p.add_media(MediaItem { name: "/one".into(), path: "/one".into(), info, ..Default::default() });
        let mut h = Transition { kind: "cross_dissolve".into(), dur: f(20), align: 0.5, ..Default::default() };
        let s = schemas::transition("cross_dissolve").unwrap();
        h.params.set(s, "missing", [instead, 0.0, 0.0, 0.0], None).unwrap();
        // nothing behind the first, nothing before the second
        let a = Clip { id: p.new_id(), media: m, dur: f(40), src_in: f(20), ..Default::default() };
        let b = Clip { id: p.new_id(), media: m, start: f(40), dur: f(40), head: Some(h), ..Default::default() };
        let v1 = p.new_id();
        let s = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![Arc::new(Track { id: v1, clips: vec![Arc::new(a), Arc::new(b)], ..Default::default() })], ..Default::default() });
        let before = shots(&p, s, &at, &film);
        for x in cuts {
            split(&mut p, s, f(x), &[], true).unwrap();
        }
        let off = apart(&at, &before, &shots(&p, s, &at, &film));
        assert!(off.is_empty(), "instead {instead}, cuts {cuts:?}: {off:?}");
    }
}
/// Every transition there is, at the head and at the tail, with and without a neighbour: cut before it, in it on either side, behind it, what it
/// draws by chance included.
#[test]
fn every_transition_goes_on_over_a_cut() {
    if !pn_gpu::available() {
        return;
    }
    let film = Film::default();
    let at: Vec<i64> = (18..62).collect();
    let mut off = vec![];
    for kind in schemas::TRANSITIONS.iter().map(|s| s.id).filter(|id| *id != "audio_fade") {
        for (what, head, tail, gap) in [("between", true, false, 0), ("in from nothing", true, false, 2), ("out into nothing", false, true, 2)] {
            let mut p = Project::default();
            let v = VideoStream { width: W, height: H, coded_w: W, coded_h: H, par: 1.0, rate: R, frames: 200, duration: f(200), bit_depth: 10, chroma: 444, ..Default::default() };
            let info = MediaInfo { video: vec![v], duration: f(200), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
            let m = p.add_media(MediaItem { name: "/one".into(), path: "/one".into(), info, ..Default::default() });
            let of = |on: bool| {
                let mut x = Transition { kind: kind.into(), dur: f(16), align: 0.5, ..Default::default() };
                if kind == "matte_wipe" {
                    x.params.set_json(schemas::transition(kind).unwrap(), "media", &json!(format!("media:{m}")), None).unwrap()
                }
                on.then_some(x)
            };
            let a = Clip { id: p.new_id(), media: m, dur: f(40), src_in: f(20), tail: of(tail), ..Default::default() };
            let b = Clip { id: p.new_id(), media: m, start: f(40 + gap), dur: f(40), src_in: f(100), head: of(head), ..Default::default() };
            let v1 = p.new_id();
            let s = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![Arc::new(Track { id: v1, clips: vec![Arc::new(a), Arc::new(b)], ..Default::default() })], ..Default::default() });
            let before = shots(&p, s, &at, &film);
            for cuts in [&[27][..], &[36], &[45], &[54], &[34, 38, 43, 47]] {
                let mut p = p.clone();
                cuts.iter().for_each(|x| {
                    split(&mut p, s, f(*x), &[], true).unwrap();
                });
                let x = apart(&at, &before, &shots(&p, s, &at, &film));
                if !x.is_empty() {
                    off.push(format!("{kind}, {what}, cuts {cuts:?}: {} frames from {} by {:.3}", x.len(), x[0].0, x[0].1))
                }
            }
        }
    }
    assert!(off.is_empty(), "{}", off.join("\n"));
}
