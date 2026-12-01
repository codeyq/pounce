//! Moves by insert close and open time in one edit: linked items stay together, or the track of the one that stays is named (G-97 d).
//! POUNCE_ARRANGE = random edits (default 6 000, 100 000 in release); POUNCE_PLAIN = all tracks with sync lock, the usual settings only.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

fn f(n: i64) -> Time { R24.from_frame(n) }
fn rig(video: usize, audio: usize) -> Rig {
    let mut g = Rig::new(R24);
    let s = g.s;
    for _ in 2..video { add_track(&mut g.p, s, TrackKind::Video, None, "").unwrap(); }
    for _ in 2..audio { add_track(&mut g.p, s, TrackKind::Audio, None, "").unwrap(); }
    g
}
/// Runs an edit; labels of the tracks that did not follow.
fn go<R>(g: &mut Rig, e: impl FnOnce(&mut Project) -> Result<R>) -> Result<Vec<String>> {
    let (_, report) = rippling(RippleOptions::default(), || e(&mut g.p))?;
    g.ok();
    Ok(report.stayed.iter().map(|t| g.seq().track_label(*t)).collect())
}
/// Q-052: the clips that go leave gaps of their own on several tracks. The picture on V3 closes one of them and goes by what opens; its
/// sound on A4, which is no track of the edit, begins inside the time that another gap closes: it goes with its picture.
#[test]
fn a_partner_goes_with_a_picture_on_an_edited_track() {
    let mut g = rig(4, 5);
    let (v1, _) = g.put_on(200, 0, 100, "V1", "A2");
    let x = g.put_v(150, 0, 4, "V3");
    let y = g.put_a(60, 0, 1, "A4");
    // the gap that y leaves is not free on A3
    g.put_a(50, 0, 20, "A3");
    let (v, a) = g.put_on(299, 0, 200, "V3", "A4");
    let s = g.s;
    let stayed = go(&mut g, |p| move_clips(p, s, &[v1, x, y], f(-6), 1, PlaceMode::Insert, false, true)).unwrap();
    let (v, a) = (g.c(v).start, g.c(a).start);
    assert_eq!((v, a), (f(299 - 4 + 240), v), "{stayed:?} {}", g.show());
    assert!(!stayed.contains(&"A4".to_string()), "{stayed:?}");
}
/// The same where the sound has no room: its track is named.
#[test]
fn where_it_has_no_room_its_track_is_named() {
    let mut g = rig(4, 5);
    let (v1, _) = g.put_on(200, 0, 100, "V1", "A2");
    let x = g.put_v(150, 0, 4, "V3");
    let y = g.put_a(60, 0, 1, "A4");
    g.put_a(50, 0, 20, "A3");
    let (v, a) = g.put_on(299, 0, 200, "V3", "A4");
    g.put_a(298, 0, 1, "A4");
    let s = g.s;
    let stayed = go(&mut g, |p| move_clips(p, s, &[v1, x, y], f(-6), 1, PlaceMode::Insert, false, true)).unwrap();
    assert!(g.c(v).start == g.c(a).start || stayed.contains(&"A4".to_string()) || stayed.contains(&"V3".to_string()), "silent: {stayed:?} {}", g.show());
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: i64) -> i64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as i64 % n.max(1)
    }
}
/// Short clips on four tracks of each kind, most of them linked pairs, some at an offset, some groups of three.
fn crowd(r: &mut Rng) -> (Rig, Vec<Id>) {
    let mut g = rig(4, 4);
    let mut all = vec![];
    for _ in 0..4 + r.below(8) {
        let (v, a) = (format!("V{}", 1 + r.below(4)), format!("A{}", 1 + r.below(4)));
        let (at, from, n) = (r.below(120), r.below(300), 1 + r.below(30));
        match r.below(10) {
            0 => all.push(g.put_v(at, from, from + n, &v)),
            1 => all.push(g.put_a(at, from, from + n, &a)),
            2 => {
                let x = [g.put_v(at, from, from + n, &v), g.put_a(at + r.below(12), from, from + 1 + r.below(30), &a)];
                let s = g.s;
                let _ = link(&mut g.p, s, &x);
                all.extend(x);
            }
            k => {
                let x = g.put_on(at, from, from + n, &v, &a);
                all.extend([x.0, x.1]);
                if k == 3 {
                    let y = g.put_a(at, from, from + n, &format!("A{}", 1 + r.below(4)));
                    let s = g.s;
                    let _ = link(&mut g.p, s, &[x.0, y]);
                }
            }
        }
    }
    for l in ["V1", "V2", "V3", "V4", "A1", "A2", "A3", "A4"] {
        if r.below(8) == 0 { g.tm(l).sync_lock = false }
    }
    all.retain(|c| g.seq().clip(*c).is_some());
    (g, all)
}
/// Linked items that lay over each other and moved apart although no track of theirs was named.
fn silent(before: &Sequence, after: &Sequence, stayed: &[Id]) -> Option<String> {
    let place = |s: &Sequence, c: Id| s.find(c).map(|(t, _, c)| (t.id, c.start - c.key_origin, c.start, c.end()));
    let linked: Vec<(Id, Id)> = before.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0).map(|c| (c.link, c.id)).collect();
    for (n, (l, x)) in linked.iter().enumerate() {
        for (_, y) in linked[n + 1..].iter().filter(|o| o.0 == *l) {
            let (Some(x0), Some(y0), Some(x1), Some(y1)) = (place(before, *x), place(before, *y), place(after, *x), place(after, *y)) else { continue };
            let (over, apart) = (x0.2 < y0.3 && y0.2 < x0.3, x1.1 - x0.1 != y1.1 - y0.1);
            let whole = x0.3 - x0.2 == x1.3 - x1.2 && y0.3 - y0.2 == y1.3 - y1.2;
            // a part that was cut off may belong to others
            let one = |c: Id| after.clip(c).map(|c| c.link);
            // of one that runs at another speed the beginning says nothing
            let speed = |s: &Sequence, c: Id| s.clip(c).map(|c| c.speed);
            if [*x, *y].into_iter().any(|c| speed(before, c) != speed(after, c)) { continue }
            let apart = apart && one(*x) == one(*y) && (whole || x1.2 < y1.3 && y1.2 < x1.3);
            if over && apart && ![x1.0, y1.0].iter().any(|t| stayed.contains(t)) {
                let say = |a: (Id, Time, Time, Time), b: (Id, Time, Time, Time)| format!("{} {} -> {}", after.track_label(b.0), R24.to_frame(a.2), R24.to_frame(b.2));
                return Some(format!("{}; {}", say(x0, x1), say(y0, y1)));
            }
        }
    }
    None
}
/// Whatever is moved or taken out, and however the tracks are set: nothing loses its sync without a word.
#[test]
fn no_edit_that_closes_or_opens_time_loses_sync_silently() {
    let n = std::env::var("POUNCE_ARRANGE").ok().and_then(|n| n.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 6_000 } else { 100_000 });
    let mut found: std::collections::BTreeMap<&str, (usize, String)> = Default::default();
    let (mut done, mut changed) = (0, 0);
    for k in 0..n {
        let mut r = Rng(0x9e37_79b9_7f4a_7c15 ^ (k as u64 + 1) << 20);
        (0..8).for_each(|_| _ = r.below(2));
        let (mut g, all) = crowd(&mut r);
        if all.is_empty() { continue }
        let pick: Vec<Id> = (0..1 + r.below(4)).map(|_| all[r.below(all.len() as i64) as usize]).collect();
        let (s, dt, d) = (g.s, f(r.below(80) - 40), r.below(4) as i32 - 1);
        let plain = std::env::var("POUNCE_PLAIN").is_ok();
        if plain { for l in ["V1", "V2", "V3", "V4", "A1", "A2", "A3", "A4"] { g.tm(l).sync_lock = true } }
        let tracks = match if plain { 7 } else { r.below(8) } { 0 => RippleTracks::All, 1 => RippleTracks::Only(vec![]), 2 => RippleTracks::Only(vec![g.tid("V1"), g.tid("A2")]), _ => RippleTracks::Locked };
        let (before, shown) = (g.seq().clone(), g.show());
        let what = ["move", "copy", "remove", "range", "gap", "trim", "trim to", "insert", "paste", "speed"][r.below(10) as usize];
        let what = if r.below(3) == 0 { "move" } else { what };
        let labels = ["V1", "V2", "V3", "V4", "A1", "A2", "A3", "A4"];
        let on: Vec<Id> = if r.below(2) == 0 { vec![] } else { (0..1 + r.below(3)).map(|_| g.tid(labels[r.below(8) as usize])).collect() };
        let gap = g.tid(labels[r.below(8) as usize]);
        let m = g.m;
        let p = &mut g.p;
        let (a, b) = (f(r.below(90)), f(1 + r.below(30)));
        let res = rippling(RippleOptions { tracks: tracks.clone() }, || match what {
            "move" => move_clips(p, s, &pick, dt, d, PlaceMode::Insert, false, true).map(drop),
            "copy" => move_clips(p, s, &pick, dt, d, PlaceMode::Insert, true, true).map(drop),
            "remove" => remove_clips(p, s, &pick, true, true),
            "range" => extract(p, s, a, a + b, &on),
            "trim" => trim(p, s, pick[0], d > 0, dt, true, true).map(drop),
            "trim to" => trim_to(p, s, &pick, a, d > 0, true).map(drop),
            "insert" => place(p, s, &range(m, R24, 0, 20), PlaceMode::Insert, a, on.first().copied(), None, None).map(drop),
            "paste" => copy_clips(p, s, &pick).and_then(|x| paste_clips(p, s, &x, a, PlaceMode::Insert, d)).map(drop),
            "speed" => set_speed(p, s, pick[0], 0.5 + b.0 as f64 / f(20).0 as f64, false, true, false, true),
            _ => close_all_gaps(p, s, gap).map(drop),
        });
        let Ok((_, report)) = res else { continue };
        done += 1;
        changed += (*g.seq() != before) as usize;
        g.ok();
        if let Some(x) = silent(&before, g.seq(), &report.stayed) {
            let e = found.entry(what).or_insert((0, format!("case {k}: {x}\n  {pick:?} dt {} tracks {d} {tracks:?} sync {}\n  {shown}\n  {}", R24.to_frame(dt), before.tracks().map(|t| t.sync_lock as u8 as char as u32).map(|x| x.to_string()).collect::<String>(), g.show())));
            e.0 += 1;
        }
    }
    println!("{done} edits, {changed} of them changed something");
    assert!(found.is_empty(), "{}", found.iter().map(|(w, (n, x))| format!("{n} x {w}: {x}")).collect::<Vec<_>>().join("\n"));
}
/// A pair that runs at another speed stays in sync, also where its sound begins earlier: nobody is named.
#[test]
fn a_pair_at_another_speed_is_not_named() {
    let mut g = rig(2, 2);
    let (v, a) = g.put(80, 100, 140);
    let (w, _) = g.put(200, 300, 320);
    let s = g.s;
    trim(&mut g.p, s, a, true, f(-10), false, false).unwrap();
    let stayed = go(&mut g, |p| set_speed(p, s, v, 2.0, false, true, false, true)).unwrap();
    println!("{}", g.show());
    assert!(stayed.is_empty() && g.c(w).start < f(200) && g.c(a).speed == 2.0 && g.c(a).start != f(70), "{stayed:?} {}", g.show());
}
