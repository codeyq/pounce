//! fast-pace-check: long and short shots, jump cuts and what is shown twice, on timelines that are made so that the answer is known.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::cut_pace::{Limits, Pace, check, shots};
use pn_model::*;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
const LIMITS: Limits = Limits { long: Time(Time::SECOND.0 * 4), short: Time(Time::SECOND.0 / 2) };
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        (self.0 >> 33) as usize % n.max(1)
    }
}
/// The answer, worked out frame by frame and without the code that is tested.
fn by_frames(p: &Project, s: &Sequence, l: Limits) -> std::collections::BTreeSet<(i64, &'static str)> {
    let n = s.rate.to_frame(s.duration());
    let top = |k: i64| -> Option<&ClipRef> {
        let t = f(k);
        s.video.iter().rev().filter(|x| !x.muted).filter_map(|x| x.at(t).map(|y| y.1)).find(|c| c.enabled && !matches!(c.kind, ClipKind::Title | ClipKind::Adjustment))
    };
    // which frame of which recording, and how it lies
    let shows = |k: i64| top(k).map(|c| {
        let v = |id: &str| c.video.value(schemas::clip_video(), id, c.local_time(f(k)));
        let src = if c.kind == ClipKind::Media { p.media[&c.media].info.video[0].rate.to_frame(c.source_time(f(k))) } else { -1 };
        (c.kind as u8, c.media, src, v("zoom"), v("position"), c.id)
    });
    let frames: Vec<_> = (0..n).map(shows).collect();
    let mut runs: Vec<(i64, i64)> = vec![];
    for k in 0..n {
        let Some(x) = &frames[k as usize] else { continue };
        let on = k > 0 && frames[k as usize - 1].as_ref().is_some_and(|y| {
            if x.0 != 0 { return y.5 == x.5 }
            (y.0, y.1, y.3, y.4) == (x.0, x.1, x.3, x.4) && ((x.2 - y.2 == 1) || y.5 == x.5)
        });
        match runs.last_mut() {
            Some(r) if on && r.1 == k => r.1 = k + 1,
            _ => runs.push((k, k + 1)),
        }
    }
    let mut out = std::collections::BTreeSet::new();
    let media = |r: &(i64, i64)| frames[r.0 as usize].as_ref().unwrap();
    for (i, r) in runs.iter().enumerate() {
        let len = f(r.1) - f(r.0);
        if len > l.long { out.insert((r.0, "long")); }
        if len < l.short { out.insert((r.0, "short")); }
        let x = media(r);
        if x.0 != 0 { continue }
        if let Some(q) = i.checked_sub(1).map(|j| &runs[j]).filter(|q| q.1 == r.0) {
            let y = frames[q.1 as usize - 1].as_ref().unwrap();
            let near = |a: f32, b: f32| (a - b).abs() <= 0.15 * a.abs().max(b.abs());
            if (y.0, y.1) == (x.0, x.1) && near(x.3[0], y.3[0]) && near(x.3[1], y.3[1]) && (x.4[0] - y.4[0]).hypot(x.4[1] - y.4[1]) < 0.05 * s.width as f32 {
                out.insert((r.0, "jump_cut"));
            }
        }
        let set = |r: &(i64, i64)| (r.0..r.1).filter_map(|k| frames[k as usize].as_ref().map(|x| x.2)).collect::<std::collections::BTreeSet<_>>();
        let mine = set(r);
        if runs.iter().enumerate().any(|(j, q)| j != i && media(q).0 == 0 && media(q).1 == x.1 && set(q).intersection(&mine).count() > 1) {
            out.insert((r.0, "repeated"));
        }
    }
    out
}
#[test]
fn the_flagged_ones_are_those_that_the_frames_say() {
    let (mut kinds, mut worlds) = (std::collections::BTreeMap::<&str, usize>::new(), 0);
    for seed in 0..600u64 {
        let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut p = Project::default();
        let m = [footage(&mut p, R24, 3000, 0), footage(&mut p, R24, 3000, 0)];
        let s = new_sequence(&mut p, "T", R24, 1920, 1080, 2, 0).unwrap();
        let (v1, v2) = (p.sequences[&s].video[0].id, p.sequences[&s].video[1].id);
        let mut at = 0;
        let mut last = (0usize, 0i64);
        for _ in 0..4 + r.below(8) {
            let len = [5 + r.below(8) as i64, 14 + r.below(70) as i64, 97 + r.below(40) as i64][r.below(3)];
            // a part that goes on from the last one, some of what was there, or another one
            let (k, from) = match r.below(6) { 0 => last, 1 => (last.0, (last.1 - 30).max(0)), 2 => (last.0, last.1 + 40), _ => (r.below(2), 100 * r.below(20) as i64) };
            let src = SourceSpec { want_audio: false, ..range(m[k], R24, from, from + len) };
            let c = place(&mut p, s, &src, PlaceMode::Overwrite, f(at), Some(v1), None, None).unwrap().video[0];
            match r.below(8) {
                0 => p.clip_mut(s, c).unwrap().video.set(schemas::clip_video(), "zoom", [1.4, 1.4, 0.0, 0.0], None).unwrap(),
                1 => p.clip_mut(s, c).unwrap().video.set(schemas::clip_video(), "zoom", [1.1, 1.1, 0.0, 0.0], None).unwrap(),
                2 => p.clip_mut(s, c).unwrap().video.set(schemas::clip_video(), "position", [300.0, 0.0, 0.0, 0.0], None).unwrap(),
                _ => {}
            }
            last = (k, from + len);
            at += len + if r.below(5) == 0 { 10 } else { 0 };
        }
        // a cutaway, a title and an adjustment over it
        for kind in [ClipKind::Media, ClipKind::Title, ClipKind::Adjustment, ClipKind::Generator] {
            if r.below(2) == 0 {
                let n = 8 + r.below(60) as i64;
                let src = SourceSpec { kind, media: m[1], generator: if kind == ClipKind::Generator { "solid".into() } else { String::new() }, src_in: (kind == ClipKind::Media).then(|| f(2500)), src_out: Some(f(if kind == ClipKind::Media { 2500 + n } else { n })), want_audio: false, ..Default::default() };
                place(&mut p, s, &src, PlaceMode::Overwrite, f(r.below(at as usize) as i64), Some(v2), None, None).unwrap();
            }
        }
        // a cut that shows on is none
        let t = f(r.below(at as usize) as i64);
        let _ = split(&mut p, s, t, &[v1], false);
        let q = p.sequences[&s].clone();
        let (list, flags) = check(&q, LIMITS);
        let mine: std::collections::BTreeSet<(i64, &str)> = flags.iter().map(|x| (R24.to_frame(list[x.shot].from), x.what.id())).collect();
        let want = by_frames(&p, &q, LIMITS);
        assert_eq!(mine, want, "{seed}\n{}", show(&p, s));
        for x in &flags {
            *kinds.entry(x.what.id()).or_default() += 1;
            assert_eq!(x.with.is_some(), matches!(x.what, Pace::Jump | Pace::Repeat), "{x:?}");
        }
        worlds += 1;
    }
    assert!(worlds == 600 && Pace::IDS.iter().all(|k| kinds.get(k).is_some_and(|n| *n > 200)), "{kinds:?}");
}
#[test]
fn limits_are_what_is_longer_and_shorter() {
    let mut g = Rig::new(R24);
    g.put_v(0, 0, 96, "V1");
    g.put_v(96, 200, 297, "V1");
    g.put_v(193, 400, 412, "V1");
    g.put_v(205, 500, 511, "V1");
    let (_, v) = check(g.seq(), LIMITS);
    let of = |what| v.iter().filter(|x| x.what == what).map(|x| x.shot).collect::<Vec<_>>();
    assert_eq!((of(Pace::Long), of(Pace::Short)), (vec![1], vec![3]), "four seconds are not longer than four, half a second not shorter than half");
    assert_eq!(of(Pace::Jump), [1, 2, 3]);
    assert!(of(Pace::Repeat).is_empty());
    assert_eq!(shots(g.seq()).len(), 4);
    // hidden and disabled pictures are not seen
    g.tm("V1").muted = true;
    assert!(shots(g.seq()).is_empty());
}
