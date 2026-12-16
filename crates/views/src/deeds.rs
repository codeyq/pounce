//! What was done, as somebody tells it who has watched: "Split at 00:00:01:05", "Removed 0.8 s", "Opacity · C0013.MP4 100 → 70 %". It is made of the states of the project before and
//! after, so that the same change is told in the same words whatever command has made it; equal ones are told as one ("Split in 3 places"). The steps of the assistant and those of a replay are told so.
use crate::replay::changes::{self, Change, What};
use crate::objects::{Edge, Kind, Obj, clip_name};
use crate::params::{self, Table};
use pn_base::{Id, Time};
use pn_model::{Clip, ClipKind, Project, Sequence, TrackKind, schemas};
use pn_ui::i18n::{Entry, Lang, lang, tr, trf};
use pn_ui::prelude::ParamKind;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("deed.split_at", "Split at {at}", "在 {at} 分割"),
    ("deed.split_n", "Split in {n} places", "分割 {n} 处"),
    ("deed.removed", "Removed {what}", "删除 {what}"),
    ("deed.removed_n", "Removed {n} parts, {s} in all", "删除 {n} 段，共 {s}"),
    ("deed.pause", "Removed a pause of {s}", "删除停顿 {s}"),
    ("deed.pauses", "Removed {n} pauses, {s} in all", "删除 {n} 处停顿，共 {s}"),
    ("deed.fillers", "Removed filler words, {s} in all", "删除口头语，共 {s}"),
    ("deed.secs", "{n} s", "{n} 秒"),
    ("deed.added", "Added {what}", "加入 {what}"),
    ("deed.added_at", "Added {what} at {at}", "在 {at} 加入 {what}"),
    ("deed.imported", "Imported {what}", "导入 {what}"),
    ("deed.moved", "Moved {what}", "移动 {what}"),
    ("deed.moved_to", "Moved {what} to {at}", "将 {what} 移到 {at}"),
    ("deed.trimmed", "Trimmed {what}", "修剪 {what}"),
    ("deed.changed", "Changed {what}", "更改 {what}"),
    ("deed.named", "{kind} “{name}”", "{kind}“{name}”"),
    ("deed.title", "title", "标题"),
    ("deed.subtitle", "subtitle", "字幕"),
    ("deed.n_titles", "{n} titles", "{n} 个标题"),
    ("deed.n_subtitles", "{n} subtitles", "{n} 条字幕"),
    ("deed.n_markers", "{n} markers", "{n} 个标记"),
    ("deed.n_transitions", "{n} transitions", "{n} 个转场"),
    ("deed.n_effects", "{n} effects", "{n} 个特效"),
    ("deed.n_files", "{n} files", "{n} 个文件"),
];
/// Why parts of a timeline were taken out, where the command says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Why {
    #[default]
    None,
    /// How many, where it is known.
    Pauses(Option<usize>),
    Fillers,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Clip,
    Photo,
    Title,
    Subtitle,
    File,
    Of(Kind),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    /// Where.
    Split(Vec<String>),
    /// Parts that are no longer in the timeline, and how long they were together, seconds.
    Took { n: usize, secs: f64, names: Vec<String>, why: Why },
    Added { what: Thing, n: usize, names: Vec<String>, at: Option<String> },
    Removed { what: Thing, n: usize, names: Vec<String> },
    Moved { what: Thing, n: usize, names: Vec<String>, to: Option<String> },
    /// From so many seconds to so many.
    Trimmed { n: usize, names: Vec<String>, secs: Option<(f64, f64)> },
    /// Parameters of objects (by their addresses, with their names) have other values: the numbers that differ, what each is called, what it was and is.
    Set { params: Vec<String>, of: Vec<(String, String)>, values: Vec<Number> },
    Changed { what: Thing, names: Vec<String> },
}
/// What it is called (one that is alone has no name), what it was, what it is (`replay::differing`).
pub type Number = (String, String, String);
/// So many of several are named.
const NAMED: usize = 3;

