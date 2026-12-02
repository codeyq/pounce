//! edit-cleanup-tracks: tracks of pictures put in order. What is seen is the same at every time: the same clips from below to above, with the same transitions
//! between them. (Frames are compared in commands/b_edit.)
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::sync::Arc;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        (self.0 >> 33) % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}
/// A timeline of some tracks: pictures, titles, adjustments, holes, transitions, parts of one clip.
fn world(seed: u64) -> (Project, Id) {
    let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut p = Project::default();
    let m = footage(&mut p, R24, 2000, 0);
    let s = new_sequence(&mut p, "T", R24, 1920, 1080, 0, 1).unwrap();
    let n = 2 + r.below(5) as usize;
    for k in 0..n {
        let id = add_track(&mut p, s, TrackKind::Video, None, "").unwrap();
        let mut at = r.below(60) as i64;
        let busy = 20 + r.below(80);
        while at < 600 {
            let len = 5 + r.below(50) as i64;
            if r.chance(busy) {
                let kind = match r.below(8) { 0 => ClipKind::Title, 1 => ClipKind::Generator, 2 if k > 0 => ClipKind::Adjustment, _ => ClipKind::Media };
                let src = SourceSpec { kind, media: m, generator: if kind == ClipKind::Generator { "solid".into() } else { String::new() }, src_in: (kind == ClipKind::Media).then(|| R24.from_frame(at + 100)), src_out: Some(if kind == ClipKind::Media { R24.from_frame(at + 100 + len) } else { R24.from_frame(len) }), want_audio: false, ..Default::default() };
                let c = place(&mut p, s, &src, PlaceMode::Overwrite, R24.from_frame(at), Some(id), None, None).unwrap().video[0];
                if r.chance(15) && len > 20 {
                    split_clip(&mut p, s, c, R24.from_frame(at + len / 2), false).unwrap();
                }
                for head in [true, false] {
                    if r.chance(25) {
                        let _ = set_transition(&mut p, s, c, head, Some(Transition { kind: "cross_dissolve".into(), dur: R24.from_frame(4), align: [0.0, 0.5, 1.0][r.below(3) as usize], ..Default::default() }));
                    }
                }
            }
            at += len + if r.chance(40) { 0 } else { r.below(30) as i64 };
        }
        let fx = p.new_id();
        let t = p.track_mut(s, id).unwrap();
        match r.below(14) {
            0 => t.muted = true,
            1 => t.fx = vec![Effect::new(fx, "vignette")],
            2 => t.locked = true,
            3 => t.position_lock = true,
            4 if seed % 3 == 0 => t.solo = true,
            _ => {}
        }
        if t.locked {
            unlink_widows(&mut p, s).unwrap();
        }
    }
    (p, s)
}
/// What is seen: at every edge the clips from below to above, and the neighbour of every transition.
type Seen = (Vec<(Time, Vec<Id>)>, Vec<(Id, Option<Id>, Option<Id>)>);
fn seen(s: &Sequence, at: &[Time]) -> Seen {
    let mut trans = vec![];
    for t in &s.video {
        for (i, c) in t.clips.iter().enumerate() {
            let before = t.adjacent_prev(i).filter(|l| c.head.is_some() || pn_model::through::one_source(l, c)).map(|l| l.id);
            let after = t.adjacent_next(i).filter(|n| c.tail.is_some() || pn_model::through::one_source(c, n)).map(|n| n.id);
            trans.push((c.id, before, after));
        }
    }
    trans.sort();
    (at.iter().map(|t| (*t, stack(s, *t))).collect(), trans)
}
/// What each clip is: the same object, and what lies on its track besides (effects of tracks are seen with it).
fn looks(s: &Sequence) -> Vec<(Id, Clip, bool, Vec<Effect>)> {
    let mut v: Vec<_> = s.video.iter().flat_map(|t| t.clips.iter().map(|c| (c.id, (**c).clone(), t.muted, t.fx.clone()))).collect();
    v.sort_by_key(|x| x.0);
    v
}
#[test]
fn what_is_seen_stays_the_same() {
    let (mut did, mut gone, mut made) = ([0; 4], 0, 0);
    for seed in 0..1500 {
        let (p, s) = world(seed);
        let was = p.seq(s).unwrap().clone();
        let mut at: Vec<Time> = was.tracks().flat_map(|t| &t.clips).flat_map(|c| [c.start, c.end(), c.end() - Time(1), c.start + c.dur / 2]).collect();
        at.sort();
        at.dedup();
        let before = seen(&was, &at);
        for (k, how) in [Arrange::Stay, Arrange::Lowest, Arrange::Compact, Arrange::ByKind].into_iter().enumerate() {
            for sweep in [false, true] {
                let mut q = p.clone();
                let o = clean_up(&mut q, s, &Cleanup { arrange: how, remove_empty: sweep, clips: &[] }).unwrap_or_else(|e| panic!("{seed} {how:?}: {e:#}"));
                let now = q.seq(s).unwrap();
                let e = pn_model::validate::validate(&q);
                assert!(e.is_empty(), "{seed} {how:?}: {e:?}");
                let after = seen(now, &at);
                for (x, y) in before.0.iter().zip(&after.0) {
                    assert_eq!(x, y, "{seed} {how:?} {sweep} at {}\n{}\n{}", R24.to_frame(x.0), show(&p, s), show(&q, s));
                }
                for (x, y) in before.1.iter().zip(&after.1) {
                    assert_eq!(x, y, "{seed} {how:?} {sweep}: clip {:?}\n{}\n{}", was.clip(x.0).map(|c| R24.to_frame(c.start)), show(&p, s), show(&q, s));
                }
                assert_eq!(after, before);
                assert_eq!(looks(now), looks(&was), "{seed} {how:?} {sweep}");
                // what is locked is as it was
                for t in was.tracks().filter(|t| was.fixed(t)) {
                    assert_eq!(now.track(t.id), Some(t), "{seed} {how:?}");
                }
                did[k] += (!o.moved.is_empty()) as usize;
                gone += o.removed.len();
                made += o.made.len();
                // those that are said to have moved did, and no other
                for (t, c) in was.video.iter().flat_map(|t| t.clips.iter().map(move |c| (t.id, c.id))) {
                    let on = now.find(c).unwrap().0.id;
                    assert_eq!(on != t, o.moved.contains(&c), "{seed} {how:?} clip {c}");
                }
                if sweep {
                    let left = now.video.iter().filter(|t| t.clips.is_empty() && !o.kept.contains(&t.id)).count();
                    assert!(left == 0 || now.video.len() == left, "{seed} {how:?}: {left} empty tracks are left");
                }
                // done again it finds nothing to do
                let mut again = q.clone();
                let o2 = clean_up(&mut again, s, &Cleanup { arrange: how, remove_empty: sweep, clips: &[] }).unwrap();
                assert!(o2.moved.is_empty() && o2.removed.is_empty() && o2.made.is_empty(), "{seed} {how:?}: again {o2:?}");
            }
        }
    }
    assert!(did[0] == 0 && did[1..].iter().all(|n| *n > 100) && gone > 100 && made > 20, "{did:?} {gone} {made}");
}
fn rig() -> Rig {
    let mut g = Rig::new(R24);
    add_track(&mut g.p, g.s, TrackKind::Video, None, "").unwrap();
    g
}
fn tidy(g: &mut Rig, arrange: Arrange, remove_empty: bool, clips: &[Id]) -> CleanedUp {
    let s = g.s;
    clean_up(&mut g.p, s, &Cleanup { arrange, remove_empty, clips }).unwrap()
}
#[test]
fn lowest_compact_and_kinds_are_what_they_are_called() {
    // two clips of V3 over nothing, one of them over a clip of V1; one of V2 that lies free
    let mut g = rig();
    let a = g.put_v(0, 0, 100, "V1");
    let b = g.put_v(50, 0, 20, "V3");
    let c = g.put_v(200, 0, 50, "V3");
    let d = g.put_v(300, 0, 10, "V2");
    let mut x = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
    let o = tidy(&mut x, Arrange::Lowest, true, &[]);
    x.is("V1 0-100@0 200-250@0 300-310@0 | V2 50-70@0");
    assert!(o.moved.len() == 3 && !o.moved.contains(&a));
    assert_eq!(o.removed.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["V3", "A2"], "one of sound stays: {o:?}");
    // whole tracks: V3 falls onto V2 as far as all of it has room
    let mut x = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
    tidy(&mut x, Arrange::Compact, true, &[]);
    x.is("V1 0-100@0 300-310@0 | V2 50-70@0 200-250@0");
    // only what is named
    let mut x = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
    let o = tidy(&mut x, Arrange::Lowest, false, &[c]);
    x.is("V1 0-100@0 200-250@0 | V2 300-310@0 | V3 50-70@0");
    assert_eq!((o.moved, o.removed.len()), (vec![c], 0));
    // a title and a picture on one track get tracks of their own, the title over what it lies over
    let mut x = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
    let (s, v1, t0) = (x.s, x.tid("V1"), x.f(120));
    let title = place(&mut x.p, s, &SourceSpec { kind: ClipKind::Title, src_out: Some(R24.from_frame(40)), ..Default::default() }, PlaceMode::Overwrite, t0, Some(v1), None, None).unwrap().video[0];
    tidy(&mut x, Arrange::ByKind, true, &[]);
    let on = |c: Id| x.seq().track_label(x.seq().find(c).unwrap().0.id);
    assert_eq!([a, b, c, d, title].map(on), ["V1", "V3", "V1", "V1", "V2"].map(String::from));
}
#[test]
fn what_holds_together_goes_together_and_nothing_new_is_joined() {
    // two clips that dissolve into each other; under the second one lies something: neither falls
    let mut g = rig();
    let a = g.put_v(0, 0, 50, "V2");
    let b = g.put_v(50, 60, 110, "V2");
    g.put_v(60, 0, 10, "V1");
    let s = g.s;
    set_transition(&mut g.p, s, b, true, Some(Transition { kind: "cross_dissolve".into(), dur: R24.from_frame(8), align: 0.5, ..Default::default() })).unwrap();
    assert!(tidy(&mut g, Arrange::Lowest, false, &[]).moved.is_empty());
    // without the dissolve the first one falls
    set_transition(&mut g.p, s, b, true, None).unwrap();
    assert_eq!(tidy(&mut g, Arrange::Lowest, false, &[]).moved, [a]);
    // a clip that fades into nothing must not fall beside one that it would then cross
    let mut g = rig();
    g.put_v(0, 0, 50, "V1");
    let c = g.put_v(50, 200, 250, "V2");
    let s = g.s;
    set_transition(&mut g.p, s, c, true, Some(Transition { kind: "cross_dissolve".into(), dur: R24.from_frame(8), align: 0.0, ..Default::default() })).unwrap();
    assert!(tidy(&mut g, Arrange::Lowest, false, &[]).moved.is_empty(), "{}", g.show());
    // and one that goes on as the other would be one clip with it for the transitions at its ends
    let mut g = rig();
    g.put_v(0, 0, 50, "V1");
    g.put_v(50, 50, 80, "V2");
    assert!(tidy(&mut g, Arrange::Lowest, false, &[]).moved.is_empty(), "{}", g.show());
}
#[test]
fn what_is_set_on_a_track_stays_on_it() {
    let mut g = rig();
    g.put_v(0, 0, 50, "V1");
    g.put_v(100, 0, 50, "V2");
    for set in [|t: &mut Track| t.muted = true, |t: &mut Track| t.solo = true, |t: &mut Track| t.fx = vec![Effect::new(9000, "vignette")], |t: &mut Track| t.locked = true, |t: &mut Track| t.position_lock = true] {
        for on in ["V1", "V2"] {
            let mut x = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
            set(x.tm(on));
            for how in [Arrange::Lowest, Arrange::Compact, Arrange::ByKind] {
                assert!(tidy(&mut x, how, false, &[]).moved.is_empty(), "{how:?} {on}");
            }
        }
    }
    // empty tracks: what is set on them is not thrown away
    let mut x = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
    x.tm("A2").audio.set(schemas::track_audio(), "volume", [-6.0; 4], None).unwrap();
    let (a1, a2) = (x.tid("A1"), x.tid("A2"));
    let o = tidy(&mut x, Arrange::Stay, true, &[]);
    assert_eq!(o.kept, [a2]);
    assert!(o.removed.iter().any(|r| r.0 == a1) && x.seq().track(a2).is_some() && x.seq().video.len() == 2, "{o:?}");
    // what another one listens to is part of the mix
    let mut x = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
    let (a1, a2) = (x.tid("A1"), x.tid("A2"));
    let a = &mut x.tm("A2").audio;
    pn_model::duck::set_source(a, Some(a1));
    let o = tidy(&mut x, Arrange::Stay, true, &[]);
    assert!(o.kept.contains(&a1) && o.kept.contains(&a2), "{o:?}");
    // tracks of a multicam timeline are its angles
    let mut x = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
    Arc::make_mut(x.p.sequences.get_mut(&g.s).unwrap()).multicam = true;
    let s = x.s;
    let e = clean_up(&mut x.p, s, &Cleanup { arrange: Arrange::Lowest, ..Default::default() }).unwrap_err();
    assert!(e.to_string().contains("angles"), "{e}");
}
