//! Where everything lies that is not of the storyline, when two films of one come together. It belongs to the picture that it lies over: where that is, it is. Only what somebody's hand has moved
//! was moved: what lies where the storyline of that one brings it by itself was not.
use super::*;
use crate::edit::gapless::carried;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Picture,
    Sound,
    Caption,
    Mark,
}
/// Something beside the storyline: how much of its content lies before it, how long it is.
#[derive(Clone, Copy)]
pub(super) struct Thing {
    pub id: Id,
    pub kind: Kind,
    pub link: Id,
    pub key: Time,
    pub dur: Time,
}
impl Thing {
    /// As one of them has it.
    fn as_in(self, s: &State) -> Thing {
        s.clips.get(&self.id).map_or(self, |c| Thing { key: c.1.key_origin, dur: c.1.dur, ..self })
    }
    /// The moment of it that says to which picture it belongs: most of a caption counts.
    fn half(&self) -> Time {
        if self.kind == Kind::Caption { self.dur / 2 } else { Time::ZERO }
    }
}
/// Where it lies.
pub(super) struct Place {
    pub at: Time,
    /// Over which clip, which shows what it lay over. None: over whatever is there.
    pub on: Option<ClipRef>,
    /// How long it is over a shot that runs otherwise now (where it lies is so to a frame, more or less).
    pub lasts: Option<Time>,
    /// The shot shows another part of the recording.
    slid: bool,
    /// Over a shot that the other one took out.
    pub lost: bool,
}
impl Place {
    fn at(at: Time) -> Place {
        Place { at, on: None, lasts: None, slid: false, lost: false }
    }
    pub fn on(at: Time, on: Option<ClipRef>) -> Place {
        Place { on, ..Place::at(at) }
    }
    fn later(self, d: Time) -> Place {
        Place { at: self.at + d, ..self }
    }
}
/// The clips of a storyline by the shots that they are parts of.
pub(super) type Parts = HashMap<Id, Vec<ClipRef>>;
pub(super) fn parts<'a>(line: impl Iterator<Item = &'a ClipRef>, root: &dyn Fn(Id) -> Id) -> Parts {
    let mut l: Vec<&ClipRef> = line.collect();
    l.sort_by_key(|c| c.start);
    let mut m: Parts = HashMap::new();
    l.into_iter().for_each(|x| m.entry(root(x.id)).or_default().push(x.clone()));
    m
}
/// Whether `n` shows what `w` showed `k` behind the beginning of its content (what lay beside it, anything does).
pub(super) fn shows(n: &Clip, w: &Clip, k: Time) -> bool {
    match base(w) + k {
        t if !w.contains(t) => true,
        t if runs_otherwise(w, n) => (n.source_range().0..n.source_range().1).contains(&w.source_time(t)),
        _ => (n.key_origin..n.key_origin + n.dur).contains(&k),
    }
}
/// A storyline, and the films that it is of.
#[derive(Clone, Copy)]
struct Line<'a>(&'a Parts, &'a [&'a State]);
/// It shows another part of its recording, as long as it did. (With other ends: its picture went where it went.)
fn slipped(was: &Clip, now: &Clip) -> bool {
    was.id == now.id && was.dur == now.dur && was.key_origin != now.key_origin
}
/// Three films, and the storyline that comes of them.
pub(super) struct Beside<'a> {
    pub b: &'a State,
    pub o: &'a State,
    pub t: &'a State,
    pub root: &'a dyn Fn(Id) -> Id,
    /// The storylines of both, and the new one.
    pub lo: Parts,
    pub lt: Parts,
    pub now: Parts,
    /// Where each clip of any of them begins in the new one, or would.
    pub stands: HashMap<Id, Time>,
    /// The links of the new one.
    pub links: &'a BTreeSet<Id>,
    pub rate: FrameRate,
}
impl Beside<'_> {
    /// Where something that hangs on a shot of `was` lies in a storyline, if nobody moves it: over the part of that shot that shows what it lay over, or what stands in its place, as long as it was
    /// (a compound that was made of it or taken apart). Where none does it stays where that was (`on`: None); where nothing is left of the shot: None.
    fn lies(&self, Line(line, films): Line, was: &State, h: Hang, x: Thing) -> Option<Place> {
        let w = was.by.get(&h.to)?;
        let (k, probe) = (h.at + x.key, h.at + x.key + x.half());
        let Some(v) = line.get(&(self.root)(h.to)) else {
            let (n, at) = films.iter().flat_map(|now| [(was, now), (self.b, now)]).find_map(|(was, now)| shown_by(instead(was, now, h.to)?, h.to, probe))?;
            let a = line.get(&(self.root)(n))?.first()?;
            return Some(Place { on: Some(a.clone()), ..Place::at(base(a) + at - x.half()) });
        };
        // (its own picture)
        let own = x.link != 0 && v.iter().any(|a| a.link == x.link);
        let far = |a: &Clip| if probe < a.key_origin { a.key_origin - probe } else { (probe - (a.key_origin + a.dur - Time(1))).max(Time::ZERO) };
        let a = v.iter().filter(|a| !own || a.link == x.link).min_by_key(|a| (!shows(a, w, probe), far(a), a.id != h.to, a.freeze))?;
        // (another part of the recording at the same place)
        let slip = !own && slipped(w, a);
        if !own && !slip && !shows(a, w, probe) {
            let before = v.iter().filter(|p| p.key_origin <= probe).max_by_key(|p| p.key_origin);
            return Some(Place::at(match (before, x.kind) {
                (Some(p), Kind::Mark) => p.end(),
                (Some(p), _) => base(p) + k,
                (None, kind) => v.iter().map(|p| p.start).min()? + if kind == Kind::Mark { Time::ZERO } else { k - w.key_origin },
            }));
        }
        if own || !runs_otherwise(w, a) || !w.contains(base(w) + k) {
            return Some(Place { at: if slip { a.start + (k - w.key_origin) } else { base(a) + k }, lasts: None, on: Some(a.clone()), slid: slip, lost: false });
        }
        // in one that runs otherwise: at that moment of the recording
        let long = x.dur.max(self.rate.frame_dur());
        let (from, to) = carried(w, a, base(w) + k, base(w) + k + long);
        let from = if x.kind == Kind::Sound { from } else { self.rate.snap(from) }.min(a.end() - self.rate.frame_dur()).max(Time::ZERO);
        Some(Place { at: from, on: Some(a.clone()), lasts: Some((self.rate.snap(to) - from).max(self.rate.frame_dur())), slid: false, lost: false })
    }
    /// Where a shot of B that is not in a storyline would begin there: behind what was before it.
    fn stood(&self, line: &Parts, shot: Id) -> Time {
        let i = self.b.main.iter().position(|c| c.id == shot).unwrap_or(0);
        let end = |p: &ClipRef| line.get(&(self.root)(p.id)).and_then(|v| v.iter().map(|c| c.end()).max());
        self.b.main[..i].iter().rev().find_map(end).unwrap_or_default()
    }
    pub fn place(&self, x: Thing, (object, field): (&str, &str), c: &mut Ctx) -> Place {
        let (b, o, t) = (self.b, self.o, self.t);
        // (its own picture is of the storyline)
        let x = Thing { link: if self.links.contains(&x.link) { x.link } else { 0 }, ..x };
        let [hb, ho, ht] = [b, o, t].map(|s| s.hangs.get(&x.id).copied());
        let films = [o, t];
        let (now, lo, lt) = (Line(&self.now, &films), Line(&self.lo, &films[..1]), Line(&self.lt, &films[1..]));
        // where it lies in a line if nobody has moved it; None where its picture is not there
        let carried = |line: Line, x: Thing| {
            self.lies(line, b, hb?, x.as_in(b)).filter(|l| l.on.is_some())?;
            self.lies(line, b, hb?, x).filter(|l| l.on.is_some())
        };
        // (of one whose picture is not in that line: how far behind the beginning of its shot)
        let far = |h: Hang, of: &State| of.by.get(&h.to).filter(|_| x.kind != Kind::Mark).map_or(Time::ZERO, |w| h.at + x.key - w.key_origin);
        // nobody's hand has moved it: it lies where the storyline of that one brings it. (Where its picture is not there nothing can be said: then it lies somewhere)
        let idle = |h: Option<Hang>, s: &State, line: Line| {
            let (Some(hb), Some(h), Some(at)) = (hb, h, s.starts.get(&x.id)) else { return false };
            hb == h || carried(line, x.as_in(s)).map_or(hb.to != 0, |l| (l.at - *at).0.abs() <= if l.lasts.is_some() { self.rate.frame_dur().0 } else { 0 })
        };
        // (it lay behind the film, and lies where it did, or as far behind its end)
        let behind = |s: &State| b.behind.get(&x.id).zip(s.starts.get(&x.id)).is_some_and(|(was, now)| was == now || *was - b.end == *now - s.end);
        // (where its own picture is of the storyline, one of them may have had that elsewhere: where the other one has both counts)
        let beside = |h: Option<Hang>, s: &State| x.link != 0 && h.and_then(|h| s.by.get(&h.to)).map(|a| a.link) == Some(x.link);
        // (in the shot as that one has it)
        let exact = |h: Option<Hang>, s: &State| h.and_then(|h| self.lies(now, s, h, x)).is_some_and(|l| l.on.is_some() && l.lasts.is_none() && !l.slid);
        let slid = |s: &State| hb.and_then(|h| Some(slipped(b.by.get(&h.to)?, s.by.get(&h.to)?))).unwrap_or(false);
        let rehung = |h: Option<Hang>, line: Line| h.zip(hb).is_some_and(|(h, b)| h.to != 0 && (self.root)(h.to) != (self.root)(b.to)) && carried(line, x).and_then(|l| l.on).is_some_and(|a| Some((self.root)(a.id)) == hb.map(|b| (self.root)(b.to)));
        let (ours, theirs, was) = ((ho, o), (ht, t), (hb, b));
        let (h, of) = match () {
            _ if ho.is_none() || ht.is_none() => if ho.is_some() { ours } else { theirs },
            _ if beside(ho, o) != beside(ht, t) => if beside(ho, o) { ours } else { theirs },
            _ if ho == ht && exact(ho, o) => ours,
            _ if ho == ht && exact(ht, t) => theirs,
            _ if ho == ht => if ho == hb { was } else { ours },
            // (behind the film: where one of them has put a picture under it; where both have, over that of what comes in: a shot that is there again by an undo has what lay over it)
            _ if ho != hb && ht != hb && behind(o) && behind(t) => if t.behind.contains_key(&x.id) && !o.behind.contains_key(&x.id) { ours } else { theirs },
            _ => match (idle(ho, o, lo) || behind(o), idle(ht, t, lt) || behind(t)) {
                // its picture is there (or was for both): as it was, but where the line of one of them has brought it along in its shot (another speed, another part of it)
                (true, true) if carried(now, x).is_some() || carried(lo, x).is_some() && carried(lt, x).is_some() => match () {
                    // (one has hung it on another shot, and it lies where it did)
                    _ if rehung(ho, lo) != rehung(ht, lt) => if rehung(ho, lo) { ours } else { theirs },
                    _ if ho != hb && carried(lo, x).is_some() && (exact(ho, o) || slid(o)) => ours,
                    _ if ht != hb && carried(lt, x).is_some() && (exact(ht, t) || slid(t)) => theirs,
                    _ => was,
                },
                // it is not: over what one has put there, or where one who took it out has put this since; else where it was
                (true, true) => {
                    let h = hb.unwrap_or(Hang { to: 0, at: Time::ZERO });
                    let there = |line: Line, x: Thing| self.lies(line, b, h, x).map_or_else(|| self.stood(line.0, h.to) + far(h, b), |l| l.at);
                    let new = |h: Option<Hang>| h.is_some_and(|h| !b.by.contains_key(&(self.root)(h.to)) && self.now.contains_key(&(self.root)(h.to)));
                    let put = |s: &State, line: Line| carried(line, x).is_none() && s.starts.get(&x.id) != Some(&there(line, x.as_in(s)));
                    match () {
                        _ if new(ho) => ours,
                        _ if new(ht) => theirs,
                        _ if put(o, lo) => ours,
                        _ if put(t, lt) => theirs,
                        _ => return Place::at(self.lies(now, b, h, x).map(|l| l.at).or_else(|| Some(*self.stands.get(&h.to)? + far(h, b))).unwrap_or_else(|| there(now, x))),
                    }
                }
                (true, false) if !c.strange => theirs,
                (false, true) => ours,
                _ => if c.add(object, field, "was moved to another place meanwhile") == Side::Ours { ours } else { theirs },
            },
        };
        let Some(h) = h.or(hb) else { return Place::at(x.key) };
        if h.to == 0 {
            return Place::at(h.at + x.key);
        }
        if let Some(l) = self.lies(now, of, h, x) {
            return Place { lasts: l.lasts.filter(|_| x.kind == Kind::Caption && (ho.is_none() || ht.is_none())), ..l };
        }
        // one has moved it over a shot in whose place the other one has put something, and has it over that: as far from there
        let other = if std::ptr::eq(of, o) { (ht, t) } else { (ho, o) };
        if let Some((hb, l)) = hb.filter(|b| b.to == h.to).zip(other.0.and_then(|h| self.lies(now, other.1, h, x)).filter(|l| l.on.is_some())) {
            return Place { lasts: None, ..l }.later(h.at - hb.at);
        }
        if x.kind != Kind::Mark {
            c.told.push(format!("{object} lay over a clip that was taken out meanwhile: it lies over another one now"))
        }
        Place { lost: true, ..Place::at(self.stands.get(&h.to).copied().unwrap_or_default() + far(h, of)) }
    }
}
/// What is linked beside the storyline and lies over each other lies so wherever it is: for each but the first of them (pictures from below, sounds, captions) that one, and how far from where its
/// content begins its own does. That is what the two have made of it; where both have moved it somebody decides.
pub(super) fn together(homes: &BTreeMap<Id, Home>, first: Id, links: &BTreeSet<Id>, films: [&Sequence; 3], [b, o, t]: [&State; 3], c: &mut Ctx) -> HashMap<Id, (Id, Time)> {
    let mut out = HashMap::new();
    let mut groups: BTreeMap<Id, Vec<(usize, Id)>> = BTreeMap::new();
    let rank: HashMap<Id, usize> = films[1..].iter().rev().flat_map(|s| s.tracks().enumerate().map(|(i, t)| (t.id, i + if t.kind == TrackKind::Video { 0 } else { 100_000 * (1 + usize::from(t.kind == TrackKind::Subtitle)) }))).collect();
    let locked: BTreeSet<Id> = films.iter().flat_map(|s| s.tracks()).filter(|t| t.locked).map(|t| t.id).collect();
    for (id, h) in homes.iter().filter(|h| h.1.0 != first && h.1.1.link != 0 && !links.contains(&h.1.1.link)) {
        groups.entry(h.1.link).or_default().push((rank.get(&h.0).copied().unwrap_or(usize::MAX), *id))
    }
    for mut g in groups.into_values().filter(|g| g.len() > 1) {
        g.sort();
        if g.iter().any(|x| locked.contains(&homes[&x.1].0)) {
            continue;
        }
        let mut left: Vec<Id> = g.into_iter().map(|x| x.1).collect();
        while left.len() > 1 {
            let lead = left.remove(0);
            let linked = |s: &State, id: Id| s.clips.get(&id).zip(s.clips.get(&lead)).is_some_and(|(x, l)| x.1.link == l.1.link && x.1.link != 0);
            let begins = |s: &State, id: Id| s.starts.get(&id).copied().or_else(|| s.by.get(&id).map(|x| x.start));
            // (of those that one has linked, the ones that lie over each other, directly or through one another, with the first)
            let at_once = |s: &State| -> HashMap<Id, Option<Time>> {
                let Some(l) = begins(s, lead).zip(s.clips.get(&lead)) else { return HashMap::new() };
                let all: Vec<(Id, Time, Time, Time)> = left.iter().filter(|x| linked(s, **x)).filter_map(|x| { let (at, h) = (begins(s, *x)?, s.clips.get(x)?); Some((*x, at, at + h.1.dur, at - h.1.key_origin)) }).collect();
                let (mut from, mut to) = (l.0, l.0 + l.1.1.dur);
                for _ in 0..all.len() {
                    for x in all.iter().filter(|x| x.1 < to && from < x.2).copied().collect::<Vec<_>>() {
                        (from, to) = (from.min(x.1), to.max(x.2))
                    }
                }
                all.iter().map(|x| (x.0, (x.1 < to && from < x.2).then_some(x.3 - (l.0 - l.1.1.key_origin)))).collect()
            };
            let [hb, ho, ht] = [b, o, t].map(at_once);
            left.retain(|id| {
                let far = match (hb.get(id).copied().flatten(), ho.get(id).copied(), ht.get(id).copied()) {
                    (_, Some(Some(x)), None) | (_, None, Some(Some(x))) => x,
                    (_, Some(Some(x)), Some(Some(y))) if x == y => x,
                    (Some(w), Some(Some(x)), Some(Some(y))) if w == y => x,
                    (Some(w), Some(Some(x)), Some(Some(y))) if w == x && !c.strange => y,
                    (_, Some(Some(x)), Some(Some(y))) => if c.add(&format!("clip:{id}"), "start", "was moved to another place meanwhile") == Side::Ours { x } else { y },
                    (Some(x), None, None) => x,
                    _ => return true,
                };
                out.insert(*id, (lead, far));
                false
            })
        }
    }
    out
}
/// What stands in `now` where `gone` stood in `was`, if it is as long as all that went there: that, and those.
pub(super) fn instead<'a>(was: &'a State, now: &'a State, gone: Id) -> Option<(&'a [ClipRef], &'a [ClipRef])> {
    let w = was.main.iter().position(|c| c.id == gone).filter(|_| !now.by.contains_key(&gone))?;
    let stays = |c: &&ClipRef| now.by.contains_key(&c.id);
    let from = was.main[..w].iter().rposition(|c| stays(&c)).map_or(0, |i| i + 1);
    let to = was.main[w..].iter().position(|c| stays(&c)).map_or(was.main.len(), |i| w + i);
    let at = |id: Id| now.main.iter().position(|c| c.id == id);
    let new = |c: &&ClipRef| !was.by.contains_key(&c.id);
    // (what is new behind the one that was before them, or before the one that was behind them: one of the two may have been taken elsewhere)
    let first = if from == 0 { 0 } else { at(was.main[from - 1].id)? + 1 };
    let last = if to == was.main.len() { now.main.len() } else { at(was.main[to].id)? };
    let behind = &now.main[first..first + now.main[first..].iter().take_while(new).count()];
    let before = &now.main[last - now.main[..last].iter().rev().take_while(new).count()..last];
    let (old, long) = (&was.main[from..to], |l: &[ClipRef]| l.iter().map(|c| c.dur.0).sum::<i64>());
    [behind, before].into_iter().find(|l| !l.is_empty() && long(l) == long(old)).map(|l| (old, l))
}
/// Which of that shows what that shot did `k` behind the beginning of its content, and where in it.
fn shown_by((old, new): (&[ClipRef], &[ClipRef]), gone: Id, k: Time) -> Option<(Id, Time)> {
    let t = new[0].start + (base(old.iter().find(|c| c.id == gone)?) + k - old[0].start);
    new.iter().find(|c| c.contains(t)).map(|c| (c.id, t - base(c)))
}
/// The sound of a shot is of the shot: it runs as that runs, and by how much it begins and ends before its picture or behind it is what the two did to it.
pub(super) fn with_pictures(homes: &mut BTreeMap<Id, Home>, main: &[ClipRef], sounds: &BTreeSet<Id>, [b, o, t]: [&State; 3]) {
    let mut of: HashMap<Id, Vec<&ClipRef>> = HashMap::new();
    main.iter().filter(|c| c.link != 0).for_each(|c| of.entry(c.link).or_default().push(c));
    for (id, h) in homes.iter_mut().filter(|h| sounds.contains(&h.1.0)) {
        let Some(&[v]) = of.get(&h.1.link).map(|v| &v[..]) else { continue };
        let had = |s: &State| {
            let (x, w, at) = (&s.clips.get(id)?.1, s.by.get(&v.id)?, *s.starts.get(id)?);
            Pair::of(x, at, w).filter(|_| s.clips.get(&v.id).is_some_and(|c| extent(&c.1) == extent(w)))
        };
        let alone = o.clips.contains_key(id) != t.clips.contains_key(id);
        if let Some(x) = fitted(&h.1, v, [had(b), had(o), had(t)], alone) {
            h.1 = Arc::new(Clip { start: h.1.start, ..x })
        }
    }
}
/// A sound and its picture, as one has both. (They run alike.)
pub(in crate::merge3) struct Pair {
    x: Clip,
    w: ClipRef,
}
fn runs_alike(x: &Clip, y: &Clip) -> bool {
    (x.speed, x.reverse, x.freeze, &x.remap) == (y.speed, y.reverse, y.freeze, &y.remap)
}
impl Pair {
    pub fn of(x: &Clip, at: Time, w: &ClipRef) -> Option<Pair> {
        (x.link == w.link && x.link != 0 && runs_alike(x, w)).then(|| Pair { x: Clip { start: at, ..x.clone() }, w: w.clone() })
    }
    /// How far from the ends of its picture its own are.
    fn ends(&self) -> (Time, Time) {
        (self.x.start - self.w.start, self.x.end() - self.w.end())
    }
    /// Beside that picture as it is now, with such ends.
    fn beside(&self, c: &Clip, v: &Clip, (head, tail): (Time, Time)) -> Option<Clip> {
        let (x, w, mut c) = (&self.x, &self.w, c.clone());
        c.dur = v.dur + tail - head;
        if v.freeze || c.dur.0 <= 0 {
            return None;
        }
        let up = |d: Time| if d.0 < 0 { -scale_up(-d, v.speed) } else { scale_up(d, v.speed) };
        // (what it has of the recording beside what its picture has, at one moment of both)
        let at = x.start.max(w.start);
        let off = x.source_time(at) - w.source_time(at);
        c.key_origin = v.key_origin + (head - self.ends().0) + (x.key_origin - w.key_origin);
        (c.speed, c.reverse, c.remap) = (v.speed, v.reverse, v.remap.clone());
        c.remap.iter_mut().for_each(|p| p.src += off);
        c.src_in = match () {
            _ if c.remap.len() > 1 => c.source_range().0,
            _ if v.reverse => v.src_in - up(tail) + off,
            _ => v.src_in + up(head) + off,
        }
        .max(Time::ZERO);
        Some(c)
    }
}
/// The sound of a picture `v` of three that each may have both: how far their ends are from each other is what the two did to it, the rest is the picture's. None: it cannot be said. `alone`: one of
/// the two has it alone.
pub(in crate::merge3) fn fitted(c: &Clip, v: &Clip, [b, o, t]: [Option<Pair>; 3], alone: bool) -> Option<Clip> {
    let pick = |b: Time, o: Time, t: Time| if o == b || o == t { Some(t) } else { Some(o).filter(|_| t == b) };
    let alike = |x: &Clip, y: &Clip| extent(x) == extent(y) && runs_alike(x, y);
    let (ends, e) = match (&b, &o, &t) {
        (_, Some(e), None) | (_, None, Some(e)) if alone => (e.ends(), e),
        (Some(b), Some(o), Some(t)) => {
            let [eb, eo, et] = [b, o, t].map(Pair::ends);
            let ends = (pick(eb.0, eo.0, et.0)?, pick(eb.1, eo.1, et.1)?);
            // (of one who has its beginning so, and, where both do, has moved it in its content)
            let lay = |p: &Pair| p.x.key_origin - p.w.key_origin - p.ends().0;
            (ends, if et.0 == ends.0 && (eo.0 != ends.0 || lay(o) == lay(b)) { t } else { o })
        }
        _ => return None,
    };
    let mut c = Clip { start: v.start + ends.0, ..c.clone() };
    if alone && e.x.enabled == e.w.enabled {
        c.enabled = v.enabled
    }
    // (one of them has both as they are)
    let there = |p: &Option<Pair>| p.as_ref().is_some_and(|p| p.ends() == ends && alike(&p.x, &c) && alike(&p.w, v));
    if there(&o) || there(&t) { Some(c) } else { Some(e.beside(&c, v, ends).unwrap_or(c)) }
}
