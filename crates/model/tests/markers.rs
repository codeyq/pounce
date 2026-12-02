//! V-6, R3 (G-97 g): a marker of the timeline goes with the picture at its frame, and nowhere without it.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

fn f(n: i64) -> Time { R24.from_frame(n) }
fn mark(g: &mut Rig, at: &[i64]) {
    for n in at {
        let id = g.p.new_id();
        g.p.seq_mut(g.s).unwrap().markers.push(Marker { id, t: f(*n), name: format!("m{n}"), ..Default::default() });
    }
    g.p.seq_mut(g.s).unwrap().markers.sort_by_key(|m| (m.t, m.id));
}
/// Where the markers are, by where they were.
fn marks(g: &Rig) -> Vec<(i64, i64)> {
    let mut v: Vec<(i64, i64)> = g.seq().markers.iter().map(|m| (m.name[1..].parse().unwrap(), R24.to_frame(m.t))).collect();
    v.sort();
    v
}
/// V1+A1: A [0,100) B [100,150) C [150,250); V2: a title over B, one over C; A2: narration [10,40) [60,80) [200,230).
fn film() -> (Rig, [(Id, Id); 3], [Id; 2], [Id; 3]) {
    let mut g = Rig::new(R24);
    let x = [g.put(0, 0, 100), g.put(100, 300, 350), g.put(150, 600, 700)];
    let t = [g.put_v(110, 900, 920, "V2"), g.put_v(200, 930, 950, "V2")];
    let n = [g.put_a(10, 710, 740, "A2"), g.put_a(60, 750, 770, "A2"), g.put_a(200, 780, 810, "A2")];
    mark(&mut g, &[0, 5, 50, 99, 100, 115, 149, 150, 205, 249, 250, 300]);
    (g, x, t, n)
}
fn moved(g: &Rig) -> Vec<(i64, i64)> {
    marks(g).into_iter().filter(|(a, b)| a != b).collect()
}
#[test]
fn a_ripple_that_the_picture_does_not_follow_leaves_them() {
    let gap = |p: &mut Project, s: Id, only: bool| rippling(RippleOptions { tracks: if only { RippleTracks::Only(vec![]) } else { RippleTracks::Locked } }, || insert_gap(p, s, f(120), f(48))).map(drop);
    type Op<'a> = Box<dyn Fn(&mut Project, Id) -> Result<()> + 'a>;
    let (g, _, t, n) = film();
    let (a2, v2) = (g.tid("A2"), g.tid("V2"));
    // a gap of the narration or of the titles is closed, a narration goes or is made shorter or longer: V1 has no room, it stays
    let ops: Vec<(&str, Op)> = vec![
        ("close_all_gaps A2", Box::new(move |p, s| close_all_gaps(p, s, a2).map(drop))),
        ("close_gap A2", Box::new(move |p, s| close_gap(p, s, a2, f(50)))),
        ("close_all_gaps V2", Box::new(move |p, s| close_all_gaps(p, s, v2).map(drop))),
        ("ripple_delete narration", Box::new(move |p, s| remove_clips(p, s, &[n[1]], true, true))),
        ("ripple_delete title", Box::new(move |p, s| remove_clips(p, s, &[t[0]], true, true))),
        ("ripple trim narration", Box::new(move |p, s| trim(p, s, n[0], false, f(-10), true, true).map(drop))),
        ("ripple trim title", Box::new(move |p, s| trim(p, s, t[0], true, f(6), true, true).map(drop))),
        ("insert_gap same", Box::new(move |p, s| gap(p, s, true))),
        ("faster narration", Box::new(move |p, s| set_speed(p, s, n[0], 2.0, false, true, false, true))),
    ];
    for (what, op) in ops {
        let (mut g, ..) = film();
        let before = g.track("V1").clips.clone();
        op(&mut g.p, g.s).unwrap_or_else(|e| panic!("{what}: {e}"));
        g.ok();
        assert!(g.track("V1").clips == before && moved(&g).is_empty(), "{what}: {:?} {}", moved(&g), g.show());
    }
    // with a picture that follows
    let (mut g, ..) = film();
    gap(&mut g.p, g.s, false).unwrap();
    // B spans it and stays, with what is marked on it; C goes
    assert_eq!(moved(&g), [(150, 198), (205, 253), (249, 297), (250, 298), (300, 348)], "{}", g.show());
    // an empty timeline
    for (tracks, want) in [(RippleTracks::Only(vec![]), 10), (RippleTracks::Locked, 58)] {
        let mut g = Rig::new(R24);
        mark(&mut g, &[10]);
        let s = g.s;
        rippling(RippleOptions { tracks }, || insert_gap(&mut g.p, s, f(5), f(48))).unwrap();
        assert_eq!(marks(&g), [(10, want)]);
    }
}
#[test]
fn they_go_with_the_picture() {
    let (g, x, t, _) = film();
    let (s, v1) = (g.s, g.tid("V1"));
    // B goes: what was marked on it lies where it was
    let (mut g, ..) = film();
    remove_clips(&mut g.p, s, &[x[1].0], true, true).unwrap();
    assert_eq!(marks(&g), [(0, 0), (5, 5), (50, 50), (99, 99), (100, 100), (115, 100), (149, 100), (150, 100), (205, 155), (249, 199), (250, 200), (300, 250)], "{}", g.show());
    // its head, its tail
    let (mut g, ..) = film();
    trim(&mut g.p, s, x[1].0, true, f(20), true, true).unwrap();
    assert_eq!(marks(&g)[4..8], [(100, 100), (115, 100), (149, 129), (150, 130)], "{}", g.show());
    let (mut g, ..) = film();
    trim(&mut g.p, s, x[1].0, false, f(-20), true, true).unwrap();
    assert_eq!(marks(&g)[4..8], [(100, 100), (115, 115), (149, 130), (150, 130)], "{}", g.show());
    // longer at its head: the picture that was marked moves, and what is marked on it
    let (mut g, ..) = film();
    trim(&mut g.p, s, x[1].0, true, f(-30), true, true).unwrap();
    assert_eq!(marks(&g)[3..8], [(99, 99), (100, 130), (115, 145), (149, 179), (150, 180)], "{}", g.show());
    // B at double speed: what was marked on it keeps its place, or lies at its end
    let (mut g, ..) = film();
    set_speed(&mut g.p, s, x[1].0, 2.0, false, true, false, true).unwrap();
    assert_eq!(marks(&g)[4..8], [(100, 100), (115, 115), (149, 125), (150, 125)], "{}", g.show());
    // also one that begins later than its media
    let (mut g, ..) = film();
    trim(&mut g.p, s, x[1].0, true, f(10), false, true).unwrap();
    set_speed(&mut g.p, s, x[1].0, 2.0, false, true, false, true).unwrap();
    assert_eq!(marks(&g)[4..8], [(100, 100), (115, 115), (149, 130), (150, 130)], "{}", g.show());
    let (mut g, ..) = film();
    trim(&mut g.p, s, x[1].0, true, f(10), false, true).unwrap();
    let at = |t: i64, src: i64| RemapPoint { t: f(t), src: f(src), interp: Interp::Linear, ..Default::default() };
    set_remap_len(&mut g.p, s, x[1].0, vec![at(10, 310), at(30, 320), at(40, 350)], true, None).unwrap();
    assert_eq!(marks(&g)[4..8], [(100, 100), (115, 115), (149, 140), (150, 140)], "{}", g.show());
    // an insert in the middle of B
    let (mut g, ..) = film();
    place(&mut g.p, s, &range(1, R24, 400, 430), PlaceMode::Insert, f(120), None, None, None).unwrap();
    assert_eq!(marks(&g)[4..8], [(100, 100), (115, 115), (149, 179), (150, 180)], "{}", g.show());
    // B is carried behind C, and what is marked on it goes along
    let (mut g, ..) = film();
    move_clips(&mut g.p, s, &[x[1].0], f(150), 0, PlaceMode::Insert, false, true).unwrap();
    assert_eq!(marks(&g)[3..10], [(99, 99), (100, 250), (115, 265), (149, 299), (150, 100), (205, 155), (249, 199)], "{:?} {}", marks(&g), g.show());
    // moved, rolled, slipped, overwritten: no time is opened, no marker moves
    type Op = fn(&mut Project, Id, [(Id, Id); 3]) -> Result<()>;
    let still: [(&str, Op); 5] = [
        ("move", |p, s, x| move_clips(p, s, &[x[2].0], f(400), 0, PlaceMode::Overwrite, false, true).map(drop)),
        ("roll", |p, s, x| roll(p, s, x[0].0, x[1].0, f(12), true).map(drop)),
        ("slide", |p, s, x| slide(p, s, x[1].0, f(12), true).map(drop)),
        ("slip", |p, s, x| slip(p, s, x[1].0, f(12), true).map(drop)),
        ("delete", |p, s, x| remove_clips(p, s, &[x[1].0], false, true)),
    ];
    for (what, op) in still {
        let (mut g, ..) = film();
        op(&mut g.p, s, x).unwrap();
        assert!(moved(&g).is_empty(), "{what}");
    }
    // under a title of its own track: the lowest picture counts; where there is none, the title
    let (mut g, ..) = film();
    remove_clips(&mut g.p, s, &[x[1].0], false, true).unwrap();
    let title = g.c(t[0]).start;
    g.p.track_mut(s, v1).unwrap().sync_lock = false;
    g.tm("A1").sync_lock = false;
    rippling(RippleOptions::default(), || insert_gap(&mut g.p, s, f(105), f(24))).unwrap();
    assert_eq!((g.c(t[0]).start - title, moved(&g)), (f(24), vec![(115, 139)]), "V1 did not follow, the title did: {}", g.show());
    // in a gap that closes: no further than to the end of what lies in front of it
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    g.put(150, 300, 350);
    mark(&mut g, &[99, 105, 130, 149, 150]);
    let t = g.tid("V1");
    close_gap(&mut g.p, g.s, t, f(120)).unwrap();
    assert_eq!(marks(&g), [(99, 99), (105, 100), (130, 100), (149, 100), (150, 100)], "{}", g.show());
    // a timeline of sound alone
    let mut g = Rig::new(R24);
    let (a, b) = (g.put_a(0, 0, 50, "A1"), g.put_a(60, 100, 150, "A1"));
    g.put_a(0, 300, 420, "A2");
    mark(&mut g, &[10, 55, 70, 130]);
    let s = g.s;
    trim(&mut g.p, s, a, false, f(-10), true, true).unwrap();
    // (behind the last sound of all it is A2 that ends there, and stays)
    assert_eq!(marks(&g), [(10, 10), (55, 55), (70, 60), (130, 130)], "{}", g.show());
    remove_clips(&mut g.p, s, &[b], true, true).unwrap();
    g.ok();
}
/// What a moment of a track shows: (clip, source frame).
fn shows(t: &Track, at: Time) -> Option<(Id, Time)> {
    t.at(at).map(|(_, c)| (c.id, c.src_in + (at - c.start)))
}
/// Random films (pictures that differ everywhere), random ripples on any track: every marker is on the picture that it was on, and one whose picture
/// did not move has not moved.
#[test]
fn random_ripples() {
    struct Rng(u64);
    impl Rng {
        fn n(&mut self, n: i64) -> i64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) % n.max(1) as u64) as i64
        }
    }
    let (mut on, mut gone, mut stayed) = (0, 0, 0);
    for seed in 0..1500u64 {
        let mut r = Rng(seed * 977 + 5);
        let mut g = Rig::new(R24);
        let s = g.s;
        // sources never repeat: each place takes the next frames
        let mut src = 0;
        for (v, a, k) in [("V1", "A1", 5), ("V2", "A2", 3)] {
            let mut at = r.n(20);
            for _ in 0..k {
                let n = 8 + r.n(40);
                let alone = r.n(3);
                match alone {
                    0 => { g.put_v(at, src, src + n, v); }
                    1 if v == "V2" => { g.put_a(at, src, src + n, a); }
                    _ => { g.put_on(at, src, src + n, v, a); }
                }
                src += n;
                at += n + if r.n(2) == 0 { 0 } else { r.n(30) };
            }
        }
        for l in ["V1", "V2", "A1", "A2"] {
            g.tm(l).sync_lock = r.n(4) != 0;
        }
        mark(&mut g, &(0..40).map(|k| k * 8 + 3).collect::<Vec<_>>());
        let old = g.p.clone();
        let q = old.seq(s).unwrap().clone();
        let clips: Vec<Id> = q.tracks().flat_map(|t| &t.clips).map(|c| c.id).collect();
        let c = clips[r.n(clips.len() as i64) as usize];
        let track = q.find(c).unwrap().0.id;
        let (t, d) = (f(r.n(260)), f(1 + r.n(30)));
        let what = r.n(9);
        let links = r.n(3) != 0;
        let tracks = match r.n(4) { 0 => RippleTracks::All, 1 => RippleTracks::Only(vec![]), _ => RippleTracks::Locked };
        let done = rippling(RippleOptions { tracks }, || match what {
            0 => remove_clips(&mut g.p, s, &[c], true, links),
            1 => trim(&mut g.p, s, c, false, d - f(15), true, links).map(drop),
            2 => trim(&mut g.p, s, c, true, d - f(15), true, links).map(drop),
            3 => close_gap(&mut g.p, s, track, t),
            4 => close_all_gaps(&mut g.p, s, track).map(drop),
            5 => insert_gap(&mut g.p, s, t, d),
            6 => place(&mut g.p, s, &range(1, R24, 900, 900 + 12), PlaceMode::Insert, t, None, None, None).map(drop),
            7 => extract(&mut g.p, s, t, t + d, &[track]),
            _ => trim_to_with(&mut g.p, s, &[c], t, r.n(2) == 0, true, links),
        });
        if done.is_err() {
            continue;
        }
        g.ok();
        let now = g.seq();
        for m in &q.markers {
            let to = now.markers.iter().find(|x| x.id == m.id).unwrap().t;
            let Some((track, was)) = q.video.iter().find_map(|k| Some((k.id, shows(k, m.t)?))) else { continue };
            let k = now.track(track).unwrap();
            // in the same clip, or in a part that was cut off it
            let holds = |c: &&ClipRef| (c.id == was.0 || q.clip(c.id).is_none()) && c.src_in <= was.1 && was.1 < c.src_in + c.dur;
            let there = k.clips.iter().find(holds).map(|c| c.start + (was.1 - c.src_in));
            match there {
                Some(t) => {
                    assert_eq!(to, t, "seed {seed} op {what}: the marker at {} is at {}, its picture at {}: {} -> {}", R24.to_frame(m.t), R24.to_frame(to), R24.to_frame(t), show(&old, s), g.show());
                    on += 1;
                    stayed += (t == m.t) as usize;
                }
                None => gone += 1,
            }
        }
    }
    println!("{on} with their picture, {stayed} of them where they were, {gone} of which it is gone");
    assert!(on - stayed > 3000 && gone > 500 && stayed > 3000);
}
