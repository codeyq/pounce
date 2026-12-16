//! Keyframe rows (ui-spec 6.14): which parameters of the open clips of a track have a row, and what is open. Made per clip and per track and
//! kept until one of them changes; what is open, row heights and folded groups are view state of the timeline (7.6).
use super::geom::GAP;
use super::prelude::*;
use super::tracks::TrackViews;
use crate::params::{group_name, param_name};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

pub const ROW: f32 = 24.0;
/// (what is pressed in a row is 22 high, G-74)
pub const ROW_MIN: f32 = 22.0;
pub const ROW_MAX: f32 = 96.0;
pub const GROUP: f32 = 18.0;
/// Keyframes stand at their value from this height on.
pub const TALL: f32 = 40.0;

/// Whose parameter: the same for all clips that have an object of this kind at this place.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Src {
    /// Title or generator, by schema.
    Content(&'static str),
    Main,
    Fx(Arc<str>, u16),
    Node(u16, &'static str),
    Window(u16, u16),
    Audio,
    Afx(Arc<str>, u16),
}
impl Src {
    fn rank(&self) -> (u8, u16, u16) {
        match self {
            Src::Content(_) => (0, 0, 0),
            Src::Main => (1, 0, 0),
            Src::Fx(_, n) => (2, *n, 0),
            Src::Node(n, _) => (3, *n, 0),
            Src::Window(n, w) => (3, *n, w + 1),
            Src::Audio => (4, 0, 0),
            Src::Afx(_, n) => (5, *n, 0),
        }
    }
}
/// What a row shows, wherever the parameter occurs.
pub struct Kindred {
    pub src: Src,
    pub schema: &'static ParamSchema,
    pub index: usize,
    /// Where the parameter that it is an axis of stands in its table (itself, where it is none), and which axis, counted from 1.
    pub of: (&'static ParamSchema, usize, usize),
    pub group: String,
    pub title: String,
}
impl Kindred {
    pub fn def(&self) -> &'static ParamDef {
        &self.schema.defs[self.index]
    }
    pub fn name(&self) -> &'static str {
        param_name(self.def())
    }
}
/// One animated parameter of one clip.
pub struct Anim {
    pub row: usize,
    /// Address of the parameter and of its object: "node:12/3.gain", "node:12/3".
    pub addr: Arc<str>,
    pub target: String,
    pub keys: Arc<Vec<Keyframe>>,
    pub around: Around,
    /// Its axes have keyframes of their own: they say what it is between its keyframes.
    split: Option<pn_model::params::ParamValue>,
}
/// A parameter of a clip in its row.
#[derive(Clone)]
pub struct Seg {
    pub clip: ClipRef,
    anims: Rc<[Anim]>,
    at: usize,
}
impl Seg {
    pub fn anim(&self) -> &Anim {
        &self.anims[self.at]
    }
    /// Timeline time of the clip's local time 0.
    pub fn zero(&self) -> Time {
        self.clip.start - self.clip.key_origin
    }
    /// Key times on the timeline and whether they lie in the visible part of the clip.
    pub fn at(&self, k: &Keyframe) -> (Time, bool) {
        let t = self.zero() + k.t;
        (t, t >= self.clip.start && t < self.clip.end())
    }
    pub fn value(&self, d: &ParamDef, t: Time) -> [f32; 4] {
        if let Some(p) = &self.anim().split {
            return p.at(t - self.zero(), d.ty.discrete());
        }
        pn_model::params::eval_around(&self.anim().keys, self.anim().around, t - self.zero(), d.ty.discrete())
    }
    pub fn obj(&self, t: Time) -> Obj {
        Obj::Key(self.anim().addr.clone(), t)
    }
    /// Keyframes before and after the visible part of the clip: trimmed away, kept.
    pub fn gone(&self) -> (usize, usize) {
        let (keys, a) = (&self.anim().keys, self.clip.key_origin);
        let (i, j) = (keys.partition_point(|k| k.t < a), keys.partition_point(|k| k.t < a + self.clip.dur));
        (i, keys.len() - j)
    }
    /// First and last keyframe in the visible part of the clip.
    pub fn shown(&self) -> Option<(Time, Time)> {
        let (keys, a) = (&self.anim().keys, self.clip.key_origin);
        let (i, j) = (keys.partition_point(|k| k.t < a), keys.partition_point(|k| k.t < a + self.clip.dur));
        (i < j).then(|| (self.zero() + keys[i].t, self.zero() + keys[j - 1].t))
    }
}
pub enum Row {
    /// Heading of the parameters that follow it.
    Group { key: String, title: String, folded: bool, ids: Vec<usize>, coarse: CoarseCell },
    Param { id: usize, segs: Vec<Seg>, indent: bool, coarse: CoarseCell },
}
/// Clips narrower than this are painted together.
pub const THIN: f32 = 4.0;
/// Keyframes closer than this are one bar.
pub const MERGE: f32 = 4.0;
/// What of a row does not depend on where it is scrolled to: the thin clips in stretches, the others by index. Made once per row and half octave
/// of the zoom; the row is made anew when its track changes, so it cannot be old.
#[derive(Default)]
pub struct Coarse {
    level: i32,
    /// Stretches of thin clips with the clip that gives the colour.
    pub runs: Vec<(Time, Time, usize)>,
    /// Keyframes in them.
    pub bars: Vec<(Time, Time)>,
    wide: Vec<u32>,
    /// Clips by the address of their parameter, made when something is selected.
    index: std::cell::OnceCell<HashMap<Arc<str>, u32>>,
}
#[derive(Default)]
pub struct CoarseCell(RefCell<Option<Coarse>>);
impl CoarseCell {
    /// The steps of the zoom are never above it: what is thin for the step is at most 1.42 times as wide on screen, what is wide is wide.
    fn step(ppf: f64) -> (i32, f64) {
        let l = (ppf.log2() * 2.0).floor();
        (l as i32, (l / 2.0).exp2())
    }
    /// Of one parameter.
    pub fn of(&self, segs: &[Seg], ppf: f64, fd: f64) -> std::cell::Ref<'_, Coarse> {
        self.made(ppf, |level, ppf| {
            let px = |t: Time| t.0 as f64 / fd * ppf;
            let mut c = Coarse { level, ..Default::default() };
            for (i, s) in segs.iter().enumerate() {
                if px(s.clip.dur) >= THIN as f64 {
                    c.wide.push(i as u32);
                    continue;
                }
                let (a, b) = (s.clip.start, s.clip.end());
                match c.runs.last_mut() {
                    Some(r) if px(a - r.1) <= 1.0 => r.1 = b,
                    _ => c.runs.push((a, b, i)),
                }
                if let Some((a, b)) = s.shown() {
                    join(&mut c.bars, a, b, &px);
                }
            }
            c
        })
    }
    /// Of the parameters of a group together.
    pub fn union<'a>(&self, list: impl Iterator<Item = &'a [Seg]>, ppf: f64, fd: f64) -> std::cell::Ref<'_, Coarse> {
        self.made(ppf, |level, ppf| {
            let px = |t: Time| t.0 as f64 / fd * ppf;
            let mut all: Vec<(Time, Time)> = list.flat_map(|segs| segs.iter().filter(|s| px(s.clip.dur) < THIN as f64).filter_map(Seg::shown)).collect();
            all.sort_unstable();
            let mut c = Coarse { level, ..Default::default() };
            all.into_iter().for_each(|(a, b)| join(&mut c.bars, a, b, &px));
            c
        })
    }
    fn made(&self, ppf: f64, make: impl FnOnce(i32, f64) -> Coarse) -> std::cell::Ref<'_, Coarse> {
        let (level, at) = CoarseCell::step(ppf);
        if self.0.borrow().as_ref().is_none_or(|c| c.level != level) {
            *self.0.borrow_mut() = Some(make(level, at));
        }
        std::cell::Ref::map(self.0.borrow(), |c| c.as_ref().unwrap())
    }
}
// Clips that the painting of rows looked at, counted in debug builds only: tests count them, a busy machine does not matter.
#[cfg(debug_assertions)]
thread_local!(static VISITED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
pub fn visit() {
    #[cfg(debug_assertions)]
    VISITED.set(VISITED.get() + 1);
}
#[cfg(debug_assertions)]
pub fn visited() -> usize {
    VISITED.get()
}
fn join(v: &mut Vec<(Time, Time)>, a: Time, b: Time, px: &impl Fn(Time) -> f64) {
    match v.last_mut() {
        Some(r) if px(a - r.1) < MERGE as f64 => r.1 = r.1.max(b),
        _ => v.push((a, b)),
    }
}
impl Coarse {
    /// Pieces in a range of time.
    pub fn between<T: Copy>(v: &[T], a: Time, b: Time, at: impl Fn(&T) -> (Time, Time)) -> &[T] {
        let i = v.partition_point(|x| at(x).1 < a);
        let j = v.partition_point(|x| at(x).0 <= b);
        &v[i..j.max(i)]
    }
    /// The thin clips in a range of time whose parameter has selected keyframes.
    pub fn lit<'a>(&self, segs: &'a [Seg], lit: &HashSet<&str>, a: Time, b: Time) -> Vec<&'a Seg> {
        if lit.is_empty() || self.runs.is_empty() {
            return vec![];
        }
        let thin = |i: &u32| self.wide.binary_search(i).is_err();
        let mut v: Vec<u32> = if lit.len() * 4 < segs.len() {
            let all = self.index.get_or_init(|| segs.iter().enumerate().map(|(i, s)| (s.anim().addr.clone(), i as u32)).collect());
            lit.iter().filter_map(|x| all.get(*x).copied()).filter(|i| segs[*i as usize].clip.end() > a && segs[*i as usize].clip.start < b).filter(thin).collect()
        } else {
            let (i, j) = (segs.partition_point(|s| s.clip.end() <= a), segs.partition_point(|s| s.clip.start < b));
            (i as u32..j.max(i) as u32).filter(|i| lit.contains(&*segs[*i as usize].anim().addr)).filter(thin).collect()
        };
        v.sort_unstable();
        v.into_iter().map(|i| &segs[i as usize]).collect()
    }
    /// The clips that are not thin, in a range of time.
    pub fn wide<'a>(&'a self, segs: &'a [Seg], a: Time, b: Time) -> impl Iterator<Item = &'a Seg> {
        let i = self.wide.partition_point(|i| segs[*i as usize].clip.end() <= a);
        let j = self.wide.partition_point(|i| segs[*i as usize].clip.start < b);
        self.wide[i..j.max(i)].iter().map(|i| &segs[*i as usize])
    }
}
/// Rows of one track with their offsets in the drawer.
#[derive(Default)]
pub struct TrackRows {
    key: (usize, u64),
    /// Some clip has keyframes; some of those are open; all are.
    pub any: bool,
    pub some: bool,
    pub all: bool,
    pub rows: Vec<(f32, f32, Row)>,
    /// Height of all of them, and of the drawer that shows them.
    pub h: f32,
    pub shown: f32,
    row_h: f32,
}
impl TrackRows {
    /// Height at a height of the rows.
    fn natural(&self, row_h: f32) -> f32 {
        self.rows.iter().map(|r| match r.2 {
            Row::Group { .. } => GROUP,
            Row::Param { .. } if r.1 > 0.0 => row_h,
            Row::Param { .. } => 0.0,
        }).sum()
    }
    fn layout(&mut self, row_h: f32) {
        let mut y = 0.0;
        for r in &mut self.rows {
            r.0 = y;
            r.1 = match r.2 {
                Row::Group { .. } => GROUP,
                Row::Param { .. } if r.1 > 0.0 => row_h,
                Row::Param { .. } => 0.0,
            };
            y += r.1;
        }
        (self.h, self.row_h) = (y, row_h);
    }
    /// Rows that touch a range of offsets.
    pub fn between(&self, a: f32, b: f32) -> &[(f32, f32, Row)] {
        let i = self.rows.partition_point(|r| r.0 + r.1 <= a);
        let j = self.rows.partition_point(|r| r.0 < b);
        &self.rows[i..j.max(i)]
    }
    pub fn at(&self, y: f32) -> Option<&(f32, f32, Row)> {
        let i = self.rows.partition_point(|r| r.0 + r.1 <= y);
        self.rows.get(i).filter(|r| y >= r.0)
    }
}
/// Components of which a row draws the curves: all; of a colour those of the light.
pub fn comps_of(d: &ParamDef) -> usize {
    if d.ty == ParamType::Color { 3 } else { d.ty.comps().clamp(1, 4) }
}
/// Parameter rows of a list of segments, which is in the order of time.
pub fn segs_in(segs: &[Seg], a: Time, b: Time) -> &[Seg] {
    let i = segs.partition_point(|s| s.clip.end() <= a);
    let j = segs.partition_point(|s| s.clip.start < b);
    &segs[i..j.max(i)]
}
/// What is open on one timeline.
#[derive(Clone, Default, PartialEq)]
struct Open {
    clips: HashSet<Id>,
    tracks: HashSet<Id>,
    heights: HashMap<Id, f32>,
    folded: HashSet<String>,
}
impl Open {
    fn save(&self, q: &Sequence) -> String {
        let mut clips: Vec<Id> = self.clips.iter().copied().filter(|i| q.clip(*i).is_some()).collect();
        clips.sort_unstable();
        let mut tracks: Vec<Id> = self.tracks.iter().copied().collect();
        tracks.sort_unstable();
        let mut folded: Vec<&String> = self.folded.iter().collect();
        folded.sort();
        let h: serde_json::Map<String, Value> = self.heights.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        json!({"clips": clips, "tracks": tracks, "heights": h, "folded": folded}).to_string()
    }
    fn load(s: &str) -> Open {
        let v: Value = serde_json::from_str(s).unwrap_or_default();
        let ids = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|x| x.as_u64()).collect();
        Open {
            clips: ids("clips"),
            tracks: ids("tracks"),
            heights: v["heights"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.parse().ok()?, v.as_f64()? as f32))).collect(),
            folded: v["folded"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        }
    }
}
#[derive(Default)]
pub struct KeyRows {
    kinds: Vec<Kindred>,
    by: HashMap<(Src, &'static str), usize>,
    clips: HashMap<Id, (usize, Option<Rc<[Anim]>>)>,
    pub(super) tracks: HashMap<Id, TrackRows>,
    open: Open,
    /// Project, timeline and state the rest belongs to.
    of: (String, Id),
    seq: Option<SequenceRef>,
    rev: u64,
    lang: Option<Lang>,
    /// Where the badges of clips were painted, for presses.
    pub badges: RefCell<Vec<(Id, Rect)>>,
    /// The highest a drawer is, per half: at least two lanes stay in view (6.14). Not set: as high as its rows.
    pub limit: [f32; 2],
    pub(super) scroll: HashMap<Id, f32>,
    /// Where drawers scroll to.
    pub(super) glide: HashMap<Id, f32>,
    /// What they came to show last.
    pub(super) followed: Option<Obj>,
    /// The parameter whose rows alone are shown, where a track has it (`keyframe.only`).
    pub only: Option<Arc<str>>,
    /// The badge that is being pressed.
    pub armed: Option<Id>,
    pub input: super::keyrows_input::Input,
}
impl KeyRows {
    fn store(&self) -> String {
        format!("keyrows/{}/{}", self.of.0, self.of.1)
    }
    /// Only the rows of this parameter; None: all.
    pub fn show_only(&mut self, id: &Option<Arc<str>>) {
        if self.only != *id {
            self.only = id.clone();
            self.rev += 1;
        }
    }
    /// Follows the timeline; heights go to `tv`. Cheap when nothing changed.
    pub fn sync(&mut self, ui: &Ui, p: &Project, q: &SequenceRef, tv: &mut TrackViews) {
        let of = (p.uuid.chars().take(12).collect::<String>(), q.id);
        if self.of != of || self.lang != Some(pn_ui::i18n::lang()) {
            if self.of.0 != of.0 || self.lang != Some(pn_ui::i18n::lang()) {
                (self.kinds, self.by, self.clips) = Default::default();
            }
            (self.of, self.lang) = (of, Some(pn_ui::i18n::lang()));
            self.open = ui.persist.get(&self.store()).map(Open::load).unwrap_or_default();
            self.tracks.clear();
            self.seq = None;
            self.rev += 1;
        }
        if self.seq.as_ref().is_some_and(|s| Arc::ptr_eq(s, q)) && self.tracks.len() == q.tracks().count() && q.tracks().all(|t| self.tracks.get(&t.id).is_some_and(|r| r.key == (crate::number::number(t), self.rev))) {
            self.fit(q);
            self.give(q, tv);
            return;
        }
        self.adopt(q);
        self.tracks.retain(|id, _| q.track(*id).is_some());
        for t in q.tracks() {
            let key = (crate::number::number(t), self.rev);
            if self.tracks.get(&t.id).is_none_or(|r| r.key != key) {
                let r = self.make(q, t, key);
                self.tracks.insert(t.id, r);
            }
        }
        // what belongs to clips that are gone
        let n = q.tracks().map(|t| t.clips.len()).sum::<usize>();
        if self.clips.len() > 4 * n + 4096 {
            let ids: HashSet<Id> = q.tracks().flat_map(|t| t.clips.iter()).map(|c| c.id).collect();
            self.clips.retain(|k, _| ids.contains(k));
        }
        self.seq = Some(q.clone());
        self.fit(q);
        self.give(q, tv);
    }
    /// Rows that nobody has sized are lower where they would take the timeline; what still does not fit is scrolled.
    fn fit(&mut self, q: &Sequence) {
        for t in q.tracks() {
            let Some(r) = self.tracks.get_mut(&t.id).filter(|r| !r.rows.is_empty()) else { continue };
            let limit = match self.limit[(t.kind == TrackKind::Audio) as usize] {
                l if l > 0.0 => l,
                _ => f32::MAX,
            };
            let row = match self.open.heights.get(&t.id) {
                Some(h) => h.clamp(ROW_MIN, ROW_MAX),
                None if r.natural(ROW) > limit => ROW_MIN,
                None => ROW,
            };
            if row != r.row_h {
                r.layout(row);
            }
            // it ends with a whole row
            let whole = r.rows.iter().map(|x| x.0 + x.1).take_while(|b| *b <= limit).last();
            r.shown = if r.h <= limit { r.h } else { whole.unwrap_or(limit) };
            let s = self.scroll.entry(t.id).or_default();
            *s = s.clamp(0.0, r.h - r.shown);
        }
    }
    /// Scrolls the rows of a drawer; false where they are at their end (then the half scrolls).
    pub fn scroll_by(&mut self, track: Id, d: f32) -> bool {
        self.glide.remove(&track);
        let Some(r) = self.tracks.get(&track) else { return false };
        let room = (r.h - r.shown).max(0.0);
        let s = self.scroll.entry(track).or_default();
        let want = (*s + d).clamp(0.0, room);
        let moved = want != *s;
        *s = want;
        moved
    }
    /// Height of the rows of a drawer that are not shown, and how far it is scrolled.
    pub fn hidden(&self, track: Id) -> Option<(f32, f32)> {
        let r = self.tracks.get(&track).filter(|r| r.h > r.shown)?;
        Some((r.h - r.shown, self.scroll.get(&track).copied().unwrap_or(0.0)))
    }
    fn give(&self, q: &Sequence, tv: &mut TrackViews) {
        tv.rows.clear();
        tv.row_scroll.clear();
        tv.keyed.clear();
        for t in q.tracks() {
            if let Some(r) = self.tracks.get(&t.id) {
                if r.h > 0.0 {
                    tv.rows.insert(t.id, r.shown);
                    if let Some(s) = self.scroll.get(&t.id).filter(|s| **s > 0.0) {
                        tv.row_scroll.insert(t.id, *s);
                    }
                }
                if r.any {
                    tv.keyed.insert(t.id);
                }
            }
        }
    }
    /// Clips made from open ones (split, copied, pasted) are open too.
    fn adopt(&mut self, q: &Sequence) {
        let Some(old) = self.seq.clone().filter(|_| !self.open.clips.is_empty()) else { return };
        let mut new: Vec<ClipRef> = vec![];
        for t in q.tracks() {
            match old.track(t.id) {
                Some(o) if Arc::ptr_eq(o, t) => {}
                Some(o) => {
                    let ids: HashSet<Id> = o.clips.iter().map(|c| c.id).collect();
                    new.extend(t.clips.iter().filter(|c| !ids.contains(&c.id)).cloned());
                }
                None => new.extend(t.clips.iter().cloned()),
            }
        }
        new.retain(|c| !self.open.clips.contains(&c.id));
        if new.is_empty() {
            return;
        }
        let there: HashSet<Id> = old.tracks().flat_map(|t| t.clips.iter()).map(|c| c.id).collect();
        let like = |c: &Clip| (c.kind as u8, c.media, c.sequence, c.name.clone());
        let from: HashSet<_> = old.tracks().flat_map(|t| t.clips.iter()).filter(|c| self.open.clips.contains(&c.id)).map(|c| like(c)).collect();
        for c in new {
            if !there.contains(&c.id) && from.contains(&like(&c)) {
                self.open.clips.insert(c.id);
                self.rev += 1;
            }
        }
    }
    fn kind(&mut self, src: Src, schema: &'static ParamSchema, index: usize, of: (&'static ParamSchema, usize, usize), title: &dyn Fn() -> String) -> usize {
        let key = (src, schema.defs[index].id);
        if let Some(i) = self.by.get(&key) {
            return *i;
        }
        let src = key.0.clone();
        let (group, title) = match &src {
            Src::Main | Src::Audio => {
                let g = schema.defs[index].group;
                (format!("{}.{g}", schema.id), group_name(g).to_string())
            }
            s => (format!("{s:?}"), title()),
        };
        self.kinds.push(Kindred { src, schema, index, of, group, title });
        self.by.insert(key, self.kinds.len() - 1);
        self.kinds.len() - 1
    }
    /// Animated parameters of a clip, kept as long as the clip is the same object.
    fn anims(&mut self, c: &ClipRef, k: TrackKind) -> Option<Rc<[Anim]>> {
        let key = crate::number::number(c);
        if let Some((at, v)) = self.clips.get(&c.id) {
            if *at == key {
                return v.clone();
            }
        }
        let mut v: Vec<Anim> = vec![];
        let mut add = |me: &mut KeyRows, src: Src, schema: &'static ParamSchema, set: &ParamSet, target: String, title: &dyn Fn() -> String| {
            if !set.any_animated() {
                return;
            }
            for p in set.iter() {
                let Some(keys) = p.keys.as_ref().filter(|k| !k.is_empty()) else { continue };
                let Some(i) = schema.find(&p.id).filter(|i| schema.defs[*i].ty.comps() > 0) else { continue };
                let row = me.kind(src.clone(), schema, i, (schema, i, 0), title);
                v.push(Anim { row, addr: format!("{target}.{}", p.id).into(), target: target.clone(), keys: keys.clone(), around: p.around, split: p.axes.is_some().then(|| p.clone()) });
                // axes with keyframes of their own: a row each, under it
                for (c, l) in p.axes.iter().flat_map(|a| a.iter().enumerate()).filter(|x| !x.1.is_empty()) {
                    let one = pn_model::params::axis_schema(schema, i, c);
                    let row = me.kind(src.clone(), one, 0, (schema, i, c + 1), title);
                    v.push(Anim { row, addr: format!("{target}.{}", one.defs[0].id).into(), target: target.clone(), keys: l.clone().into(), around: p.around, split: None });
                }
            }
        };
        let fx_title = |e: &Effect, n: u16| {
            let name = fx_schema(&e.kind).map(schema_name).unwrap_or("").to_string();
            if n > 0 { format!("{name} {}", n + 1) } else { name }
        };
        if k == TrackKind::Audio {
            add(self, Src::Audio, schemas::clip_audio(), &c.audio, format!("clip:{}", c.id), &String::new);
            for (n, e) in nth(&c.afx) {
                if let Some(sc) = schemas::audio_fx(&e.kind) {
                    add(self, Src::Afx(e.kind.as_str().into(), n), sc, &e.params, format!("fx:{}", e.id), &|| fx_title(e, n));
                }
            }
        } else {
            let content = match c.kind {
                ClipKind::Title => Some((schemas::title(), "title")),
                ClipKind::Generator => schemas::generator(&c.generator).map(|s| (s, "generator")),
                _ => None,
            };
            if let Some((sc, head)) = content {
                add(self, Src::Content(sc.id), sc, &c.gen_params, format!("{head}:{}", c.id), &|| schema_name(sc).to_string());
            }
            add(self, Src::Main, schemas::clip_video(), &c.video, format!("clip:{}", c.id), &String::new);
            for (n, e) in nth(&c.fx) {
                if let Some(sc) = schemas::video_fx(&e.kind) {
                    add(self, Src::Fx(e.kind.as_str().into(), n), sc, &e.params, format!("fx:{}", e.id), &|| fx_title(e, n));
                }
            }
            for (i, n) in c.grade.iter().flat_map(|g| g.nodes.iter()).enumerate() {
                let i = i as u16;
                let name = || if n.label.is_empty() { format!("{} {:02}", Kind::Node.name(), i + 1) } else { format!("{:02} {}", i + 1, n.label) };
                add(self, Src::Node(i, n.schema().id), n.schema(), &n.params, format!("node:{}/{}", c.id, n.id), &name);
                for (j, w) in n.windows.iter().enumerate() {
                    let title = || format!("{} · {}", name(), if w.name.is_empty() { Kind::Window.name() } else { &w.name });
                    add(self, Src::Window(i, j as u16), schemas::window(), &w.params, format!("window:{}", w.id), &title);
                }
            }
        }
        let v: Option<Rc<[Anim]>> = (!v.is_empty()).then(|| v.into());
        self.clips.insert(c.id, (key, v.clone()));
        v
    }
    fn make(&mut self, q: &Sequence, t: &TrackRef, key: (usize, u64)) -> TrackRows {
        let _ = q;
        let whole = self.open.tracks.contains(&t.id);
        let mut out = TrackRows { key, all: true, ..Default::default() };
        let mut by: Vec<Vec<Seg>> = vec![];
        for c in &t.clips {
            let Some(a) = self.anims(c, t.kind) else { continue };
            out.any = true;
            if !whole && !self.open.clips.contains(&c.id) {
                out.all = false;
                continue;
            }
            out.some = true;
            for at in 0..a.len() {
                let row = a[at].row;
                if by.len() <= row {
                    by.resize_with(row + 1, Vec::new);
                }
                by[row].push(Seg { clip: c.clone(), anims: a.clone(), at });
            }
        }
        out.all &= out.any;
        let mut ids: Vec<usize> = (0..by.len()).filter(|i| !by[*i].is_empty()).collect();
        if let Some(id) = &self.only {
            let has = |i: &usize| self.kinds[*i].def().id == &**id;
            if ids.iter().any(has) {
                ids.retain(has)
            }
        }
        ids.sort_by_key(|i| {
            let k = &self.kinds[*i];
            let (table, i, axis) = k.of;
            let first = table.defs.iter().position(|d| d.group == k.def().group).unwrap_or(0);
            (k.src.rank(), if matches!(k.src, Src::Main | Src::Audio) { first } else { 0 }, i, axis)
        });
        let h = self.open.heights.get(&t.id).copied().unwrap_or(ROW).clamp(ROW_MIN, ROW_MAX);
        let mut y = 0.0;
        let mut i = 0;
        while i < ids.len() {
            let g = &self.kinds[ids[i]].group;
            let n = ids[i..].iter().take_while(|x| self.kinds[**x].group == *g).count();
            let folded = self.open.folded.contains(g);
            if n > 1 {
                out.rows.push((y, GROUP, Row::Group { key: g.clone(), title: self.kinds[ids[i]].title.clone(), folded, ids: ids[i..i + n].to_vec(), coarse: Default::default() }));
                y += GROUP;
            }
            if n == 1 || !folded {
                for id in &ids[i..i + n] {
                    out.rows.push((y, h, Row::Param { id: *id, segs: std::mem::take(&mut by[*id]), indent: n > 1, coarse: Default::default() }));
                    y += h;
                }
            } else {
                // what a folded group stands for is still known, without a row of its own
                for id in &ids[i..i + n] {
                    out.rows.push((y, 0.0, Row::Param { id: *id, segs: std::mem::take(&mut by[*id]), indent: true, coarse: Default::default() }));
                }
            }
            i += n;
        }
        (out.h, out.shown, out.row_h) = (y, y, h);
        out
    }
    pub fn info(&self, id: usize) -> &Kindred {
        &self.kinds[id]
    }
    pub fn rows(&self, track: Id) -> Option<&TrackRows> {
        self.tracks.get(&track)
    }
    pub fn row_height(&self, track: Id) -> f32 {
        match (self.open.heights.get(&track), self.tracks.get(&track)) {
            (Some(h), _) => h.clamp(ROW_MIN, ROW_MAX),
            (None, Some(r)) if r.row_h > 0.0 => r.row_h,
            _ => ROW,
        }
    }
    /// The clip has keyframes, and its rows are open.
    pub fn badge(&self, c: &ClipRef, track: Id) -> Option<bool> {
        let (at, v) = self.clips.get(&c.id)?;
        if *at != crate::number::number(c) || v.is_none() {
            return None;
        }
        Some(self.open.tracks.contains(&track) || self.open.clips.contains(&c.id))
    }
    /// Clip whose badge is under a point.
    pub fn badge_at(&self, p: Vec2) -> Option<Id> {
        self.badges.borrow().iter().find(|b| b.1.contains(p)).map(|b| b.0)
    }
    fn changed(&mut self, ui: &mut Ui) {
        self.rev += 1;
        if let Some(q) = &self.seq {
            let s = self.open.save(q);
            let k = self.store();
            if self.open == Open::default() { ui.persist.remove(&k) } else { ui.persist.set(&k, s) }
        }
        ui.relayout();
    }
    pub fn set_height(&mut self, ui: &mut Ui, track: Id, h: f32) {
        let h = h.round().clamp(ROW_MIN, ROW_MAX);
        if (self.row_height(track) - h).abs() > 0.1 {
            self.open.heights.insert(track, h);
            self.changed(ui);
        }
    }
    /// The height that the person gave the rows of a track; None: as high as they come.
    pub fn own_height_of(&self, track: Id) -> Option<f32> {
        self.open.heights.get(&track).copied()
    }
    /// Rows as high as they come.
    pub fn own_height(&mut self, ui: &mut Ui, track: Id) {
        if self.open.heights.remove(&track).is_some() {
            self.changed(ui);
        }
    }
    pub fn fold(&mut self, ui: &mut Ui, group: &str) {
        if !self.open.folded.remove(group) {
            self.open.folded.insert(group.into());
        }
        self.changed(ui);
    }
    /// All clips of these tracks, also those that get keyframes later; closed when all are open.
    pub fn toggle_tracks(&mut self, ui: &mut Ui, q: &Sequence, tracks: &[Id]) {
        let on = !tracks.iter().all(|t| self.track_open(*t));
        for t in tracks.iter().filter_map(|t| q.track(*t)) {
            if on {
                self.open.tracks.insert(t.id);
            } else {
                self.open.tracks.remove(&t.id);
                for c in &t.clips {
                    self.open.clips.remove(&c.id);
                }
            }
        }
        self.changed(ui);
    }
    pub fn track_on(&self, t: Id) -> bool {
        self.open.tracks.contains(&t)
    }
    /// The rows of all its clips are open, as `toggle_tracks` decides.
    pub fn track_open(&self, t: Id) -> bool {
        self.open.tracks.contains(&t) || self.tracks.get(&t).is_some_and(|r| r.all)
    }
    /// New with every change of what is open.
    pub fn rev(&self) -> u64 {
        self.rev
    }
    pub fn animated(&mut self, c: &ClipRef, k: TrackKind) -> bool {
        self.anims(c, k).is_some()
    }
    pub fn is_open(&self, clip: Id, track: Id) -> bool {
        self.open.tracks.contains(&track) || self.open.clips.contains(&clip)
    }
    /// The rows of these clips, opened or (when all of them are) closed.
    pub fn toggle_clips(&mut self, ui: &mut Ui, q: &Sequence, clips: &[Id]) {
        let on = !clips.iter().all(|c| q.find(*c).is_some_and(|f| self.is_open(*c, f.0.id)));
        for id in clips {
            let Some((t, ..)) = q.find(*id) else { continue };
            if on {
                self.open.clips.insert(*id);
            } else {
                if self.open.tracks.remove(&t.id) {
                    // of a whole track the others stay open
                    let has: Vec<Id> = t.clips.iter().filter(|c| c.id != *id && self.clips.get(&c.id).is_some_and(|x| x.1.is_some())).map(|c| c.id).collect();
                    self.open.clips.extend(has);
                }
                self.open.clips.remove(id);
            }
        }
        self.changed(ui);
    }
    /// Height of a drawer with its separator.
    pub fn pitch(h: f32) -> f32 {
        if h > 0.0 { h + GAP } else { 0.0 }
    }
}
/// Effects with their place among those of the same kind.
fn nth(l: &[Effect]) -> Vec<(u16, &Effect)> {
    l.iter().enumerate().map(|(i, e)| (l[..i].iter().filter(|x| x.kind == e.kind).count() as u16, e)).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn view_state_round_trip() {
        let o = Open { clips: [3, 1 << 60].into(), tracks: [7].into(), heights: [(7, 40.0)].into(), folded: ["clip_video.transform".to_string()].into() };
        let c = Arc::new(Clip { id: 3, ..Default::default() });
        let d = Arc::new(Clip { id: 1 << 60, start: Time::SECOND, ..Default::default() });
        let q = Sequence { video: vec![Arc::new(Track { id: 7, clips: vec![c, d], ..Default::default() })], ..Default::default() };
        assert!(Open::load(&o.save(&q)) == o);
        assert!(Open::load("") == Open::default() && Open::load("{\"clips\": 3}") == Open::default());
    }
    #[test]
    fn effects_are_numbered_by_kind() {
        let l = [Effect::new(1, "blur"), Effect::new(2, "glow"), Effect::new(3, "blur")];
        assert_eq!(nth(&l).iter().map(|x| x.0).collect::<Vec<_>>(), [0, 0, 1]);
    }
}
