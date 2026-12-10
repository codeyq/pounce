//! A montage to music: which shot stands where, chosen together, with the reason for every choice.
use crate::facts::{Facts, Shot};
use crate::music::Music;
use crate::pace::{self, Pace, Slot};
use crate::plan::*;
use crate::seed::noise;
use pn_base::*;

use pn_vision::shot::ShotSize;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A media item that may be used.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub media: Id,
    pub name: String,
    /// Sorts by when it was recorded.
    pub when: f64,
    pub facts: Facts,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// What fits best.
    #[default]
    Free,
    /// As it was recorded.
    Recorded,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub seed: u64,
    pub rate: FrameRate,
    pub size: [u32; 2],
    /// Wanted length.
    pub secs: f64,
    pub pace: Pace,
    pub order: Order,
    /// Seconds of the music where the film begins; None = chosen.
    pub from: Option<f64>,
    /// Media that has to be in it.
    pub must: Vec<Id>,
    /// Use pictures with flaws as well.
    pub flawed: bool,
    /// Show the same view more than once (takes of one picture, another camera beside the first).
    pub repeat: bool,
}
/// Two shots above this show the same thing the same way.
pub const SAME: f32 = 0.80;
/// Two shots above this are the same picture to a viewer, whichever camera took it.
pub const VIEW: f32 = 0.90;
/// Cuts between two shots of one scene.
const APART: usize = 4;
/// Not used at the ends of a shot: the hand on the button.
const GUARD: f64 = 0.15;
const BEAM: usize = 32;

/// A stretch of a shot that can fill one slot.
struct Cand {
    src: usize,
    shot: usize,
    from: f64,
    to: f64,
    group: usize,
    view: usize,
    /// Share of its picture that is seen in a frame of the film's shape.
    keep: f32,
    /// 0..1
    merit: f32,
    energy: f32,
}
impl Cand {
    fn secs(&self) -> f64 {
        self.to - self.from
    }
}
fn size_rank(s: Option<ShotSize>) -> f32 {
    match s {
        None | Some(ShotSize::ExtremeWide) => 0.0,
        Some(ShotSize::Wide) => 1.0,
        Some(ShotSize::MediumWide) => 2.0,
        Some(ShotSize::Medium) => 3.0,
        Some(ShotSize::MediumClose) => 4.0,
        Some(ShotSize::Close) => 5.0,
        Some(ShotSize::ExtremeClose) => 6.0,
    }
}
fn size_name(s: Option<ShotSize>) -> String {
    match s {
        None => "no people".into(),
        Some(s) => serde_json::to_value(s).ok().and_then(|v| v.as_str().map(|s| s.replace('_', " "))).unwrap_or_default(),
    }
}
/// Why a shot is not used; None when it may be.
pub fn unfit(s: &Shot, shortest: f64, flawed: bool) -> Option<String> {
    if s.secs() < shortest + 0.1 {
        return Some(format!("{:.2} s is shorter than the shortest shot ({shortest:.2} s)", s.secs()));
    }
    if s.samples.is_empty() {
        return Some("no frame could be looked at".into());
    }
    if flawed {
        return None;
    }
    if s.utility {
        return Some("a picture of something useful (test chart, document, screen), not of a place or a person".into());
    }
    if let Some(f) = s.flaws.iter().find(|f| matches!(f.as_str(), "blurred" | "empty" | "underexposed" | "overexposed" | "motion_blurred")) {
        return Some(format!("{} in more than half of its frames", f.replace('_', " ")));
    }
    if s.shake > 9.0 {
        return Some(format!("shakes by {:.1} px (of 1080 lines)", s.shake));
    }
    (s.keeper < 0.12).then(|| format!("keeper score {:.2}", s.keeper))
}

