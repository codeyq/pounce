//! Captions that are linked to clips go where what they say goes (docs/design/ui-spec.md, G-97 h): whatever opens or closes time, over every frame of sound that is
//! still there stands the caption that stood over it, on every caption track.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::collections::HashMap;

struct Rng(u64);
impl Rng {
    fn range(&mut self, a: i64, b: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        a + (self.0 % (b - a) as u64) as i64
    }
}
/// V1+A1: A [0,100) B [100,150) C [150,250) D [280,380); S1 and S2 with captions all over them, each linked to the clip that most of it lies over.
fn kit(seed: u64, rate: FrameRate) -> (Rig, [(Id, Id); 4]) {
    let mut g = Rig::new(rate);
    let ids = [g.put(0, 0, 100), g.put(100, 300, 350), g.put(150, 600, 700), g.put(280, 850, 950)];
    let mut r = Rng(seed * 7919 + 77);
    let s = g.s;
    let mut n = 0;
    for _ in 0..2 {
        let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
        let mut at = r.range(0, 12);
        while at < 380 {
            let long = if r.range(0, 3) == 0 { r.range(1, 9) } else { r.range(9, 50) };
            let (from, dur) = (g.f(at), g.f(long));
            let mid = at + long / 2;
            // (one that is linked to nothing may be in the way: G-97 b)
            let under = g.track("A1").clips.iter().find(|c| c.start <= g.f(mid) && g.f(mid) < c.end()).map(|c| c.id);
            if let Some(c) = under {
                let id = add_subtitle(&mut g.p, s, Some(t), from, dur, &format!("{n}")).unwrap();
                n += 1;
                link_captions(&mut g.p, s, &[(id, c)]).unwrap();
            }
            at += long + if r.range(0, 2) == 0 { r.range(0, 12) } else { 0 };
        }
    }
    (g, ids)
}
/// For every frame of sound (by its frame in the recording): what stands over it on each caption track, of what is linked to its clip; and of any.
fn said(s: &Sequence) -> Vec<(i64, [String; 2], [String; 2], i64)> {
    let mut out = vec![];
    for c in s.audio.iter().flat_map(|t| &t.clips).filter(|c| c.link != 0) {
        for n in s.rate.to_frame(c.start)..s.rate.to_frame(c.end()) {
            let t = s.rate.from_frame(n);
            let src = s.rate.to_frame(c.source_time(t + s.rate.frame_dur() / 2));
            let over = |i: usize, all: bool| s.subs[i].at(t).filter(|(_, x)| all || x.link == c.link).map_or(String::new(), |(_, x)| x.gen_params.text("text").to_string());
            out.push((src, [over(0, false), over(1, false)], [over(0, true), over(1, true)], n))
        }
    }
    out
}
/// The caption tracks: frames, the text, whose it is (the source frame at which its clip begins).
fn captions(s: &Sequence) -> String {
    let head = |l: Id| s.audio.iter().flat_map(|t| &t.clips).find(|c| c.link == l && l != 0).map_or(-1, |c| s.rate.to_frame(c.src_in));
    let one = |t: &TrackRef| t.clips.iter().map(|c| format!("{}-{}'{}'@{}", s.rate.to_frame(c.start), s.rate.to_frame(c.end()), c.gen_params.text("text"), head(c.link))).collect::<Vec<_>>().join(" ");
    let sound = s.audio[0].clips.iter().map(|c| format!("{}-{}@{}", s.rate.to_frame(c.start), s.rate.to_frame(c.end()), s.rate.to_frame(c.src_in))).collect::<Vec<_>>().join(" ");
    format!("A1 {sound}\nS1 {}\nS2 {}", one(&s.subs[0]), one(&s.subs[1]))
}
type Op = (&'static str, i64, fn(&mut Project, Id, &[(Id, Id); 4], &Rig) -> Result<()>);
fn f(g: &Rig, n: i64) -> Time {
    g.f(n)
}
/// Every edit that opens or closes time, on B, and by how many frames of the recording a caption may be beside its place (of what runs otherwise).
const OPS: &[Op] = &[
    ("ripple delete", 0, |p, s, x, _| remove_clips(p, s, &[x[1].0], true, true)),
    ("a tail, 20", 0, |p, s, x, g| trim(p, s, x[1].0, false, f(g, -20), true, true).map(drop)),
    ("a tail, 45", 0, |p, s, x, g| trim(p, s, x[1].0, false, f(g, -45), true, true).map(drop)),
    ("a tail by its sound", 0, |p, s, x, g| trim(p, s, x[1].1, false, f(g, -33), true, true).map(drop)),
    ("a head, 20", 0, |p, s, x, g| trim(p, s, x[1].0, true, f(g, 20), true, true).map(drop)),
    ("a head, 45", 0, |p, s, x, g| trim(p, s, x[1].0, true, f(g, 45), true, true).map(drop)),
    ("the first head", 0, |p, s, x, g| trim(p, s, x[0].0, true, f(g, 70), true, true).map(drop)),
    ("the first tail", 0, |p, s, x, g| trim(p, s, x[0].0, false, f(g, -90), true, true).map(drop)),
    ("longer", 0, |p, s, x, g| trim(p, s, x[1].0, false, f(g, 20), true, true).map(drop)),
    ("a longer head", 0, |p, s, x, g| trim(p, s, x[1].0, true, f(g, -20), true, true).map(drop)),
    ("in sync, tail", 0, |p, s, x, g| trim_in_sync(p, s, x[1].0, false, f(g, -31), true).map(drop)),
    ("in sync, head", 0, |p, s, x, g| trim_in_sync(p, s, x[1].0, true, f(g, 31), true).map(drop)),
    ("edges, tails of two", 0, |p, s, x, g| trim_set(p, s, &[(x[0].0, false), (x[2].0, false)], TrimBy::Ripple, f(g, -30), true).map(drop)),
    ("edges, a head and a tail", 0, |p, s, x, g| trim_set(p, s, &[(x[1].0, false), (x[2].0, true)], TrimBy::Ripple, f(g, -9), true).map(drop)),
    ("edges, the head", 0, |p, s, x, g| trim_set(p, s, &[(x[1].0, true)], TrimBy::Ripple, f(g, 26), true).map(drop)),
    ("edges, both of one", 0, |p, s, x, g| trim_set(p, s, &[(x[2].0, false), (x[2].0, true)], TrimBy::Ripple, f(g, -20), true).map(drop)),
    ("Q", 0, |p, s, x, g| trim_to_with(p, s, &[x[1].0, x[1].1], f(g, 120), true, true, true)),
    ("W", 0, |p, s, x, g| trim_to_with(p, s, &[x[1].0, x[1].1], f(g, 113), false, true, true)),
    ("W of the picture that is chosen", 0, |p, s, x, g| trim_to_with(p, s, &[x[1].0], f(g, 109), false, true, true)),
    ("insert", 0, |p, s, _, g| place(p, s, &range(1, g.r, 800, 830), PlaceMode::Insert, f(g, 120), None, None, None).map(drop)),
    ("duplicate", 0, |p, s, x, g| move_clips(p, s, &[x[1].0], f(g, 50), 0, PlaceMode::Insert, true, true).map(drop)),
    ("another place", 0, |p, s, x, g| move_clips(p, s, &[x[2].0], f(g, -150), 0, PlaceMode::Insert, false, true).map(drop)),
    ("paste", 0, |p, s, x, g| {
        let c = copy_clips(p, s, &expand_linked(&p.sequences[&s], &[x[1].0]))?;
        paste_clips(p, s, &c, f(g, 250), PlaceMode::Insert, 0).map(drop)
    }),
    ("swap", 0, |p, s, x, _| swap_clips(p, s, x[0].0, x[1].0, true)),
    ("swap back", 0, |p, s, x, _| swap_clips(p, s, x[2].0, x[1].0, true)),
    ("slide", -1, |p, s, x, g| slide(p, s, x[1].0, f(g, 17), true).map(drop)),
    ("roll", 0, |p, s, x, g| roll(p, s, x[1].0, x[2].0, f(g, -22), true).map(drop)),
    ("roll on", 0, |p, s, x, g| roll(p, s, x[0].0, x[1].0, f(g, 26), true).map(drop)),
    ("a tail alone", 0, |p, s, x, g| trim(p, s, x[2].0, false, f(g, -41), false, true).map(drop)),
    ("rolls of two", 0, |p, s, x, g| trim_set(p, s, &[(x[0].0, false), (x[2].0, true)], TrimBy::Roll, f(g, 19), true).map(drop)),
    ("a tail over", 0, |p, s, x, g| trim_set(p, s, &[(x[1].0, false)], TrimBy::Over, f(g, 23), true).map(drop)),
    ("a freeze", 0, |p, s, x, g| insert_freeze(p, s, x[1].0, f(g, 125), f(g, 30)).map(drop)),
    ("ripple overwrite", 0, |p, s, _, g| place(p, s, &range(1, g.r, 720, 730), PlaceMode::RippleOverwrite, f(g, 120), None, None, None).map(drop)),
    ("extract", 0, |p, s, _, g| {
        let t = [p.sequences[&s].video[0].id, p.sequences[&s].audio[0].id];
        extract(p, s, f(g, 110), f(g, 130), &t)
    }),
    ("extract over a cut", 0, |p, s, _, g| {
        let t = [p.sequences[&s].video[0].id, p.sequences[&s].audio[0].id];
        extract(p, s, f(g, 70), f(g, 180), &t)
    }),
    ("extract two", 0, |p, s, _, g| {
        let t = vec![p.sequences[&s].video[0].id, p.sequences[&s].audio[0].id];
        extract_ranges(p, s, &[(f(g, 20), f(g, 33), t.clone()), (f(g, 40), f(g, 72), t.clone()), (f(g, 160), f(g, 290), t)])
    }),
    ("close the gap", 0, |p, s, _, g| {
        let t = p.sequences[&s].video[0].id;
        close_gap(p, s, t, f(g, 260))
    }),
    ("the gap is shorter", 0, |p, s, _, g| {
        let t = p.sequences[&s].video[0].id;
        set_gap(p, s, t, f(g, 260), f(g, 5)).map(drop)
    }),
    ("faster", 4, |p, s, x, _| set_speed(p, s, x[1].0, 2.0, false, true, false, true)),
    ("much faster", 12, |p, s, x, _| set_speed(p, s, x[0].1, 5.0, false, true, false, true)),
    ("slower", 2, |p, s, x, _| set_speed(p, s, x[1].0, 0.5, false, true, false, true)),
    ("faster without a ripple", 4, |p, s, x, _| set_speed(p, s, x[1].0, 2.0, false, false, false, true)),
    ("backwards, faster", 4, |p, s, x, _| set_speed(p, s, x[2].0, 2.0, true, true, false, true)),
    ("a ramp", 0, |p, s, x, g| {
        // (the sound keeps its speed and ends with the picture)
        let pts = [(0, 600), (10, 620), (31, 695)].map(|(t, v)| RemapPoint::new(f(g, t), g.r.from_frame(v))).to_vec();
        set_remap(p, s, x[2].0, pts, true)
    }),
    ("a ramp that the sound takes too", 8, |p, s, x, g| {
        let pts = [(0, 600), (10, 620), (31, 660), (51, 700)].map(|(t, v)| RemapPoint::new(f(g, t), g.r.from_frame(v))).to_vec();
        set_remap_with(p, s, x[2].0, pts.clone(), true, None, true)?;
        set_remap(p, s, x[2].1, pts, false)?;
        Ok(())
    }),
    ("a slow ramp that the sound takes too", 3, |p, s, x, g| {
        let pts = [(0, 600), (60, 630), (90, 660), (170, 700)].map(|(t, v)| RemapPoint::new(f(g, t), g.r.from_frame(v))).to_vec();
        set_remap_with(p, s, x[2].0, pts.clone(), true, None, true)?;
        set_remap(p, s, x[2].1, pts, false)?;
        trim(p, s, x[2].1, false, f(g, 70), false, false).map(drop)
    }),
];
#[test]
fn over_every_frame_of_sound_stands_its_caption() {
    let mut wrong = vec![];
    let mut seen = 0;
    let mut examples: Vec<String> = vec![];
    for rate in [R24, RATES[3], RATES[4]] {
        for seed in 0..60u64 {
            for (what, near, op) in OPS {
                let (mut g, x) = kit(seed, rate);
                // (one track follows by its links alone)
                g.tm("S2").sync_lock = seed % 3 != 0;
                let before = g.p.clone();
                let was = said(g.seq());
                let mut texts: HashMap<i64, [String; 2]> = HashMap::new();
                let mut around: HashMap<i64, [String; 2]> = HashMap::new();
                was.iter().for_each(|(k, v, ..)| drop(texts.insert(*k, v.clone())));
                was.iter().for_each(|(k, _, v, _)| drop(around.insert(*k, v.clone())));
                let rig = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
                let s = g.s;
                let (_, report) = rippling(RippleOptions::default(), || op(&mut g.p, s, &x, &rig)).unwrap_or_else(|e| panic!("{what} ({seed}): {e}"));
                g.ok();
                // captions change nothing of what pictures and sounds do
                let mut bare = before.clone();
                bare.seq_mut(s).unwrap().subs.clear();
                op(&mut bare, s, &x, &rig).unwrap();
                let shape = |p: &Project| p.sequences[&s].video.iter().chain(&p.sequences[&s].audio).map(|t| t.clips.iter().map(|c| (c.start, c.dur, c.source_time(c.start))).collect::<Vec<_>>()).collect::<Vec<_>>();
                if shape(&bare) != shape(&g.p) {
                    wrong.push(format!("pictures and sounds of {what} ({seed}, {:.2})", rate.fps()));
                    if !wrong.iter().rev().skip(1).any(|w| w.starts_with(&format!("pictures and sounds of {what} ("))) {
                        examples.push(format!("{}\n{}\n-- after\n{}\n-- without captions\n{}", wrong.last().unwrap(), captions(&before.sequences[&s]), captions(g.seq()), show(&bare, s)));
                    }
                }
                // (a slide takes time from a neighbour, whose captions stay where they are: they may reach into what comes there)
                for (k, linked, any, n) in if *near < 0 { vec![] } else { said(g.seq()) } {
                    // what comes out longer, or was placed, says nothing that was there
                    let Some(t) = texts.get(&k) else { continue };
                    for i in 0..2 {
                        seen += 1;
                        // (a caption over a cut between two parts of a clip belongs to one of them)
                        let now = if t[i].is_empty() { &linked[i] } else { &any[i] };
                        let close = |d: i64| [&texts, &around].iter().any(|m| m.get(&(k + d)).is_some_and(|v| v[i] == *now));
                        // (a caption begins with a frame)
                        let beside = |d: i64| *near > 0 && g.seq().subs[i].at(g.f(n + d)).is_some_and(|(_, x)| x.gen_params.text("text") == t[i]);
                        if *now != t[i] && !(-near..=*near).any(close) && !beside(1) && !beside(-1) {
                            wrong.push(format!("{what} ({seed}, {:.2}): over frame {k} of the recording, at {n}, S{} says '{}' for '{}' (stayed: {:?})", rate.fps(), i + 1, now, t[i], report.stayed.iter().map(|t| g.seq().track_label(*t)).collect::<Vec<_>>()));
                            if wrong.len() == 1 || !wrong.iter().rev().skip(1).any(|w| w.starts_with(&format!("{what} ("))) {
                                examples.push(format!("{}\n{}\n-- after\n{}", wrong.last().unwrap(), captions(&before.sequences[&s]), captions(g.seq())));
                            }
                            break;
                        }
                    }
                }
                // nothing that says something to what is still there is gone
                assert_eq!(report.gone.len(), before.sequences[&s].subs.iter().flat_map(|t| &t.clips).filter(|c| report.gone.contains(&c.id) && g.seq().clip(c.id).is_none()).count(), "{what}");
            }
        }
    }
    assert!(seen > 1_000_000, "{seen}");
    let mut by: HashMap<String, usize> = HashMap::new();
    wrong.iter().for_each(|w| *by.entry(w.split(" (").next().unwrap().to_string()).or_default() += 1);
    assert!(wrong.is_empty(), "{by:#?}\n{}", examples.join("\n\n"));
}
/// A clip that was made shorter by hand, without a ripple, has a caption that lies behind its end and is still linked. A copy of it that is inserted opens the time that the clip
/// takes ("captions limit nothing: an insert, a removal or a copy does with pictures and sounds what it would do without them"; judged on a5a9f8ab).
#[test]
fn a_caption_behind_its_clip_opens_no_time() {
    let mut wrong = vec![];
    for (what, over, mode, at) in [("behind it", true, PlaceMode::Insert, 200), ("over its end", false, PlaceMode::Insert, 200), ("behind it, over what is there", true, PlaceMode::Overwrite, 110), ("behind it, at the end", true, PlaceMode::Append, 0), ("behind it, on top", true, PlaceMode::PlaceOnTop, 110)] {
        let mut g = Rig::new(R24);
        let (v, a) = g.put(0, 100, 200);
        g.put(100, 600, 800);
        let s = g.s;
        let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
        for (at, dur) in if over { [(10, 30), (70, 20)] } else { [(10, 30), (40, 30)] } {
            let (x, y) = (g.f(at), g.f(dur));
            let id = add_subtitle(&mut g.p, s, Some(t), x, y, "said").unwrap();
            link_captions(&mut g.p, s, &[(id, a)]).unwrap();
        }
        let mut bare = g.p.clone();
        bare.seq_mut(s).unwrap().subs.clear();
        let shape = |p: &Project| p.sequences[&s].video.iter().chain(&p.sequences[&s].audio).filter(|t| !t.clips.is_empty()).map(|t| t.clips.iter().map(|c| (R24.to_frame_round(c.start), R24.to_frame_round(c.end()))).collect::<Vec<_>>()).collect::<Vec<_>>();
        for p in [&mut g.p, &mut bare] {
            trim(p, s, v, false, R24.from_frame(-50), false, true).unwrap();
            let c = copy_clips(p, s, &expand_linked(&p.sequences[&s], &[v])).unwrap();
            paste_clips(p, s, &c, R24.from_frame(at), mode, 0).unwrap();
        }
        println!("{what}: {:?} with captions, {:?} without", shape(&g.p), shape(&bare));
        if shape(&g.p) != shape(&bare) {
            wrong.push(what)
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
/// Captions limit nothing, whatever way a copy goes: what is appended comes behind the pictures also where captions reach further, and a caption that has no room there is on a
/// track beside it; what is copied of a range lies as it lay; a caption that is copied by itself is all of it.
#[test]
fn a_copy_with_captions_goes_where_it_goes_without_them() {
    let f = |g: &Rig, n: i64| g.f(n);
    let shape = |p: &Project, s: Id| p.sequences[&s].video.iter().chain(&p.sequences[&s].audio).map(|t| t.clips.iter().map(|c| (R24.to_frame_round(c.start), R24.to_frame_round(c.end()))).collect::<Vec<_>>()).collect::<Vec<_>>();
    // the end of the pictures is at 300, a caption goes on to 340
    for (what, over, linked) in [("linked to the last clip", 250, true), ("linked to nothing", 250, false), ("behind everything", 320, false)] {
        let mut g = Rig::new(R24);
        let (v, a) = g.put(0, 100, 200);
        let (_, b) = g.put(100, 600, 800);
        let s = g.s;
        let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
        for (at, dur, to) in [(10, 30, a), (over, 340 - over, b)] {
            let (x, y) = (f(&g, at), f(&g, dur));
            let id = add_subtitle(&mut g.p, s, Some(t), x, y, if at == 10 { "said" } else { "long" }).unwrap();
            if at == 10 || linked {
                link_captions(&mut g.p, s, &[(id, to)]).unwrap();
            }
        }
        let mut bare = g.p.clone();
        bare.seq_mut(s).unwrap().subs.clear();
        for p in [&mut g.p, &mut bare] {
            let c = copy_clips(p, s, &expand_linked(&p.sequences[&s], &[v])).unwrap();
            paste_clips(p, s, &c, Time::ZERO, PlaceMode::Append, 0).unwrap();
        }
        g.ok();
        assert_eq!(shape(&g.p, s), shape(&bare, s), "{what}");
        // everything that was said is there, the copy over its clip
        let mut said: Vec<(i64, i64, String)> = g.seq().subs.iter().flat_map(|t| &t.clips).map(|c| (R24.to_frame_round(c.start), R24.to_frame_round(c.end()), c.gen_params.text("text").to_string())).collect();
        said.sort();
        let mut want = vec![(10, 40, "said".to_string()), (over, 340, "long".into()), (310, 340, "said".into())];
        want.sort();
        assert_eq!(said, want, "{what}");
        assert_eq!(g.seq().subs.len(), 2, "{what}");
    }
    // a range that begins and ends with captions beside their clips lies where it lay
    let mut g = Rig::new(R24);
    let (v, a) = g.put(50, 100, 150);
    let s = g.s;
    let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
    for (at, dur) in [(20, 20), (60, 30), (110, 20)] {
        let (x, y) = (f(&g, at), f(&g, dur));
        let id = add_subtitle(&mut g.p, s, Some(t), x, y, "said").unwrap();
        link_captions(&mut g.p, s, &[(id, a)]).unwrap();
    }
    let before = g.p.clone();
    let c = copy_range(&g.p, s, f(&g, 10), f(&g, 140), &[]).unwrap().unwrap();
    let (at, to) = (f(&g, 10), f(&g, 140));
    lift(&mut g.p, s, at, to, &[]).unwrap();
    paste_clips(&mut g.p, s, &c, at, PlaceMode::Overwrite, 0).unwrap();
    let all = |p: &Project| p.sequences[&s].tracks().map(|t| t.clips.iter().map(|c| (c.start, c.dur)).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(all(&g.p), all(&before));
    // and by itself
    let ids: Vec<Id> = before.sequences[&s].subs[0].clips.iter().map(|c| c.id).collect();
    let c = copy_clips(&before, s, &[ids[2]]).unwrap();
    assert_eq!((c["clips"].as_array().unwrap().len(), copied_at(&c)), (1, f(&g, 110)));
    let c = copy_clips(&before, s, &expand_linked(&before.sequences[&s], &[v])).unwrap();
    assert_eq!((c["clips"].as_array().unwrap().len(), copied_at(&c)), (3, f(&g, 50)), "picture, sound and what is said in them");
}
/// One edit after the other, on two caption tracks of which one also has captions that are linked to nothing: pictures and sounds are, after every edit, what they are without
/// captions, and what is refused is refused without them too; everything stays whole (judged on a5a9f8ab).
#[test]
fn many_edits_do_what_they_do_without_captions() {
    let shape = |p: &Project, s: Id| p.sequences[&s].video.iter().chain(&p.sequences[&s].audio).map(|t| t.clips.iter().map(|c| (c.start, c.dur, c.media, c.source_time(c.start), c.speed.to_bits(), c.remap.len())).collect::<Vec<_>>()).collect::<Vec<_>>();
    let (mut done, mut refused) = (0, 0);
    for rate in [R24, RATES[3], RATES[4]] {
        for seed in 0..40u64 {
            let (mut g, x) = kit(seed, rate);
            let s = g.s;
            // captions of nobody, in the gaps of S1
            let mut r = Rng(seed * 31 + 5);
            let t = g.seq().subs[0].id;
            for at in (3..370).step_by(29) {
                let (a, b) = (g.f(at), g.f(at + r.range(2, 8)));
                if g.seq().subs[0].clips.iter().all(|c| c.end() <= a || c.start >= b) {
                    add_subtitle(&mut g.p, s, Some(t), a, b - a, "nobody").unwrap();
                }
            }
            g.tm("S2").sync_lock = seed % 3 != 0;
            let mut bare = g.p.clone();
            bare.seq_mut(s).unwrap().subs.clear();
            let mut log: Vec<&str> = vec![];
            for _ in 0..14 {
                let (what, _, op) = &OPS[r.range(0, OPS.len() as i64) as usize];
                let rig = Rig { p: g.p.clone(), s, m: g.m, r: g.r };
                let (mut a, mut b) = (g.p.clone(), bare.clone());
                let (x1, x2) = (op(&mut a, s, &x, &rig), op(&mut b, s, &x, &rig));
                log.push(what);
                // (what cannot be done of an edit that has gone before is refused both ways)
                assert_eq!(x1.is_ok(), x2.is_ok(), "{log:?} ({seed}, {:.2}): {:?} with captions, {:?} without", rate.fps(), x1.err().map(|e| e.to_string()), x2.err().map(|e| e.to_string()));
                if x1.is_err() {
                    refused += 1;
                    log.pop();
                    continue;
                }
                done += 1;
                (g.p, bare) = (a, b);
                assert_eq!(shape(&g.p, s), shape(&bare, s), "{log:?} ({seed}, {:.2})\n{}", rate.fps(), captions(g.seq()));
                let bad = pn_model::validate::validate(&g.p);
                assert!(bad.is_empty(), "{log:?} ({seed}): {bad:?}");
                // a part of a recording has one caption of a text on a track: nothing is there twice but what was copied
                for t in &g.seq().subs {
                    assert!(t.clips.windows(2).all(|w| w[0].end() <= w[1].start), "{log:?} ({seed})");
                }
            }
        }
    }
    println!("{done} edits, {refused} refused");
    assert!(done > 800, "{done}");
}
/// The words of a caption light up when they are said, after a part of it went and after its clip was made faster or slower.
#[test]
fn words_of_captions_are_lit_when_they_are_said() {
    let kit = || {
        let mut g = Rig::new(R24);
        let (v, a) = g.put(0, 100, 300);
        g.put(200, 600, 700);
        let s = g.s;
        let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
        let mut ids = vec![];
        for (at, dur) in [(10, 40), (60, 100), (170, 24)] {
            let (x, y) = (g.f(at), g.f(dur));
            let id = add_subtitle(&mut g.p, s, Some(t), x, y, "one two three four").unwrap();
            link_captions(&mut g.p, s, &[(id, a)]).unwrap();
            let f = |n: i64| R24.from_frame(n);
            g.p.clip_mut(s, id).unwrap().words = (0..4).map(|k| transcript::CaptionWord { t: f(k * dur / 4), dur: f(dur / 4 - 1), text: format!("w{k}") }).collect();
            ids.push(id);
        }
        (g, v, ids)
    };
    // the source frame that is heard when a word begins and ends, by the word
    let said = |g: &Rig, ids: &[Id]| {
        let mut out: Vec<(usize, String, i64, i64)> = vec![];
        for (n, id) in ids.iter().enumerate() {
            let Some(c) = g.seq().clip(*id) else { continue };
            let sound = |t: Time| g.track("A1").clips.iter().find(|a| a.start <= t && t < a.end()).map_or(-1, |a| R24.to_frame(a.source_time(t)));
            for w in &c.words {
                let (a, b) = (c.start + (w.t - c.key_origin), c.start + (w.t + w.dur - c.key_origin));
                out.push((n, w.text.clone(), sound(a), sound(b - Time(1))))
            }
        }
        out
    };
    let (g, _, ids) = kit();
    let was = said(&g, &ids);
    type Do = fn(&mut Project, Id, Id) -> Result<()>;
    let ops: [(&str, i64, Do); 5] = [
        ("twice as fast", 2, |p, s, v| set_speed(p, s, v, 2.0, false, true, false, true)),
        ("half as fast", 1, |p, s, v| set_speed(p, s, v, 0.5, false, true, false, true)),
        ("cut out of the middle", 0, |p, s, _| {
            let t = [p.sequences[&s].video[0].id, p.sequences[&s].audio[0].id];
            extract(p, s, R24.from_frame(90), R24.from_frame(115), &t)
        }),
        ("a head", 0, |p, s, v| trim(p, s, v, true, R24.from_frame(75), true, true).map(drop)),
        ("a tail", 0, |p, s, v| trim(p, s, v, false, R24.from_frame(-60), true, true).map(drop)),
    ];
    for (what, near, op) in ops {
        let (mut g, v, ids) = kit();
        let s = g.s;
        op(&mut g.p, s, v).unwrap_or_else(|e| panic!("{what}: {e}"));
        g.ok();
        let there: Vec<i64> = g.track("A1").clips.iter().flat_map(|a| (R24.to_frame(a.start)..R24.to_frame(a.end())).map(|n| R24.to_frame(a.source_time(R24.from_frame(n))))).collect();
        let now = said(&g, &ids);
        let mut seen = 0;
        for (n, w, a, b) in &was {
            // (a word of which all is heard)
            if !(*a..=*b).all(|x| there.iter().any(|y| (x - y).abs() <= near)) {
                continue;
            }
            let Some(x) = now.iter().find(|x| (x.0, &x.1) == (*n, w)) else { panic!("{what}: the word {w} of caption {n} is gone") };
            seen += 1;
            assert!((x.2 - a).abs() <= near + 1 && (x.3 - b).abs() <= near + 1, "{what}: {w} of caption {n} is lit at {} to {} of the recording, it is said at {a} to {b}", x.2, x.3);
        }
        assert!(seen >= 5, "{what}: {seen}");
    }
}
/// Captions by text, start and end in frames.
fn at(g: &Rig) -> Vec<(String, i64, i64)> {
    g.seq().subs.iter().flat_map(|t| &t.clips).map(|c| (c.gen_params.text("text").to_string(), g.r.to_frame(c.start), g.r.to_frame(c.end()))).collect()
}
fn caption(g: &mut Rig, track: Id, a: i64, b: i64, text: &str, of: Id) -> Id {
    let (s, x, y) = (g.s, g.f(a), g.f(b - a));
    let id = add_subtitle(&mut g.p, s, Some(track), x, y, text).unwrap();
    if of != 0 {
        link_captions(&mut g.p, s, &[(id, of)]).unwrap();
    }
    id
}
fn is(v: &[(&str, i64, i64)]) -> Vec<(String, i64, i64)> {
    v.iter().map(|x| (x.0.to_string(), x.1, x.2)).collect()
}
/// One that is linked to nothing stays; it ends where the first of those that go with their clips begins, and where nothing of it would be left the track stays and is
/// named (G-97 b).
#[test]
fn a_caption_of_nobody_makes_room() {
    for (a, b, want, stays) in [(90, 120, 110, false), (104, 130, 110, false), (110, 140, 140, true), (40, 60, 60, false)] {
        let mut g = Rig::new(R24);
        let (first, second) = (g.put(0, 0, 150), g.put(150, 300, 400));
        let s = g.s;
        let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
        caption(&mut g, t, a, b, "note", 0);
        caption(&mut g, t, 155, 180, "x", second.1);
        let before = at(&g);
        let (_, r) = rippling(RippleOptions::default(), || trim(&mut g.p, s, first.0, false, R24.from_frame(-45), true, true)).unwrap();
        g.ok();
        if stays {
            assert_eq!((at(&g), r.stayed.len(), r.shortened.len()), (before, 1, 0));
        } else {
            assert_eq!(at(&g), is(&[("note", a, want), ("x", 110, 135)]), "{a} to {b}");
            assert_eq!((r.stayed.len(), r.shortened.len(), r.gone.len()), (0, (want < b) as usize, 0));
        }
    }
}
/// What is said while the time under another track closes is whole: the captions of a voice that spans the edit.
#[test]
fn captions_of_a_voice_that_spans_the_edit_stay_whole() {
    for head in [false, true] {
        let mut g = Rig::new(R24);
        let (first, second) = (g.put(0, 0, 100), g.put(100, 300, 400));
        let voice = g.put_on(60, 600, 740, "V2", "A2");
        let s = g.s;
        let t = [0, 1].map(|_| add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap());
        caption(&mut g, t[0], 70, 98, "a", first.1);
        caption(&mut g, t[0], 125, 150, "b", second.1);
        caption(&mut g, t[1], 85, 130, "voice", voice.1);
        let (clip, d) = if head { (second.0, 15) } else { (first.0, -15) };
        let (_, r) = rippling(RippleOptions::default(), || trim(&mut g.p, s, clip, head, R24.from_frame(d), true, true)).unwrap();
        g.ok();
        let a = if head { 98 } else { 85 };
        assert_eq!(at(&g), is(&[("a", 70, a), ("b", 110, 135), ("voice", 85, 130)]), "{head}");
        assert_eq!((g.c(voice.1).start, r.shortened.len()), (g.f(60), !head as usize));
    }
}
/// A split edit: captions end where the sound of their clip does, not its picture.
#[test]
fn captions_of_a_split_edit_end_with_its_sound() {
    let mut g = Rig::new(R24);
    let (first, second) = (g.put(0, 0, 100), g.put(100, 300, 400));
    let s = g.s;
    roll(&mut g.p, s, first.1, second.1, R24.from_frame(20), false).unwrap();
    let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
    caption(&mut g, t, 60, 92, "one", first.1);
    caption(&mut g, t, 95, 118, "two", first.1);
    caption(&mut g, t, 122, 150, "three", second.1);
    trim(&mut g.p, s, first.0, false, R24.from_frame(-15), true, true).unwrap();
    g.ok();
    assert_eq!(at(&g), is(&[("one", 60, 92), ("two", 95, 105), ("three", 107, 135)]), "{}", g.show());
}
/// Two stretches out of one caption: what is left of it stands where most of it is said, and belongs to that part of its clip.
#[test]
fn a_caption_that_loses_two_stretches_belongs_to_the_longest_rest() {
    let mut g = Rig::new(R24);
    let a = g.put(0, 0, 100);
    let s = g.s;
    let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
    let id = caption(&mut g, t, 12, 50, "x", a.1);
    let on = vec![g.tid("V1"), g.tid("A1")];
    let f = |n| R24.from_frame(n);
    extract_ranges(&mut g.p, s, &[(f(20), f(30), on.clone()), (f(35), f(45), on)]).unwrap();
    g.is("V1 0-20@0 20-25@30 25-80@45 | A1 0-20@0 20-25@30 25-80@45 | S1 12-30");
    assert_eq!(g.c(id).link, g.track("A1").clips[0].link);
    // and where it is said at the end
    let mut g = Rig::new(R24);
    let a = g.put(0, 0, 100);
    let s = g.s;
    let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
    let id = caption(&mut g, t, 17, 80, "x", a.1);
    let on = vec![g.tid("V1"), g.tid("A1")];
    extract_ranges(&mut g.p, s, &[(f(20), f(30), on.clone()), (f(35), f(45), on)]).unwrap();
    assert_eq!((at(&g), g.c(id).link), (is(&[("x", 17, 60)]), g.track("A1").clips[2].link));
}
/// A locked track of captions: what is linked to the clip stops the edit, what only reaches into the time that closes does not and stays (G-97 e).
#[test]
fn locked_captions() {
    let kit = |of: usize| {
        let mut g = Rig::new(R24);
        let clips = [g.put(0, 0, 100), g.put(100, 300, 400)];
        let s = g.s;
        let t = add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap();
        caption(&mut g, t, 80, 112, "x", clips[of].1);
        g.tm("S1").locked = true;
        (g, clips)
    };
    let (mut g, c) = kit(0);
    let (s, before) = (g.s, at(&g));
    trim(&mut g.p, s, c[1].0, false, R24.from_frame(-30), true, true).unwrap();
    assert_eq!(at(&g), before);
    let (_, r) = rippling(RippleOptions::default(), || trim(&mut g.p, s, c[1].0, true, R24.from_frame(20), true, true)).unwrap();
    g.ok();
    assert_eq!((at(&g), r.shortened.len() + r.gone.len()), (before, 0));
    let (mut g, c) = kit(1);
    let (s, before) = (g.s, g.p.clone());
    let e = trim(&mut g.p, s, c[1].0, true, R24.from_frame(20), true, true).unwrap_err().to_string();
    assert!(e.contains("S1") && e.contains("locked") && g.p == before, "{e}");
}
