//! Two timelines, or two states of one (a backup): what is different, object by object, and any of it taken over. All of it taken over, the one is as the
//! other (but for its name and its ids). Clips are the same ones where they have one id; else by what they show: from the most certain to the least.
use super::primitives::{fresh_fx, fresh_grade, fresh_ids};
use super::transaction::{Ed, in_place};
use crate::duck;
use crate::mixing::{Bus, Feed, Vca};
use crate::model::*;
use crate::origins::{Here, Reads};
use pn_base::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What is different of one object. A clip can be taken over in parts: its place (time, track, the part of its source), and all else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// "+clip:4" comes, "-clip:4" goes, "clip:4" is another one; so of track: and marker:; "order" of tracks, "mix", "settings".
    pub key: String,
    /// The object in the first timeline, and in the second one; 0 = it is not there.
    pub a: Id,
    pub b: Id,
    pub moved: bool,
    pub track: bool,
    pub trimmed: bool,
    pub look: bool,
    /// What it shows is something else: only as a whole.
    pub source: bool,
    /// Its partners are others.
    pub links: bool,
}
impl Difference {
    fn of(key: String, a: Id, b: Id) -> Difference {
        Difference { key, a, b, moved: false, track: false, trimmed: false, look: false, source: false, links: false }
    }
    pub fn place(&self) -> bool {
        self.moved || self.track || self.trimmed
    }
    /// The parts in which it can be taken over.
    pub fn parts(&self) -> Vec<String> {
        match !self.source && self.place() && (self.look || self.links) && self.key.starts_with("clip:") {
            true => vec![format!("{}.place", self.key), format!("{}.look", self.key)],
            false => vec![],
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Compared {
    pub changes: Vec<Difference>,
    /// What is the same object in both: id of the second one → id of the first one.
    pub clips: HashMap<Id, Id>,
    pub tracks: HashMap<Id, Id>,
    /// How many clips are as they were.
    pub same: usize,
}
/// What a clip shows, without its place.
pub fn same_source(a: &Clip, b: &Clip) -> bool {
    (a.kind, a.media, a.sequence, a.comp, a.stream, a.angle, &a.generator) == (b.kind, b.media, b.sequence, b.comp, b.stream, b.angle, &b.generator)
}
fn overlap(a: &Clip, b: &Clip) -> Time {
    let ((x, y), (u, v)) = (a.source_range(), b.source_range());
    y.min(v) - x.max(u)
}
fn label_of(s: &Sequence, t: Id) -> String {
    s.track_label(t)
}
/// Clips of both that are one: (place in the list of a, place in that of b).
pub fn pair_clips(a: &[(TrackKind, String, ClipRef)], b: &[(TrackKind, String, ClipRef)]) -> Vec<Option<usize>> {
    let mut pair: Vec<Option<usize>> = vec![None; a.len()];
    let mut taken = vec![false; b.len()];
    let by_id: HashMap<Id, usize> = b.iter().enumerate().map(|(j, x)| (x.2.id, j)).collect();
    for (i, x) in a.iter().enumerate() {
        if let Some(j) = by_id.get(&x.2.id).copied().filter(|j| b[*j].0 == x.0) {
            (pair[i], taken[j]) = (Some(j), true)
        }
    }
    // (what is left, by what it shows: a list of thousands is not looked through for every clip)
    type Shown = (TrackKind, u8, Id, Id, Id, u32, u32);
    let shown = |x: &(TrackKind, String, ClipRef)| -> Shown { (x.0, x.2.kind as u8, x.2.media, x.2.sequence, x.2.comp, x.2.stream, x.2.angle) };
    let mut of: HashMap<Shown, Vec<usize>> = HashMap::default();
    for (j, x) in b.iter().enumerate().filter(|(j, _)| !taken[*j]) {
        of.entry(shown(x)).or_default().push(j)
    }
    for pass in 0..4 {
        for (i, x) in a.iter().enumerate() {
            if pair[i].is_some() {
                continue;
            }
            let Some(list) = of.get(&shown(x)) else { continue };
            let (c, on) = (&x.2, &x.1);
            let hit = list
                .iter()
                .copied()
                .filter(|j| {
                    let (_, t, d) = &b[*j];
                    !taken[*j]
                        && same_source(c, d)
                        && match pass {
                            0 => (c.start, c.dur, c.src_in, on) == (d.start, d.dur, d.src_in, t),
                            1 => (c.dur, c.src_in) == (d.dur, d.src_in),
                            2 => c.has_source() && overlap(c, d).0 > 0 && on == t,
                            _ => if c.has_source() { overlap(c, d).0 > 0 } else { on == t && (c.start == d.start || c.name == d.name) },
                        }
                })
                .min_by_key(|j| ((b[*j].2.start - c.start).abs(), b[*j].1 != *on));
            if let Some(j) = hit {
                (pair[i], taken[j]) = (Some(j), true)
            }
        }
    }
    pair
}
fn items(s: &Sequence) -> Vec<(TrackKind, String, ClipRef)> {
    s.tracks().flat_map(|t| { let l = label_of(s, t.id); t.clips.iter().map(move |c| (t.kind, l.clone(), c.clone())).collect::<Vec<_>>() }).collect()
}
/// A clip without what says which one it is: numbers of its own for all that has one.
fn plain(c: &Clip) -> Clip {
    let mut p = Project { next_id: 1, ..Default::default() };
    let mut c = c.clone();
    c.off_with = 0;
    fresh_ids(&mut p, &mut c);
    c.link = 0;
    c
}
fn place_of(c: &Clip) -> Clip {
    let mut out = Clip { start: c.start, dur: c.dur, src_in: c.src_in, speed: c.speed, reverse: c.reverse, freeze: c.freeze, key_origin: c.key_origin, life: c.life, ..Default::default() };
    out.remap = c.remap.clone();
    out
}
/// The place of `from`: a trim, or another speed, of what stands there, whose keyframes follow as they do by hand.
fn set_place(c: &mut Clip, from: &Clip) {
    let old = c.clone();
    (c.start, c.dur, c.src_in, c.speed, c.reverse, c.freeze, c.key_origin, c.life) = (from.start, from.dur, from.src_in, from.speed, from.reverse, from.freeze, from.key_origin, from.life);
    c.remap = from.remap.clone();
    super::retime::placed(c, &old);
}
/// What is set on a track, without what it is called by, its clips and its routing.
fn strip(t: &Track) -> Track {
    // (nor the locks: they are of who works on it, and stay as they are when anything is taken over)
    let mut t = Track { id: 0, clips: vec![], feed: Feed::default(), locked: false, position_lock: false, ..t.clone() };
    t.fx.iter_mut().chain(&mut t.afx).for_each(|e| plain_fx(e));
    for (k, _) in duck::LISTENS {
        if duck::named(&t.audio, k).is_some() {
            duck::set_named(&mut t.audio, k, None)
        }
    }
    // (numbers that a track gets by its place are no name)
    if t.name.len() > 1 && t.name[1..].chars().all(|c| c.is_ascii_digit()) && t.name.starts_with(['V', 'A', 'S']) {
        t.name = String::new()
    }
    t
}
fn plain_fx(e: &mut Effect) {
    let mut p = Project { next_id: 1, ..Default::default() };
    fresh_fx(&mut p, e);
    e.id = 0;
    // (which track of its timeline it listens to has another id in each)
    if duck::fx_key(e).is_some() {
        duck::set_named(&mut e.params, duck::FX_KEY, None)
    }
}
/// What a timeline has besides tracks, clips, markers and its mixer; not its name, its place among the others, what is said of it.
fn rest(s: &Sequence) -> Sequence {
    let mut r = Sequence { id: 0, name: String::new(), bin: 0, off: false, position_lock: false, came: None, dolby: None, video: vec![], audio: vec![], subs: vec![], markers: vec![], comments: vec![], buses: vec![], vcas: vec![], ..s.clone() };
    r.grade = r.grade.take().map(|g| Arc::new(fresh_grade(&mut Project { next_id: 1, ..Default::default() }, &g)));
    r.fx.iter_mut().chain(&mut r.master_fx).for_each(plain_fx);
    (r.master_fx, r.master_muted, r.main_format) = (vec![], false, Default::default());
    r.master = Default::default();
    // (it names a track of sound, which only a multicam timeline is asked for)
    if !r.multicam {
        r.sound_angle = 0
    }
    r
}
type Mix = (Vec<Bus>, Vec<Vca>, Vec<Feed>, Vec<Vec<usize>>, (crate::ParamSet, Vec<Effect>, bool, crate::mixing::ChannelFormat));
/// The mixer with numbers instead of ids. `tracks`: those of sound, in the order in which they are compared.
fn mix(s: &Sequence, tracks: &[Id]) -> Mix {
    let bus = |i: Id| s.buses.iter().position(|b| b.id == i).map_or(0, |k| k as Id + 1);
    let vca = |i: Id| s.vcas.iter().position(|b| b.id == i).map_or(0, |k| k as Id + 1);
    let feed = |f: &Feed| {
        let mut f = f.clone();
        (f.out, f.vca) = (bus(f.out), vca(f.vca));
        f.sends.iter_mut().for_each(|x| (x.id, x.bus) = (0, bus(x.bus)));
        f
    };
    // (which tracks are listened to, by their place among the compared ones)
    let ears = |p: &crate::ParamSet| duck::LISTENS.iter().map(|(k, _)| duck::named(p, k).map_or(0, |t| tracks.iter().position(|x| *x == t).map_or(1, |i| i + 2))).collect::<Vec<_>>();
    let deaf = |p: &crate::ParamSet| {
        let mut p = p.clone();
        duck::LISTENS.iter().filter(|(k, _)| duck::named(&p, k).is_some()).map(|x| x.0).collect::<Vec<_>>().into_iter().for_each(|k| duck::set_named(&mut p, k, None));
        p
    };
    let buses = s.buses.iter().enumerate().map(|(k, b)| {
        let mut b = Bus { id: k as Id + 1, feed: feed(&b.feed), audio: deaf(&b.audio), ..(**b).clone() };
        b.afx.iter_mut().for_each(plain_fx);
        b
    });
    let vcas = s.vcas.iter().enumerate().map(|(k, v)| Vca { id: k as Id + 1, ..v.clone() });
    let on = |t: &Id| s.audio.iter().find(|x| x.id == *t);
    let hears = tracks.iter().filter_map(on).map(|t| ears(&t.audio)).chain(s.buses.iter().map(|b| ears(&b.audio))).collect();
    let mut fx = s.master_fx.clone();
    fx.iter_mut().for_each(plain_fx);
    (buses.collect(), vcas.collect(), tracks.iter().filter_map(on).map(|t| feed(&t.feed)).collect(), hears, (s.master.clone(), fx, s.master_muted, s.main_format))
}
fn pair_tracks(a: &Sequence, b: &Sequence) -> HashMap<Id, Id> {
    let mut to: HashMap<Id, Id> = HashMap::default();
    for k in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
        let (x, y) = (a.list(k), b.list(k));
        let known = |t: &TrackRef| x.iter().any(|u| u.id == t.id);
        y.iter().filter(|t| known(t)).for_each(|t| _ = to.insert(t.id, t.id));
        // what is called otherwise in both: by its place
        let mut free: Vec<(usize, Id)> = x.iter().enumerate().filter(|(_, u)| !y.iter().any(|t| t.id == u.id)).map(|(i, u)| (i, u.id)).collect();
        let shared = x.iter().any(|u| y.iter().any(|t| t.id == u.id));
        for (i, t) in y.iter().enumerate().filter(|(_, t)| !known(t)) {
            // (of one history a track that is in one of them alone came or went)
            if shared {
                continue;
            }
            if let Some(k) = free.iter().position(|f| f.0 == i) {
                to.insert(t.id, free.remove(k).1);
            }
        }
    }
    to
}
/// Partners of a clip, by the ids of the first timeline where they are there.
fn partners(s: &Sequence, to: impl Fn(Id) -> Id) -> HashMap<Id, Vec<Id>> {
    let mut of: HashMap<Id, Vec<Id>> = HashMap::default();
    s.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0).for_each(|c| of.entry(c.link).or_default().push(to(c.id)));
    let mut out = HashMap::default();
    for c in s.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0) {
        let mut v = of[&c.link].clone();
        v.sort_unstable();
        out.insert(to(c.id), v);
    }
    out
}
/// Which disabling a clip belongs to, counted among its partners: 0 = with all of them.
fn parts_off(s: &Sequence) -> HashMap<Id, usize> {
    let mut of: HashMap<Id, Vec<Id>> = HashMap::default();
    let mut out = HashMap::default();
    for c in s.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0 && !c.enabled && c.off_with != 0) {
        let v = of.entry(c.link).or_default();
        let k = v.iter().position(|x| *x == c.off_with).unwrap_or_else(|| {
            v.push(c.off_with);
            v.len() - 1
        });
        out.insert(c.id, k + 1);
    }
    out
}
/// Everything of a clip that has a number.
fn ids_of(c: &Clip, out: &mut HashSet<Id>) {
    let fx = |e: &Effect, out: &mut HashSet<Id>| {
        out.insert(e.id);
        out.extend(e.masks.iter().map(|m| m.id));
    };
    out.insert(c.id);
    c.fx.iter().chain(&c.afx).for_each(|e| fx(e, out));
    out.extend(c.markers.iter().map(|m| m.id));
    for g in c.grade.iter().chain(&c.versions) {
        out.extend(g.nodes.iter().flat_map(|n| n.windows.iter().map(|w| w.id).chain([n.id])));
    }
}
/// The clips of the second one as clips of the first: those that are the same have its ids, also where one follows another one. What comes back to the
/// timeline that it was of has the numbers that it had there.
fn as_first(b: &Sequence, clips: &HashMap<Id, Id>, p: &mut Project) -> HashMap<Id, Clip> {
    let olds: Vec<&ClipRef> = b.tracks().flat_map(|t| &t.clips).collect();
    let here = p.sequences.contains_key(&b.id);
    let mut used: HashMap<Id, u32> = HashMap::default();
    if here {
        for c in p.sequences.values().flat_map(|s| s.tracks().flat_map(|t| &t.clips)) {
            let mut v = HashSet::default();
            ids_of(c, &mut v);
            v.into_iter().for_each(|i| *used.entry(i).or_default() += 1);
        }
    }
    // (numbers of everything else: a file that went its own way has given them to clips)
    let mut other: HashSet<Id> = p.media.keys().chain(p.sequences.keys()).chain(p.comps.keys()).copied().collect();
    other.extend(p.groups.iter().map(|g| g.id).chain(p.bins.iter().map(|b| b.id)));
    for s in p.sequences.values() {
        other.extend(s.markers.iter().map(|m| m.id).chain(s.tracks().map(|t| t.id)).chain(crate::mixing::all_ids(s)));
    }
    other.extend(p.comps.values().flat_map(|c| &c.nodes).map(|n| n.id));
    // (one that was not given here yet, or means something else here, comes under another one)
    let given = p.given();
    let mut news: Vec<Clip> = olds
        .iter()
        .map(|c| {
            let mut n = (***c).clone();
            if here {
                let (mut own, mut mine) = (HashSet::default(), HashSet::default());
                ids_of(c, &mut own);
                if let Some(x) = p.seq(b.id).and_then(|s| s.clip(c.id)).filter(|_| clips.get(&c.id) == Some(&c.id)) {
                    ids_of(x, &mut mine);
                }
                if own.iter().all(|i| *i < given && !other.contains(i) && used.get(i).is_none_or(|k| *k == 1 && mine.contains(i))) {
                    return n;
                }
            }
            fresh_ids(p, &mut n);
            if let Some(a) = clips.get(&c.id) {
                // (what follows itself goes on doing so)
                let made = Clip { id: n.id, ..Default::default() };
                n.id = *a;
                crate::links::follow_copies(vec![(&made, &mut n)]);
            }
            n
        })
        .collect();
    crate::links::follow_copies(olds.iter().map(|c| &***c).zip(news.iter_mut()).collect());
    olds.iter().map(|c| c.id).zip(news).collect()
}
/// What is different of the second timeline: taken over, the first one is as it.
pub fn compare(a: &Sequence, b: &Sequence) -> Compared {
    let mut out = Compared { tracks: pair_tracks(a, b), ..Default::default() };
    let (ia, ib) = (items(a), items(b));
    let pair = pair_clips(&ia, &ib);
    for (i, j) in pair.iter().enumerate() {
        if let Some(j) = j {
            out.clips.insert(ib[*j].2.id, ia[i].2.id);
        }
    }
    let back: HashMap<Id, Id> = out.tracks.iter().map(|(b, a)| (*a, *b)).collect();
    // tracks
    for t in a.tracks() {
        match back.get(&t.id).and_then(|x| b.track(*x)) {
            None => out.changes.push(Difference::of(format!("-track:{}", t.id), t.id, 0)),
            Some(u) if strip(t) != strip(u) => out.changes.push(Difference { look: true, ..Difference::of(format!("track:{}", t.id), t.id, u.id) }),
            _ => {}
        }
    }
    for u in b.tracks().filter(|u| !out.tracks.contains_key(&u.id)) {
        out.changes.push(Difference::of(format!("+track:{}", u.id), 0, u.id))
    }
    let order = |s: &Sequence, to: &dyn Fn(Id) -> Option<Id>| s.tracks().filter_map(|t| to(t.id)).collect::<Vec<Id>>();
    if order(a, &|t| back.contains_key(&t).then_some(t)) != order(b, &|t| out.tracks.get(&t).copied()) {
        out.changes.push(Difference { moved: true, ..Difference::of("order".into(), 0, 0) })
    }
    // clips
    let mut scratch = Project { next_id: 1 << 40, ..Default::default() };
    let mine = as_first(b, &out.clips, &mut scratch);
    let (la, lb) = (partners(a, |c| c), partners(b, |c| out.clips.get(&c).copied().unwrap_or(c + (1 << 41))));
    let (oa, ob) = (parts_off(a), parts_off(b));
    let mut rows: Vec<(Time, usize, Difference)> = vec![];
    for (i, (_, _, c)) in ia.iter().enumerate() {
        let Some(d) = pair[i].map(|j| &ib[j].2) else {
            rows.push((c.start, 0, Difference::of(format!("-clip:{}", c.id), c.id, 0)));
            continue;
        };
        let on = a.find(c.id).map_or(0, |f| f.0.id);
        let there = b.find(d.id).map_or(0, |f| f.0.id);
        let n = &mine[&d.id];
        let mut x = Difference::of(format!("clip:{}", c.id), c.id, d.id);
        x.track = out.tracks.get(&there) != Some(&on);
        // (a head that was trimmed is no move: what it shows stands where it stood)
        let origin = |c: &Clip| c.start - c.key_origin;
        x.moved = origin(c) != origin(d);
        x.trimmed = { let mut y = place_of(d); y.start = y.key_origin + origin(c); y != place_of(c) };
        x.source = !same_source(c, d);
        // (what is remembered of where keyframes were set is nothing that is seen)
        let look = |c: &Clip, like: &Clip| { let mut k = plain(c); set_place(&mut k, like); k.keys_from = None; k };
        x.look = x.source || look(c, c) != look(n, c) || oa.get(&c.id) != ob.get(&d.id);
        x.links = la.get(&c.id) != lb.get(&c.id);
        match x.place() || x.look || x.links {
            true => rows.push((d.start.min(c.start), 1, x)),
            false => out.same += 1,
        }
    }
    for (_, _, d) in ib.iter().filter(|x| !out.clips.contains_key(&x.2.id)) {
        rows.push((d.start, 2, Difference::of(format!("+clip:{}", d.id), 0, d.id)))
    }
    rows.sort_by_key(|r| (r.0, r.1));
    out.changes.extend(rows.into_iter().map(|r| r.2));
    // markers
    let what = |m: &Marker| Marker { id: 0, ..m.clone() };
    let mut free: Vec<&Marker> = b.markers.iter().collect();
    let mut left: Vec<&Marker> = vec![];
    for m in &a.markers {
        match free.iter().position(|x| x.id == m.id) {
            Some(k) => {
                let x = free.remove(k);
                if what(x) != what(m) {
                    out.changes.push(Difference { moved: x.t != m.t, look: Marker { t: m.t, ..what(x) } != what(m), ..Difference::of(format!("marker:{}", m.id), m.id, x.id) })
                }
            }
            None => left.push(m),
        }
    }
    left.retain(|m| match free.iter().position(|x| what(x) == what(m)) {
        Some(k) => {
            free.remove(k);
            false
        }
        None => true,
    });
    for m in left {
        match free.iter().position(|x| x.t == m.t || !x.name.is_empty() && x.name == m.name) {
            Some(k) => {
                let x = free.remove(k);
                out.changes.push(Difference { moved: x.t != m.t, look: Marker { t: m.t, ..what(x) } != what(m), ..Difference::of(format!("marker:{}", m.id), m.id, x.id) })
            }
            None => out.changes.push(Difference::of(format!("-marker:{}", m.id), m.id, 0)),
        }
    }
    out.changes.extend(free.into_iter().map(|m| Difference::of(format!("+marker:{}", m.id), 0, m.id)));
    // the rest
    let sound: Vec<(Id, Id)> = b.audio.iter().filter_map(|t| out.tracks.get(&t.id).map(|a| (*a, t.id))).collect();
    let (x, y): (Vec<Id>, Vec<Id>) = sound.into_iter().unzip();
    if mix(a, &x) != mix(b, &y) {
        out.changes.push(Difference { look: true, ..Difference::of("mix".into(), 0, 0) })
    }
    if rest(a) != rest(b) {
        out.changes.push(Difference { look: true, ..Difference::of("settings".into(), 0, 0) })
    }
    out
}
/// What a clip of another state shows that is something else here: what it is there, what the number is here.
pub type Others = HashMap<Id, (String, String)>;
/// Looks through states until one is found.
pub type States<'a> = &'a dyn Fn(&mut dyn FnMut(&Project) -> bool) -> bool;
/// What is known of the way that a project went.
#[derive(Default)]
pub struct Line<'a> {
    /// The other state is a step or a snapshot of it.
    pub same: bool,
    /// Who has given numbers in it, also those that were undone.
    pub givers: std::collections::BTreeSet<u64>,
    /// States that it went through since it was opened: what had a number then has it still, or is gone.
    pub states: Option<States<'a>>,
}
/// A timeline of another state in the numbers of a project.
pub struct InHere {
    pub timeline: Sequence,
    pub others: Others,
    /// What its clips show that was here and is not any more (media, timelines, compositions, groups), by its number there.
    pub gone: HashMap<Id, Vec<(&'static str, Id)>>,
}
/// Numbers of another state, read as those of this one.
struct Numbers<'a> {
    here: &'a Project,
    there: &'a Project,
    /// What was noted of them: a number of one origin is one thing, whatever was done to it.
    reads: Reads<'a>,
    /// Of what nobody noted: it is a state of this very project (a step, a snapshot), so a number is the same thing. In a file beside it, which may have gone its own
    /// way, it is the same only where what it is says so, or a state that this project went through.
    line: &'a Line<'a>,
    /// What came back a moment ago, by its number there.
    brought: &'a HashMap<Id, Id>,
    /// What was here and is not any more, of the clip that is read.
    gone: std::cell::RefCell<Vec<(&'static str, Id)>>,
    /// Timelines of that file that were looked at.
    known: std::cell::RefCell<HashMap<Id, bool>>,
    /// One that nothing has here.
    none: Id,
}
impl Numbers<'_> {
    /// It is there under this number, or (where it went and came again) under another one.
    fn under(&self, id: Id, m: Id, has: &dyn Fn(Id) -> bool) -> Option<Id> {
        if has(m) {
            return Some(m);
        }
        let o = self.there.origins.of(id).or_else(|| self.here.origins.of(m))?;
        self.here.origins.numbers(o).into_iter().find(|n| has(*n))
    }
    /// A state that this project went through says what nobody has noted.
    fn went(&self, as_is: Here, f: &dyn Fn(&Project) -> bool) -> bool {
        as_is == Here::Unknown && !self.line.same && self.line.states.is_some_and(|s| s(&mut |p| f(p)))
    }
    /// It was here, as far as anybody knows.
    fn was_here(&self, kind: &str, id: Id, as_is: Here) -> bool {
        // (given here, and undone: who gave it says so)
        let given_here = || self.there.origins.of(id).is_some_and(|o| self.line.givers.contains(&o.0));
        match as_is {
            Here::Is(_) => true,
            Here::Other => given_here(),
            Here::Unknown => given_here() || self.line.same || self.went(as_is, &|p| match kind {
                "media" => p.media.get(&id).zip(self.there.media.get(&id)).is_some_and(|(a, b)| crate::merge::alike(a, b)),
                "timeline" => p.sequences.get(&id).zip(self.there.sequences.get(&id)).is_some_and(|(a, b)| a == b),
                "composition" => p.comps.get(&id).is_some_and(|a| self.there.comps.get(&id) == Some(a)),
                _ => p.groups.iter().any(|g| g.id == id && self.there.groups.contains(g)),
            }),
        }
    }
    /// The media of this project that one of that state is.
    fn media(&self, id: Id, as_is: Here) -> Option<Id> {
        let m = match as_is {
            Here::Is(m) => Some(self.under(id, m, &|n| self.here.media.contains_key(&n)).unwrap_or(m)),
            _ => Some(id),
        };
        let (a, b) = (m.and_then(|m| self.here.media.get(&m)), self.there.media.get(&id)?);
        let line = self.line.same && as_is == Here::Unknown;
        // (two items of one file are read in two ways: in a file beside this one they are one only where they are read alike)
        let known = |m: &MediaItem| m.info.fingerprint != 0 && m.info.fingerprint == b.info.fingerprint && (line || crate::merge::alike(m, b));
        match a {
            Some(_) if matches!(as_is, Here::Is(_)) => m,
            // (a generated one has no file that could be known again)
            Some(a) if known(a) || a.info.fingerprint == 0 && b.info.fingerprint == 0 && (&a.path, &a.name) == (&b.path, &b.name) => Some(id),
            Some(a) if line && (a.path == b.path || a.name == b.name) => Some(id),
            Some(_) if self.went(as_is, &|p| p.media.get(&id).is_some_and(|x| crate::merge::alike(x, b))) => Some(id),
            // (it was here, and comes back as what it was; one that was imported again in its place is the same)
            _ if matches!(as_is, Here::Is(_)) || self.was_here("media", id, as_is) => self.here.media.iter().find(|m| known(m.1) && m.1.path == b.path && m.1.name == b.name).map(|m| *m.0),
            _ => self.here.media.iter().find(|m| known(m.1)).map(|m| *m.0),
        }
    }
    /// The same of a timeline.
    fn line(&self, id: Id, as_is: Here, depth: u32) -> Option<Id> {
        let Some(b) = self.there.sequences.get(&id) else { return None };
        let here = |i: Id| self.here.sequences.get(&i);
        if let Here::Is(m) = as_is {
            return self.under(id, m, &|n| here(n).is_some());
        }
        let Some(a) = here(id) else { return None };
        if self.line.same && as_is == Here::Unknown {
            let part = |x: &ClipRef| b.clip(x.id).is_some_and(|y| (x.kind, x.media) == (y.kind, y.media));
            return (a.name == b.name || a.tracks().flat_map(|t| &t.clips).any(part)).then_some(id);
        }
        if let Some(k) = self.known.borrow().get(&id) {
            return k.then_some(id);
        }
        let same = depth < 16 && (a.rate, a.width, a.height) == (b.rate, b.width, b.height) && {
            let (b, others) = self.sequence(b, depth + 1);
            others.is_empty() && compare(a, &b).changes.is_empty()
        };
        let same = same || self.went(as_is, &|p| p.sequences.get(&id).is_some_and(|x| **x == **b));
        self.known.borrow_mut().insert(id, same);
        same.then_some(id)
    }
    fn comp(&self, id: Id, as_is: Here, depth: u32) -> Option<Id> {
        let b = self.there.comps.get(&id)?;
        if let Here::Is(m) = as_is {
            return self.under(id, m, &|n| self.here.comps.contains_key(&n));
        }
        let a = self.here.comps.get(&id)?;
        if self.line.same && as_is == Here::Unknown {
            return (a == b || a.name == b.name).then_some(id);
        }
        // (what it loads is the same as well)
        let same = a == b && depth < 16 && {
            let other = std::cell::Cell::new(false);
            let mut c = b.clone();
            crate::merge::map_comp(&mut c, &|id| {
                let was = *id;
                if was != b.id && self.read(id, depth + 1).is_some() || *id != was {
                    other.set(true)
                }
            });
            !other.get()
        };
        let same = same || self.went(as_is, &|p| p.comps.get(&id) == Some(b));
        same.then_some(id)
    }
    fn group(&self, id: Id, as_is: Here) -> Option<Id> {
        let of = |p: &Project, id: Id| p.groups.iter().find(|g| g.id == id).cloned();
        let b = of(self.there, id)?;
        if let Here::Is(m) = as_is {
            return self.under(id, m, &|n| of(self.here, n).is_some());
        }
        let a = of(self.here, id)?;
        (a == b || self.line.same && as_is == Here::Unknown && a.name == b.name || self.went(as_is, &|p| of(p, id).as_ref() == Some(&b))).then_some(id)
    }
    /// A number that names nothing which clips show: of something that was made there it is one that nothing has.
    fn own(&self, id: &mut Id, as_is: Here) {
        match as_is {
            Here::Is(m) => *id = m,
            Here::Other => *id += self.none,
            Here::Unknown => {}
        }
    }
    /// A number of that state as one of these; and, where it is something else here, what it is there and what the number is here (the number is one that nothing has).
    fn read(&self, id: &mut Id, depth: u32) -> Option<(String, String)> {
        let i = *id;
        if i == 0 {
            return None;
        }
        if let Some(n) = self.brought.get(&i) {
            *id = *n;
            return None;
        }
        let as_is = self.reads.number(i);
        let group = |p: &Project, id: Id| p.groups.iter().find(|g| g.id == id).map(|g| g.name.clone());
        let n = match as_is {
            Here::Is(m) => m,
            _ => i,
        };
        let (kind, there, here, now) = if let Some(m) = self.there.media.get(&i) {
            ("media", m.name.clone(), self.media(i, as_is), self.here.media.get(&n).map(|m| m.name.clone()))
        } else if let Some(q) = self.there.sequences.get(&i) {
            ("timeline", q.name.clone(), self.line(i, as_is, depth), self.here.sequences.get(&n).map(|q| q.name.clone()))
        } else if let Some(x) = self.there.comps.get(&i) {
            ("composition", x.name.clone(), self.comp(i, as_is, depth), self.here.comps.get(&n).map(|x| x.name.clone()))
        } else if let Some(g) = group(self.there, i) {
            ("group", g, self.group(i, as_is), group(self.here, n))
        } else {
            self.own(id, as_is);
            return None;
        };
        match here {
            Some(x) => {
                *id = x;
                None
            }
            None => {
                *id += self.none;
                let was = self.was_here(kind, i, as_is);
                if was {
                    self.gone.borrow_mut().push((kind, i))
                }
                // (a project of before: nobody has noted whose its numbers are)
                let untold = if as_is == Here::Unknown && !was && self.there.origins.of(i).is_none() { " (it was made before it was noted whose a number is, and no state of this project says that they are one)" } else { "" };
                Some((format!("'{there}'"), format!("{kind}:{n} is {}{untold}", now.map_or("nothing".into(), |n| format!("'{n}'")))))
            }
        }
    }
    /// A clip in these numbers; and what it shows that is something else here: wherever it names it (numbers are unique in a project, so what is one of a kind is
    /// of that kind wherever it stands).
    fn clip(&self, c: &ClipRef, depth: u32) -> (ClipRef, Option<(String, String)>) {
        let what: std::cell::RefCell<Option<(String, String)>> = Default::default();
        let up = |id: &mut Id| {
            if let Some(w) = self.read(id, depth) {
                what.borrow_mut().get_or_insert(w);
            }
        };
        let mut c = c.clone();
        crate::merge::map_clip(&mut c, &up);
        let what = what.into_inner();
        (c, what)
    }
    fn sequence(&self, b: &Sequence, depth: u32) -> (Sequence, Others) {
        let x = self.in_here(b, depth);
        (x.timeline, x.others)
    }
    fn in_here(&self, b: &Sequence, depth: u32) -> InHere {
        let (mut q, mut others, mut gone) = (b.clone(), Others::default(), HashMap::default());
        crate::merge::map_frame(&mut q, &|id| {
            if *id != 0 {
                self.own(id, self.reads.number(*id))
            }
        });
        for t in q.tracks_mut() {
            let mut changed = vec![];
            for (i, c) in t.clips.iter().enumerate() {
                let before = std::mem::take(&mut *self.gone.borrow_mut());
                let (n, what) = self.clip(c, depth);
                let mut of = std::mem::replace(&mut *self.gone.borrow_mut(), before);
                if let Some(w) = what {
                    others.insert(n.id, w);
                }
                if !of.is_empty() {
                    of.sort_unstable();
                    of.dedup();
                    gone.insert(n.id, of);
                }
                if !Arc::ptr_eq(&n, c) {
                    changed.push((i, n))
                }
            }
            if !changed.is_empty() {
                let t = Arc::make_mut(t);
                changed.into_iter().for_each(|(i, n)| t.clips[i] = n);
            }
        }
        InHere { timeline: q, others, gone }
    }
}
/// A timeline of another state in the numbers of this project, and its clips that show something else than the numbers are here. `line`: a step or a snapshot of this
/// project; else a file beside it.
pub fn in_these_numbers(here: &Project, there: &Project, b: &Sequence, line: bool) -> (Sequence, Others) {
    let x = in_here(here, there, b, &Line { same: line, ..Default::default() }, None, &HashMap::default());
    (x.timeline, x.others)
}
/// The same, with all that is known of the way that this project went. `free`: numbers from here on are those of nothing here (None: behind all that there are); `brought`:
/// what came back a moment ago.
pub fn in_here(here: &Project, there: &Project, b: &Sequence, line: &Line, free: Option<Id>, brought: &HashMap<Id, Id>) -> InHere {
    let none = free.unwrap_or(here.next_id.max(there.next_id).max(1));
    Numbers { here, there, reads: here.reads(there), line, brought, gone: Default::default(), known: Default::default(), none }.in_here(b, 0)
}
/// What of `q` (a part of another state, with all that it needs) is not here comes back, under the numbers that it had where nothing else has them, with who gave them.
/// Numbers there → numbers here, of media, timelines, compositions and groups.
pub fn come_back(p: &mut Project, there: &Project, mut q: Project, line: &Line) -> HashMap<Id, Id> {
    let mut to: HashMap<Id, Id> = HashMap::default();
    {
        let none = HashMap::default();
        let n = Numbers { here: p, there, reads: p.reads(there), line, brought: &none, gone: Default::default(), known: Default::default(), none: p.next_id.max(there.next_id).max(1) };
        let things = q.media.keys().chain(q.sequences.keys()).chain(q.comps.keys()).copied().chain(q.groups.iter().map(|g| g.id));
        for i in things.collect::<Vec<_>>() {
            let mut m = i;
            // (what is here already is that)
            if n.read(&mut m, 0).is_none() {
                to.insert(i, m);
            }
        }
    }
    q.media.retain(|i, _| !to.contains_key(i));
    q.sequences.retain(|i, _| !to.contains_key(i));
    q.comps.retain(|i, _| !to.contains_key(i));
    q.groups.retain(|g| !to.contains_key(&g.id));
    let homes: HashSet<Id> = p.bins.iter().filter(|b| !b.trash).map(|b| b.id).collect();
    // (the bins that it lay in there and that are gone here come back as well, all the way up)
    {
        let reads = p.reads(there);
        let here = |b: Id| match reads.number(b) {
            Here::Is(m) => homes.contains(&m),
            Here::Unknown => homes.contains(&b),
            Here::Other => false,
        };
        let mut need: HashSet<Id> = HashSet::default();
        let mut todo: Vec<Id> = q.media.keys().filter_map(|i| there.media.get(i)).map(|m| m.bin).chain(q.sequences.keys().filter_map(|i| there.sequences.get(i)).map(|s| s.bin)).chain(q.comps.keys().filter_map(|i| there.comps.get(i)).map(|k| k.bin)).collect();
        while let Some(b) = todo.pop() {
            if b == 0 || here(b) || need.contains(&b) {
                continue;
            }
            if let Some(x) = there.bins.iter().find(|x| x.id == b && !x.trash) {
                need.insert(b);
                todo.push(x.parent)
            }
        }
        q.bins = there.bins.iter().filter(|b| need.contains(&b.id)).cloned().collect();
    }
    (q.stills, q.queue) = (vec![], vec![]);
    let things: Vec<Id> = q.media.keys().chain(q.sequences.keys()).chain(q.comps.keys()).copied().chain(q.groups.iter().map(|g| g.id)).collect();
    let used = crate::ways::numbers_of(p);
    let given = p.given();
    let mut all = to.clone();
    for i in crate::ways::numbers_of(&q) {
        if all.contains_key(&i) {
            continue;
        }
        let own = match p.reads(there).number(i) {
            Here::Is(m) => Some(m),
            Here::Unknown => Some(i),
            Here::Other => None,
        };
        // (the bin that it lay in, where it is here)
        if let Some(m) = own.filter(|m| homes.contains(m)) {
            all.insert(i, m);
            continue;
        }
        let m = own.filter(|m| *m < given && !used.contains(m)).unwrap_or_else(|| {
            let m = p.new_id();
            if let Some((of, from)) = there.origins.of(i) {
                p.origins.lay(m, m + 1, of, from)
            }
            m
        });
        all.insert(i, m);
    }
    crate::merge::map_ids(&mut q, &|id| {
        if let Some(m) = all.get(id) {
            *id = *m
        }
    });
    // (into the bin that it lay in there, where that is here, or came back with it)
    let back: HashMap<Id, Id> = all.iter().map(|(i, m)| (*m, *i)).collect();
    let mine = p.origins.clone();
    let reads = mine.reads(&there.origins);
    let came: HashSet<Id> = q.bins.iter().map(|b| b.id).collect();
    p.bins.append(&mut q.bins);
    let home = |b: &mut Id, there: Option<Id>| {
        let was = there.map(|b| match (all.get(&b).filter(|m| came.contains(m)), reads.number(b)) {
            (Some(m), _) => *m,
            (None, Here::Is(m)) => m,
            (None, Here::Unknown) => b,
            (None, Here::Other) => 0,
        });
        *b = was.filter(|b| homes.contains(b) || came.contains(b)).unwrap_or(0)
    };
    for (i, mut m) in std::mem::take(&mut q.media).into_inner() {
        home(&mut Arc::make_mut(&mut m).bin, back.get(&i).and_then(|o| there.media.get(o)).map(|x| x.bin));
        p.media.insert(i, m);
    }
    for (i, mut s) in std::mem::take(&mut q.sequences) {
        home(&mut Arc::make_mut(&mut s).bin, back.get(&i).and_then(|o| there.sequences.get(o)).map(|x| x.bin));
        p.sequences.insert(i, s);
    }
    for (i, mut c) in std::mem::take(&mut q.comps) {
        home(&mut Arc::make_mut(&mut c).bin, back.get(&i).and_then(|o| there.comps.get(o)).map(|x| x.bin));
        p.comps.insert(i, c);
    }
    p.groups.append(&mut q.groups);
    crate::own_spaces::remember(p, &q.spaces);
    to.extend(things.into_iter().filter_map(|i| Some((i, *all.get(&i)?))));
    to
}
/// Takes changes over into a timeline; none named: all of them. They are those of `compare` of it and the other one.
pub fn take_over(p: &mut Project, seq: Id, b: &Sequence, keys: &[String]) -> Result<Vec<Difference>> {
    take_over_from(p, seq, b, &Others::default(), keys)
}
/// The same, of a timeline of another state (`in_these_numbers`): what shows something else is not taken over.
pub fn take_over_from(p: &mut Project, seq: Id, b: &Sequence, others: &Others, keys: &[String]) -> Result<Vec<Difference>> {
    let a = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
    ensure!(a.rate == b.rate, "'{}' has {} frames a second and '{}' {}: timelines of one rate are brought together", a.name, a.rate, b.name, b.rate);
    let cmp = compare(&a, b);
    let mut want: Vec<&Difference> = vec![];
    let mut parts: HashMap<&str, (bool, bool)> = HashMap::default();
    for k in keys {
        let (key, part) = match k.rsplit_once('.') {
            Some((k, "place")) => (k, (true, false)),
            Some((k, "look")) => (k, (false, true)),
            _ => (k.as_str(), (true, true)),
        };
        let c = cmp.changes.iter().find(|c| c.key == key).with_context(|| format!("there is no change '{k}' between the two. There are: {}", some(&cmp)))?;
        // (of one that is another in one way alone, the other part is nothing)
        ensure!(part == (true, true) || key.starts_with("clip:") && !c.source, "'{k}' is taken over as a whole: {key}");
        if !want.iter().any(|w| w.key == c.key) {
            want.push(c)
        }
        let e = parts.entry(c.key.as_str()).or_default();
        *e = (e.0 || part.0, e.1 || part.1);
    }
    if keys.is_empty() {
        want = cmp.changes.iter().collect();
    }
    if want.is_empty() {
        return Ok(vec![]);
    }
    let done: Vec<Difference> = want.iter().map(|c| (*c).clone()).collect();
    let has = |k: &str| want.iter().any(|c| c.key == k);
    // (looks go where places are locked: what must stay is looked at at the end)
    in_place(p, seq, |e| {
        let mine = as_first(b, &cmp.clips, e.p);
        if has("settings") {
            let mut r = Sequence { id: a.id, name: a.name.clone(), bin: a.bin, off: a.off, position_lock: a.position_lock, multicam: a.multicam, came: a.came.clone(), dolby: a.dolby.clone(), comments: a.comments.clone(), markers: a.markers.clone(), ..b.clone() };
            (r.video, r.audio, r.subs) = (a.video.clone(), a.audio.clone(), a.subs.clone());
            (r.buses, r.vcas, r.master, r.master_fx, r.master_muted, r.main_format) = (a.buses.clone(), a.vcas.clone(), a.master.clone(), a.master_fx.clone(), a.master_muted, a.main_format);
            r.grade = r.grade.take().map(|g| Arc::new(fresh_grade(e.p, &g)));
            r.fx.iter_mut().for_each(|x| fresh_fx(e.p, x));
            e.s = r;
        }
        let tracks = e.take_tracks(&a, b, &cmp, &want)?;
        // clips: first away, then to their places
        let gone: HashSet<Id> = want.iter().filter(|c| c.key.starts_with("-clip:") || c.key.starts_with("clip:")).map(|c| c.a).collect();
        let mut held: HashMap<Id, (Id, ClipRef)> = HashMap::default();
        for tr in e.all() {
            if !e.t(tr).clips.iter().any(|c| gone.contains(&c.id)) {
                continue;
            }
            e.unlocked(tr)?;
            let id = e.t(tr).id;
            for c in e.tm(tr).clips.extract_if(.., |c| gone.contains(&c.id)) {
                held.insert(c.id, (id, c));
            }
        }
        // (who is left alone of a link has none)
        held.values().map(|h| h.1.link).collect::<Vec<_>>().into_iter().for_each(|l| e.note_thinned(l));
        let mut came: Vec<(Id, Id)> = vec![];
        for c in want.iter().filter(|c| c.key.starts_with("+clip:") || c.key.starts_with("clip:")) {
            let (place, look) = parts.get(c.key.as_str()).copied().unwrap_or((true, true));
            let from = b.find(c.b).map(|f| f.0.id).context("clip")?;
            let to = if place { tracks.get(&from).copied() } else { held.get(&c.a).map(|h| h.0) };
            let Some(to) = to else { bail!("'{}' goes to {}, which is not there: take over its track as well (+track:{from})", mine[&c.b].name, label_of(b, from)) };
            let mut n = match held.get(&c.a) {
                Some((_, old)) if !look => { let mut n = (**old).clone(); set_place(&mut n, &mine[&c.b]); n }
                Some((_, old)) if !place => { let mut n = mine[&c.b].clone(); set_place(&mut n, old); n }
                _ => mine[&c.b].clone(),
            };
            if let Some((was, is)) = others.get(&c.b).filter(|_| look || c.a == 0) {
                bail!("'{}' shows {was} there, and here {is}: nothing was taken over. A bin that is written to a file there (bin_file op=export) brings it here", n.name)
            }
            // who is linked with whom comes at the end
            n.link = held.get(&c.a).map_or(0, |h| h.1.link);
            if look || c.a == 0 {
                came.push((n.id, c.b));
            }
            let tr = e.track(to)?;
            e.unlocked(tr)?;
            if c.a == 0 && e.p.media.get(&n.media).is_none() && n.kind == ClipKind::Media {
                bail!("'{}' shows media that is not in this project (media:{})", n.name, n.media)
            }
            e.tm(tr).clips.push(Arc::new(n));
        }
        for tr in e.all() {
            let t = e.t(tr);
            if t.clips.windows(2).any(|w| w[0].start > w[1].start) {
                e.tm(tr).clips.sort_by_key(|c| c.start);
            }
            if let Some(w) = e.t(tr).clips.windows(2).find(|w| w[0].end() > w[1].start) {
                bail!("'{}' and '{}' would lie over each other on {} at {}: take over both, or neither", w[0].name, w[1].name, e.label(tr), e.tc(w[1].start));
            }
        }
        e.take_links(b, &cmp, &came);
        // whom values follow is there as well
        for (n, from) in &came {
            let Some(old) = b.clip(*from) else { continue };
            let lost = crate::links::followed(old).into_iter().find(|x| mine.get(x).is_some_and(|m| e.find(m.id).is_err()));
            if let Some(x) = lost {
                bail!("a value of '{}' follows '{}', which is not there: take over that as well (+clip:{x})", e.find(*n).map_or(String::new(), |(tr, i)| e.c(tr, i).name.clone()), mine[&x].name)
            }
        }
        for c in want.iter().filter(|c| c.key.starts_with("-track:")) {
            let tr = e.track(c.a)?;
            e.unlocked(tr)?;
            ensure!(e.t(tr).clips.is_empty(), "{} is not empty: take over what becomes of its clips as well", e.label(tr));
            e.drop_track(tr);
        }
        if has("order") {
            for k in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
                let want: Vec<Id> = b.list(k).iter().filter_map(|t| tracks.get(&t.id).copied()).collect();
                let at = |id: Id| want.iter().position(|w| *w == id);
                let list = e.s.list_mut(k);
                let mut known: Vec<TrackRef> = list.iter().filter(|t| at(t.id).is_some()).cloned().collect();
                known.sort_by_key(|t| at(t.id));
                let mut next = known.into_iter();
                list.iter_mut().filter(|t| at(t.id).is_some()).for_each(|t| *t = next.next().unwrap_or_else(|| t.clone()));
            }
        }
        for c in want.iter().filter(|c| c.key.contains("marker:")) {
            match b.markers.iter().find(|m| m.id == c.b) {
                None => e.s.markers.retain(|m| m.id != c.a),
                Some(m) => {
                    let id = if c.a != 0 { c.a } else { e.p.new_id() };
                    e.s.markers.retain(|m| m.id != c.a || c.a == 0);
                    e.s.markers.push(Marker { id, ..m.clone() });
                }
            }
        }
        if has("mix") {
            e.take_mix(b, &tracks);
        } else {
            let new: Vec<Id> = want.iter().filter(|c| c.key.starts_with("+track:")).map(|c| c.b).collect();
            e.take_feeds(b, &tracks, &new);
        }
        Ok(())
    })?;
    Ok(done)
}
fn some(c: &Compared) -> String {
    let v: Vec<&str> = c.changes.iter().take(12).map(|c| c.key.as_str()).collect();
    if v.is_empty() { "none, they are alike".into() } else { v.join(", ") }
}
impl Ed<'_> {
    /// Tracks that come and what is set on others; which track of the second timeline is which one now.
    fn take_tracks(&mut self, a: &Sequence, b: &Sequence, cmp: &Compared, want: &[&Difference]) -> Result<HashMap<Id, Id>> {
        let mut to = cmp.tracks.clone();
        for c in want.iter().filter(|c| c.key.starts_with("+track:")) {
            let t = b.track(c.b).context("track")?;
            // behind the one that it stands behind there
            let list = b.list(t.kind);
            let k = list.iter().position(|x| x.id == t.id).unwrap_or(0);
            let behind = list[..k].iter().rev().find_map(|x| to.get(&x.id)).and_then(|x| self.s.list(t.kind).iter().position(|y| y.id == *x));
            let at = behind.map_or(0, |i| i + 1);
            let tr = self.new_track(t.kind, Some(at), "")?;
            let id = self.t(tr).id;
            // (one that comes back to its timeline is called as it was)
            // (where the others are paired by their places, it is too)
            let by_id = a.list(t.kind).is_empty() || a.list(t.kind).iter().any(|x| list.iter().any(|y| y.id == x.id));
            let back = by_id && t.id < self.p.given() && self.p.sequences.contains_key(&b.id) && !self.p.sequences.having_id(t.id).any(|s| s.track(t.id).is_some()) && self.s.track(t.id).is_none();
            let id = if back { t.id } else { id };
            let mut n = Track { id, clips: vec![], feed: Feed { format: t.feed.format, channels: t.feed.channels, auto: t.feed.auto, ..Default::default() }, locked: false, ..(**t).clone() };
            n.fx.iter_mut().chain(&mut n.afx).for_each(|e| fresh_fx(self.p, e));
            *self.tm(tr) = n;
            to.insert(t.id, id);
        }
        for c in want.iter().filter(|c| c.key.starts_with("track:")) {
            let (old, t) = (a.track(c.a).context("track")?, b.track(c.b).context("track")?);
            let tr = self.track(c.a)?;
            let mut n = Track { id: old.id, clips: self.t(tr).clips.clone(), feed: old.feed.clone(), locked: old.locked, position_lock: old.position_lock, ..(**t).clone() };
            n.fx.iter_mut().chain(&mut n.afx).for_each(|e| fresh_fx(self.p, e));
            *self.tm(tr) = n;
        }
        // whom they listen to, as far as it is there
        let s = &mut self.s;
        duck::follow(s, &to);
        Ok(to)
    }
    /// Who is linked with whom, of what came: as there, as far as it is here.
    fn take_links(&mut self, b: &Sequence, cmp: &Compared, came: &[(Id, Id)]) {
        let here: HashMap<Id, Id> = cmp.clips.iter().map(|(b, a)| (*b, *a)).chain(came.iter().map(|(n, b)| (*b, *n))).collect();
        let mut groups: HashMap<Id, Vec<Id>> = HashMap::default();
        for c in b.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0) {
            groups.entry(c.link).or_default().push(c.id)
        }
        let link_of = |e: &Ed, id: Id| e.find(id).ok().map(|(tr, i)| e.c(tr, i).link);
        let mut groups: Vec<Vec<Id>> = groups.into_values().collect();
        groups.sort();
        let moved: HashSet<Id> = came.iter().map(|x| x.0).collect();
        // out of the groups of before
        for (n, _) in came {
            if let Some(old) = link_of(self, *n).filter(|l| *l != 0) {
                self.note_thinned(old);
                if let Ok((tr, i)) = self.find(*n) {
                    self.cm(tr, i).link = 0
                }
            }
        }
        for g in groups {
            let members: Vec<Id> = g.iter().filter_map(|b| here.get(b).copied()).filter(|c| self.find(*c).is_ok()).collect();
            if members.len() < 2 || !members.iter().any(|m| moved.contains(m)) {
                continue;
            }
            // the link that those have that stay as they were, where it is one
            let mut old: Vec<Id> = members.iter().filter(|m| !moved.contains(m)).filter_map(|m| link_of(self, *m)).collect();
            old.sort_unstable();
            old.dedup();
            let link = match old[..] {
                [one] if one != 0 => one,
                _ => self.p.new_id(),
            };
            for m in members.iter().filter(|m| moved.contains(m)) {
                if let Ok((tr, i)) = self.find(*m) {
                    self.cm(tr, i).link = link
                }
            }
            // and which were disabled together
            let off = parts_off(b);
            for bid in g.iter().filter(|x| here.get(x).is_some_and(|m| moved.contains(m))) {
                let part = off.get(bid).copied().unwrap_or(0);
                let others: Vec<Id> = g.iter().filter(|x| *x != bid && off.get(x).copied().unwrap_or(0) == part).filter_map(|x| here.get(x).copied()).filter(|m| !moved.contains(m) || *m < here[bid]).collect();
                let known = others.iter().filter_map(|m| self.find(*m).ok()).map(|(tr, i)| self.c(tr, i).off_with).find(|x| *x != 0);
                if let Ok((tr, i)) = self.find(here[bid]) {
                    self.cm(tr, i).off_with = if part == 0 { 0 } else { known.unwrap_or(here[bid]) };
                }
            }
            self.note_thinned(link);
        }
    }
    /// Where tracks of sound that came go to, as far as that is here.
    fn take_feeds(&mut self, b: &Sequence, tracks: &HashMap<Id, Id>, new: &[Id]) {
        let bus = |k: usize, x: &Bus| self.s.buses.iter().find(|y| y.id == x.id).or(self.s.buses.get(k).filter(|y| y.name == x.name)).map(|y| (x.id, y.id));
        let vca = |k: usize, x: &Vca| self.s.vcas.iter().find(|y| y.id == x.id).or(self.s.vcas.get(k).filter(|y| y.name == x.name)).map(|y| (x.id, y.id));
        let buses: HashMap<Id, Id> = b.buses.iter().enumerate().filter_map(|(k, x)| bus(k, x)).collect();
        let vcas: HashMap<Id, Id> = b.vcas.iter().enumerate().filter_map(|(k, x)| vca(k, x)).collect();
        for t in b.audio.iter().filter(|t| new.contains(&t.id)) {
            let mut f = t.feed.clone();
            (f.out, f.vca) = (buses.get(&f.out).copied().unwrap_or(0), vcas.get(&f.vca).copied().unwrap_or(0));
            f.sends.retain(|x| buses.contains_key(&x.bus));
            f.sends.iter_mut().for_each(|x| (x.id, x.bus) = (self.p.new_id(), buses[&x.bus]));
            if let Some(x) = tracks.get(&t.id).and_then(|id| self.s.track_mut(*id)) {
                x.feed = f
            }
        }
        // and who listens to them there does here
        let ears = |p: &crate::ParamSet| duck::LISTENS.iter().filter_map(|(k, _)| duck::named(p, k).filter(|x| new.contains(x)).and_then(|x| Some((*k, *tracks.get(&x)?)))).collect::<Vec<_>>();
        for t in &b.audio {
            let v = ears(&t.audio);
            if let Some(x) = tracks.get(&t.id).filter(|_| !v.is_empty()).and_then(|id| self.s.track_mut(*id)) {
                v.into_iter().for_each(|(k, of)| duck::set_named(&mut x.audio, k, Some(of)))
            }
        }
        for x in &b.buses {
            let v = ears(&x.audio);
            if let Some(y) = buses.get(&x.id).filter(|_| !v.is_empty()).and_then(|i| self.s.buses.iter_mut().find(|y| y.id == *i)) {
                v.into_iter().for_each(|(k, of)| duck::set_named(&mut Arc::make_mut(y).audio, k, Some(of)))
            }
        }
        ears(&b.master).into_iter().for_each(|(k, of)| duck::set_named(&mut self.s.master, k, Some(of)));
    }
    fn take_mix(&mut self, b: &Sequence, tracks: &HashMap<Id, Id>) {
        let (mut buses, mut vcas): (HashMap<Id, Id>, HashMap<Id, Id>) = Default::default();
        for (k, x) in b.buses.iter().enumerate() {
            let same = self.s.buses.iter().find(|y| y.id == x.id).or(self.s.buses.get(k).filter(|y| y.name == x.name && !b.buses.iter().any(|z| z.id == y.id)));
            let id = same.map(|y| y.id).unwrap_or_else(|| self.p.new_id());
            buses.insert(x.id, id);
        }
        for (k, x) in b.vcas.iter().enumerate() {
            let same = self.s.vcas.iter().find(|y| y.id == x.id).or(self.s.vcas.get(k).filter(|y| y.name == x.name && !b.vcas.iter().any(|z| z.id == y.id)));
            let id = same.map(|y| y.id).unwrap_or_else(|| self.p.new_id());
            vcas.insert(x.id, id);
        }
        let mut feed = |p: &mut Project, f: &Feed| {
            let mut f = f.clone();
            let of = |m: &HashMap<Id, Id>, i: Id| m.get(&i).copied().unwrap_or(0);
            (f.out, f.vca) = (of(&buses, f.out), of(&vcas, f.vca));
            f.sends.retain(|x| buses.contains_key(&x.bus));
            f.sends.iter_mut().for_each(|x| (x.id, x.bus) = (p.new_id(), of(&buses, x.bus)));
            f
        };
        let mut list = vec![];
        for x in &b.buses {
            let mut n = Bus { id: buses[&x.id], feed: feed(self.p, &x.feed), ..(**x).clone() };
            n.afx.iter_mut().for_each(|e| fresh_fx(self.p, e));
            list.push(Arc::new(n));
        }
        self.s.buses = list;
        self.s.vcas = b.vcas.iter().map(|x| Vca { id: vcas[&x.id], ..x.clone() }).collect();
        for t in &b.audio {
            let Some(id) = tracks.get(&t.id) else { continue };
            let f = feed(self.p, &t.feed);
            let ears: Vec<(&str, Option<Id>)> = duck::LISTENS.iter().map(|(k, _)| (*k, duck::named(&t.audio, k).and_then(|x| tracks.get(&x).copied().or(Some(x))))).collect();
            if let Some(x) = self.s.track_mut(*id) {
                x.feed = f;
                ears.into_iter().filter(|(k, of)| duck::named(&x.audio, k) != *of).collect::<Vec<_>>().into_iter().for_each(|(k, of)| duck::set_named(&mut x.audio, k, of));
            }
        }
        let s = &mut self.s;
        duck::follow(s, tracks);
        (s.master, s.master_muted, s.main_format) = (b.master.clone(), b.master_muted, b.main_format);
        s.master_fx = b.master_fx.clone();
        let p = &mut *self.p;
        self.s.master_fx.iter_mut().for_each(|x| fresh_fx(p, x));
    }
}