/// A cut list for the footage. `music` None: an even pulse of 100 a minute.
pub fn plan(sources: &[Source], music: Option<&Music>, o: &Options) -> Result<Plan> {
    ensure!(o.rate.num > 0, "the rate of the timeline is missing");
    ensure!(o.secs > 0.5, "a film needs a length");
    let mut notes = vec![];
    let mut left: Vec<Left> = vec![];
    let pulse;
    let m = match music {
        Some(m) => m,
        None => {
            pulse = Music::metronome(100.0, o.secs + 8.0);
            &pulse
        }
    };
    if music.is_some() && m.confidence < 0.3 {
        notes.push(format!("the pulse of the music is faint (confidence {:.2}): look whether the cuts feel right", m.confidence));
    }
    // ------------------------------------------------ what there is
    let shortest = o.pace.shortest;
    let mut cands: Vec<Cand> = vec![];
    for (i, s) in sources.iter().enumerate() {
        for (k, x) in s.facts.shots.iter().enumerate() {
            if let Some(why) = unfit(x, shortest, o.flawed || o.must.contains(&s.media)) {
                left.push(Left { media: s.media, name: s.name.clone(), shot: k, why });
                continue;
            }
            let guard = if s.facts.still { 0.0 } else { GUARD.min((x.secs() - shortest) * 0.4).max(0.0) };
            let (from, to) = (x.start + guard, x.end - guard);
            // a long shot can be seen more than once, at different moments
            let parts = if s.facts.still { 1 } else { (((to - from) / (1.6 * o.pace.longest)).floor() as usize).clamp(1, 8) };
            for p in 0..parts {
                let at = |q: usize| from + (to - from) * q as f64 / parts as f64;
                let (a, b) = (at(p), at(p + 1));
                let n = x.within(a, b).count().max(1) as f32;
                let good = x.within(a, b).map(|s| s.good).sum::<f32>() / n;
                let taste = x.within(a, b).filter_map(|s| s.taste).sum::<f32>() / n;
                let merit = (0.45 * good + 0.35 * x.keeper + 0.20 * ((taste + 0.6) / 1.4).clamp(0.0, 1.0)).clamp(0.0, 1.0);
                let energy = x.energy(a, b);
                let film = if o.size[1] > 0 { o.size[0] as f32 / o.size[1] as f32 } else { s.facts.aspect as f32 };
                let keep = if s.facts.aspect > 0.0 { (film / s.facts.aspect as f32).min(s.facts.aspect as f32 / film) } else { 1.0 };
                // a tall picture in a wide frame shows a third of itself, enlarged
                let merit = merit * (0.5 + 0.5 * keep.min(1.0));
                cands.push(Cand { src: i, shot: k, from: a, to: b, group: 0, view: 0, keep, merit, energy });
            }
        }
    }
    ensure!(!cands.is_empty(), "no shot can be used: {}", brief(&left));
    // lively is what is livelier than the rest: footage of calm places has its own high points
    let mut order: Vec<usize> = (0..cands.len()).collect();
    order.sort_by(|a, b| cands[*a].energy.total_cmp(&cands[*b].energy).then(a.cmp(b)));
    let n = cands.len();
    for (rank, i) in order.into_iter().enumerate() {
        let r = if n > 1 { rank as f32 / (n - 1) as f32 } else { 0.5 };
        cands[i].energy = 0.35 * cands[i].energy + 0.65 * r;
    }
    let shot = |c: &Cand| &sources[c.src].facts.shots[c.shot];
    let like = |a: &Cand, b: &Cand| if (a.src, a.shot) == (b.src, b.shot) { 1.0 } else { shot(a).likeness(shot(b)) };
    let scene = groups(&cands, SAME, &like);
    // parts of a long shot are moments of it, not repetitions
    let view = groups(&cands, VIEW, &|a, b| if (a.src, a.shot) == (b.src, b.shot) && a.from != b.from { 0.0 } else { like(a, b) });
    for (i, c) in cands.iter_mut().enumerate() {
        (c.group, c.view) = (scene[i], view[i]);
    }
    let views = view.iter().max().map_or(0, |v| v + 1);
    // places that can be filled
    let room_for = if o.repeat { cands.len() } else { views };
    let scenes = cands.iter().map(|c| c.group).max().unwrap_or(0) + 1;
    if !o.repeat && views < cands.len() {
        notes.push(format!("{} usable shots show {views} different views; of shots that show the same picture one is used (repeat=true uses them all, {APART} cuts apart where that is possible)", cands.len()));
    }
    // ------------------------------------------------ when to cut
    let mut lens: Vec<f64> = cands.iter().map(Cand::secs).collect();
    lens.sort_by(f64::total_cmp);
    // most shots can fill any slot
    let room = lens[lens.len() * 3 / 10];
    let mut p = Pace { longest: o.pace.longest.min(room), shortest: shortest.min(room), ..o.pace };
    let first = start_beat(m, o, &mut notes);
    let want = o.secs.min(m.secs - m.at(first) + 0.5);
    if want + 1.0 < o.secs {
        notes.push(format!("the music ends after {want:.1} s; {:.1} s were asked for", o.secs));
    }
    let mut slots = pace::slots(m, first, want, &p, o.seed);
    let asked = slots.len();
    // not enough shots: they stand longer, and when that is not possible the film ends earlier
    while slots.len() > room_for && p.speed > 0.25 * o.pace.speed {
        p.speed *= 0.8;
        slots = pace::slots(m, first, want, &p, o.seed);
    }
    if slots.len() < asked {
        notes.push(format!("{room_for} different shots for {asked} places at this pace: shots stand longer (pace {:.2} of 1), so that none is seen twice", p.speed / o.pace.speed));
    }
    let mut short = false;
    if slots.len() > room_for {
        // the end of a phrase that the footage reaches
        let keep = (1..=room_for).rev().find(|n| slots.get(*n).is_none_or(|s| s.opens || (s.beat - first) % 8 == 0)).unwrap_or(room_for);
        slots.truncate(keep);
        short = true;
    }
    ensure!(!slots.is_empty(), "the music leaves no place for a shot");
    // ------------------------------------------------ what stands where
    let f = |t: f64| (t * o.rate.fps()).round() as i64;
    let mut chosen = Film { sources, cands: &cands, slots: &slots, o, rate: o.rate.fps(), scenes }.choose();
    // little footage: shots stand as long as they can before the film ends early, and places that nothing is long enough for are made shorter
    let secs = |s: &[Slot], n: usize| if n == 0 { 0.0 } else { s[n - 1].end - s[0].start };
    let mut filled = secs(&slots, chosen.len());
    let mut best = slots.clone();
    if chosen.len() < best.len() || room_for <= 12 && filled + 1.0 < want {
        let all = o.pace.longest.min(lens.last().copied().unwrap_or(room)).max(p.shortest);
        let mut longest = all;
        while longest > p.shortest * 1.01 {
            for speed in [p.speed, 0.25 * o.pace.speed] {
                let q = Pace { longest, speed, ..p };
                let mut s = pace::slots(m, first, want, &q, o.seed);
                s.truncate(room_for);
                let c = Film { sources, cands: &cands, slots: &s, o, rate: o.rate.fps(), scenes }.choose();
                // as long as what there was, with more of it: several shots before one
                let now = secs(&s, c.len());
                if now > filled + 0.5 || now > filled - 1e-6 && c.len() > chosen.len() {
                    filled = now;
                    (best, chosen) = (s, c);
                }
            }
            longest *= 0.8;
        }
    }
    let mut slots = best;
    if chosen.len() < slots.len() {
        ensure!(
            !chosen.is_empty(),
            "no shot fills a place of the music: the longest usable one has {:.2} s, the shortest place {:.2} s. Faster music, or longer shots",
            lens.last().copied().unwrap_or(0.0),
            slots.iter().map(Slot::secs).fold(f64::MAX, f64::min)
        );
        slots.truncate(chosen.len());
        notes.push(format!("the footage fills {:.1} s: no shot that is left is long enough for the place after it; {:.1} s were asked for", secs(&slots, slots.len()), o.secs));
    }
    if short && !notes.iter().any(|n| n.starts_with("the footage fills")) {
        notes.push(format!("the footage fills {:.1} s without repeating a shot; {:.1} s were asked for. More footage, a longer longest shot or a slower pace makes it longer", slots.last().map_or(0.0, |s| s.end), o.secs));
    }
    let film = Film { sources, cands: &cands, slots: &slots, o, rate: o.rate.fps(), scenes };
    let mut cuts = vec![];
    for (k, (c, at)) in chosen.iter().enumerate() {
        let s = &slots[k];
        let (start, end) = (f(s.start), f(s.end));
        let x = &cands[*c];
        let (score, why) = film.explain(k, &chosen, m);
        cuts.push(Cut {
            start,
            frames: end - start,
            track: 1,
            media: sources[x.src].media,
            name: sources[x.src].name.clone(),
            shot: x.shot,
            at: round3(*at),
            section: s.section.clone(),
            score,
            why,
            others: film.others(k, &chosen),
            ..Default::default()
        });
    }
    for (k, c) in cands.iter().enumerate() {
        if !chosen.iter().any(|x| x.0 == k) {
            let name = sources[c.src].name.clone();
            left.push(Left { media: sources[c.src].media, name, shot: c.shot, why: format!("usable (merit {:.2}), another shot fitted better everywhere", c.merit) });
        }
    }
    for id in &o.must {
        if !cuts.iter().any(|c| c.media == *id) {
            notes.push(format!("media:{id} had to be in it but no place is free for it"));
        }
    }
    let frames = cuts.last().map_or(0, Cut::end);
    Ok(Plan { kind: "montage".into(), seed: o.seed, rate: o.rate, size: o.size, frames, cuts, notes, left, ..Default::default() })
}
fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
fn brief(left: &[Left]) -> String {
    let mut v: Vec<String> = left.iter().take(4).map(|l| format!("{}: {}", l.name, l.why)).collect();
    if left.len() > 4 {
        v.push(format!("and {} more", left.len() - 4));
    }
    if v.is_empty() { "there is no moving picture".into() } else { v.join("; ") }
}
/// Beat of the music where the film begins: a section whose part of the film ends well, when the music is longer than the film.
fn start_beat(m: &Music, o: &Options, notes: &mut Vec<String>) -> usize {
    if let Some(t) = o.from {
        return m.beats.partition_point(|b| *b < t - 0.02).min(m.beats.len().saturating_sub(1));
    }
    if m.secs <= o.secs * 1.15 || m.sections.len() < 2 {
        return m.sections.first().map_or(0, |s| s.beat);
    }
    let score = |s: &crate::music::Section| {
        let (a, b) = (s.start, s.start + o.secs);
        if b > m.secs + 1.0 {
            return f64::MIN;
        }
        // it ends where something ends
        let end = m.sections.iter().map(|x| (x.start - b).abs()).chain([(m.secs - b).abs()]).fold(f64::MAX, f64::min);
        let inside: Vec<&crate::music::Section> = m.sections.iter().filter(|x| x.end > a + 1.0 && x.start < b - 1.0).collect();
        let (lo, hi) = inside.iter().fold((1.0f32, 0.0f32), |r, x| (r.0.min(x.energy), r.1.max(x.energy)));
        let calm_start = 1.0 - s.energy as f64;
        (hi - lo) as f64 + 0.5 * calm_start - (end / 8.0).min(1.0)
    };
    let best = m.sections.iter().max_by(|a, b| score(a).total_cmp(&score(b)).then(b.start.total_cmp(&a.start)));
    match best {
        Some(s) if s.start > 0.5 => {
            notes.push(format!("the music is used from {:.1} s ({}): from there {:.0} s hold a rise and end near the end of a section", s.start, s.kind, o.secs));
            s.beat
        }
        Some(s) => s.beat,
        None => 0,
    }
}
/// Candidates that show the same thing get the same number.
fn groups(c: &[Cand], least: f32, like: &(dyn Fn(&Cand, &Cand) -> f32 + Sync)) -> Vec<usize> {
    let n = c.len();
    let pairs: Vec<(usize, usize)> = (0..n).into_par_iter().flat_map_iter(|i| (0..i).filter(move |j| like(&c[i], &c[*j]) >= least).map(move |j| (j, i))).collect();
    let mut p: Vec<usize> = (0..n).collect();
    fn root(p: &[usize], mut i: usize) -> usize {
        while p[i] != i {
            i = p[i]
        }
        i
    }
    for (a, b) in pairs {
        let (a, b) = (root(&p, a), root(&p, b));
        p[a.max(b)] = a.min(b);
    }
    let mut names: HashMap<usize, usize> = HashMap::new();
    (0..n)
        .map(|i| {
            let r = root(&p, i);
            let k = names.len();
            *names.entry(r).or_insert(k)
        })
        .collect()
}