fn noun(k: Kind) -> String {
    // (a name in the middle of a sentence; German ones are written large there too)
    if lang() == Lang::De { k.name().to_string() } else { k.name().to_lowercase() }
}
impl Thing {
    fn one(self) -> String {
        match self {
            Thing::Title => tr("deed.title").text.into(),
            Thing::Subtitle => tr("deed.subtitle").text.into(),
            Thing::Clip | Thing::Photo => noun(Kind::Clip),
            Thing::File => noun(Kind::File),
            Thing::Of(Kind::Lut) => "LUT".into(),
            Thing::Of(k) => noun(k),
        }
    }
    fn words(self, n: usize, names: &[String]) -> String {
        if n > 1 {
            let key = match self {
                Thing::Clip => "tl.n_clips",
                Thing::Photo => "grid.photos",
                Thing::Title => "deed.n_titles",
                Thing::Subtitle => "deed.n_subtitles",
                Thing::File => "deed.n_files",
                Thing::Of(Kind::Marker) => "deed.n_markers",
                Thing::Of(Kind::Transition) => "deed.n_transitions",
                Thing::Of(Kind::Fx) => "deed.n_effects",
                Thing::Of(Kind::Track) => "tl.n_tracks",
                Thing::Of(_) => return format!("{} × {n}", self.one()),
            };
            return trf(key, &[("n", &n.to_string())]);
        }
        let (kind, name) = (self.one(), names.first().map_or("", String::as_str));
        match self {
            _ if name.is_empty() || name.to_lowercase() == kind.to_lowercase() => kind,
            // what is known by its name
            Thing::Clip | Thing::Photo | Thing::File | Thing::Of(Kind::Track | Kind::Media | Kind::Bus) => name.into(),
            _ => trf("deed.named", &[("kind", &kind), ("name", name)]),
        }
    }
}
/// "0.8 s", "1:02".
fn long(secs: f64) -> String {
    if secs >= 59.95 {
        let s = secs.round() as u64;
        return format!("{}:{:02}", s / 60, s % 60);
    }
    trf("deed.secs", &[("n", &pn_ui::num!("{:.1}", secs.max(0.0)))])
}
/// The signs between the parts of a list.
fn listed(v: &[String], most: usize) -> String {
    let sep = if matches!(lang(), Lang::Zh | Lang::Ja) { "\u{3001}" } else { ", " };
    let more = v.len().saturating_sub(most);
    v[..v.len() - more].join(sep) + &if more > 0 { format!(" +{more}") } else { String::new() }
}
fn unite<T: PartialEq + Clone>(a: &mut Vec<T>, b: &[T]) {
    for x in b {
        if !a.contains(x) {
            a.push(x.clone())
        }
    }
}
/// Chinese and Japanese words have no space between them (what is filled in may be one).
fn close(s: String) -> String {
    let wide = |c: &char| matches!(*c, '\u{2e80}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}' | '“' | '”');
    let v: Vec<char> = s.chars().collect();
    (0..v.len()).filter(|i| !(v[*i] == ' ' && i.checked_sub(1).is_some_and(|p| wide(&v[p])) && v.get(i + 1).is_some_and(wide))).map(|i| v[i]).collect()
}
impl Deed {
    pub fn words(&self) -> String {
        if matches!(lang(), Lang::Zh | Lang::Ja) { close(self.plain()) } else { self.plain() }
    }
    fn plain(&self) -> String {
        match self {
            Deed::Split(at) if at.len() == 1 => trf("deed.split_at", &[("at", &at[0])]),
            Deed::Split(at) => trf("deed.split_n", &[("n", &at.len().to_string())]),
            Deed::Took { n, secs, names, why } => {
                let (s, count) = (long(*secs), n.to_string());
                match why {
                    Why::Fillers => trf("deed.fillers", &[("s", &s)]),
                    Why::Pauses(_) if *n == 1 => trf("deed.pause", &[("s", &s)]),
                    Why::Pauses(_) => trf("deed.pauses", &[("n", &count), ("s", &s)]),
                    Why::None if *n == 1 => trf("deed.removed", &[("what", &names.first().filter(|x| !x.is_empty()).map_or(s.clone(), |x| format!("{s} · {x}")))]),
                    Why::None => trf("deed.removed_n", &[("n", &count), ("s", &s)]),
                }
            }
            Deed::Added { what: Thing::File, n, names, .. } => trf("deed.imported", &[("what", &Thing::File.words(*n, names))]),
            Deed::Added { what, n: 1, names, at: Some(at) } => trf("deed.added_at", &[("what", &what.words(1, names)), ("at", at)]),
            Deed::Added { what, n, names, .. } => trf("deed.added", &[("what", &what.words(*n, names))]),
            Deed::Removed { what, n, names } => trf("deed.removed", &[("what", &what.words(*n, names))]),
            Deed::Moved { what, n: 1, names, to: Some(at) } => trf("deed.moved_to", &[("what", &what.words(1, names)), ("at", at)]),
            Deed::Moved { what, n, names, .. } => trf("deed.moved", &[("what", &what.words(*n, names))]),
            Deed::Trimmed { n, names, secs } => {
                let w = trf("deed.trimmed", &[("what", &Thing::Clip.words(*n, names))]);
                match secs.filter(|s| *n == 1 && long(s.0) != long(s.1)) {
                    Some((a, b)) => format!("{w} {} → {}", long(a), long(b)),
                    None => w,
                }
            }
            Deed::Set { params, of, values } => {
                let mut w = listed(params, NAMED);
                let names: Vec<String> = of.iter().map(|o| o.1.clone()).collect();
                let whose = match of.len() {
                    n if n > 1 && of.iter().all(|o| o.0.starts_with("clip:")) => Thing::Clip.words(n, &names),
                    _ => listed(&names, 1),
                };
                if !whose.is_empty() {
                    w = format!("{w} · {whose}")
                }
                let v: Vec<String> = values.iter().map(|(n, a, b)| format!("{n} {a} → {b}").trim_start().to_string()).collect();
                if v.is_empty() { w } else { format!("{w} {}", v.join(crate::replay::list_mark())) }
            }
            Deed::Changed { what, names } => trf("deed.changed", &[("what", &what.words(names.len().max(1), names))]),
        }
    }
    /// Takes another into this one, when both are told as one.
    pub fn join(&mut self, o: &Deed) -> bool {
        match (self, o) {
            (Deed::Split(a), Deed::Split(b)) => a.extend(b.iter().cloned()),
            (Deed::Took { n, secs, names, why }, Deed::Took { n: m, secs: t, names: x, why: w }) if std::mem::discriminant(why) == std::mem::discriminant(w) => {
                *n += m;
                *secs += t;
                unite(names, x)
            }
            (Deed::Added { what, n, names, at }, Deed::Added { what: w, n: m, names: x, .. }) if what == w => {
                *n += m;
                *at = None;
                unite(names, x)
            }
            (Deed::Removed { what, n, names }, Deed::Removed { what: w, n: m, names: x }) if what == w => {
                *n += m;
                unite(names, x)
            }
            (Deed::Moved { what, n, names, to }, Deed::Moved { what: w, n: m, names: x, .. }) if what == w => {
                *n += m;
                *to = None;
                unite(names, x)
            }
            (Deed::Trimmed { n, names, secs }, Deed::Trimmed { n: m, names: x, .. }) => {
                *n += m;
                *secs = None;
                unite(names, x)
            }
            (Deed::Set { params, of, values }, Deed::Set { params: p, of: o, values: v }) if params == p || of == o => {
                if params == p && of == o {
                    // the same one again: from where it was first to where it is now
                    for n in v {
                        match values.iter_mut().find(|x| x.0 == n.0) {
                            Some(x) => x.2.clone_from(&n.2),
                            None => values.push(n.clone()),
                        }
                    }
                    values.retain(|x| x.1 != x.2)
                } else if params != p || values != v {
                    // (the same for others, otherwise)
                    values.clear()
                }
                unite(params, p);
                unite(of, o)
            }
            (Deed::Changed { what, names }, Deed::Changed { what: w, names: x }) if what == w => unite(names, x),
            _ => return false,
        }
        true
    }
}
fn put(l: &mut Vec<Deed>, d: Deed) {
    if !l.iter_mut().any(|x| x.join(&d)) {
        l.push(d)
    }
}
/// Equal ones are told as one.
pub fn gathered(v: impl IntoIterator<Item = Deed>) -> Vec<Deed> {
    let mut l = vec![];
    v.into_iter().for_each(|d| put(&mut l, d));
    l
}
/// All of them in one line.
pub fn line(v: &[Deed]) -> String {
    listed(&v.iter().map(Deed::words).collect::<Vec<_>>(), NAMED)
}
fn tidy(s: &str) -> String {
    pn_base::plain::name(s, 60)
}
fn timecode(q: &Sequence, t: Time) -> String {
    q.rate.timecode(q.rate.to_frame_round(t + q.start_tc), q.drop_frame)
}

