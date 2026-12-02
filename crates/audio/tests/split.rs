//! A cut is no edit of what is heard: wherever a clip is divided, in a fade, in a crossfade, backwards, at another speed, every sample stays what it
//! was, and joined again it is the clip that it was. What carves (lift, overwrite, extract) changes nothing but what it carves and its own edges.
mod common;
use common::*;
use pn_audio::dsp::math::Rng;
use pn_base::{FrameRate, Id, Time};
use pn_model::edit::*;
use pn_model::*;
use std::collections::BTreeMap;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
const LEN: i64 = 100;
struct Gen(Rng);
impl Gen {
    fn n(&mut self, n: usize) -> usize {
        (self.0.unit() * n as f64) as usize % n.max(1)
    }
    fn chance(&mut self, p: f64) -> bool {
        self.0.unit() < p
    }
}
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn frames(n: i64) -> usize {
    (n * SR as i64 / 25) as usize
}
/// Two tracks; clips that touch or not, with fades and their curves, crossfades, keyed volume, speeds, ramps, effects. The first track is linked to
/// a picture.
fn timeline(seed: u64) -> (Rig, Id) {
    let mut g = Gen(Rng(seed * 6007 + 11));
    let mut r = Rig::new(2);
    let media: Vec<Id> = (0..2).map(|k| r.media(2, music(seed * 3 + k, SR as usize * 16))).collect();
    for t in 0..2 {
        let mut at = g.n(8) as i64;
        while at < LEN - 14 {
            let len = (12 + g.n(40) as i64).min(LEN - at);
            let id = r.p.new_id();
            let mut c = Clip { id, media: media[g.n(2)], start: f(at), dur: f(len), src_in: f(60 + g.n(40) as i64), ..Default::default() };
            let s = schemas::clip_audio();
            match g.n(8) {
                0 => (c.speed, c.preserve_pitch) = ([0.5, 2.0, 1.25][g.n(3)], g.chance(0.5)),
                1 => c.reverse = true,
                2 => c.remap = vec![RemapPoint { t: Time::ZERO, src: f(70), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: f(len / 2), src: f(80), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: f(len), src: f(80 + len), interp: Interp::Linear, ..Default::default() }],
                _ => {}
            }
            if c.remap.len() > 1 {
                c.src_in = c.source_range().0;
                c.preserve_pitch = false
            }
            if g.chance(0.4) {
                c.audio.set_keys(s, "volume", vec![Keyframe::new(f(0), -18.0), Keyframe::new(f(len / 3), 0.0), Keyframe::new(f(len - 1), -12.0)]).unwrap()
            }
            if g.chance(0.2) {
                c.audio.set_f(s, "pan", g.n(100) as f32 - 50.0).unwrap()
            }
            if g.chance(0.55) {
                c.fade_in = f(1 + g.n(len as usize / 2) as i64)
            }
            if g.chance(0.55) {
                c.fade_out = f((1 + g.n(len as usize / 2) as i64).min(len - R.to_frame(c.fade_in)).max(0))
            }
            for k in ["fade_in_curve", "fade_out_curve"] {
                c.audio.set_f(s, k, g.n(5) as f32).unwrap()
            }
            if g.chance(0.15) {
                c.afx.push(Effect::new(r.p.new_id(), ["reverb", "filter", "delay"][g.n(3)]))
            }
            let x = |g: &mut Gen, most: i64| Transition { kind: "audio_fade".into(), dur: f((2 + g.n(12) as i64).min(most).max(2)), align: [0.0, 0.5, 1.0][g.n(3)], off: g.chance(0.1), ..Default::default() };
            if g.chance(0.5) {
                let prev = r.track_mut(t).clips.last().filter(|p| p.end() == c.start).map(|p| R.to_frame(p.dur));
                c.head = Some(x(&mut g, (len / 2).min(prev.unwrap_or(len) / 2)))
            }
            if g.chance(0.25) {
                c.tail = Some(x(&mut g, len / 2))
            }
            r.track_mut(t).clips.push(Arc::new(c));
            at += len + if g.chance(0.7) { 0 } else { g.n(10) as i64 };
        }
    }
    let v = r.p.new_id();
    r.seq_mut().video.push(Arc::new(Track { id: v, kind: TrackKind::Video, name: "V1".into(), ..Default::default() }));
    for i in 0..r.seq_mut().audio[0].clips.len() {
        let (id, link) = (r.p.new_id(), r.p.new_id());
        let c = r.seq_mut().audio[0].clips[i].clone();
        let x = Clip { id, link, kind: ClipKind::Generator, generator: "solid".into(), start: c.start, dur: c.dur, ..Default::default() };
        Arc::make_mut(&mut r.track_mut(0).clips[i]).link = link;
        Arc::make_mut(&mut r.seq_mut().video[0]).clips.push(Arc::new(x));
    }
    (r, v)
}
fn show(s: &Sequence) -> String {
    let fr = |t: Time| R.to_frame(t);
    let mut out = String::new();
    for (n, t) in s.audio.iter().enumerate() {
        for c in &t.clips {
            let tr = |t: &Option<Transition>| t.as_ref().map(|h| format!("{}f at {}{}", fr(h.dur), h.align, if h.off { " off" } else { "" })).unwrap_or_default();
            out += &format!("    A{} {} link {} {}-{} @{} x{}{} ramp {} fades {}/{} {:?} {:?} in [{}] out [{}] fx {}\n", n + 1, c.id, c.link, fr(c.start), fr(c.end()), fr(c.src_in), c.speed, if c.reverse { "r" } else { "" }, c.remap.len(), fr(c.fade_in), fr(c.fade_out), c.fade_in_part, c.fade_out_part, tr(&c.head), tr(&c.tail), c.afx.len());
        }
    }
    out
}
/// The largest difference of two renders, and the frame where it is.
fn apart(a: &[f32], b: &[f32]) -> (f32, i64) {
    a.iter().zip(b).enumerate().fold((0.0, 0), |m, (i, (x, y))| if (x - y).abs() > m.0 { ((x - y).abs(), i as i64 / 2 * 25 / SR as i64) } else { m })
}
fn cases() -> (u64, Option<u64>) {
    let get = |k: &str| std::env::var(k).ok().and_then(|x| x.parse::<u64>().ok());
    (get("POUNCE_SPLITS").unwrap_or(30), get("POUNCE_SPLIT_ONE"))
}
#[test]
fn a_cut_changes_no_sample() {
    let (n, only) = cases();
    let mut found: Vec<String> = vec![];
    let mut tally: BTreeMap<&str, usize> = BTreeMap::new();
    for k in only.map_or(0..n, |k| k..k + 1) {
        let (mut r, _) = timeline(k);
        let mut g = Gen(Rng(k * 7919 + 13));
        assert!(validate::validate(&r.p).is_empty(), "{k}: {:?}", validate::validate(&r.p));
        let old = r.p.clone();
        let before = r.render(0, frames(LEN + 4));
        let mut cuts = vec![];
        for _ in 0..1 + g.n(4) {
            let t = 1 + g.n(LEN as usize - 2) as i64;
            // the picture is cut, and with it its sound; or all tracks
            let on: Vec<Id> = if g.chance(0.5) { vec![r.p.sequences[&r.seq].video[0].id] } else { vec![] };
            let s = r.seq;
            if split(&mut r.p, s, f(t), &on, true).is_ok_and(|v| !v.is_empty()) {
                cuts.push(t);
                for c in old.sequences[&r.seq].audio.iter().flat_map(|t| &t.clips).filter(|c| c.start < f(t) && f(t) < c.end()) {
                    *tally.entry("clips").or_default() += 1;
                    if c.start + c.fade_in > f(t) || c.end() - c.fade_out < f(t) {
                        *tally.entry("in a fade").or_default() += 1
                    }
                    if c.head.as_ref().is_some_and(|h| f(t) < c.start + h.dur) || c.tail.as_ref().is_some_and(|h| f(t) > c.end() - h.dur) {
                        *tally.entry("in a transition").or_default() += 1
                    }
                }
            }
        }
        let bad = validate::validate(&r.p);
        let (d, at) = apart(&before, &r.render(0, frames(LEN + 4)));
        if d > 2e-5 || !bad.is_empty() {
            found.push(format!("{k}: cuts at {cuts:?}: differs by {d} at frame {at} {bad:?}\n{}  after\n{}", show(&old.sequences[&r.seq]), show(&r.p.sequences[&r.seq])));
            continue;
        }
        // through the edits again it is what it was, with its links
        for t in cuts.iter().rev() {
            let s = r.seq;
            loop {
                // (an edit that was there before is no cut of ours)
                let there = |p: &Project| -> Vec<(Id, Id)> { p.sequences[&s].tracks().flat_map(|x| x.clips.iter().map(|c| (x.id, c))).filter(|c| c.1.end() == f(*t)).map(|c| (c.0, c.1.id)).collect() };
                let was = there(&old);
                let Some((_, l)) = there(&r.p).into_iter().find(|l| was.iter().all(|w| w.0 != l.0)) else { break };
                if let Err(e) = join_through(&mut r.p, s, l) {
                    found.push(format!("{k}: cannot be joined at {t}: {e:#}\n{}", show(&r.p.sequences[&s])));
                    break;
                }
            }
        }
        let same = |a: &Sequence, b: &Sequence| {
            a.tracks().zip(b.tracks()).all(|(a, b)| a.clips.len() == b.clips.len() && a.clips.iter().zip(&b.clips).all(|(x, y)| Clip { link: 0, ..Clip::clone(x) } == Clip { link: 0, ..Clip::clone(y) }))
        };
        if !same(&old.sequences[&r.seq], &r.p.sequences[&r.seq]) {
            found.push(format!("{k}: cuts at {cuts:?}: joined it is another\n{}  after\n{}", show(&old.sequences[&r.seq]), show(&r.p.sequences[&r.seq])))
        }
    }
    println!("{tally:?}");
    assert!(found.is_empty(), "{} of {n}\n{}", found.len(), found.iter().take(4).cloned().collect::<Vec<_>>().join("\n"));
    if only.is_none() {
        assert!(["in a transition", "in a fade", "clips"].iter().all(|k| tally.get(k).is_some_and(|x| *x >= 8)), "{tally:?}");
    }
}
/// What is left of a fade after a lift begins and ends on the way, as loud as it was there, without a click.
#[test]
fn a_part_of_a_fade_is_as_loud_as_it_was() {
    let mut r = Rig::new(1);
    let m = r.mono(sine(110.0, 0.4, SR as usize * 20));
    let c = r.clip(0, m, 0.0, 4.0, 2.0);
    r.edit(c, |c| (c.fade_in, c.fade_out) = (Time::from_secs(2.0), Time::from_secs(2.0)));
    let before = left(&r.render(0, SR as usize * 4));
    let s = r.seq;
    lift(&mut r.p, s, Time::from_secs(0.8), Time::from_secs(1.2), &[]).unwrap();
    lift(&mut r.p, s, Time::from_secs(2.8), Time::from_secs(3.2), &[]).unwrap();
    let after = left(&r.render(0, SR as usize * 4));
    let k = |t: f64| (t * SR as f64) as usize;
    // (away from the ramps that keep the new edges from clicking)
    for (a, b) in [(0.0, 0.78), (1.22, 2.78), (3.22, 4.0)] {
        assert!(max_diff(&before[k(a)..k(b)], &after[k(a)..k(b)]) < 1e-5, "{a}..{b}");
    }
    assert!(after[k(0.81)..k(1.19)].iter().all(|x| *x == 0.0));
    let (v, i, _) = roughest(&after);
    assert!(v < 2.5e-3, "a click of {v} at {}", i as f64 / SR as f64);
}
/// A crossfade whose clips are cut beside their edit, on one side and on both.
#[test]
fn a_crossfade_goes_over_the_parts_of_its_clips() {
    for align in [0.0, 0.5, 1.0] {
        for cuts in [&[1.95][..], &[2.05], &[1.8, 1.95], &[1.95, 2.05, 2.3], &[1.2, 2.9]] {
            let mut r = Rig::new(1);
            let m = r.media(2, music(5, SR as usize * 16));
            r.clip(0, m, 0.0, 2.0, 3.0);
            let b = r.clip(0, m, 2.0, 2.0, 8.0);
            r.edit(b, |c| c.head = Some(Transition { kind: "audio_fade".into(), dur: Time::SECOND, align, ..Default::default() }));
            let before = r.render(0, SR as usize * 4);
            let s = r.seq;
            for t in cuts {
                split(&mut r.p, s, Time::from_secs(*t), &[], true).unwrap();
            }
            assert!(validate::validate(&r.p).is_empty());
            let (d, at) = apart(&before, &r.render(0, SR as usize * 4));
            assert!(d < 2e-5, "align {align}, cuts {cuts:?}: {d} at frame {at}");
        }
    }
}