// ------------------------------------------------------------------ choosing
struct Film<'a> {
    sources: &'a [Source],
    cands: &'a [Cand],
    slots: &'a [Slot],
    o: &'a Options,
    rate: f64,
    scenes: usize,
}
#[derive(Clone)]
struct State {
    score: f32,
    chosen: Vec<(usize, f64)>,
}
impl Film<'_> {
    fn shot(&self, c: usize) -> &Shot {
        &self.sources[self.cands[c].src].facts.shots[self.cands[c].shot]
    }
    /// Best start of a stretch of `secs` within a candidate, and how good it is.
    fn window(&self, c: usize, secs: f64) -> Option<(f64, f32)> {
        let k = &self.cands[c];
        if k.secs() + 1e-6 < secs {
            return None;
        }
        let s = self.shot(c);
        let fps = self.sources[k.src].facts.fps.max(1.0);
        let room = k.secs() - secs;
        let steps = ((room / 0.25).floor() as usize).min(400);
        (0..=steps)
            .map(|i| {
                let at = k.from + if steps == 0 { 0.0 } else { room * i as f64 / steps as f64 };
                // on a frame of the source
                let at = ((at * fps).round() / fps).clamp(k.from, (k.to - secs).max(k.from));
                let (mut sum, mut low, mut n) = (0.0f32, 1.0f32, 0.0f32);
                for x in s.within(at, at + secs) {
                    let v = 0.75 * x.good + 0.25 * x.taste.map_or(0.5, |t| ((t + 0.6) / 1.4).clamp(0.0, 1.0));
                    sum += v;
                    low = low.min(v);
                    n += 1.0;
                }
                // one move from beginning to end is worth more than a move that stops
                let kinds = s.moves.iter().filter(|m| m.start < at + secs - 0.2 && m.end > at + 0.2).count();
                let whole = if kinds <= 1 { 0.04 } else { 0.0 };
                (at, 0.7 * sum / n.max(1.0) + 0.3 * low + whole)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.total_cmp(&a.0)))
    }
    /// How well a shot suits a place by itself.
    fn suits(&self, c: usize, k: usize) -> f32 {
        let (x, s) = (&self.cands[c], &self.slots[k]);
        let shot = self.shot(c);
        let mut v = x.merit - 0.40 * (x.energy - s.energy).abs();
        let wide = size_rank(shot.size) <= 1.0;
        let taste = shot.samples.iter().filter_map(|s| s.taste).sum::<f32>() / shot.samples.len().max(1) as f32;
        if k == 0 {
            // it says where we are
            v += if wide { 0.15 } else { -0.05 } + 0.15 * taste;
        } else if k + 1 == self.slots.len() {
            v += 0.15 * taste + 0.12 * (1.0 - x.energy);
        } else if s.opens {
            v += 0.18 * taste;
        }
        if let Some(t) = shot.tilt {
            v -= ((t.abs() - 0.8).max(0.0) * 0.06).min(0.25);
        }
        if self.o.must.contains(&self.sources[x.src].media) {
            v += 0.6;
        }
        v + 0.02 * noise(self.o.seed, c as u64, k as u64)
    }
    /// What the joint to the shot before adds.
    fn follows(&self, prev: (usize, f64), k: usize, c: usize, at: f64) -> f32 {
        let (p, q) = (self.shot(prev.0), self.shot(c));
        let (Some((_, a)), Some((b, _))) = (ends(p, prev.1, self.slots[k - 1].secs()), ends(q, at, self.slots[k].secs())) else { return 0.0 };
        let j = joint(a, b);
        let section = self.slots[k].opens;
        // a step of the light belongs where the music steps
        let ease = if section { 0.4 } else { 1.0 };
        let mut v = -ease * 1.1 * (j.light - 0.12).max(0.0) - ease * 0.8 * (j.colour - 0.06).max(0.0);
        if let Some(t) = j.turn {
            v += if t < -0.4 { -0.22 } else if t > 0.6 { 0.06 } else { 0.0 };
        }
        v -= 0.12 * (j.eye - 0.2).max(0.0);
        v -= 0.35 * (j.alike - 0.45).max(0.0);
        let d = (size_rank(p.size) - size_rank(q.size)).abs();
        if d >= 1.0 {
            v += 0.05;
        }
        if self.o.order == Order::Recorded {
            let (x, y) = (&self.sources[self.cands[prev.0].src], &self.sources[self.cands[c].src]);
            if (y.when, self.cands[c].shot) < (x.when, self.cands[prev.0].shot) {
                v -= 0.9;
            }
        }
        v
    }
    /// Used already, or (unless that is wished) a picture that was seen already.
    fn spent(&self, chosen: &[(usize, f64)], c: usize) -> bool {
        chosen.iter().any(|x| x.0 == c || !self.o.repeat && self.cands[x.0].view == self.cands[c].view)
    }
    /// What repeating a scene costs.
    fn repeats(&self, chosen: &[(usize, f64)], c: usize) -> f32 {
        let g = self.cands[c].group;
        let near = chosen.iter().rev().take(APART).position(|x| self.cands[x.0].group == g);
        let times = chosen.iter().filter(|x| self.cands[x.0].group == g).count() as f32;
        let mut v = near.map_or(0.0, |d| 0.6 * (1.0 - d as f32 / APART as f32));
        // a scene comes back when there is nothing new left
        v += times * if self.scenes >= self.slots.len() { 0.5 } else { 0.12 };
        v
    }
    fn choose(&self) -> Vec<(usize, f64)> {
        let mut memo: HashMap<(usize, i64), Option<(f64, f32)>> = HashMap::new();
        let mut beam = vec![State { score: 0.0, chosen: vec![] }];
        // slots that few shots can fill are known beforehand: long shots are not spent on short places
        let able: Vec<usize> = self.slots.iter().map(|s| self.cands.iter().filter(|c| c.secs() + 1e-6 >= s.secs()).count()).collect();
        for k in 0..self.slots.len() {
            let secs = self.slots[k].secs();
            let key = (secs * self.rate).round() as i64;
            let mut next: Vec<(f32, usize, usize, f64)> = vec![];
            for (si, st) in beam.iter().enumerate() {
                for c in 0..self.cands.len() {
                    if self.spent(&st.chosen, c) {
                        continue;
                    }
                    let Some((at, w)) = *memo.entry((c, key)).or_insert_with(|| self.window(c, secs)) else { continue };
                    let mut v = self.suits(c, k) + 0.5 * w - self.repeats(&st.chosen, c);
                    if let Some(p) = st.chosen.last() {
                        v += self.follows(*p, k, c, at);
                    }
                    // a later place needs it more
                    let spent = (k + 1..self.slots.len()).any(|q| able[q] < self.slots.len() - k && self.slots[q].secs() > secs + 0.2 && self.cands[c].secs() >= self.slots[q].secs());
                    if spent {
                        v -= 0.15;
                    }
                    next.push((st.score + v, si, c, at));
                }
            }
            if next.is_empty() {
                // the film ends before a place that nothing can fill
                break;
            }
            next.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
            next.truncate(BEAM);
            beam = next
                .into_iter()
                .map(|(score, si, c, at)| {
                    let mut chosen = beam[si].chosen.clone();
                    chosen.push((c, at));
                    State { score, chosen }
                })
                .collect();
        }
        beam.into_iter().next().map(|s| s.chosen).unwrap_or_default()
    }
    // -------------------------------------------------------------- explaining
    fn explain(&self, k: usize, chosen: &[(usize, f64)], m: &Music) -> (f32, Vec<Reason>) {
        let (c, at) = chosen[k];
        let (x, s, shot) = (&self.cands[c], &self.slots[k], self.shot(c));
        let mut v = vec![];
        let bar = if s.beat >= m.downbeat { format!("bar {}, beat {}", (s.beat - m.downbeat) / m.bar() + 1, (s.beat - m.downbeat) % m.bar() + 1) } else { format!("beat {}", s.beat + 1) };
        v.push(Reason::new("beat", s.beat as f64, 0.0, format!("begins on {bar}, stands {} beats ({:.2} s); {} with energy {:.2}{}", s.beats, s.secs(), s.section, s.energy, if s.opens { ", opens the section" } else { "" })));
        let flaws = if shot.flaws.is_empty() { String::new() } else { format!(", flaws: {}", shot.flaws.join(", ")) };
        v.push(Reason::new("quality", x.merit as f64, x.merit, format!("keeper {:.2}, sharp {:.2}, exposure {:.2}, shake {:.1} px{flaws}", shot.keeper, shot.sharp, shot.exposure, shot.shake)));
        if x.keep < 0.9 {
            v.push(Reason::new("shape", x.keep as f64, 0.0, format!("of another shape: {:.0} % of its picture fill the frame", x.keep * 100.0)));
        }
        let w = self.window(c, s.secs()).map_or(0.0, |w| w.1);
        if self.sources[x.src].facts.still {
            v.push(Reason::new("moment", at, 0.5 * w, "a photo".into()))
        } else {
            v.push(Reason::new("moment", at, 0.5 * w, format!("the best {:.2} s of {:.2} s begin at {:.2} s of the source", s.secs(), x.secs(), at)));
        }
        v.push(Reason::new("energy", x.energy as f64, -0.40 * (x.energy - s.energy).abs(), format!("liveliness {:.2} for a place of {:.2}; the camera: {}", x.energy, s.energy, shot.movement().replace('_', " "))));
        if let Some(t) = shot.tilt {
            v.push(Reason::new("horizon", t as f64, -((t.abs() - 0.8).max(0.0) * 0.06).min(0.25), format!("horizon off by {t:+.1} degrees")));
        }
        if k > 0 {
            let p = chosen[k - 1];
            if let (Some((_, a)), Some((b, _))) = (ends(self.shot(p.0), p.1, self.slots[k - 1].secs()), ends(shot, at, s.secs())) {
                let j = joint(a, b);
                let dir = match j.turn {
                    Some(t) if t < -0.4 => "the movement turns round",
                    Some(t) if t > 0.6 => "the movement goes on",
                    Some(_) => "the movement changes direction",
                    None => "no movement to join",
                };
                let text = format!("to the shot before: light {:.2}, colour {:.2}, the eye goes {:.2} of the picture, {dir}; {} after {}", j.light, j.colour, j.eye, size_name(shot.size), size_name(self.shot(p.0).size));
                v.push(Reason::new("joint", (j.light + j.colour) as f64, self.follows(p, k, c, at), text));
            }
            let g = x.group;
            match chosen[..k].iter().rev().position(|y| self.cands[y.0].group == g) {
                Some(d) => v.push(Reason::new("scene", d as f64 + 1.0, -self.repeats(&chosen[..k], c), format!("the same scene was seen {} cuts ago", d + 1))),
                None => v.push(Reason::new("scene", 0.0, 0.0, "a scene not seen yet".into())),
            }
        }
        let score = v.iter().map(|r| r.weight).sum::<f32>();
        ((score * 1000.0).round() / 1000.0, v)
    }
    /// The unused shots that come closest.
    fn others(&self, k: usize, chosen: &[(usize, f64)]) -> Vec<Other> {
        let secs = self.slots[k].secs();
        let value = |c: usize, at: f64, w: f32| {
            let mut v = self.suits(c, k) + 0.5 * w - self.repeats(&chosen[..k], c);
            if k > 0 {
                v += self.follows(chosen[k - 1], k, c, at);
            }
            if let Some(n) = chosen.get(k + 1) {
                v += self.follows((c, at), k + 1, n.0, n.1);
            }
            v
        };
        let own = value(chosen[k].0, chosen[k].1, self.window(chosen[k].0, secs).map_or(0.0, |w| w.1));
        let mut v: Vec<(f32, usize, f64)> = (0..self.cands.len())
            .filter(|c| !chosen.iter().enumerate().any(|(i, x)| x.0 == *c || i != k && !self.o.repeat && self.cands[x.0].view == self.cands[*c].view))
            .filter_map(|c| self.window(c, secs).map(|(at, w)| (value(c, at, w), c, at)))
            .collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        v.into_iter()
            .take(3)
            .map(|(s, c, at)| {
                let x = &self.cands[c];
                Other { media: self.sources[x.src].media, name: self.sources[x.src].name.clone(), shot: x.shot, at: round3(at), behind: ((own - s) * 1000.0).round() / 1000.0, text: format!("merit {:.2}, liveliness {:.2}", x.merit, x.energy), secs: 0.0 }
            })
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::facts::{Print, Sample, Span};
    use crate::seed::Seed;
    /// A shot of a scene: the print depends on the scene, light and movement are given.
    pub fn footage(id: Id, scene: u64, secs: f64, light: f32, flow: [f32; 2], good: f32) -> Source {
        let mut r = Seed::new(scene * 77 + 5);
        let base: Vec<f32> = (0..256).map(|_| (r.next() >> 40) as f32 / (1u64 << 24) as f32 - 0.5).collect();
        let samples = (0..(secs * 2.0) as usize)
            .map(|i| {
                let mut q = Seed::new(id * 1000 + i as u64);
                let print: Vec<f32> = base.iter().map(|v| v + 0.12 * ((q.next() >> 40) as f32 / (1u64 << 24) as f32 - 0.5)).collect();
                // the middle is the best of it
                let mid = 1.0 - ((i as f32 + 0.5) / (secs as f32 * 2.0) - 0.5).abs();
                Sample { t: i as f64 * 0.5 + 0.25, frame: i as i64 * 15 + 7, good: good * (0.7 + 0.3 * mid), sharp: good, taste: Some(good - 0.4), lab: [light, 0.0, 0.0], span: [light - 0.2, light + 0.2], flow, change: 0.05, eye: [0.5, 0.5], print: Print::new(&print), ..Default::default() }
            })
            .collect();
        let shot = Shot {
            last: (secs * 30.0) as i64 - 1,
            end: secs,
            keeper: good,
            sharp: good,
            exposure: 1.0,
            moves: vec![Span { end: secs, kind: if flow[0] != 0.0 { "pan_right".into() } else { "static".into() }, ..Default::default() }],
            samples,
            ..Default::default()
        };
        Source { media: id, name: format!("clip {id}"), when: id as f64, facts: Facts { version: crate::facts::VERSION, fingerprint: id, fps: 30.0, frames: (secs * 30.0) as i64, aspect: 16.0 / 9.0, shots: vec![shot], still: false } }
    }
    pub fn set(n: u64, scenes: u64) -> Vec<Source> {
        (0..n).map(|i| footage(i + 1, i % scenes + 1, 5.0, 0.35 + 0.03 * (i % 7) as f32, [if i % 3 == 0 { 0.2 } else { 0.0 }, 0.0], 0.5 + 0.04 * (i % 9) as f32)).collect()
    }
    fn o(secs: f64) -> Options {
        Options { seed: 7, rate: FrameRate::new(30000, 1001), size: [1920, 1080], secs, ..Default::default() }
    }
    #[test]
    fn cuts_are_on_the_beat_and_nothing_is_seen_twice() {
        let m = Music::metronome(104.0, 60.0);
        for seed in 0..6 {
            let s = set(40, 40);
            let p = plan(&s, Some(&m), &Options { seed, ..o(40.0) }).unwrap();
            assert!(p.problems().is_empty(), "{:?}", p.problems());
            let half = 0.5 / p.rate.fps() + 1e-9;
            assert!(p.cuts.iter().all(|c| m.off(c.start as f64 / p.rate.fps()) <= half), "every cut within half a frame of a beat");
            assert!(p.cuts.windows(2).all(|w| w[0].end() == w[1].start));
            let used: std::collections::HashSet<Id> = p.cuts.iter().map(|c| c.media).collect();
            assert_eq!(used.len(), p.cuts.len());
            assert!((p.secs() - 40.0).abs() < 5.0, "{}", p.secs());
            assert!(p.cuts.iter().all(|c| c.why.len() >= 4 && c.at >= 0.0 && c.at + c.secs(p.rate) <= 5.0 + 1e-6));
            assert_eq!(p, plan(&s, Some(&m), &Options { seed, ..o(40.0) }).unwrap(), "the same seed, the same film");
        }
    }
    #[test]
    fn scenes_are_kept_apart() {
        let m = Music::metronome(110.0, 40.0);
        let s = set(24, 8);
        let p = plan(&s, Some(&m), &Options { repeat: true, ..o(30.0) }).unwrap();
        let g: Vec<u64> = p.cuts.iter().map(|c| (c.media - 1) % 8).collect();
        assert!(g.windows(2).all(|w| w[0] != w[1]), "{g:?}");
        let near = g.windows(4).filter(|w| w[0] == w[1] || w[0] == w[2] || w[0] == w[3]).count();
        assert!(near <= 1, "{g:?}");
        // unless it is wished, a view is seen once and the film is as long as that allows
        let p = plan(&s, Some(&m), &o(30.0)).unwrap();
        let g: std::collections::HashSet<u64> = p.cuts.iter().map(|c| (c.media - 1) % 8).collect();
        assert!(g.len() == p.cuts.len() && p.cuts.len() <= 8 && p.notes.iter().any(|n| n.contains("8 different views")), "{:?}", p.notes);
    }
    #[test]
    fn too_little_footage_is_said_and_not_repeated() {
        let m = Music::metronome(120.0, 200.0);
        let p = plan(&set(5, 5), Some(&m), &o(120.0)).unwrap();
        assert!(p.cuts.len() <= 5 && p.notes.iter().any(|n| n.contains("120.0 s were asked for")), "{:?}", p.notes);
        // where there is room, shots stand longer first
        let p = plan(&set(12, 12), Some(&m), &Options { pace: Pace { speed: 2.0, ..Default::default() }, ..o(40.0) }).unwrap();
        assert!(p.notes.iter().any(|n| n.contains("stand longer")) && (p.secs() - 40.0).abs() < 5.0, "{} {:?}", p.secs(), p.notes);
    }
    /// A recording of which one part is good and the rest is not.
    fn partly(id: Id, secs: f64, good: (f64, f64)) -> Source {
        let mut s = footage(id, id, secs, 0.45, [0.0, 0.0], 0.8);
        for x in &mut s.facts.shots[0].samples {
            let g = if x.t >= good.0 && x.t <= good.1 { 0.9 } else { 0.15 };
            (x.good, x.sharp, x.taste) = (g, g, Some(g - 0.4));
        }
        s.facts.shots[0].keeper = 0.4;
        s
    }
    /// (ai-montage) Of recordings of which a part is good the cuts lie in it, wherever it is, whatever the pulse and however long the recordings are: none of them
    /// shows more of the rest than a tenth of itself; one that stands longer than the good part shows all of it.
    #[test]
    fn the_best_moment_of_a_recording_is_used() {
        let (mut n, mut out) = (0, vec![]);
        for seed in 0..12u64 {
            let mut r = Seed::new(seed * 31 + 3);
            let mut f = || (r.next() >> 40) as f64 / (1u64 << 24) as f64;
            let s: Vec<(Source, (f64, f64))> = (0..14)
                .map(|i| {
                    let secs = 6.0 + (f() * 16.0).round();
                    let from = 0.5 + (f() * (secs - 5.0) * 2.0).round() / 2.0;
                    let part = (from, from + 3.5);
                    (partly(i + 1, secs, part), part)
                })
                .collect();
            let m = Music::metronome(92.0 + 6.0 * seed as f64, 60.0);
            let all: Vec<Source> = s.iter().map(|x| x.0.clone()).collect();
            let p = plan(&all, Some(&m), &Options { seed, ..o(18.0) }).unwrap();
            assert!(p.cuts.len() >= 5, "{}", p.cuts.len());
            for c in &p.cuts {
                let part = s[c.media as usize - 1].1;
                let (a, b) = (c.at, c.at + c.secs(p.rate));
                // (a sample stands for the quarter of a second before and behind it)
                let inside = (b.min(part.1 + 0.25) - a.max(part.0 - 0.25)).max(0.0) / (b - a).min(part.1 - part.0 + 0.5);
                n += 1;
                if inside < 0.9 {
                    out.push((seed, c.media, a, b, part))
                }
            }
        }
        assert!(n > 60 && out.is_empty(), "{} of {n}: {out:?}", out.len());
    }
    /// (ai-montage) Recordings of one view, used again because that is wished: as long a film as they give, not one cut; without the wish the view is seen once,
    /// and that is said.
    #[test]
    fn one_view_again_and_again() {
        let m = Music::metronome(104.0, 60.0);
        for n in 1..=6 {
            let s: Vec<Source> = (0..n).map(|i| footage(i + 1, 1, 6.0, 0.4, [0.0, 0.0], 0.7)).collect();
            let p = plan(&s, Some(&m), &Options { repeat: true, ..o(10.0) }).unwrap();
            assert!(p.problems().is_empty(), "{:?}", p.problems());
            // every recording can stand for the longest shot once
            let can = (n as f64 * 3.0).min(8.0);
            assert!(p.secs() >= can.min(n as f64 * Pace::default().longest) - 1.0, "{n} recordings: {:.2} s in {} cuts; {:?}", p.secs(), p.cuts.len(), p.notes);
            assert!(p.cuts.len() as u64 >= n.min(2), "{n}: {} cuts", p.cuts.len());
            let once = plan(&s, Some(&m), &o(10.0)).unwrap();
            assert!(once.cuts.len() == 1 && (n == 1 || once.notes.iter().any(|x| x.contains("1 different views"))), "{n}: {:?}", once.notes);
        }
    }
    /// (ai-montage) However little footage there is, what there is becomes a film: as long as it can be, on the beat, nothing seen twice, no shot longer than
    /// it was recorded; and it says how long it is and why.
    #[test]
    fn little_footage_makes_a_short_film() {
        let mut made = 0;
        for bpm in [72.0, 104.0, 150.0] {
            let m = Music::metronome(bpm, 90.0);
            for lens in [vec![3.0], vec![1.5], vec![6.0], vec![1.5, 6.0], vec![6.0, 1.5, 1.5], vec![2.0, 2.0, 2.0, 12.0], vec![1.5, 1.5, 1.5, 1.5, 1.5], vec![20.0], vec![1.0, 8.0, 1.0, 3.0]] {
                for secs in [6.0, 30.0, 60.0] {
                    let s: Vec<Source> = lens.iter().enumerate().map(|(i, l)| footage(i as Id + 1, i as u64 + 1, *l, 0.35 + 0.05 * i as f32, [0.0, 0.0], 0.8)).collect();
                    let what = format!("{bpm} {lens:?} {secs}");
                    let p = match plan(&s, Some(&m), &o(secs)) {
                        Ok(p) => p,
                        // a shot that is shorter than a beat fills none
                        Err(e) => {
                            assert!(lens.iter().all(|l| *l < 2.0 * 60.0 / bpm + 0.8) && format!("{e:#}").contains("fills a place"), "{what}: {e:#}");
                            continue;
                        }
                    };
                    made += 1;
                    assert!(!p.cuts.is_empty() && p.problems().is_empty(), "{what}: {:?}", p.problems());
                    let half = 0.5 / p.rate.fps() + 1e-9;
                    assert!(p.cuts.iter().all(|c| m.off(c.start as f64 / p.rate.fps()) <= half), "{what}: on the beat");
                    assert!(p.cuts.windows(2).all(|w| w[0].end() == w[1].start), "{what}: no holes");
                    let own = |c: &Cut| lens[c.media as usize - 1];
                    assert!(p.cuts.iter().all(|c| c.at >= 0.0 && c.at + c.secs(p.rate) <= own(c) + 0.04), "{what}: {:?}", p.cuts);
                    for (i, a) in p.cuts.iter().enumerate() {
                        for b in &p.cuts[..i] {
                            assert!(a.media != b.media || a.at >= b.at + b.secs(p.rate) - 0.04 || b.at >= a.at + a.secs(p.rate) - 0.04, "{what}: seen twice");
                        }
                    }
                    // shorter than it was asked for: that is said
                    if p.secs() + 2.0 < secs {
                        assert!(p.notes.iter().any(|n| n.contains(&format!("{secs:.1} s were asked for"))), "{what}: {:?}", p.notes);
                    }
                    // and it is no less than the longest shot that there is, or what was asked for, but for the beat
                    let longest = lens.iter().copied().fold(0.0, f64::max).min(Pace::default().longest);
                    assert!(p.secs() >= (longest - 0.5).min(secs) * 0.5 - 60.0 / bpm, "{what}: {} s of {longest}", p.secs());
                }
            }
        }
        assert!(made > 60, "{made}");
    }
    #[test]
    fn what_is_left_out_is_named() {
        let mut s = set(20, 20);
        s[3].facts.shots[0].utility = true;
        s[4].facts.shots[0].flaws = vec!["blurred".into()];
        s[5].facts.shots[0].end = 0.3;
        let m = Music::metronome(104.0, 60.0);
        let p = plan(&s, Some(&m), &o(20.0)).unwrap();
        let why = |id: Id| p.left.iter().find(|l| l.media == id).map(|l| l.why.clone()).unwrap_or_default();
        assert!(why(4).contains("test chart") && why(5).contains("blurred") && why(6).contains("shorter"));
        assert!(!p.cuts.iter().any(|c| (4..=6).contains(&c.media)));
        // unless it has to be in it
        let p = plan(&s, Some(&m), &Options { must: vec![5], ..o(20.0) }).unwrap();
        assert!(p.cuts.iter().any(|c| c.media == 5));
        let e = plan(&s[3..4], Some(&m), &o(20.0)).unwrap_err();
        assert!(format!("{e:#}").contains("test chart"), "{e:#}");
    }
    #[test]
    fn recorded_order_is_kept() {
        let m = Music::metronome(104.0, 60.0);
        let p = plan(&set(30, 30), Some(&m), &Options { order: Order::Recorded, ..o(25.0) }).unwrap();
        let back = p.cuts.windows(2).filter(|w| w[1].media < w[0].media).count();
        assert!(back <= 1, "{:?}", p.cuts.iter().map(|c| c.media).collect::<Vec<_>>());
    }
}
