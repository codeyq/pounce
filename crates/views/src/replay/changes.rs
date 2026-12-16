//! What differs between two states of a project, as the interface names it: objects, and parameters by the address that their control has. Nothing here knows a command: whatever
//! made the difference, it is found.
use crate::objects::*;
use crate::params::Table;
use pn_base::Id;
use pn_commands::tools::objects as own;
use pn_model::params::ParamSet;
use pn_model::*;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// A parameter has another value.
    Value(String),
    Added,
    Removed,
    /// It lies elsewhere, or is longer or shorter.
    Moved,
    /// Something else of it: its name, its colour, what it is switched to.
    Other,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub obj: Obj,
    pub table: Table,
    pub what: What,
    /// Of sound: a track, a clip on one, a bus.
    pub sound: bool,
}
impl Change {
    /// The address of the parameter, or of the object.
    pub fn addr(&self, q: Option<&Sequence>) -> String {
        match &self.what {
            What::Value(id) => format!("{}.{id}", head(q, &self.obj, self.table)),
            _ => object(q, &self.obj),
        }
    }
}
/// The address of an object, as the interface has it: the first node of a grade is "node:12/1" whatever its number is (`Session::node_addr`).
pub fn object(q: Option<&Sequence>, o: &Obj) -> String {
    let Obj::Node(owner, node) = o else { return o.addr(q) };
    let grade = q.and_then(|q| if q.id == *owner { q.grade.as_ref() } else { q.clip(*owner).and_then(|c| c.grade.as_ref()) });
    let first = *node == 0 || grade.is_some_and(|g| g.nodes.first().is_some_and(|n| n.id == *node) && (*node == 1 || g.node(1).is_none()));
    if first { format!("node:{owner}/1") } else { o.addr(q) }
}
/// As `Session::table_addr`, of any state.
pub fn head(q: Option<&Sequence>, o: &Obj, t: Table) -> String {
    match (o, t) {
        (Obj::Clip(i), Table::Content) => match q.and_then(|q| q.clip(*i)).map(|c| c.kind) {
            Some(ClipKind::Generator | ClipKind::Comp) => format!("generator:{i}"),
            _ => format!("title:{i}"),
        },
        (Obj::Clip(i) | Obj::Timeline(i), Table::Trim) => format!("trim:{i}"),
        (Obj::Timeline(_), Table::Main) | (Obj::Bus(0), _) => "master".into(),
        (o, _) => object(q, o),
    }
}
/// A parameter, and the one of its numbers that is meant ("softness[2]": the upper side).
pub fn part_of(id: &str) -> (&str, Option<usize>) {
    match id.strip_suffix(']').and_then(|x| x.rsplit_once('[')) {
        Some((id, k)) => (id, k.parse().ok().filter(|k| *k < 4)),
        None => (id, None),
    }
}
/// A mask that is turned round: what is outside of it changes.
pub const INVERT: &str = "invert";
impl Change {
    pub fn inverts(&self) -> bool {
        self.table == Table::Own && matches!((&self.obj, &self.what), (Obj::Window(..), What::Value(id)) if id == INVERT)
    }
}
/// A change and the rest of them are told: this many are looked for.
const MANY: usize = 400;
struct List(Vec<Change>);
impl List {
    fn put(&mut self, obj: Obj, what: What, sound: bool) {
        self.0.push(Change { obj, table: Table::Main, what, sound })
    }
    /// Something that the object itself has: its speed, its length.
    fn own(&mut self, obj: &Obj, id: &str, sound: bool) {
        self.0.push(Change { obj: obj.clone(), table: Table::Own, what: What::Value(id.into()), sound })
    }
    fn values(&mut self, obj: &Obj, table: Table, a: &ParamSet, b: &ParamSet, sound: bool) {
        if a == b {
            return;
        }
        let mut ids: Vec<&str> = a.iter().chain(b.iter()).map(|v| &*v.id).collect();
        ids.sort_unstable();
        ids.dedup();
        let n = self.0.len();
        for id in ids.into_iter().filter(|id| a.find(id) != b.find(id) || a.is_off(id) != b.is_off(id)) {
            self.0.push(Change { obj: obj.clone(), table, what: What::Value(id.into()), sound })
        }
        if self.0.len() == n {
            self.0.push(Change { obj: obj.clone(), table, what: What::Other, sound })
        }
    }
    fn effects(&mut self, owner: Id, a: &[Effect], b: &[Effect], sound: bool) {
        if a == b {
            return;
        }
        for e in b {
            match a.iter().find(|x| x.id == e.id) {
                None => self.put(Obj::Fx(owner, e.id), What::Added, sound),
                Some(x) => {
                    self.values(&Obj::Fx(owner, e.id), Table::Main, &x.params, &e.params, sound);
                    if x.enabled != e.enabled {
                        self.put(Obj::Fx(owner, e.id), What::Other, sound)
                    }
                }
            }
        }
        for e in a.iter().filter(|e| !b.iter().any(|x| x.id == e.id)) {
            self.put(Obj::Fx(owner, e.id), What::Removed, sound)
        }
    }
    /// A curve is one value, with the name that its editor has.
    fn curves(&mut self, o: &Obj, a: &Curves, b: &Curves) {
        if a == b {
            return;
        }
        let of = |c: &Curves| serde_json::to_value(c).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
        let (a, b) = (of(a), of(b));
        let names: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k)).collect();
        for k in names {
            self.0.push(Change { obj: o.clone(), table: Table::Main, what: What::Value(format!("curves.{k}")), sound: false })
        }
    }
    fn grade(&mut self, owner: Id, a: Option<&Arc<Grade>>, b: Option<&Arc<Grade>>) {
        let same = match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let none = vec![];
        let (na, nb) = (a.map_or(&none, |g| &g.nodes), b.map_or(&none, |g| &g.nodes));
        let n = self.0.len();
        for x in nb {
            let o = Obj::Node(owner, x.id);
            let Some(w) = na.iter().find(|w| w.id == x.id) else {
                // (a grade that comes into being has its first node; what is set in it is what was done)
                if a.is_some_and(|g| !g.nodes.is_empty()) || nb.first().is_some_and(|f| f.id != x.id) {
                    self.put(o.clone(), What::Added, false)
                }
                self.values(&o, Table::Main, &ParamSet::default(), &x.params, false);
                self.curves(&o, &Default::default(), &x.curves);
                x.windows.iter().for_each(|k| self.put(Obj::Window(owner, x.id, k.id), What::Added, false));
                if !x.lut.is_empty() {
                    self.0.push(Change { obj: o.clone(), table: Table::Main, what: What::Value("lut".into()), sound: false })
                }
                continue;
            };
            self.values(&o, Table::Main, &w.params, &x.params, false);
            self.curves(&o, &w.curves, &x.curves);
            if w.lut != x.lut {
                self.0.push(Change { obj: o.clone(), table: Table::Main, what: What::Value("lut".into()), sound: false })
            }
            for k in &x.windows {
                match w.windows.iter().find(|y| y.id == k.id) {
                    None => self.put(Obj::Window(owner, x.id, k.id), What::Added, false),
                    Some(y) if y != k => {
                        let (o, n) = (Obj::Window(owner, x.id, k.id), self.0.len());
                        self.values(&o, Table::Main, &y.params, &k.params, false);
                        if y.invert != k.invert {
                            self.own(&o, INVERT, false)
                        }
                        if self.0.len() == n {
                            self.put(o, What::Other, false)
                        }
                    }
                    _ => {}
                }
            }
            w.windows.iter().filter(|y| !x.windows.iter().any(|k| k.id == y.id)).for_each(|y| self.put(Obj::Window(owner, x.id, y.id), What::Removed, false));
            if (w.enabled, &w.label, &w.inputs, w.color) != (x.enabled, &x.label, &x.inputs, x.color) {
                self.put(o.clone(), What::Other, false)
            }
        }
        na.iter().filter(|w| !nb.iter().any(|x| x.id == w.id)).for_each(|w| self.put(Obj::Node(owner, w.id), What::Removed, false));
        if self.0.len() == n {
            match nb.first() {
                Some(x) => self.put(Obj::Node(owner, x.id), What::Other, false),
                None => self.put(Obj::Clip(owner), What::Other, false),
            }
        }
    }
    fn clip(&mut self, (ta, a): (Id, &Clip), (tb, b): (Id, &Clip), sound: bool) {
        let o = Obj::Clip(b.id);
        let n = self.0.len();
        self.values(&o, Table::Main, &a.video, &b.video, sound);
        self.values(&o, Table::Audio, &a.audio, &b.audio, true);
        self.values(&o, Table::Content, &a.gen_params, &b.gen_params, false);
        self.effects(b.id, &a.fx, &b.fx, false);
        self.effects(b.id, &a.afx, &b.afx, true);
        self.grade(b.id, a.grade.as_ref(), b.grade.as_ref());
        for (e, x, y) in [(Edge::Head, &a.head, &b.head), (Edge::Tail, &a.tail, &b.tail)] {
            let t = Obj::Transition(b.id, e);
            match (x, y) {
                (None, Some(_)) => self.put(t, What::Added, sound),
                (Some(_), None) => self.put(t, What::Removed, sound),
                (Some(x), Some(y)) if x != y => {
                    let n = self.0.len();
                    for (id, other) in [("type", x.kind != y.kind), ("duration", x.dur != y.dur), ("align", x.align != y.align)] {
                        if other {
                            self.own(&t, id, sound)
                        }
                    }
                    self.values(&t, Table::Main, &x.params, &y.params, sound);
                    if self.0.len() == n {
                        self.put(t, What::Other, sound)
                    }
                }
                _ => {}
            }
        }
        if ta != tb || (a.start, a.dur, a.src_in) != (b.start, b.dur, b.src_in) {
            self.put(o.clone(), What::Moved, sound)
        }
        for (id, other) in [("speed", a.speed != b.speed), ("reverse", a.reverse != b.reverse), ("freeze", a.freeze != b.freeze), ("fade_in", a.fade_in != b.fade_in), ("fade_out", a.fade_out != b.fade_out), ("name", a.name != b.name)] {
            if other {
                self.own(&o, id, sound)
            }
        }
        let bare = |c: &Clip| Clip { by_ai: Default::default(), ..c.clone() };
        if self.0.len() == n && bare(a) != bare(b) {
            self.put(o, What::Other, sound)
        }
    }
    fn sequence(&mut self, a: &Sequence, b: &Sequence) {
        // clips: only of tracks that are not shared
        let mut was: BTreeMap<Id, (Id, &ClipRef)> = BTreeMap::new();
        let mut is: Vec<(Id, &ClipRef, bool)> = vec![];
        for t in a.tracks() {
            if !b.track(t.id).is_some_and(|x| Arc::ptr_eq(x, t)) {
                was.extend(t.clips.iter().map(|c| (c.id, (t.id, c))));
            }
        }
        for t in b.tracks() {
            let old = a.track(t.id);
            if old.is_some_and(|x| Arc::ptr_eq(x, t)) {
                continue;
            }
            let sound = t.kind == TrackKind::Audio;
            match old {
                None => self.put(Obj::Track(t.id), What::Added, sound),
                Some(x) => {
                    self.values(&Obj::Track(t.id), Table::Main, &x.audio, &t.audio, true);
                    if t.kind == TrackKind::Subtitle {
                        self.values(&Obj::Track(t.id), Table::Main, &x.style, &t.style, false)
                    }
                    self.effects(0, &x.afx, &t.afx, true);
                    if (&x.name, x.muted, x.solo, x.locked, x.label, &x.feed, x.target, x.sync_lock) != (&t.name, t.muted, t.solo, t.locked, t.label, &t.feed, t.target, t.sync_lock) {
                        self.put(Obj::Track(t.id), What::Other, sound)
                    }
                }
            }
            is.extend(t.clips.iter().map(|c| (t.id, c, sound)));
        }
        let (mut added, mut gone) = (vec![], vec![]);
        for (t, c, sound) in &is {
            match was.get(&c.id) {
                None => added.push((c.id, *sound)),
                Some((x, w)) if *x == *t && Arc::ptr_eq(w, c) => {}
                Some((x, w)) => self.clip((*x, w), (*t, c), *sound),
            }
            if self.0.len() > MANY {
                return;
            }
        }
        for (id, (t, _)) in &was {
            if !is.iter().any(|x| x.1.id == *id) {
                gone.push((*id, a.track(*t).is_some_and(|t| t.kind == TrackKind::Audio)))
            }
        }
        added.into_iter().for_each(|(c, s)| self.put(Obj::Clip(c), What::Added, s));
        gone.into_iter().for_each(|(c, s)| self.put(Obj::Clip(c), What::Removed, s));
        a.tracks().filter(|t| b.track(t.id).is_none()).for_each(|t| self.put(Obj::Track(t.id), What::Removed, t.kind == TrackKind::Audio));
        for m in &b.markers {
            match a.markers.iter().find(|x| x.id == m.id) {
                None => self.put(Obj::Marker(m.id), What::Added, false),
                Some(x) if x.t != m.t => self.put(Obj::Marker(m.id), What::Moved, false),
                Some(x) if x.name != m.name && Marker { name: m.name.clone(), ..x.clone() } == *m => self.own(&Obj::Marker(m.id), "name", false),
                Some(x) if x != m => self.put(Obj::Marker(m.id), What::Other, false),
                _ => {}
            }
        }
        a.markers.iter().filter(|m| !b.markers.iter().any(|x| x.id == m.id)).for_each(|m| self.put(Obj::Marker(m.id), What::Removed, false));
        self.values(&Obj::Bus(0), Table::Main, &a.master, &b.master, true);
        self.effects(0, &a.master_fx, &b.master_fx, true);
        for x in &b.buses {
            match a.buses.iter().find(|y| y.id == x.id) {
                None => self.put(Obj::Bus(x.id), What::Added, true),
                Some(y) if y != x => {
                    self.values(&Obj::Bus(x.id), Table::Main, &y.audio, &x.audio, true);
                    if y.audio == x.audio {
                        self.put(Obj::Bus(x.id), What::Other, true)
                    }
                }
                _ => {}
            }
        }
        self.values(&Obj::Timeline(b.id), Table::Sizing, &a.sizing, &b.sizing, false);
        self.grade(b.id, a.grade.as_ref(), b.grade.as_ref());
        for (id, other) in [("size", (a.width, a.height) != (b.width, b.height)), ("scaling", a.scaling != b.scaling)] {
            if other {
                self.own(&Obj::Timeline(b.id), id, false)
            }
        }
        if (a.mark_in, a.mark_out) != (b.mark_in, b.mark_out) || (&a.name, a.rate) != (&b.name, b.rate) {
            self.put(Obj::Timeline(b.id), What::Other, false)
        }
    }
}
/// From `a` to `b`: the open timeline, then the pool, the queue and the rest.
pub fn between(a: &Project, b: &Project) -> Vec<Change> {
    if std::ptr::eq(a, b) {
        return vec![];
    }
    let mut l = List(vec![]);
    // (what neither has read is the same)
    for (id, q) in b.sequences.changed_pairs(&a.sequences) {
        match a.sequences.get(id) {
            None => l.put(Obj::Timeline(*id), What::Added, false),
            Some(x) if Arc::ptr_eq(x, q) => {}
            Some(x) => l.sequence(x, q),
        }
    }
    a.sequences.keys().filter(|id| !b.sequences.contains_key(id)).for_each(|id| l.put(Obj::Timeline(*id), What::Removed, false));
    if !a.media.same(&b.media) {
        for (id, m) in b.media.iter() {
            match a.media.get(id) {
                None => l.put(Obj::Media(*id), What::Added, false),
                Some(x) if !Arc::ptr_eq(x, m) && **x != **m => l.put(Obj::Media(*id), What::Other, false),
                _ => {}
            }
        }
        a.media.keys().filter(|id| !b.media.contains_key(id)).for_each(|id| l.put(Obj::Media(*id), What::Removed, false));
    }
    for x in &b.bins {
        match a.bins.iter().find(|y| y.id == x.id) {
            None => l.put(Obj::Bin(x.id), What::Added, false),
            Some(y) if y != x => l.put(Obj::Bin(x.id), What::Other, false),
            _ => {}
        }
    }
    a.bins.iter().filter(|y| !b.bins.iter().any(|x| x.id == y.id)).for_each(|y| l.put(Obj::Bin(y.id), What::Removed, false));
    b.stills.iter().filter(|x| !a.stills.iter().any(|y| y.id == x.id)).for_each(|x| l.put(Obj::Still(x.id), What::Added, false));
    for x in &b.queue {
        match a.queue.iter().find(|y| y.id == x.id) {
            None => l.put(Obj::Job(x.id), What::Added, false),
            Some(y) if y != x => l.put(Obj::Job(x.id), What::Other, false),
            _ => {}
        }
    }
    a.queue.iter().filter(|y| !b.queue.iter().any(|x| x.id == y.id)).for_each(|y| l.put(Obj::Job(y.id), What::Removed, false));
    if a.color != b.color || (&a.name, a.default_rate, a.default_w, a.default_h) != (&b.name, b.default_rate, b.default_w, b.default_h) {
        l.put(Obj::Project, What::Other, false)
    }
    // (what comes by itself with something else that is done to a photo)
    if b.active().is_some_and(|q| q.album) {
        let itself = |c: &Change| matches!(&c.what, What::Value(id) if WITH_PHOTOS.contains(&id.as_str()));
        if l.0.iter().any(|c| !itself(c)) {
            l.0.retain(|c| !itself(c))
        }
    }
    l.0
}
/// Values that are set by themselves where others of a photo are (`pn_model::edit`, `photo op=edit`).
const WITH_PHOTOS: [&str; 8] = ["keep_ends", "tone_seen", "keep_hue", "slice_even", "spare_skin", "qual_seen", "hue_bright", "crop_stays"];
/// The value of a parameter in a state, at a moment of the timeline.
pub fn value(p: &Project, c: &Change, t: pn_base::Time) -> Option<[f32; 4]> {
    let What::Value(id) = &c.what else { return None };
    // (one number of several)
    if let (id, Some(k)) = part_of(id) {
        return value(p, &Change { what: What::Value(id.into()), ..c.clone() }, t).map(|v| [v[k], 0.0, 0.0, 0.0]);
    }
    let q = p.active()?;
    let r = match c.table {
        Table::Content => crate::params::lookup_content(q.clip(if let Obj::Clip(i) = c.obj { i } else { return None })?, t)?,
        Table::Sizing => crate::params::ParamRef { schema: schemas::output_sizing(), set: &q.sizing, t },
        Table::Main | Table::Audio => crate::params::lookup(q, &c.obj, t, c.table == Table::Audio)?,
        Table::Own => {
            let of = crate::params::target_of(&c.obj)?;
            let d = own::table(&of)?.defs.iter().find(|d| d.id == id)?;
            let v = own::get(p, Some(q), &of, id).filter(|_| d.ty != pn_model::params::ParamType::Str)?;
            return pn_model::params::parse_value(d, &v).ok();
        }
        _ => return None,
    };
    let i = r.schema.find(id)?;
    // (what captions do not have themselves lies under them)
    if let Some(u) = crate::params::under(q, &c.obj, c.table).filter(|u| r.set.is_default(id) && u.find(id).is_some()) {
        return (r.schema.defs[i].ty != pn_model::params::ParamType::Str).then(|| u.get(r.schema, i, r.t));
    }
    // (words are no number)
    (r.schema.defs[i].ty != pn_model::params::ParamType::Str).then(|| r.set.get(r.schema, i, r.t))
}
