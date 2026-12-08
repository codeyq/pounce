//! What two people did to one gapless timeline. Where something lies there is not a thing that anybody sets: the storyline has no gaps, and everything else lies over a
//! picture of it. So the order of its clips and their lengths come together, and of the rest to which picture it belongs and where in it; the places follow from that.
//! Nothing is black then, and what lay over a picture lies over it still. What cannot come together is a conflict that names it: a clip that one has cut in two and the
//! other made longer or shorter, or taken out; a clip over the film that both have moved.
use super::*;
use crate::edit::gapless::{base, connect_all, connection, nearest, runs_otherwise, slipped};
use std::collections::{HashMap, HashSet};
mod beside;
pub(super) use beside::{Pair, fitted};
use beside::{Beside, Kind, Parts, Place, Thing, instead, parts, shows, together, with_pictures};

/// Both are gapless, and the storyline is one for all three. (Whether one of them has locked it: the other one did what they did.)
pub(super) fn is([b, o, t]: [&Sequence; 3]) -> bool {
    let first = |s: &Sequence| s.video.first().map(|t| t.id);
    o.gapless && t.gapless && first(b).is_some() && first(b) == first(o) && first(b) == first(t)
}
/// One has made a timeline gapless, and the other has left gaps in what is its storyline then: either they close, or it stays one of tracks.
pub(super) fn closed(mut s: Sequence, o: &Sequence, t: &Sequence, name: &str, c: &mut Ctx) -> Sequence {
    if !s.gapless || o.gapless == t.gapless || crate::edit::gapless::gaps(&s).is_empty() {
        return s;
    }
    let side = c.add(name, "gapless", "was made gapless by one, and has gaps in its first video track by the other: gapless they close");
    if if side == Side::Ours { o.gapless } else { t.gapless } {
        return sequence(&s, &s, &s, name, c, None);
    }
    s.gapless = false;
    s
}
/// Clips of the storyline are gone, or are as one of them has them: those behind them move up, with what lies over them. Where it came of two, everything else
/// comes of them again over the clips as they are now (what lay over a picture that is there again lies over it); what is said and decided of it, once.
pub(crate) fn moved_up(s: &Sequence, c: &mut Ctx) -> Sequence {
    let Some(([b, o, t], said)) = c.gapless.get(&s.id).cloned() else { return sequence(s, s, s, "", c, None) };
    let mut d = Ctx { decide: c.decide, next: c.next, whose: c.whose, strange: c.strange, others: c.others, rate: Some(s.rate), ..Default::default() };
    let x = sequence(&b, &o, &t, &format!("timeline:{}", s.id), &mut d, Some(s));
    c.next = d.next;
    for l in &said {
        if let Some(i) = c.told.iter().position(|x| x == l) {
            c.told.remove(i);
        }
    }
    c.told.extend(d.told.iter().cloned());
    let settled: Vec<_> = d.settled.into_iter().filter(|x| !c.settled.contains(x)).collect();
    c.settled.extend(settled);
    let out: Vec<_> = d.out.into_iter().filter(|x| !c.out.contains(x)).collect();
    c.out.extend(out);
    c.gapless.insert(s.id, ([b, o, t], d.told));
    x
}
/// To which clip of the storyline something belongs, and where its content begins in that clip's. (`to` 0: to none; it stays at its time.)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hang {
    to: Id,
    at: Time,
}
type Home = (Id, ClipRef);
/// What a clip shows of what it was: from, to.
fn extent(c: &Clip) -> (Time, Time, Time) {
    (c.key_origin, c.key_origin + c.dur, c.src_in)
}
struct State {
    /// The storyline, in order.
    main: Vec<ClipRef>,
    by: HashMap<Id, ClipRef>,
    /// All clips with their tracks, without their places.
    clips: BTreeMap<Id, Home>,
    /// What is not of the storyline, markers too.
    hangs: HashMap<Id, Hang>,
    /// Where that lies, and of what lies behind the end of the film.
    starts: HashMap<Id, Time>,
    behind: HashMap<Id, Time>,
    end: Time,
}
impl State {
    fn of(s: &Sequence) -> State {
        let main = s.video.first().map_or(vec![], |t| t.clips.clone());
        let by: HashMap<Id, ClipRef> = main.iter().map(|c| (c.id, c.clone())).collect();
        let mut links: HashMap<Id, Vec<&ClipRef>> = HashMap::new();
        main.iter().filter(|c| c.link != 0).for_each(|c| links.entry(c.link).or_default().push(c));
        let over = |a: &Clip, b: &Clip| a.end().min(b.end()) - a.start.max(b.start);
        let (mut clips, mut hangs) = (BTreeMap::new(), HashMap::new());
        let first = s.video.first().map(|t| t.id);
        for t in s.tracks() {
            for c in &t.clips {
                clips.insert(c.id, (t.id, Arc::new(Clip { start: Time::ZERO, connected: Default::default(), ..(**c).clone() })));
                if Some(t.id) == first {
                    continue;
                }
                let caption = t.kind == TrackKind::Subtitle;
                let mine = links.get(&c.link).and_then(|v| v.iter().max_by_key(|v| over(v, c))).filter(|v| !caption || over(v, c).0 > 0).copied();
                let held = || by.get(&c.connected.to).filter(|a| base(a) + c.connected.at == base(c));
                let on = mine.or_else(held).or_else(|| nearest(&main, if caption { c.start + c.dur / 2 } else { c.start })).filter(|_| !t.locked);
                hangs.insert(c.id, on.map_or(Hang { to: 0, at: base(c) }, |a| Hang { to: a.id, at: base(c) - base(a) }));
            }
        }
        for m in &s.markers {
            let on = nearest(&main, m.t).filter(|_| !s.markers_stay);
            hangs.insert(m.id, on.map_or(Hang { to: 0, at: m.t }, |a| Hang { to: a.id, at: m.t - base(a) }));
        }
        let at = |t: &TrackRef| t.clips.iter().map(|c| (c.id, c.start)).collect::<Vec<_>>();
        let starts: HashMap<Id, Time> = s.tracks().filter(|t| Some(t.id) != first).flat_map(at).chain(s.markers.iter().map(|m| (m.id, m.t))).collect();
        let end = main.last().map_or(Time::ZERO, |c| c.end());
        let behind = starts.iter().filter(|x| *x.1 >= end).map(|(i, t)| (*i, *t)).collect();
        State { main, by, clips, hangs, starts, behind, end }
    }
    /// Its clips that are parts of one that `whole` has in one piece: the part, and that clip.
    fn parts_of(&self, whole: &State) -> Vec<(Id, Id)> {
        let like = |a: &Clip, b: &Clip| (a.kind, a.media, a.sequence, a.comp, a.stream, a.speed, a.reverse, &a.generator) == (b.kind, b.media, b.sequence, b.comp, b.stream, b.speed, b.reverse, &b.generator);
        let mut out = vec![];
        for x in self.main.iter().filter(|x| !whole.by.contains_key(&x.id)) {
            let (from, to, _) = extent(x);
            // (of shots of one recording, the one that showed what it shows)
            let same = |r: &&ClipRef| (r.source_time(base(r) + from) - x.source_time(x.start)).0.abs() < FLICKS / 16;
            // (it begins where that one ends now)
            let of = |r: &&ClipRef| {
                let was = extent(r);
                let here = self.by.get(&r.id);
                // (of one whose end was pulled out since: the same picture where it begins)
                let ends = to <= was.1 || from < was.1 && x.remap.is_empty() && r.remap.is_empty() && same(r);
                like(r, x) && was.0 < from && ends && here.is_none_or(|h| extent(h).1 <= from || slipped(r, h) && was.0 + h.dur <= from)
            };
            if let Some(r) = whole.main.iter().filter(of).max_by_key(|r| (same(r), self.by.get(&r.id).map(|h| extent(h).1))) {
                out.push((x.id, r.id))
            }
        }
        out
    }
    /// A clip, what is linked to it and what was cut off from it, as they were.
    fn put_back(&mut self, was: &State, of: &BTreeSet<Id>) {
        // (what lay over one that this side had taken out lies over it again, where it stayed at its time and lies over another one only for that)
        let lost: BTreeSet<Id> = of.iter().filter(|i| was.by.contains_key(i) && !self.by.contains_key(i)).copied().collect();
        for (id, h) in was.hangs.iter().filter(|(id, h)| lost.contains(&h.to) && self.starts.get(id) == was.starts.get(id)) {
            if let Some(mine) = self.hangs.get_mut(id).filter(|m| !of.contains(&m.to)) {
                *mine = *h
            }
        }
        let links: BTreeSet<Id> = of.iter().filter_map(|i| self.clips.get(i).or(was.clips.get(i))).map(|h| h.1.link).filter(|l| *l != 0).collect();
        let with = |id: &Id, h: &Home| of.contains(id) || links.contains(&h.1.link);
        self.clips.retain(|id, h| was.clips.contains_key(id) || !with(id, h));
        for (id, h) in was.clips.iter().filter(|(id, h)| with(id, h)) {
            let mine = self.clips.entry(*id).or_insert_with(|| h.clone());
            if extent(&mine.1) != extent(&h.1) {
                let c = Arc::make_mut(&mut mine.1);
                (c.dur, c.key_origin, c.src_in) = (h.1.dur, h.1.key_origin, h.1.src_in)
            }
        }
        let there: HashMap<Id, ClipRef> = self.clips.iter().map(|(i, h)| (*i, h.1.clone())).collect();
        self.main.retain(|c| there.contains_key(&c.id));
        // (what was taken out stands where it stood)
        for (i, c) in was.main.iter().enumerate().filter(|(_, c)| of.contains(&c.id)) {
            if !self.main.iter().any(|x| x.id == c.id) {
                let behind = was.main[..i].iter().rev().find_map(|p| self.main.iter().position(|x| x.id == p.id));
                self.main.insert(behind.map_or(0, |k| k + 1), c.clone())
            }
        }
    }
}
/// Clips that one has cut in two, or made whole again, while the other changed what they show: somebody decides whose it is. The clip that each part is of.
fn cuts(b: &State, o: &mut State, t: &mut State, c: &mut Ctx) -> HashMap<Id, Id> {
    let mut root: HashMap<Id, Id> = HashMap::new();
    let mut met: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    for (one, other) in [(&*o, &*t), (&*t, &*o)] {
        let same = |id: Id| b.by.get(&id).zip(other.by.get(&id)).is_some_and(|(x, y)| extent(x) == extent(y));
        let theirs: BTreeSet<Id> = other.parts_of(b).into_iter().map(|p| p.1).collect();
        for (x, r) in one.parts_of(b) {
            root.insert(x, r);
            if !same(r) || theirs.contains(&r) {
                met.entry(r).or_default().extend([x, r])
            }
        }
        // (nothing has come between the two parts)
        let between = |s: &State, r: Id, x: Id| -> Option<BTreeSet<Id>> {
            let at = |id: Id| s.main.iter().position(|c| c.id == id);
            let (i, k) = (at(r)?, at(x)?);
            (i < k).then(|| s.main[i + 1..k].iter().map(|c| c.id).collect())
        };
        // (or the other one has left everything in its place)
        let still = other.main.iter().map(|c| c.id).eq(b.main.iter().map(|c| c.id));
        let next = |x: Id, r: Id| still || between(other, r, x).zip(between(b, r, x)).is_some_and(|(now, was)| now.is_subset(&was));
        for (x, r) in b.parts_of(one) {
            root.insert(x, r);
            let as_one = one.by.get(&r).zip(other.by.get(&r)).is_some_and(|(p, q)| extent(p) == extent(q)) && !other.by.contains_key(&x);
            if !as_one && !(same(r) && same(x) && next(x, r)) {
                met.entry(r).or_default().extend([x, r])
            }
        }
    }
    // (both have put something else in the place of a shot: a compound, each one's own)
    for r in b.main.iter().map(|r| r.id) {
        let ([Some(x), Some(y)], false) = ([&*o, &*t].map(|s| instead(b, s, r)), met.contains_key(&r)) else { continue };
        let ids = |l: &[ClipRef]| l.iter().map(|c| c.id).collect::<Vec<Id>>();
        let (old, new) = ([ids(x.0), ids(y.0)], [ids(x.1), ids(y.1)]);
        if new[0] != new[1] {
            let side = c.add(&format!("clip:{r}"), "", "each of the two has put something else in its place");
            let k = usize::from(side == Side::Ours);
            let loses = if side == Side::Ours { &mut *t } else { &mut *o };
            loses.put_back(b, &old[k].iter().chain(&new[k]).copied().collect())
        }
    }
    // (one has put something in the place of a shot, and the other has changed the shot: where that one's holds, the shot is there instead of what was put there)
    for (made, side) in [(Side::Ours, Side::Theirs), (Side::Theirs, Side::Ours)] {
        for r in b.main.iter().map(|r| r.id) {
            let (one, other) = if made == Side::Ours { (&mut *o, &*t) } else { (&mut *t, &*o) };
            let Some(run) = instead(b, one, r).filter(|_| other.by.contains_key(&r) && other.clips.get(&r) != b.clips.get(&r)) else { continue };
            let of: BTreeSet<Id> = run.0.iter().chain(run.1).map(|c| c.id).collect();
            let x = Conflict { object: format!("clip:{r}"), field: String::new(), text: gone_text(c, true, made == Side::Theirs, made == Side::Ours).into() };
            if c.decide.and_then(|d| d(&x)) == Some(side) {
                one.put_back(b, &of)
            }
        }
    }
    for (r, of) in met {
        let side = c.add(&format!("clip:{r}"), "dur", "was cut in two, or made whole again, by one, and the other has changed what it shows");
        let loses = if side == Side::Ours { &mut *t } else { &mut *o };
        loses.put_back(b, &of)
    }
    root
}
/// `fix`: what became of it since, clip by clip (gone, or as one of them has it).
pub(super) fn sequence(b: &Sequence, o: &Sequence, t: &Sequence, name: &str, c: &mut Ctx, fix: Option<&Sequence>) -> Sequence {
    let bare = |s: &Sequence| {
        let mut s = Sequence { video: vec![], audio: vec![], subs: vec![], ..s.clone() };
        s.markers.iter_mut().for_each(|m| m.t = Time::ZERO);
        Arc::new(s)
    };
    let mut s = one(Some(&bare(b)), Some(&bare(o)), Some(&bare(t)), name, c, &|_, _| {}).map_or_else(|| o.clone(), |x| (*x).clone());
    // (a clip that one of them has again under another number is the same: by the number of `ours`)
    let (mut b2, mut t2) = (None, None);
    let back: HashMap<Id, Id> = same_again(b, o).into_iter().map(|(x, r)| (r, x)).collect();
    if !back.is_empty() {
        (b2, t2) = (Some(renamed(b, &back)), Some(renamed(t, &back)))
    }
    let b = b2.as_ref().unwrap_or(b);
    let to = same_again(b, t2.as_ref().unwrap_or(t));
    if !to.is_empty() {
        t2 = Some(renamed(t2.as_ref().unwrap_or(t), &to))
    }
    let t = t2.as_ref().unwrap_or(t);
    let first = b.video[0].id;
    let (sb, mut so, mut st) = (State::of(b), State::of(o), State::of(t));
    let root = cuts(&sb, &mut so, &mut st, c);
    let root = |mut id: Id| {
        for _ in 0..1000 {
            let Some(r) = root.get(&id) else { break };
            id = *r
        }
        id
    };
    // every clip, wherever it is
    let ids: BTreeSet<Id> = sb.clips.keys().chain(so.clips.keys()).chain(st.clips.keys()).copied().collect();
    let mut homes: BTreeMap<Id, Home> = BTreeMap::new();
    let had: BTreeSet<Id> = b.tracks().map(|t| t.id).collect();
    for id in ids {
        if let Some(h) = clip(id, sb.clips.get(&id), so.clips.get(&id), st.clips.get(&id), &had, c) {
            homes.insert(id, h);
        }
    }
    if let Some(f) = fix {
        let now: HashMap<Id, &ClipRef> = f.tracks().flat_map(|t| &t.clips).map(|x| (x.id, x)).collect();
        homes.retain(|id, _| now.contains_key(id));
        for (id, h) in &mut homes {
            let x = Clip { start: Time::ZERO, connected: Default::default(), ..(**now[id]).clone() };
            if x != *h.1 {
                h.1 = Arc::new(x)
            }
        }
    }
    // the storyline: its clips in order, one behind the other. A shot that one has cut is cut for all: what is put behind it is behind its last part. And what one has put in the place of
    // shots stands where those do: what the other one put before them is before it, and where that one took them, it goes
    let family = family(&[&sb, &so, &st], &root);
    let long = |s: &State| s.main.iter().map(|c| (c.id, c.dur)).collect::<HashMap<Id, Time>>();
    let (lb, lo, lt) = (in_parts(&sb, &family, &root), in_parts(&so, &family, &root), in_parts(&st, &family, &root));
    let (db, dso, dst) = (long(&sb), long(&so), long(&st));
    let stood = [Stood::of((&lb, &db), (&lo, &dso), &lt), Stood::of((&lb, &db), (&lt, &dst), &lo)];
    let (lo, lt) = (stood[0].iter().fold(lo, |l, x| x.shots(l)), stood[1].iter().fold(lt, |l, x| x.shots(l)));
    let what = |id: &Id| {
        let Some(h) = so.clips.get(id).or(st.clips.get(id)) else { return String::new() };
        let mut x = h.1.clone();
        crate::merge::map_clip(&mut x, &|n: &mut Id| *n = 0);
        serde_json::to_string(&*x).unwrap_or_default()
    };
    let whose = c.whose;
    let before = |x: &Id, y: &Id| by_origin(whose, *x, *y).then_with(|| if x == y { Ordering::Equal } else { what(x).cmp(&what(y)) });
    let strange = c.strange;
    let mut order = order(&lb, &lo, &lt, &before, strange, &mut || c.add(name, "order", "the clips of the storyline were put into another order meanwhile"));
    for (has, l) in [Side::Ours, Side::Theirs].into_iter().zip(&stood) {
        for x in l {
            let last = x.between(&order, &|id| homes.contains_key(id)) && c.add(name, "order", "a clip was put between two that are no longer there by themselves: what stands in their place cannot be taken apart there") != has;
            order = x.back(order, last)
        }
    }
    let (mut main, mut at): (Vec<ClipRef>, Time) = (vec![], Time::ZERO);
    // (where each of them begins, and where one began that is not there any more)
    let mut stands: HashMap<Id, Time> = HashMap::new();
    for id in order {
        stands.insert(id, at);
        if let Some((_, x)) = homes.get_mut(&id).filter(|h| h.0 == first) {
            Arc::make_mut(x).start = at;
            at += x.dur;
            main.push(x.clone())
        }
    }
    let end = at;
    let links: BTreeSet<Id> = main.iter().map(|c| c.link).filter(|l| *l != 0).collect();
    let sounds: BTreeSet<Id> = [b, o, t].iter().flat_map(|s| &s.audio).map(|t| t.id).collect();
    with_pictures(&mut homes, &main, &sounds, [&sb, &so, &st]);
    // (the storylines of both as they had them, whatever was decided)
    let (po, pt) = (parts(so.by.values(), &root), parts(st.by.values(), &root));
    let of_root = parts(main.iter(), &root);
    // (no part of that shot shows that picture of it where one of them has it, and it is here)
    let lost = |mine: &Parts, w: &Clip, k: Time| {
        let any = |v: Option<&Vec<ClipRef>>| v.is_some_and(|v| v.iter().any(|x| shows(x, w, k)));
        !any(mine.get(&root(w.id))) && any(of_root.get(&root(w.id)))
    };
    // (what one of them cut off a clip over the film only where the picture under it went, and that picture is here: it is whole again)
    for (id, h) in homes.iter_mut().filter(|h| h.1.0 != first) {
        let Some((was, at)) = sb.clips.get(id).zip(sb.starts.get(id)) else { continue };
        for (one, other, mine) in [(&so, &st, &po), (&st, &so, &pt)] {
            let (Some(n), Some(m)) = (one.clips.get(id), other.clips.get(id)) else { continue };
            let (x, y) = (extent(&was.1), extent(&n.1));
            if extent(&h.1) != y || extent(&m.1) != x || y == x || y.0 < x.0 || y.1 > x.1 {
                continue;
            }
            let under = |k: Time| {
                let t = *at + k - x.0;
                sb.main.iter().find(|w| w.contains(t)).is_some_and(|w| lost(mine, w, t - base(w)))
            };
            let cut: Vec<(Time, Time)> = [(x.0, y.0), (y.1, x.1)].into_iter().filter(|(from, to)| from < to).collect();
            if !cut.is_empty() && cut.iter().all(|(from, to)| under(*from) && under((*to - b.rate.frame_dur()).max(*from))) {
                let c = Arc::make_mut(&mut h.1);
                (c.dur, c.key_origin, c.src_in) = (was.1.dur, was.1.key_origin, was.1.src_in)
            }
        }
    }
    // and everything else over its picture
    let beside = Beside { b: &sb, o: &so, t: &st, root: &root, lo: po, lt: pt, now: of_root, stands, links: &links, rate: b.rate };
    let captions: BTreeSet<Id> = [b, o, t].iter().flat_map(|s| &s.subs).map(|t| t.id).collect();
    let mut clips: BTreeMap<Id, Vec<ClipRef>> = BTreeMap::new();
    // (what is linked beside the storyline lies as one: the first of it says where)
    let with = together(&homes, first, &links, [b, o, t], [&sb, &so, &st], c);
    let mut leads: HashMap<Id, (Time, Option<ClipRef>)> = with.values().map(|w| (w.0, (Time::ZERO, None))).collect();
    let (rest, all): (Vec<_>, Vec<_>) = homes.into_iter().partition(|h| with.contains_key(&h.0));
    for (id, (track, mut x)) in all.into_iter().chain(rest) {
        if track != first {
            let kind = if captions.contains(&track) { Kind::Caption } else if sounds.contains(&track) { Kind::Sound } else { Kind::Picture };
            let p = match with.get(&id).map(|w| (&leads[&w.0], w.1)) {
                Some(((at, on), far)) => Place::on(*at + far + x.key_origin, on.clone()),
                None => beside.place(Thing { id, kind, link: x.link, key: x.key_origin, dur: x.dur }, (&format!("clip:{id}"), "start"), c),
            };
            let n = Arc::make_mut(&mut x);
            // (over the last picture, where its own one went. What would begin before the film begins with it)
            n.start = if p.lost && p.at >= end && end.0 > 0 { (end - n.dur).max(Time::ZERO) } else { p.at };
            // (the recording of a shot that runs faster may begin between two frames, what is seen over it does not)
            if kind != Kind::Sound {
                n.start = b.rate.snap(n.start)
            }
            if let Some(l) = leads.get_mut(&id) {
                *l = (base(n), p.on.clone())
            }
            let before = Time::ZERO - n.start;
            if before >= n.dur {
                n.start = Time::ZERO
            } else if before.0 > 0 {
                crate::edit::trim_head(n, before, &Default::default())
            }
            if let Some(a) = p.on.filter(|_| kind != Kind::Caption && !links.contains(&n.link)) {
                n.connected = connection(&a, n)
            }
            if let Some(d) = p.lasts.filter(|d| *d != n.dur) {
                let was = n.clone();
                n.dur = d;
                crate::edit::gapless::words_last(n, &was)
            }
        }
        clips.entry(track).or_default().push(x)
    }
    let mut marks = std::mem::take(&mut s.markers);
    for m in &mut marks {
        let x = Thing { id: m.id, kind: Kind::Mark, link: 0, key: Time::ZERO, dur: m.dur };
        m.t = beside.place(x, (name, &format!("markers.{}.t", m.id)), c).at.max(Time::ZERO)
    }
    marks.sort_by_key(|m| m.t);
    s.markers = marks;
    let mut as_they_lie = |tr: TrackRef, l: Vec<ClipRef>, _: &mut Ctx, out: &mut Vec<TrackRef>| out.push(Arc::new(Track { clips: l, ..(*tr).clone() }));
    // (a track is room here: who takes one away, takes away what they had on it)
    let has = |id: Id, side: Side| if side == Side::Ours { so.clips.get(&id) } else { st.clips.get(&id) }.map(|h| h.0);
    let mut aside = vec![];
    s.video = lay("video", [&b.video, &o.video, &t.video], &mut clips, name, c, &mut as_they_lie, Some((&has, &mut aside)));
    rehome(&mut s.video, TrackKind::Video, std::mem::take(&mut aside), c);
    s.audio = lay("audio", [&b.audio, &o.audio, &t.audio], &mut clips, name, c, &mut as_they_lie, Some((&has, &mut aside)));
    rehome(&mut s.audio, TrackKind::Audio, std::mem::take(&mut aside), c);
    s.subs = lay("subs", [&b.subs, &o.subs, &t.subs], &mut clips, name, c, &mut as_they_lie, Some((&has, &mut aside)));
    rehome(&mut s.subs, TrackKind::Subtitle, std::mem::take(&mut aside), c);
    let known = |id: Id| sb.clips.contains_key(&id);
    let here = |id: Id| so.clips.contains_key(&id);
    room(&mut s, &links, &known, &here, c);
    // (a track that was only made to have room, and is not needed)
    let full = |id: Id| o.tracks().chain(t.tracks()).any(|t| t.id == id && !t.clips.is_empty());
    [&mut s.video, &mut s.audio, &mut s.subs].into_iter().for_each(|l| l.retain(|t| !t.clips.is_empty() || had.contains(&t.id) || !full(t.id)));
    connect_all(&mut s);
    s
}
/// The parts of each shot, of all of them, in their order.
fn family(all: &[&State], root: &dyn Fn(Id) -> Id) -> HashMap<Id, Vec<(Time, Id)>> {
    let mut out: HashMap<Id, Vec<(Time, Id)>> = HashMap::new();
    for x in all.iter().flat_map(|s| &s.main).filter(|x| root(x.id) != x.id) {
        let l = out.entry(root(x.id)).or_default();
        if !l.iter().any(|y| y.1 == x.id) {
            l.push((x.key_origin, x.id))
        }
    }
    out.values_mut().for_each(|l| l.sort_by_key(|x| x.0));
    out
}
/// The storyline of one of them, with a shot that others have cut in their parts.
fn in_parts(s: &State, family: &HashMap<Id, Vec<(Time, Id)>>, root: &dyn Fn(Id) -> Id) -> Vec<Id> {
    let mut out = vec![];
    for c in &s.main {
        out.push(c.id);
        let of = family.get(&root(c.id)).into_iter().flatten();
        out.extend(of.filter(|(k, id)| !s.by.contains_key(id) && (c.key_origin..c.key_origin + c.dur).contains(k)).map(|x| x.1))
    }
    out
}
/// What one of them alone has made, which stands where shots stood that they have no more (a compound of them, or what was in one); the other one has those still.
struct Stood {
    /// Each of those shots with what stands for it. Nothing for all but the first, where it cannot be said which part is which one's.
    by: Vec<(Id, Vec<Id>)>,
    whole: bool,
}
impl Stood {
    fn of((b, db): (&[Id], &HashMap<Id, Time>), (one, d): (&[Id], &HashMap<Id, Time>), other: &[Id]) -> Vec<Stood> {
        let index = |l: &[Id]| l.iter().enumerate().map(|(i, id)| (*id, i)).collect::<HashMap<Id, usize>>();
        let (ib, i1, i2) = (index(b), index(one), index(other));
        let sum = |l: &[Id], d: &HashMap<Id, Time>| l.iter().filter_map(|x| d.get(x)).fold(Time::ZERO, |s, x| s + *x);
        let is_new = |x: &&Id| !ib.contains_key(x) && !i2.contains_key(x);
        let (mut out, mut used) = (vec![], HashSet::new());
        let mut i = 0;
        while i < b.len() {
            // shots that are gone, and what is new behind the one that was before them and before the one that was behind them
            let n = b[i..].iter().take_while(|x| !i1.contains_key(x)).count();
            if n == 0 {
                i += 1;
                continue;
            }
            let gone = &b[i..i + n];
            let (left, right) = (i.checked_sub(1).map(|k| b[k]), b.get(i + n).copied());
            i += n;
            let (from, to) = (left.map_or(0, |x| i1[&x] + 1), right.map_or(one.len(), |x| i1[&x]));
            let behind = &one[from..from + one[from..].iter().take_while(is_new).count()];
            let before = &one[to - one[..to].iter().rev().take_while(is_new).count()..to];
            let as_long = |l: &[Id]| sum(gone, db) == sum(l, d);
            // (one of the two may have been taken elsewhere: what is as long as they were)
            let (new, left, right) = match () {
                _ if behind == before && !behind.is_empty() => (behind, left, right),
                _ if !behind.is_empty() && as_long(behind) => (behind, left, None),
                _ if !before.is_empty() && as_long(before) => (before, None, right),
                _ => continue,
            };
            let here: Vec<Id> = gone.iter().filter(|x| i2.contains_key(x)).copied().collect();
            if here.is_empty() || !new.iter().all(|x| used.insert(*x)) {
                continue;
            }
            let as_long = as_long(new);
            // (the other one has taken them to another place: what is as long as they were goes with them)
            let there: Vec<usize> = left.iter().chain(&here).chain(&right).filter_map(|x| i2.get(x).copied()).collect();
            let at: Vec<usize> = here.iter().map(|x| i2[x]).collect();
            if !there.is_sorted() && !(as_long && at.windows(2).all(|w| w[1] == w[0] + 1)) {
                continue;
            }
            // (where a shot began something begins)
            let starts = |l: &[Id], d: &HashMap<Id, Time>| l.iter().scan(Time::ZERO, |s, x| Some((*x, std::mem::replace(s, *s + d.get(x).copied().unwrap_or_default())))).collect::<Vec<_>>();
            let (was, now) = (starts(gone, db), starts(new, d));
            let cuts: Vec<Time> = was.iter().filter(|x| here.contains(&x.0)).skip(1).map(|x| x.1).collect();
            let apart = as_long && cuts.iter().all(|t| now.iter().any(|x| x.1 == *t));
            let part = |k: usize| if apart { now.iter().filter(|x| cuts.iter().filter(|t| **t <= x.1).count() == k).map(|x| x.0).collect() } else if k == 0 { new.to_vec() } else { vec![] };
            out.push(Stood { by: here.iter().enumerate().map(|(k, x)| (*x, part(k))).collect(), whole: !apart })
        }
        out
    }
    /// The line of the one who made it, with the shots themselves.
    fn shots(&self, l: Vec<Id>) -> Vec<Id> {
        let new: HashSet<Id> = self.by.iter().flat_map(|x| &x.1).copied().collect();
        let at = l.iter().position(|x| new.contains(x)).unwrap_or(l.len());
        let mut l: Vec<Id> = l.into_iter().filter(|x| !new.contains(x)).collect();
        l.splice(at..at, self.by.iter().map(|x| x.0));
        l
    }
    /// The other one has put something between the shots, and no part ends there.
    fn between(&self, l: &[Id], stays: &dyn Fn(&Id) -> bool) -> bool {
        let mine = |x: &Id| self.by.iter().any(|y| y.0 == *x);
        let (a, z) = (l.iter().position(mine), l.iter().rposition(mine));
        self.whole && a.zip(z).is_some_and(|(a, z)| l[a..z].iter().any(|x| !mine(x) && stays(x)))
    }
    /// What was made instead, behind each shot. (`last`: where it is whole, behind the last one.)
    fn back(&self, l: Vec<Id>, last: bool) -> Vec<Id> {
        let of = |x: Id| match self.by.iter().position(|y| y.0 == x) {
            Some(k) if self.whole && last => if k + 1 == self.by.len() { &self.by[0].1[..] } else { &[] },
            Some(k) => &self.by[k].1[..],
            None => &[],
        };
        l.into_iter().flat_map(|x| std::iter::once(x).chain(of(x).iter().copied())).collect()
    }
}
/// Clips of the storyline that a side took away and has put in again whole, under another number (a compound that was made and taken apart, a clip that was cut
/// out and pasted): that number, and the one it had.
fn same_again(b: &Sequence, s: &Sequence) -> HashMap<Id, Id> {
    let main = |s: &Sequence| s.video.first().map(|t| t.clips.clone()).unwrap_or_default();
    let ids = |s: &Sequence| s.tracks().flat_map(|t| &t.clips).map(|c| c.id).collect::<HashSet<Id>>();
    let (here, was) = (ids(s), ids(b));
    let gone: Vec<ClipRef> = main(b).into_iter().filter(|r| !here.contains(&r.id)).collect();
    let mut to = HashMap::new();
    if gone.is_empty() {
        return to;
    }
    // (what it shows, and how: all but its numbers and its place)
    let bare = |c: &Clip| {
        let mut x = Arc::new(Clip { start: Time::ZERO, connected: Default::default(), ..c.clone() });
        crate::merge::map_clip(&mut x, &|n: &mut Id| *n = 0);
        x
    };
    let of = |c: &Clip| (c.media, c.sequence, c.comp, bare(c));
    let mut used = HashSet::new();
    for x in main(s).iter().filter(|x| !was.contains(&x.id)) {
        if let Some(r) = gone.iter().find(|r| !used.contains(&r.id) && of(r) == of(x)) {
            used.insert(r.id);
            to.insert(x.id, r.id);
        }
    }
    to
}
/// A timeline with other numbers for some of its clips, and for what is connected to them.
fn renamed(s: &Sequence, to: &HashMap<Id, Id>) -> Sequence {
    let mut s = s.clone();
    for t in s.tracks_mut().filter(|t| t.clips.iter().any(|c| to.contains_key(&c.id) || to.contains_key(&c.connected.to))) {
        for c in Arc::make_mut(t).clips.iter_mut().filter(|c| to.contains_key(&c.id) || to.contains_key(&c.connected.to)) {
            let c = Arc::make_mut(c);
            c.id = to.get(&c.id).copied().unwrap_or(c.id);
            c.connected.to = to.get(&c.connected.to).copied().unwrap_or(c.connected.to)
        }
    }
    s
}
/// A clip that all three have, or not; where it lies is another matter.
pub(super) fn clip(id: Id, b: Option<&Home>, o: Option<&Home>, t: Option<&Home>, had: &BTreeSet<Id>, c: &mut Ctx) -> Option<Home> {
    let same = |x: Option<&Home>, y: Option<&Home>| match (x, y) {
        (None, None) => true,
        (Some(x), Some(y)) => x.0 == y.0 && (Arc::ptr_eq(&x.1, &y.1) || x.1 == y.1),
        _ => false,
    };
    let at = format!("clip:{id}");
    if same(o, t) || same(o, b) && (!c.strange || b.is_none()) {
        return t.cloned();
    }
    if same(t, b) {
        return o.cloned();
    }
    let (Some(b), Some(o), Some(t)) = (b, o, t) else {
        return match c.add(&at, "", gone_text(c, b.is_some(), o.is_some(), t.is_some())) {
            Side::Ours => o.cloned(),
            Side::Theirs => t.cloned(),
        };
    };
    let track = match () {
        _ if t.0 == b.0 || t.0 == o.0 || o.0 == b.0 && c.strange => o.0,
        _ if o.0 == b.0 => t.0,
        // (a new track is one that had room: nobody has chosen it)
        _ if !had.contains(&t.0) => o.0,
        _ if !had.contains(&o.0) => t.0,
        _ => match c.add(&at, "track", "was moved to another track meanwhile") {
            Side::Ours => o.0,
            Side::Theirs => t.0,
        },
    };
    let (x, y, z) = (extent(&b.1), extent(&o.1), extent(&t.1));
    // one has slipped it, and the other given it other ends: both hold
    let slip = |e: (Time, Time, Time)| e.0 != x.0 && e.0 - x.0 == e.1 - x.1;
    if slip(y) != slip(z) && y != x && z != x && !runs_otherwise(&b.1, &o.1) && !runs_otherwise(&b.1, &t.1) {
        let back = |k: &ClipRef, e| if slip(e) { Arc::new(Clip { dur: b.1.dur, key_origin: b.1.key_origin, src_in: b.1.src_in, ..(**k).clone() }) } else { k.clone() };
        let mut m = one(Some(&b.1), Some(&back(&o.1, y)), Some(&back(&t.1, z)), &at, c, &|_, _| {})?;
        let by = if slip(y) { y } else { z };
        let n = Arc::make_mut(&mut m);
        (n.key_origin, n.src_in) = (n.key_origin + (by.0 - x.0), (n.src_in + (by.2 - x.2)).max(Time::ZERO));
        return Some((track, m));
    }
    // one has trimmed its head and the other its tail: both hold
    let ends = (y.0 == x.0) != (y.1 == x.1) && (z.0 == x.0) != (z.1 == x.1) && (y.0 == x.0) != (z.0 == x.0);
    let to = if y.1 == x.1 { z.1 } else { y.1 };
    let from = if y.0 == x.0 { z.0 } else { y.0 };
    if !ends || to <= from {
        let mut m = one(Some(&b.1), Some(&o.1), Some(&t.1), &at, c, &|_, _| {})?;
        // (a length is of a speed: whose length holds, at theirs it runs)
        if b.1.dur != o.1.dur && b.1.dur != t.1.dur && o.1.dur != t.1.dur {
            let w = if m.dur == o.1.dur { &o.1 } else { &t.1 };
            if runs_otherwise(w, &m) {
                let n = Arc::make_mut(&mut m);
                (n.speed, n.reverse, n.remap, n.src_in, n.key_origin) = (w.speed, w.reverse, w.remap.clone(), w.src_in, w.key_origin)
            }
        }
        thawed(&o.1, &t.1, &mut m);
        return Some((track, m));
    }
    let long = |k: &ClipRef| Arc::new(Clip { dur: b.1.dur, ..(**k).clone() });
    let mut m = one(Some(&b.1), Some(&long(&o.1)), Some(&long(&t.1)), &at, c, &|_, _| {})?;
    let n = Arc::make_mut(&mut m);
    n.dur = to - from;
    // (the head that one has trimmed runs at the speed of the other one, whose picture goes on as it does there: what lies over it stays over it)
    let (head, tail) = if y.0 == x.0 { (&t.1, &o.1) } else { (&o.1, &t.1) };
    let runs = |a: &Clip, b: &Clip| (a.speed, a.reverse, &a.remap) == (b.speed, b.reverse, &b.remap);
    if !runs(head, n) && runs(tail, n) && n.has_source() && !n.freeze {
        n.src_in = match () {
            _ if n.remap.len() > 1 => n.source_range().0,
            _ if n.reverse => tail.src_in + scale_up(tail.key_origin + tail.dur - to, n.speed),
            _ => tail.src_in + scale_up(from - tail.key_origin, n.speed),
        }
        .max(Time::ZERO)
    }
    Some((track, m))
}
/// Clips that one has put on a track that the other one took away, and that this other one has elsewhere: they stay, on the track where that one has them if it
/// has room there, else on the first one with room, else on a new one; and it is said.
fn rehome(l: &mut Vec<TrackRef>, kind: TrackKind, homeless: Vec<(ClipRef, Id, Id)>, c: &mut Ctx) {
    let first = usize::from(kind == TrackKind::Video);
    for (x, gone, was) in homeless {
        let free = |k: &usize| !l[*k].locked && l[*k].feed.layer_of == 0 && l[*k].clips.iter().all(|c| c.end() <= x.start || c.start >= x.end());
        let k = match (first..l.len()).find(|k| l[*k].id == was).filter(free).or_else(|| (first..l.len()).find(free)) {
            Some(k) => k,
            None => {
                let (language, style) = l.get(first).map(|t| (t.language.clone(), t.style.clone())).unwrap_or_default();
                l.push(Arc::new(Track { id: c.next, kind, language, style, ..Default::default() }));
                c.next += 1;
                l.len() - 1
            }
        };
        c.told.push(format!("clip:{} was put on track:{gone}, which was taken away meanwhile: it lies on track:{} now", x.id, l[k].id));
        let on = &mut Arc::make_mut(&mut l[k]).clips;
        on.insert(on.partition_point(|c| (c.start, c.id) < (x.start, x.id)), x)
    }
}
/// Beside the storyline nothing covers anything: of two clips that came over each other one goes to the nearest track with room, or to a new one. Captions that came
/// together end where the next one begins; two that were written for one time are a conflict.
fn room(s: &mut Sequence, links: &BTreeSet<Id>, known: &dyn Fn(Id) -> bool, here: &dyn Fn(Id) -> bool, c: &mut Ctx) {
    for kind in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
        let first = usize::from(kind == TrackKind::Video);
        let l = match kind {
            TrackKind::Video => &mut s.video,
            TrackKind::Audio => &mut s.audio,
            TrackKind::Subtitle => &mut s.subs,
        };
        let mut i = first;
        while i < l.len() {
            let Some(k) = l[i].clips.windows(2).position(|w| w[0].end() > w[1].start) else {
                i += 1;
                continue;
            };
            let (x, y) = (l[i].clips[k].clone(), l[i].clips[k + 1].clone());
            let caption = kind == TrackKind::Subtitle;
            if caption && known(x.id) && known(y.id) && y.start > x.start {
                Arc::make_mut(&mut Arc::make_mut(&mut l[i]).clips[k]).dur = y.start - x.start;
                continue;
            }
            let goes = |c: &Clip| (!links.contains(&c.link), !known(c.id));
            let mut go = if goes(&x) > goes(&y) { &x } else { &y };
            if caption {
                let there = if here(x.id) { (&y, &x) } else { (&x, &y) };
                let side = c.add(&format!("clip:{}", there.0.id), "start", format!("would lie over clip:{}, which is there now", there.1.id));
                go = if side == Side::Ours { there.0 } else { there.1 }
            }
            let go = go.clone();
            Arc::make_mut(&mut l[i]).clips.retain(|c| c.id != go.id);
            let free = |k: &usize| *k != i && !caption && !l[*k].locked && l[*k].feed.layer_of == 0 && l[*k].clips.iter().all(|c| c.end() <= go.start || c.start >= go.end());
            match (first..l.len()).filter(free).min_by_key(|k| (k.abs_diff(i), *k < i)) {
                Some(k) => {
                    let on = &mut Arc::make_mut(&mut l[k]).clips;
                    on.insert(on.partition_point(|c| c.start < go.start), go)
                }
                None => {
                    let (language, style) = (l[i].language.clone(), l[i].style.clone());
                    l.push(Arc::new(Track { id: c.next, kind, language, style, clips: vec![go], ..Default::default() }));
                    c.next += 1
                }
            }
        }
    }
}
