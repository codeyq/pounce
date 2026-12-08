//! Two hands on one gapless film, all of it : every two of the forty-four things of judge 48b, and days of several of them by chance. What must come of it is judge 48b's measure: where it is the
//! same which of two was done first, the first taken back leaves what the second alone makes, and two files come together as one after the other. Or it is refused, or asked, with the reason.
//! What three states of a film cannot say is told below (`Pair::as_well`).
#[path = "judge48b_days.rs"]
mod days;
use days::{DEEDS, Film, film, view};
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::json;

const RATE: FrameRate = FrameRate::new(25, 1);
fn fr(t: Time) -> i64 {
    RATE.to_frame_round(t)
}
fn does(k: &Film, actor: &str, d: usize, shot: usize) -> bool {
    let Some((tool, a)) = DEEDS[d].1(k, shot) else { return false };
    let at = k.app.engine.doc.position().1;
    k.app.call(&Ctx { actor, ..Ctx::none() }, tool, a).is_ok() && k.app.engine.doc.position().1 != at
}
type Step = (&'static str, usize, usize);
/// The film after these, one after the other, or none.
fn after(k: &Film, p: &Project, l: &[Step]) -> Option<Project> {
    k.app.engine.doc.reset(p.clone());
    l.iter().all(|(who, d, shot)| does(k, who, *d, *shot)).then(|| (*k.app.project()).clone())
}
fn told(l: &[Step]) -> String {
    l.iter().map(|(who, d, i)| format!("{who}: {} (c{i})", DEEDS[*d].0)).collect::<Vec<_>>().join(", ")
}
fn differs(now: &[String], want: &[String]) -> String {
    let less = |x: &[String], y: &[String]| x.iter().filter(|l| !y.contains(l)).cloned().collect::<Vec<_>>();
    format!("is: {:#?}\nshould be: {:#?}", less(now, want), less(want, now))
}
/// What is wrong with a film, whoever made it: a gap, sound out of time with its picture.
fn wrong(p: &Project, s: Id) -> Vec<String> {
    let q = p.seq(s).unwrap();
    let mut out = validate::validate(p);
    let mut at = Time::ZERO;
    for v in &q.video[0].clips {
        if v.start != at {
            out.push(format!("'{}' begins at {} and not at {}", v.name, fr(v.start), fr(at)))
        }
        at = v.end();
        let plain = |c: &Clip| c.speed == 1.0 && !c.reverse && !c.freeze && c.remap.is_empty();
        for x in q.audio.iter().flat_map(|t| &t.clips).filter(|x| x.link != 0 && x.link == v.link && x.media == v.media && plain(x) && plain(v)) {
            let late = (x.start - x.src_in) - (v.start - v.src_in);
            if late.0 != 0 {
                out.push(format!("the sound of '{}' is {} frames late", v.name, fr(late)))
            }
        }
    }
    out
}
/// The shots in order, and over which picture everything else lies, and where.
fn lies(p: &Project, s: Id) -> (Vec<String>, Vec<String>) {
    let q = p.seq(s).unwrap();
    let v = &q.video[0].clips;
    let name = |c: &Clip| format!("{} {} +{}", c.name, fr(c.src_in), fr(c.dur));
    let over = |t: Time| v.iter().find(|c| c.contains(t)).map_or("nothing".to_string(), |c| format!("{} at {}", name(c), fr(t - c.start)));
    let mut out: Vec<String> = q.video[1..].iter().chain(&q.audio).chain(&q.subs).flat_map(|t| &t.clips).map(|c| format!("{} over {}", name(c), over(c.start))).collect();
    out.extend(q.markers.iter().map(|m| format!("{} over {}", m.name, over(m.t))));
    out.sort();
    (v.iter().map(|c| name(c)).collect(), out)
}
/// What is there instead is as right.
struct Pair<'a> {
    k: &'a Film,
    base: &'a Project,
    pa: &'a Project,
    pb: &'a Project,
    ab: &'a Project,
    names: (&'a str, &'a str),
    undo: bool,
}
impl Pair<'_> {
    fn as_well(&self, now: &Project, want: &Project) -> bool {
        let s = self.k.s;
        let (is, should) = (view(now, s), view(want, s));
        // both did the same: it is done once (and what both took back is back)
        let (va, vb) = (view(self.pa, s), view(self.pb, s));
        let (x, y) = self.names;
        if va == vb && (is == va || self.undo && is == view(self.base, s)) || x == y && (x == "two shots cut to the beat" || x == "the song shorter") {
            return true;
        }
        // two things in one place: which of them comes first nobody said
        let ((l, o), (m, p)) = (lies(now, s), lies(want, s));
        let apart: Vec<usize> = (0..l.len().min(m.len())).filter(|i| l[*i] != m[*i]).collect();
        if o == p && l.len() == m.len() && matches!(apart[..], [i, j] if j == i + 1 && l[i] == m[j] && l[j] == m[i]) {
            return true;
        }
        if !self.undo {
            return false;
        }
        // what the second put over a picture lies over that picture still, where the first had taken something out before it
        let new = |p: &Project| lies(p, s).1.into_iter().filter(|x| x.starts_with("new ") || x.starts_with("over 2 ")).collect::<Vec<_>>();
        let less = |x: &[String], y: &[String]| x.iter().filter(|l| !y.contains(l)).count();
        let put = y == "a title over it" || y == "what lies over it onto the next";
        let under = |p: &Project| { let q = p.seq(s).unwrap(); let t = q.video[1..].iter().flat_map(|t| &t.clips).find(|c| c.name.starts_with("new") || y != "a title over it" && c.name == "over 2").map(|c| c.start)?; q.video[0].clips.iter().find(|c| c.contains(t)).map(|c| (c.name.clone(), fr(c.source_time(t)))) };
        if put && less(&is, &should) == 1 && !new(now).is_empty() && under(now) == under(self.ab) {
            return true;
        }
        // sound that comes back where its neighbour goes on meanwhile: both are heard
        x == "its sound gone" && y.starts_with("its sound ") && less(&is, &should) == 1
    }
}
/// **All of them with each other**, on the same shot, its neighbours and one far away.
#[test]
fn every_two_things_that_people_do() {
    let k = film(true);
    let p = (*k.app.project()).clone();
    let (mut bad, mut n) = (vec![], [0usize; 6]);
    for a in 0..DEEDS.len() {
        for b in 0..DEEDS.len() {
            for j in [1, 2, 3, 4, 6] {
                let (x, y): (Step, Step) = (("person", a, 3), ("agent:t", b, j));
                let (Some(pa), Some(pb)) = (after(&k, &p, &[x]), after(&k, &p, &[y])) else { continue };
                let Some(ba) = after(&k, &p, &[y, x]) else { continue };
                let Some(ab) = after(&k, &p, &[x, y]) else { continue };
                let free = view(&ab, k.s) == view(&ba, k.s);
                let what = told(&[x, y]);
                let pair = |undo| Pair { k: &k, base: &p, pa: &pa, pb: &pb, ab: &ab, names: (DEEDS[a].0, DEEDS[b].0), undo };
                // the first is taken back from under the second
                match k.run("person", "history", json!({"op": "undo", "actor": "person"})) {
                    Err(e) => {
                        n[1] += 1;
                        if !format!("{e:#}").contains("cannot be taken back by itself, later steps build on it: ") {
                            bad.push(format!("{what}: {e:#}"))
                        }
                    }
                    Ok(_) => {
                        let now = (*k.app.project()).clone();
                        n[0] += 1;
                        bad.extend(wrong(&now, k.s).first().filter(|_| wrong(&ab, k.s).is_empty()).map(|w| format!("{what}, taken back: {w}")));
                        if free && view(&now, k.s) != view(&pb, k.s) {
                            n[2] += 1;
                            if !pair(true).as_well(&now, &pb) {
                                bad.push(format!("{what}, taken back: {}", differs(&view(&now, k.s), &view(&pb, k.s))))
                            }
                        }
                    }
                }
                let j = ways::join(&p, &pa, &pb, &|_| None).unwrap_or_else(|e| panic!("{what}: {e:#}"));
                if !j.open.is_empty() {
                    n[4] += 1;
                    continue;
                }
                n[3] += 1;
                bad.extend(wrong(&j.p, k.s).first().filter(|_| wrong(&ab, k.s).is_empty()).map(|w| format!("{what}, two files: {w}")));
                if free && view(&j.p, k.s) != view(&ab, k.s) {
                    n[5] += 1;
                    if !pair(false).as_well(&j.p, &ab) {
                        bad.push(format!("{what}, two files: {}", differs(&view(&j.p, k.s), &view(&ab, k.s))))
                    }
                }
            }
        }
    }
    println!("taken back {} ({} refused, {} otherwise and as right), two files {} ({} asked, {} otherwise and as right)", n[0], n[1], n[2], n[3], n[4], n[5]);
    bad.iter().for_each(|b| println!("{b}"));
    assert!(n[0] > 8500 && n[3] > 8500 && n[2] < 20 && n[5] < 45, "{n:?}");
    assert!(bad.is_empty(), "{} of them, the first: {}", bad.len(), bad[0]);
}
struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}
fn count(name: &str, or: u64) -> u64 {
    std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(or)
}
/// Days of several things: the person works on the first three shots, the agent on the sixth and the seventh, each one to four things, in any order between them. All of the person's are taken back, one by one: what is left
/// is what the agent's alone make. Two files of the two come together as one day after the other.
#[test]
fn days_at_two_ends_of_a_film() {
    let k = film(true);
    let p = (*k.app.project()).clone();
    let (first, seeds) = (count("M66_FIRST", 1), count("M66_SEEDS", 150));
    let (mut bad, mut n) = (vec![], [0usize; 4]);
    for seed in first..first + seeds {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut side = |who: &'static str, shots: [usize; 3], not: &[&str]| -> Vec<Step> {
            let mut l = vec![];
            for _ in 0..1 + r.n(4) {
                let d = r.n(DEEDS.len());
                if !not.contains(&DEEDS[d].0) {
                    l.push((who, d, shots[r.n(3)]))
                }
            }
            // (what cannot be done alone is left out)
            while !l.is_empty() && after(&k, &p, &l).is_none() {
                l.pop();
            }
            l
        };
        let (a, b) = (side("person", [0, 1, 2], &["to the end", "the song shorter"]), side("agent:t", [5, 6, 5], &["to the front", "the song shorter"]));
        if a.is_empty() || b.is_empty() {
            continue;
        }
        let (Some(pa), Some(pb)) = (after(&k, &p, &a), after(&k, &p, &b)) else { continue };
        // (two shots that are not next to each other any more become a compound beside the storyline)
        let off = |p: &Project| p.seq(k.s).unwrap().video[1..].iter().flat_map(|t| &t.clips).any(|c| c.name.starts_with('K'));
        if off(&pa) || off(&pb) {
            continue;
        }
        let (Some(ba), Some(ab)) = (after(&k, &p, &[&b[..], &a[..]].concat()), after(&k, &p, &[&a[..], &b[..]].concat())) else { continue };
        if view(&ab, k.s) != view(&ba, k.s) {
            continue;
        }
        let what = format!("seed {seed}: {}", told(&[&a[..], &b[..]].concat()));
        // (shuffled)
        let (mut i, mut j, mut all) = (0, 0, vec![]);
        while i < a.len() || j < b.len() {
            if j == b.len() || i < a.len() && r.n(2) == 0 { all.push(a[i]); i += 1 } else { all.push(b[j]); j += 1 }
        }
        if after(&k, &p, &all).is_some_and(|p| view(&p, k.s) == view(&ab, k.s)) {
            let back = a.iter().all(|_| k.run("person", "history", json!({"op": "undo", "actor": "person"})).is_ok());
            n[usize::from(!back)] += 1;
            let now = (*k.app.project()).clone();
            if back && view(&now, k.s) != view(&pb, k.s) {
                bad.push(format!("{what}, taken back: {}", differs(&view(&now, k.s), &view(&pb, k.s))))
            }
        }
        let j = ways::join(&p, &pa, &pb, &|_| None).unwrap_or_else(|e| panic!("{what}: {e:#}"));
        n[2 + usize::from(!j.open.is_empty())] += 1;
        if j.open.is_empty() && view(&j.p, k.s) != view(&ab, k.s) {
            bad.push(format!("{what}, two files: {}", differs(&view(&j.p, k.s), &view(&ab, k.s))))
        }
    }
    println!("taken back {} ({} refused), two files {} ({} asked)", n[0], n[1], n[2], n[3]);
    bad.iter().for_each(|b| println!("{b}"));
    assert!(n[0] + n[2] > seeds as usize / 2, "{n:?}");
    assert!(bad.is_empty(), "{} of them", bad.len());
}
/// Days of several things by both anywhere in the film, most of which meet: no gap, the sound of every shot in time with it, what nobody took out is there. Or it is refused, or asked.
#[test]
fn days_that_meet() {
    let k = film(true);
    let p = (*k.app.project()).clone();
    let (first, seeds) = (count("M66_FIRST", 1), count("M66_SEEDS", 150));
    let (mut bad, mut n) = (vec![], [0usize; 4]);
    for seed in first..first + seeds {
        let mut r = Rng(seed.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) | 1);
        let mut side = |who: &'static str| -> Vec<Step> { (0..1 + r.n(3)).map(|_| (who, r.n(DEEDS.len()), 1 + r.n(5))).collect() };
        let (a, b) = (side("person"), side("agent:t"));
        let what = format!("seed {seed}: {}", told(&[&a[..], &b[..]].concat()));
        let ids = |p: &Project| p.seq(k.s).unwrap().tracks().flat_map(|t| &t.clips).map(|c| c.id).collect::<std::collections::BTreeSet<Id>>();
        if let (Some(pa), Some(pb)) = (after(&k, &p, &a), after(&k, &p, &b))
            && wrong(&pa, k.s).is_empty()
            && wrong(&pb, k.s).is_empty()
        {
            let j = ways::join(&p, &pa, &pb, &|_| None).unwrap_or_else(|e| panic!("{what}: {e:#}"));
            n[usize::from(!j.open.is_empty())] += 1;
            if j.open.is_empty() {
                bad.extend(wrong(&j.p, k.s).first().map(|w| format!("{what}, two files: {w}")));
                let (x, y, z) = (ids(&pa), ids(&pb), ids(&j.p));
                bad.extend(ids(&p).iter().find(|i| x.contains(i) && y.contains(i) && !z.contains(i)).map(|i| format!("{what}, two files: clip:{i} is gone")));
                // whichever of them is called ours
                let v = ways::join(&p, &pb, &pa, &|_| None).unwrap();
                if !v.open.is_empty() || view(&v.p, k.s) != view(&j.p, k.s) {
                    bad.push(format!("{what}, two files the other way round: {:?} {}", v.open, differs(&view(&v.p, k.s), &view(&j.p, k.s))))
                }
            }
        }
        if after(&k, &p, &[&a[..], &b[..]].concat()).is_some_and(|p| wrong(&p, k.s).is_empty()) {
            let back = k.run("person", "history", json!({"op": "undo", "actor": "person", "count": a.len()})).is_ok();
            n[2 + usize::from(!back)] += 1;
            bad.extend(wrong(&k.app.project(), k.s).first().map(|w| format!("{what}, taken back: {w}")))
        }
    }
    println!("two files {} ({} asked), taken back {} ({} refused)", n[0], n[1], n[2], n[3]);
    bad.iter().for_each(|b| println!("{b}"));
    assert!(n[0] > 0 && n[2] > 0, "{n:?}");
    assert!(bad.is_empty(), "{} of them", bad.len());
}
fn deed(name: &str) -> usize {
    DEEDS.iter().position(|d| d.0 == name).unwrap_or_else(|| panic!("no {name}"))
}
/// Two files, each with one thing done.
fn two(k: &Film, p: &Project, a: (&str, usize), b: (&str, usize), side: Option<merge3::Side>) -> ways::Joined {
    let of = |x: (&str, usize)| after(k, p, &[("person", deed(x.0), x.1)]).unwrap_or_else(|| panic!("{x:?}"));
    ways::join(p, &of(a), &of(b), &|_| side).unwrap()
}
/// One takes a shot to the beginning of the film, the other lets its sound begin before it: there is nothing before the film, and the sound is in time with its picture. The same with sound by itself, and with a shot that
/// shows another part of its recording.
#[test]
fn sound_is_in_time_with_its_picture() {
    let k = film(true);
    let p = (*k.app.project()).clone();
    for (a, b) in [(("to the front", 4), ("its sound begins before it", 4)), (("another part of it", 3), ("its sound goes on under the next", 2)), (("two shots cut to the beat", 1), ("its sound begins before it", 3)), (("another part of it", 3), ("shorter at its head", 3))] {
        for (a, b) in [(a, b), (b, a)] {
            let j = two(&k, &p, a, b, None);
            assert_eq!((j.open, wrong(&j.p, k.s)), (vec![], vec![]), "{a:?} {b:?}");
        }
    }
    for (a, b) in [(("its sound by itself", 3), ("another part of it", 3)), (("another part of it", 3), ("its sound by itself", 3))] {
        let j = two(&k, &p, a, b, None);
        let at = |t: &[TrackRef]| t[0].clips.iter().find(|c| c.name == "c3").map(|c| c.start - c.src_in).unwrap();
        let q = j.p.seq(k.s).unwrap();
        assert_eq!(fr(at(&q.video)), fr(at(&q.audio)), "{a:?} {b:?}");
    }
    // the person made it run backwards, the agent let its sound begin before it; the first is taken back
    for shot in [3, 4] {
        after(&k, &p, &[("person", deed("backwards"), 3), ("agent:t", deed("its sound begins before it"), shot)]).unwrap();
        k.run("person", "history", json!({"op": "undo", "actor": "person"})).unwrap();
        assert_eq!(wrong(&k.app.project(), k.s), Vec::<String>::new(), "c{shot}")
    }
}
/// Each of the two makes a compound of one shot: it is asked, and the shot is in the film once, whoever's it is. (Nothing else of either goes with what does not hold.)
#[test]
fn each_makes_a_compound_of_one_shot() {
    let k = film(true);
    let p = (*k.app.project()).clone();
    for (a, b) in [(("a compound of it", 3), ("a compound of it", 3)), (("a compound of it and the next", 3), ("a compound of it", 4)), (("a compound of it", 3), ("a compound of it and the next", 2))] {
        let j = two(&k, &p, a, b, None);
        assert!(j.open.iter().any(|c| c.text.contains("something else in its place")), "{a:?} {b:?}: {:?}", j.open);
        for side in [merge3::Side::Ours, merge3::Side::Theirs] {
            let j = two(&k, &p, a, b, Some(side));
            let long: i64 = j.p.seq(k.s).unwrap().video[0].clips.iter().map(|c| fr(c.dur)).sum();
            assert_eq!((wrong(&j.p, k.s), long), (vec![], 564), "{a:?} {b:?} {side:?}: {:?}", lies(&j.p, k.s).0);
            // what lay over the shots lies where it lay
            let marks = |p: &Project| p.seq(k.s).unwrap().markers.iter().map(|m| (m.name.clone(), fr(m.t))).collect::<Vec<_>>();
            assert_eq!(marks(&j.p), marks(&p), "{a:?} {b:?} {side:?}")
        }
    }
}
/// One makes a compound of a shot, the other changes the shot: it is asked. Whosever it is, the film has the shot once: as it was changed, or in the compound.
#[test]
fn a_compound_of_a_shot_that_the_other_changed() {
    let k = film(true);
    let p = (*k.app.project()).clone();
    for (made, long) in [(("a compound of it", 3), 1), (("a compound of it and the next", 3), 2)] {
        for b in [("shorter at its end", 3), ("half as opaque", 3), ("twice as fast", 3)] {
            for turn in [false, true] {
                let (x, y) = if turn { (b, made) } else { (made, b) };
                assert!(!two(&k, &p, x, y, None).open.is_empty(), "{x:?} {y:?}");
                for side in [merge3::Side::Ours, merge3::Side::Theirs] {
                    let j = two(&k, &p, x, y, Some(side));
                    let l: Vec<String> = j.p.seq(k.s).unwrap().video[0].clips.iter().map(|c| c.name.clone()).collect();
                    let whole = (side == merge3::Side::Ours) != turn;
                    let n = |f: &dyn Fn(&str) -> bool| l.iter().filter(|x| f(x)).count();
                    assert_eq!((n(&|x| x.starts_with('K')), n(&|x| x == "c3"), l.len()), if whole { (1, 0, 9 - long) } else { (0, 1, 8) }, "{x:?} {y:?} {side:?}: {l:?}");
                    assert_eq!(wrong(&j.p, k.s), Vec::<String>::new(), "{x:?} {y:?} {side:?}")
                }
            }
        }
    }
}
/// What one puts into a shot goes with it where the other takes it.
#[test]
fn what_is_put_into_a_shot_goes_with_it() {
    let k = film(true);
    let p = (*k.app.project()).clone();
    for to in ["to the front", "to the end"] {
        let j = two(&k, &p, ("something into it", 3), (to, 3), None);
        let l: Vec<String> = j.p.seq(k.s).unwrap().video[0].clips.iter().map(|c| c.name.clone()).collect();
        let at = l.iter().position(|n| n == "new.mov").unwrap();
        assert!(j.open.is_empty() && l[at - 1] == "c3" && l[at + 1] == "c3", "{to}: {l:?}");
    }
}
/// A moment of a shot stands for a second: what lies over the rest of the shot lies over that, and not over the picture that stands, whichever of them was put there first.
#[test]
fn what_lies_behind_a_moment_that_stands() {
    let k = film(true);
    let p = (*k.app.project()).clone();
    let title = |k: &Film| k.run("person", "title", json!({"op": "add", "text": "late", "at": format!("{}f", fr(k.shot(3).unwrap().start) + 50), "dur": "9f"})).map(drop);
    let stands = after(&k, &p, &[("person", deed("a moment that stands"), 3)]).unwrap();
    k.app.engine.doc.reset(p.clone());
    title(&k).unwrap();
    let late = (*k.app.project()).clone();
    let over = |p: &Project| {
        let q = p.seq(k.s).unwrap();
        let t = q.video[1..].iter().flat_map(|t| &t.clips).find(|c| c.gen_params.text("text") == "late").unwrap().start;
        q.video[0].clips.iter().find(|c| c.contains(t)).map(|c| (c.freeze, fr(c.source_time(t))))
    };
    for (x, y) in [(&stands, &late), (&late, &stands)] {
        let j = ways::join(&p, x, y, &|_| None).unwrap();
        assert_eq!((j.open.len(), over(&j.p)), (0, Some((false, 1050))));
    }
    // something else is taken back from under both
    k.app.engine.doc.reset(p.clone());
    assert!(does(&k, "person", deed("half as opaque"), 6));
    k.run("agent:t", "title", json!({"op": "add", "text": "late", "at": "239f", "dur": "9f"})).unwrap();
    assert!(does(&k, "agent:t", deed("a moment that stands"), 3));
    k.run("person", "history", json!({"op": "undo", "actor": "person"})).unwrap();
    assert_eq!(over(&k.app.project()), Some((false, 1050)))
}