// ------------------------------------------------------------------ clips
#[derive(Clone, Copy)]
struct There<'a> {
    kind: TrackKind,
    track: Id,
    c: &'a Clip,
}
/// The clips of tracks that the other state does not share.
fn there<'a>(q: &'a Sequence, other: &Sequence) -> HashMap<Id, There<'a>> {
    let own = q.tracks().filter(|t| !other.track(t.id).is_some_and(|o| Arc::ptr_eq(o, t)));
    own.flat_map(|t| t.clips.iter().map(|c| (c.id, There { kind: t.kind, track: t.id, c: &**c }))).collect()
}
/// Picture and sound that belong together are one; in the order of the timeline.
fn told<'a>(mut v: Vec<There<'a>>) -> Vec<There<'a>> {
    if v.iter().any(|x| x.kind != TrackKind::Audio) {
        v.retain(|x| x.kind != TrackKind::Audio)
    }
    v.sort_by_key(|x| (x.c.start, x.c.id));
    v
}
fn names(v: &[There]) -> Vec<String> {
    let mut l = vec![];
    v.iter().for_each(|x| unite(&mut l, &[tidy(clip_name(x.c))]));
    l
}
fn source(c: &Clip) -> (ClipKind, Id, Id, Id, &str) {
    (c.kind, c.media, c.sequence, c.comp, &c.generator)
}
fn near(a: Time, b: Time, by: Time) -> bool {
    (a - b).abs() <= by
}
fn cuts(x: &Sequence, y: &Sequence, why: Why, out: &mut Vec<Deed>) {
    let (xs, ys) = (there(x, y), there(y, x));
    let frame = y.rate.from_frame(1);
    let lost = x.duration() - y.duration();
    let shorter = lost > Time(frame.0 / 2);
    let mut added: Vec<There> = ys.values().filter(|n| !xs.contains_key(&n.c.id)).copied().collect();
    let removed: Vec<There> = xs.values().filter(|n| !ys.contains_key(&n.c.id)).copied().collect();
    if why != Why::None && shorter {
        let n = match why {
            Why::Pauses(Some(n)) => n,
            _ => 1,
        };
        return out.push(Deed::Took { n: n.max(1), secs: lost.secs(), names: vec![], why });
    }
    // what is new is a piece of what was there: in its place (a cut), or where something before it has gone
    let (mut splits, mut pieces) = (BTreeSet::new(), BTreeMap::new());
    added.retain(|n| {
        let of = |p: &There| p.kind == n.kind && source(p.c) == source(n.c);
        let end = |c: &Clip| c.src_in + c.dur.mul_f64(c.speed);
        let media = n.c.kind == ClipKind::Media;
        // (a cut alone makes nothing shorter: what has no source of its own is told by that)
        let goes_on = |p: &There| if media && !p.c.reverse && p.c.speed == 1.0 { near(n.c.src_in - p.c.src_in, n.c.start - p.c.start, frame) } else { !shorter };
        let here = |p: &There| p.track == n.track && p.c.start < n.c.start && n.c.end() <= p.c.end() + frame && goes_on(p);
        let less = |p: &There| ys.get(&p.c.id).is_none_or(|q| q.c.dur < p.c.dur);
        let within = |p: &There| if media { n.c.src_in + frame >= p.c.src_in && end(n.c) <= end(p.c) + frame } else { p.track == n.track && n.c.dur < p.c.dur };
        let part = |p: &There| within(p) && less(p);
        if xs.values().any(|p| of(p) && here(p)) {
            splits.insert(n.c.start);
            false
        } else if xs.values().any(|p| of(p) && part(p)) {
            pieces.insert(n.c.start, tidy(clip_name(n.c)));
            false
        } else {
            true
        }
    });
    let cut = !pieces.is_empty() && shorter;
    if !cut {
        splits.extend(std::mem::take(&mut pieces).into_keys())
    }
    if !splits.is_empty() {
        put(out, Deed::Split(splits.iter().map(|t| timecode(y, *t)).collect()))
    }
    let gone = told(removed);
    let class = |n: &There, q: &Sequence| match n.kind {
        TrackKind::Subtitle => Thing::Subtitle,
        _ if n.c.kind == ClipKind::Title => Thing::Title,
        _ if q.album => Thing::Photo,
        _ => Thing::Clip,
    };
    if cut {
        let mut of = vec![];
        unite(&mut of, &pieces.values().cloned().collect::<Vec<_>>());
        put(out, Deed::Took { n: pieces.len(), secs: lost.secs(), names: of, why: Why::None })
    } else {
        for what in [Thing::Subtitle, Thing::Title, Thing::Photo] {
            let v: Vec<There> = gone.iter().filter(|n| class(n, x) == what).copied().collect();
            if !v.is_empty() {
                put(out, Deed::Removed { what, n: v.len(), names: names(&v) })
            }
        }
        let v: Vec<There> = gone.iter().filter(|n| class(n, x) == Thing::Clip).copied().collect();
        if !v.is_empty() {
            let secs = if shorter { lost.secs() } else { v.iter().map(|n| n.c.dur.secs()).sum() };
            put(out, Deed::Took { n: v.len(), secs, names: names(&v), why: Why::None })
        }
    }
    let new = told(added);
    for n in &new {
        let what = class(n, y);
        // (a title is known by what it says)
        let name = if what == Thing::Title { title(n.c) } else if what == Thing::Subtitle { String::new() } else { tidy(clip_name(n.c)) };
        put(out, Deed::Added { what, n: 1, names: vec![name], at: (what != Thing::Photo).then(|| timecode(y, n.c.start)) })
    }
    if !splits.is_empty() || cut || !gone.is_empty() || !new.is_empty() {
        // (what moved has moved because of that)
        return;
    }
    let both = || xs.values().filter_map(|p| ys.get(&p.c.id).map(|q| (p, q)));
    let trimmed = told(both().filter(|(p, q)| p.c.dur != q.c.dur || p.c.src_in != q.c.src_in && p.c.start == q.c.start).map(|x| *x.1).collect());
    let goes_along = both().any(|(p, q)| p.c.dur == q.c.dur && p.c.start > q.c.start);
    if !trimmed.is_empty() && shorter && goes_along {
        // (the rest has moved up: so much is gone)
        put(out, Deed::Took { n: trimmed.len(), secs: lost.secs(), names: names(&trimmed), why: Why::None });
        return;
    }
    if !trimmed.is_empty() {
        let secs = trimmed.first().and_then(|q| Some((xs.get(&q.c.id)?.c.dur.secs(), q.c.dur.secs())));
        // (a change of speed makes it longer or shorter: that is told as a value)
        if both().any(|(p, q)| p.c.dur != q.c.dur && p.c.speed == q.c.speed) || trimmed.iter().any(|q| xs.get(&q.c.id).is_some_and(|p| p.c.dur == q.c.dur)) {
            put(out, Deed::Trimmed { n: trimmed.len(), names: names(&trimmed), secs })
        }
        return;
    }
    let moved = told(both().filter(|(p, q)| p.c.start != q.c.start || p.track != q.track).map(|x| *x.1).collect());
    if let Some(q) = moved.first() {
        let to = match xs.get(&q.c.id) {
            Some(p) if p.c.start == q.c.start => y.track_label(q.track),
            _ => timecode(y, q.c.start),
        };
        put(out, Deed::Moved { what: class(q, y), n: moved.len(), names: names(&moved), to: Some(to) })
    }
}
/// What a title says, in short.
fn title(c: &Clip) -> String {
    let s = tidy(c.gen_params.text("text"));
    let s = if s.is_empty() { tidy(clip_name(c)) } else { s };
    if s.chars().count() > 24 { s.chars().take(23).collect::<String>() + "…" } else { s }
}

