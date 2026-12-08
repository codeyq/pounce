//! Days of two hands on one film : judge 49b's sixty-five things and twenty of every day, by chance, on timelines of tracks and on gapless ones, as two files and as steps that are taken back. **Nothing
//! is black, every sound is in time with its picture, nothing that nobody took out is gone, and it is the same whichever of the two is called ours.** Or it is refused, or asked; and that not often.
#![allow(dead_code)]
#[path = "judge49b_days.rs"]
mod other;
use other::{Film, Parts, differs, view, wrong};
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const RATE: FrameRate = FrameRate::new(25, 1);
fn fr(t: Time) -> i64 {
    RATE.to_frame_round(t)
}
fn count(name: &str, or: u64) -> u64 {
    std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(or)
}
fn c(id: Id) -> String {
    format!("clip:{id}")
}
type Deed = (&'static str, fn(&Film, usize) -> Option<(&'static str, Value)>);
fn at(t: Time, more: i64) -> String {
    format!("{}f", fr(t) + more)
}
fn sound(k: &Film, i: usize) -> Option<ClipRef> {
    let v = k.shot(i)?;
    k.seq().audio.iter().flat_map(|t| &t.clips).find(|x| x.link == v.link && x.link != 0).cloned()
}
fn trim(op: &str, id: Id, edge: &str, d: i64, linked: bool) -> Option<(&'static str, Value)> {
    Some(("trim", json!({"op": op, "clip": c(id), "edge": edge, "delta": format!("{d}f"), "linked": linked})))
}
fn insert(k: &Film, t: Time, long: i64) -> Option<(&'static str, Value)> {
    Some(("place", json!({"source": {"media": format!("media:{}", k.new), "in": "68f", "duration": format!("{long}f")}, "mode": "insert", "at": at(t, 0), "track": "V1"})))
}
fn to(id: Id, t: Time) -> Option<(&'static str, Value)> {
    Some(("edit", json!({"op": "move", "clips": [c(id)], "to": at(t, 0), "mode": "insert"})))
}
const EVERY_DAY: &[Deed] = &[
    ("out", |k, i| Some(("edit", json!({"op": "ripple_delete", "clips": [c(k.shot(i)?.id)]})))),
    ("lifted", |k, i| Some(("edit", json!({"op": "delete", "clips": [c(k.shot(i)?.id)]})))),
    ("13 shorter", |k, i| trim("ripple", k.shot(i)?.id, "tail", -13, true)),
    ("10 longer", |k, i| trim("ripple", k.shot(i)?.id, "tail", 10, true)),
    ("its head 6 later", |k, i| trim("ripple", k.shot(i)?.id, "head", 6, true)),
    ("the cut before it 4 earlier", |k, i| trim("roll", k.shot(i)?.id, "head", -4, true)),
    ("slipped", |k, i| trim("slip", k.shot(i)?.id, "head", 9, true)),
    ("a shot before it", |k, i| insert(k, k.shot(i)?.start, 29)),
    ("a shot behind it", |k, i| insert(k, k.shot(i)?.end(), 35)),
    ("into the first place", |k, i| to(k.shot(i)?.id, Time::ZERO)),
    ("behind the next one", |k, i| to(k.shot(i)?.id, k.shot(i + 1)?.end())),
    ("changed with the next one", |k, i| Some(("edit", json!({"op": "swap", "clips": [c(k.shot(i)?.id), c(k.shot(i + 1)?.id)]})))),
    ("in two", |k, i| Some(("edit", json!({"op": "split", "clips": [c(k.shot(i)?.id)], "at": at(k.shot(i)?.start, 27)})))),
    ("ten frames of it out", |k, i| Some(("edit", json!({"op": "extract", "from": at(k.shot(i)?.start, 30), "to": at(k.shot(i)?.start, 40)})))),
    ("half as fast", |k, i| Some(("speed", json!({"op": "set", "clips": [c(k.shot(i)?.id)], "percent": 50, "ripple": true})))),
    ("runs backwards", |k, i| Some(("speed", json!({"op": "set", "clips": [c(k.shot(i)?.id)], "reverse": true})))),
    ("words over it", |k, i| Some(("title", json!({"op": "add", "text": format!("words {i}"), "at": at(k.shot(i)?.start, 41), "dur": "8f"})))),
    ("what lies over it 5 earlier", |k, i| Some(("edit", json!({"op": "move", "clips": [c(k.named(&format!("over {i}"))?.id)], "dt": "-5f"})))),
    ("a mark", |k, i| Some(("marker", json!({"op": "add", "at": at(k.shot(i)?.start, 33), "name": format!("mark of {i}")})))),
    ("its sound is out", |k, i| Some(("edit", json!({"op": "delete", "clips": [c(sound(k, i)?.id)], "linked": false})))),
    ("its sound 7 before it", |k, i| trim("roll", sound(k, i)?.id, "head", -7, false)),
    ("its sound 9 longer", |k, i| trim("roll", sound(k, i)?.id, "tail", 9, false)),
];
/// All that people do: what it is called, and how.
fn deed(d: usize) -> &'static Deed {
    EVERY_DAY.get(d).unwrap_or_else(|| &other::DEEDS[d - EVERY_DAY.len()])
}
fn things() -> usize {
    EVERY_DAY.len() + other::DEEDS.len()
}
fn called(d: usize) -> &'static str {
    deed(d).0
}
type Step = (&'static str, usize, usize);
fn after(k: &Film, p: &Project, l: &[Step]) -> Option<Project> {
    k.app.engine.doc.reset(p.clone());
    let does = |(who, d, shot): &Step| {
        let Some((tool, a)) = deed(*d).1(k, *shot) else { return false };
        let at = k.app.engine.doc.position().1;
        k.run(who, tool, a).is_ok() && k.app.engine.doc.position().1 != at
    };
    l.iter().all(does).then(|| (*k.app.project()).clone())
}
fn told(l: &[Step]) -> String {
    l.iter().map(|(who, d, i)| format!("{who}: {} (c{i})", called(*d))).collect::<Vec<_>>().join(", ")
}
/// How much of the film is black.
fn black(p: &Project, s: Id) -> i64 {
    let l = &p.seq(s).unwrap().video[0].clips;
    l.windows(2).map(|w| fr(w[1].start - w[0].end())).sum::<i64>() + l.first().map_or(0, |c| fr(c.start))
}
fn bent(p: &Project, s: Id) -> Option<String> {
    wrong(p, s).into_iter().find(|w| !w.contains(" 0 frames late"))
}
fn ids(p: &Project, s: Id) -> BTreeSet<Id> {
    p.seq(s).unwrap().tracks().flat_map(|t| &t.clips).map(|c| c.id).collect()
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
#[derive(Debug, Default)]
struct Count {
    joined: usize,
    asked: usize,
    back: usize,
    refused: usize,
}
impl Count {
    fn add(&mut self, o: Count) {
        self.joined += o.joined;
        self.asked += o.asked;
        self.back += o.back;
        self.refused += o.refused
    }
}
/// Two who did these things: what comes of it, and what is wrong with it.
fn pair(k: &Film, p: &Project, a: &[Step], b: &[Step], bad: &mut Vec<String>) -> Count {
    let (mut n, s) = (Count::default(), k.s);
    let (Some(pa), Some(pb)) = (after(k, p, a), after(k, p, b)) else { return n };
    if bent(&pa, s).is_some() || bent(&pb, s).is_some() {
        return n;
    }
    let what = told(&[a, b].concat());
    let ba = after(k, p, &[b, a].concat());
    let ab = after(k, p, &[a, b].concat());
    let fine = |x: &Option<Project>| x.as_ref().is_none_or(|x| bent(x, s).is_none());
    let none = |l: &[&Project]| l.iter().all(|p| black(p, s) == 0);
    if let Some(ab) = &ab {
        match k.run("person", "history", json!({"op": "undo", "actor": "person", "count": a.len()})) {
            Err(_) => n.refused += 1,
            Ok(_) => {
                n.back += 1;
                let now = (*k.app.project()).clone();
                bad.extend(bent(&now, s).filter(|_| bent(ab, s).is_none()).map(|w| format!("{what}, taken back: {w}")));
                if none(&[p, &pb, ab]) && black(&now, s) != 0 {
                    bad.push(format!("{what}, taken back: {} frames of black", black(&now, s)))
                }
            }
        }
    }
    let j = ways::join(p, &pa, &pb, &|_| None).unwrap_or_else(|e| panic!("{what}: {e:#}"));
    if !j.open.is_empty() {
        n.asked += 1;
        return n;
    }
    n.joined += 1;
    bad.extend(bent(&j.p, s).filter(|_| fine(&ab) && fine(&ba)).map(|w| format!("{what}: {w}")));
    if none(&[&pa, &pb]) && ab.as_ref().is_some_and(|x| none(&[x])) && black(&j.p, s) != 0 {
        bad.push(format!("{what}: {} frames of black", black(&j.p, s)))
    }
    let (x, y, z) = (ids(&pa, s), ids(&pb, s), ids(&j.p, s));
    bad.extend(ids(p, s).iter().find(|i| x.contains(i) && y.contains(i) && !z.contains(i)).map(|i| format!("{what}: clip:{i} is gone")));
    n
}
/// The same whichever of the two is called ours.
fn turned(k: &Film, p: &Project, a: &[Step], b: &[Step]) -> Option<String> {
    let (pa, pb) = (after(k, p, a)?, after(k, p, b)?);
    let (x, y) = (ways::join(p, &pa, &pb, &|_| None).ok()?, ways::join(p, &pb, &pa, &|_| None).ok()?);
    let (v, w) = (view(&x.p, k.s), view(&y.p, k.s));
    (x.open.is_empty() != y.open.is_empty() || x.open.is_empty() && v != w).then(|| format!("{}, the other way round:\n{}", told(&[a, b].concat()), differs(&w, &v)))
}
fn by_chance(parts: Parts, first: u64, seeds: u64, max: usize, not: &[&str]) -> (Count, Vec<String>) {
    let k = other::film(parts);
    let p = (*k.app.project()).clone();
    let (mut n, mut bad) = (Count::default(), vec![]);
    for seed in first..first + seeds {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        (0..5).for_each(|_| _ = r.n(7));
        // (what is done every day as often as the rest)
        let mut side = |who: &'static str| -> Vec<Step> { (0..1 + r.n(max)).map(|_| (who, if r.n(2) == 0 { r.n(EVERY_DAY.len()) } else { r.n(things()) }, r.n(8))).collect() };
        let (a, b) = (side("person"), side("agent:t"));
        if a.iter().chain(&b).any(|s| not.contains(&called(s.1))) {
            continue;
        }
        let k0 = bad.len();
        n.add(pair(&k, &p, &a, &b, &mut bad));
        if seed % 4 == 0 {
            bad.extend(turned(&k, &p, &a, &b))
        }
        bad[k0..].iter_mut().for_each(|b| *b = format!("seed {seed}: {b}"))
    }
    (n, bad)
}
#[track_caller]
fn good(what: &str, (n, bad): (Count, Vec<String>)) {
    println!("{what}: {n:?}");
    assert!(bad.is_empty(), "{what}: {} of {n:?}:\n{}", bad.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
    // (before b-mend68 on tracks: a fourth of them)
    let often = |x: usize, all: usize| x * 100 / (x + all).max(1);
    assert!(n.joined > 100 && n.back > 100 && often(n.asked, n.joined) < 18 && often(n.refused, n.back) < 18, "{what}: {n:?}");
}
const FIRST: u64 = 700_001;
/// **Timelines of tracks**, which is how most people edit: a film of shots, titles, words, captions and music; and one that has more in it (two sounds to a shot, a compound, a cut, a dissolve, a faster shot, a J-cut).
#[test]
fn days_on_tracks() {
    let seeds = count("M68_SEEDS", 900);
    good("tracks", by_chance(Parts { lav: false, special: false, gapless: false, early: false }, count("M68_FIRST", FIRST), seeds, 2, &[]));
    good("tracks, more in it", by_chance(Parts { lav: true, special: true, gapless: false, early: false }, count("M68_FIRST", FIRST), seeds, 2, &[]));
}
/// **Gapless films**, with what judge 49b found: shots that are laid over the film, pictures with sound that begins before them, ramps and shots that run backwards, a storyline that is locked. (But not: one makes a timeline of tracks of
/// it, which is another film.)
#[test]
fn days_without_gaps() {
    let seeds = count("M68_SEEDS", 900);
    let not = ["a timeline of tracks"];
    good("gapless", by_chance(Parts { lav: true, special: true, gapless: true, early: false }, count("M68_FIRST", FIRST), seeds, 2, &not));
    good("gapless, sound that begins early", by_chance(Parts { lav: true, special: false, gapless: true, early: true }, count("M68_FIRST", FIRST), seeds, 2, &not));
}
/// In a gapless film somebody takes the second half of a shot to the front; another one does something that leaves all shots where they are, or locks the storyline; the first is taken back. It was refused.
#[test]
fn half_a_shot_that_went_elsewhere_comes_back() {
    let k = other::film(Parts { lav: true, special: false, gapless: true, early: false });
    let p = (*k.app.project()).clone();
    let find = |n: &str| (0..things()).find(|d| called(*d) == n).unwrap();
    for then in ["an effect", "its caption later", "a mark", "another name and colour", "the storyline is locked"] {
        let (a, b): (Step, Step) = (("person", find("its second half to the front"), 5), ("agent:t", find(then), 2));
        let want = after(&k, &p, &[b]).unwrap();
        after(&k, &p, &[a, b]).unwrap();
        k.run("person", "history", json!({"op": "undo", "actor": "person"})).unwrap_or_else(|e| panic!("{then}: {e:#}"));
        let now = k.app.project();
        assert!(view(&now, k.s) == view(&want, k.s), "{then}:\n{}", differs(&view(&now, k.s), &view(&want, k.s)));
    }
}