// ------------------------------------------------------------------ all the rest
/// What an object is called here, and its address: a node, a mask, an effect by the clip that it is on.
fn owner(p: &Project, o: &Obj) -> (String, String) {
    let q = p.active().map(|q| &**q);
    let clip = match o {
        Obj::Clip(i) | Obj::Node(i, _) | Obj::Window(i, ..) | Obj::Fx(i, _) | Obj::Transition(i, _) => q.and_then(|q| q.clip(*i)),
        _ => None,
    };
    match clip {
        Some(c) => (format!("clip:{}", c.id), tidy(clip_name(c))),
        None => (o.addr(q), tidy(&o.name(p, q))),
    }
}
/// When it is looked at.
fn moment(p: &Project, o: &Obj) -> Time {
    match o {
        Obj::Clip(i) | Obj::Node(i, _) | Obj::Window(i, ..) | Obj::Fx(i, _) | Obj::Transition(i, _) => p.active().and_then(|q| q.clip(*i)).map_or(Time::ZERO, |c| c.start),
        _ => Time::ZERO,
    }
}
/// "100 %", "70 %": as the control says them.
fn values(a: &Project, b: &Project, c: &Change) -> Option<Vec<Number>> {
    let What::Value(id) = &c.what else { return None };
    let q = b.active()?;
    if let (Table::Own, "speed", Obj::Clip(i)) = (c.table, id.as_str(), &c.obj) {
        let of = |p: &Project| Some(format!("{} %", pn_ui::i18n::number(&format!("{:.0}", p.active()?.clip(*i)?.speed * 100.0))));
        return of(a).zip(of(b)).filter(|(a, b)| a != b).map(|(a, b)| vec![(String::new(), a, b)]);
    }
    let t = moment(b, &c.obj);
    let r = match c.table {
        Table::Content => params::lookup_content(q.clip(if let Obj::Clip(i) = c.obj { i } else { return None })?, t)?,
        Table::Sizing => params::ParamRef { schema: schemas::output_sizing(), set: &q.sizing, t },
        Table::Main | Table::Audio => params::lookup(q, &c.obj, t, c.table == Table::Audio)?,
        _ => return None,
    };
    let i = r.schema.find(id)?;
    let looks = params::look::looks(r.schema);
    let l = looks.iter().find(|l| l.desc.id == id.as_str())?;
    if !(l.desc.kind.numeric() || l.desc.kind == ParamKind::Choice) {
        return None;
    }
    let show = |v: [f32; 4]| v.map(|x| l.factor().show(x));
    // (what was not there has what it begins with)
    let was = changes::value(a, c, t).unwrap_or_else(|| params::empty().get(r.schema, i, t));
    let v = crate::replay::differing(&l.desc, show(was), show(r.set.get(r.schema, i, r.t)));
    let letters: usize = v.iter().map(|(n, x, y)| [n, x, y].iter().map(|w| w.chars().count()).sum::<usize>()).sum();
    (letters < 60).then(|| v.into_iter().map(|(n, x, y)| whole(n, x, y)).collect())
}
/// "100 %" and "70 %" of "100.0 %" and "70.0 %": the zeros where there is nothing else.
fn whole(n: String, x: String, y: String) -> Number {
    let number = |w: &str| w.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '−' | '+'));
    let zero = |w: &str| w.ends_with(".0") || w.ends_with(",0");
    if x.split(' ').chain(y.split(' ')).filter(|w| number(w)).all(zero) {
        let cut = |s: &str| s.split(' ').map(|w| if number(w) { &w[..w.len() - 2] } else { w }).collect::<Vec<_>>().join(" ");
        return (n, cut(&x), cut(&y));
    }
    (n, x, y)
}
fn rest(a: &Project, b: &Project, c: &Change, cut: bool, out: &mut Vec<Deed>, other: &mut Vec<Deed>) {
    let q = b.active().map(|q| &**q);
    let kind = c.obj.kind();
    let thing = if kind == Kind::Media { Thing::File } else { Thing::Of(kind) };
    let name = |p: &Project| tidy(&c.obj.name(p, p.active().map(|q| &**q)));
    match (&c.what, &c.obj) {
        (What::Value(_), o) => {
            let addr = c.addr(q);
            let t = params::title_of(&addr, q);
            if t.is_empty() || t == addr {
                return put(other, Deed::Changed { what: thing, names: vec![name(b)] });
            }
            out.push(Deed::Set { params: vec![t], of: vec![owner(b, o)], values: values(a, b, c).unwrap_or_default() })
        }
        // told as cuts; a track that came for what is on it
        (What::Added | What::Removed | What::Moved, Obj::Clip(_)) => {}
        (What::Added, Obj::Track(_)) if cut => {}
        (What::Added, o) => {
            let at = match o {
                Obj::Marker(i) => q.and_then(|q| q.markers.iter().find(|m| m.id == *i).map(|m| timecode(q, m.t))),
                Obj::Transition(i, e) => q.and_then(|q| q.clip(*i).map(|c| timecode(q, if *e == Edge::Head { c.start } else { c.end() }))),
                _ => None,
            };
            let d = Deed::Added { what: thing, n: 1, names: vec![name(b)], at };
            put(out, d)
        }
        (What::Removed, _) => put(out, Deed::Removed { what: thing, n: 1, names: vec![name(a)] }),
        (What::Moved, o) => {
            let to = if let Obj::Marker(i) = o { q.and_then(|q| q.markers.iter().find(|m| m.id == *i).map(|m| timecode(q, m.t))) } else { None };
            put(out, Deed::Moved { what: thing, n: 1, names: vec![name(b)], to })
        }
        (What::Other, _) => put(other, Deed::Changed { what: thing, names: vec![name(b)] }),
    }
}
/// What was done from `a` to `b`, the most telling first. Empty: nothing that a person would notice.
pub fn between(a: &Project, b: &Project, why: Why) -> Vec<Deed> {
    of(a, b, &changes::between(a, b), why)
}
/// The same of what is known to differ.
pub fn of(a: &Project, b: &Project, differ: &[Change], why: Why) -> Vec<Deed> {
    let (mut out, mut other) = (vec![], vec![]);
    // (what neither has read is the same in both: `Timelines::differ`)
    for ((_, y), x) in b.sequences.differ(&a.sequences) {
        if !Arc::ptr_eq(x, y) {
            cuts(x, y, why, &mut out)
        }
    }
    let cut = !out.is_empty();
    let mut sets = vec![];
    for c in differ {
        let l = if matches!(c.what, What::Value(_)) { &mut sets } else { &mut out };
        rest(a, b, c, cut, l, &mut other)
    }
    // values: those of one object first, then those that others have alike
    let mut each: Vec<Deed> = vec![];
    for d in sets {
        match (each.last_mut(), &d) {
            (Some(l @ Deed::Set { .. }), Deed::Set { of, .. }) if matches!(&*l, Deed::Set { of: o, .. } if o == of) => _ = l.join(&d),
            _ => each.push(d),
        }
    }
    out.extend(gathered(each));
    if out.is_empty() {
        out = other
    }
    // what was brought in came first
    out.sort_by_key(|d| !matches!(d, Deed::Added { what: Thing::File | Thing::Of(Kind::Timeline), .. }));
    out
}
