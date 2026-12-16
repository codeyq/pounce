//! Cutting, trimming, placing (ui-spec 7.2 Cutting and clips, Placing). Every command finds its target the way the registry says, explains
//! itself when there is none, and is one undo step named after the command and the object.
use super::acts;
use crate::objects::*;
use crate::session::{FILE_ID, Session};
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{CmdPhase, Ticket, Toast, ToastKind, Ui, tr, trf};
use serde_json::{Value, json};
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("doc.show", "Show", "查看"),
    ("cut.not_under_playhead", "The playhead is not inside the selected clip", "播放头不在所选片段内"),
    ("cut.nothing_under_playhead", "No clip under the playhead on the target tracks", "目标轨道的播放头处没有片段"),
    ("cut.no_track", "No track is selected", "没有选中轨道"),
    ("cut.no_target_track", "No target track; click a track's name to make it one", "没有目标轨道；点按轨道名设为目标"),
    ("cut.no_edit", "No edit point on the target tracks", "目标轨道上没有剪辑点"),
    ("cut.stopped", "{n} of {of} stopped before the playhead: the media or a neighbour ends there", "{of} 个中有 {n} 个未到播放头：素材或相邻片段到头"),
    ("cut.no_through", "The clips do not continue each other here", "这里的两个片段不是直通剪辑"),
    ("cut.no_gap", "No gap here", "这里没有空隙"),
    ("cut.no_gaps", "No gaps on the track", "轨道上没有空隙"),
    ("cut.no_range", "Mark in and out first", "先设置入点和出点"),
    ("cut.no_next", "No clip follows directly", "后面没有紧接的片段"),
    ("cut.no_prev", "No clip ends directly before it", "前面没有紧接的片段"),
    ("cut.need_two", "Select two clips or more", "至少选择两个片段"),
    ("cut.need_media", "Select two media items or more", "至少选择两个媒体"),
    ("cut.not_compound", "Not a compound clip", "不是复合片段"),
    ("cut.not_asked", "Make compound clip keeps everything as it is", "制作复合片段会保持原样"),
    ("cut.not_multicam", "Not a multicam clip", "不是多机位片段"),
    ("cut.no_angle", "The clip has no angle {n}", "片段没有机位 {n}"),
    ("cut.no_such_track", "There is no track {n}", "没有轨道 {n}"),
    ("cut.no_picture", "The source has no picture", "源素材没有画面"),
    ("cut.no_sound", "The source has no sound", "源素材没有声音"),
    ("cut.no_replace", "No clip to replace at the playhead", "播放头处没有可替换的片段"),
    ("cut.still", "A still has no speed", "静止图像没有速度"),
    ("cut.hold", "hold the key and drag", "按住此键拖动"),
    ("cut.hold_edges", "hold the key and drag an edge", "按住此键拖动边缘"),
    ("cut.subtitle", "Subtitle", "字幕"),
    ("cut.link", "Link", "链接"),
    ("cut.unlink", "Unlink", "取消链接"),
    ("cut.n_cuts", "{n} cuts", "{n} 个剪辑点"),
    ("cut.track_locked", "Track {track} is locked", "轨道 {track} 已锁定"),
];
/// A subtitle that should be typed on the timeline now.
pub struct EditSubtitle(pub Id);

type Why = Result<(), &'static str>;
fn why<T>(key: &'static str) -> Result<T, &'static str> {
    Err(tr(key).text)
}
fn fr(q: &Sequence, t: Time) -> String {
    format!("{}f", q.rate.to_frame_round(t))
}
fn addr(id: Id) -> String {
    format!("clip:{id}")
}
fn addrs(v: &[ClipRef]) -> Vec<String> {
    v.iter().map(|c| addr(c.id)).collect()
}
/// "Split · C003", "Split · 3 clips".
pub fn label(ui: &Ui, id: &str, v: &[ClipRef]) -> String {
    let what = match v {
        [] => String::new(),
        [c] => crate::objects::clip_name(c).to_string(),
        _ => trf("tl.n_clips", &[("n", &v.len().to_string())]),
    };
    named(ui, id, &what)
}
pub(super) fn named(ui: &Ui, id: &str, what: &str) -> String {
    let n = ui.cmds.label(id);
    if what.is_empty() { n } else { format!("{n} · {what}") }
}
/// Selected clips, without looking each of them up (a selection can hold thousands).
pub(super) fn selected(s: &Session) -> bool {
    s.sel.iter().next().is_some_and(|o| o.kind() == Kind::Clip)
}
/// Clips at the playhead that a cut acts on: the selection that lies under it; nothing selected: the target tracks.
fn under_playhead(s: &Session) -> Result<Vec<ClipRef>, &'static str> {
    let Some(q) = s.seq() else { return why("reason.no_timeline") };
    let t = s.f.t;
    let inside = |c: &ClipRef| c.start < t && t < c.end();
    let own = selected(s);
    let mut locked = false;
    let mut any = false;
    let mut v = vec![];
    for k in q.tracks() {
        if !own && !k.target {
            continue;
        }
        any = true;
        let Some((_, c)) = k.at(t) else { continue };
        if !inside(c) || own && !s.sel.contains(&Obj::Clip(c.id)) {
            continue;
        }
        if k.locked { locked = true } else { v.push(c.clone()) }
    }
    if !v.is_empty() {
        return Ok(v);
    }
    why(if locked {
        "tl.locked"
    } else if own {
        "cut.not_under_playhead"
    } else if !any {
        "cut.no_target_track"
    } else {
        "cut.nothing_under_playhead"
    })
}
/// Locked track that holds a linked partner of one of these clips: a ripple would take them apart (G-97 e).
fn locked_partner(s: &Session, v: &[ClipRef]) -> Option<String> {
    let q = s.seq().filter(|_| s.toggles.linked)?;
    let links: Vec<Id> = v.iter().map(|c| c.link).filter(|l| *l != 0).collect();
    if links.is_empty() {
        return None;
    }
    let k = q.tracks().find(|k| k.locked && k.clips.iter().any(|c| links.contains(&c.link)))?;
    Some(trf("cut.track_locked", &[("track", &q.track_label(k.id))]))
}
/// Runs an edit that can ripple and says in a toast what moved with it, what it covered and what stayed (G-97 f).
/// `own`: the clips it is about.
pub fn rippling(s: &mut Session, ui: &mut Ui, name: &str, own: &[Id], run: impl FnOnce(&mut Session, &mut Ui) -> Option<Value>) -> Option<Value> {
    let base = s.seq().cloned();
    let out = run(s, ui)?;
    let text = rippled(s, base.as_ref(), own, &out);
    if !text.is_empty() {
        s.toast(ui, Toast::new(ToastKind::Info, format!("{name} · {text}")));
    }
    Some(out)
}
/// What moved with an edit, what it covered and what stayed, in words; `base`: the timeline before it.
pub fn rippled(s: &Session, base: Option<&SequenceRef>, own: &[Id], out: &Value) -> String {
    let (Some(b), Some(n)) = (base, s.seq()) else { return String::new() };
    let own: std::collections::HashSet<Id> = pn_model::edit::expand_linked(b, own).into_iter().collect();
    crate::timeline::moves(b, n, &|i| own.contains(&i), None).stayed(out).text()
}
/// Where a placing or pasting command puts things: at the playhead; behind the clip that was placed last while the playhead is on its
/// last picture, where `take_placed` left it.
pub fn place_time(s: &Session, q: &Sequence) -> Time {
    let t = q.rate.snap_down(s.f.t);
    match q.clip(s.placed) {
        Some(c) if t >= c.start && t + q.rate.frame_dur() == c.end() => c.end(),
        _ => t,
    }
}
/// The place of `place_time` as an argument of commands; the playhead when there is no timeline yet.
pub fn place_at(s: &Session) -> Value {
    s.seq().map_or(json!("playhead"), |q| json!(fr(q, place_time(s, q))))
}
/// What was pasted is selected as after a drop, and looked at.
pub fn take_placed(s: &mut Session, made: &[Id]) {
    crate::timeline::take_clips(s, made);
    look_at_placed(s, made);
}
/// The playhead goes to the last picture of what was placed; the next one goes behind it.
fn look_at_placed(s: &mut Session, made: &[Id]) {
    let Some(q) = s.seq().cloned() else { return };
    let last = made.iter().filter_map(|i| q.clip(*i)).max_by_key(|c| c.end());
    if let Some(c) = last {
        s.placed = c.id;
        s.playback().seek((c.end() - q.rate.frame_dur()).max(Time::ZERO), false);
        s.f.t = s.playback().position();
    }
}
/// Linked partners that lie under the playhead come along.
fn with_partners(s: &Session, mut v: Vec<ClipRef>, linked: bool) -> Vec<ClipRef> {
    if !linked {
        return v;
    }
    let (Some(q), t) = (s.seq(), s.f.t) else { return v };
    let links: Vec<Id> = v.iter().map(|c| c.link).filter(|l| *l != 0).collect();
    for k in q.tracks().filter(|k| !k.locked) {
        if let Some((_, c)) = k.at(t) {
            if c.start < t && links.contains(&c.link) && v.iter().all(|x| x.id != c.id) {
                v.push(c.clone());
            }
        }
    }
    v
}
/// An edit: the clips on both sides and its time.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub left: Option<Id>,
    pub right: Option<Id>,
    pub t: Time,
    pub track: Id,
}
impl Point {
    /// Where a transition of this edit lives.
    pub fn home(&self) -> Option<(Id, Edge)> {
        self.right.map(|r| (r, Edge::Head)).or(self.left.map(|l| (l, Edge::Tail)))
    }
}
fn point(k: &Track, i: usize, e: Edge) -> Point {
    let c = &k.clips[i];
    match e {
        Edge::Head => Point { left: k.adjacent_prev(i).map(|x| x.id), right: Some(c.id), t: c.start, track: k.id },
        Edge::Tail => Point { left: Some(c.id), right: k.adjacent_next(i).map(|x| x.id), t: c.end(), track: k.id },
    }
}
/// The selected edit points.
fn selected_points(s: &Session) -> Vec<Point> {
    let Some(q) = s.seq() else { return vec![] };
    let mut v: Vec<Point> = vec![];
    for o in s.sel.iter() {
        let (Obj::Cut(c, e) | Obj::Transition(c, e)) = o else { continue };
        if let Some((k, i, _)) = q.find(*c) {
            let p = point(k, i, *e);
            if !v.contains(&p) {
                v.push(p);
            }
        }
    }
    v
}
/// The edit nearest to the playhead on the tracks that count: those of the selected clips, else the target tracks.
pub fn nearest_point(s: &Session) -> Option<Point> {
    let q = s.seq()?;
    let t = s.f.t;
    let own: Vec<Id> = if selected(s) { s.ids(Kind::Clip).into_iter().take(8).filter_map(|i| q.find(i)).map(|f| f.0.id).collect() } else { vec![] };
    let mut best: Option<(i64, Point)> = None;
    for k in q.tracks().filter(|k| !k.locked && if own.is_empty() { k.target } else { own.contains(&k.id) }) {
        let i = k.lower_bound(t);
        for n in i.saturating_sub(1)..(i + 2).min(k.clips.len()) {
            for e in [Edge::Head, Edge::Tail] {
                let p = point(k, n, e);
                let d = (p.t - t).abs().0;
                // a cut between two clips goes before an open end at the same distance
                let d2 = d * 2 + (p.left.is_none() || p.right.is_none()) as i64;
                if best.as_ref().is_none_or(|b| d2 < b.0) {
                    best = Some((d2, p));
                }
            }
        }
    }
    best.map(|b| b.1)
}
/// Cuts between the selected clips; when none of them touch, the cuts at their edges.
pub(super) fn cuts_between(s: &Session) -> Vec<Point> {
    let Some(q) = s.seq() else { return vec![] };
    let (mut inner, mut outer) = (vec![], vec![]);
    for k in q.tracks().filter(|k| !k.locked && k.kind != TrackKind::Subtitle) {
        for i in 1..k.clips.len() {
            if k.adjacent_prev(i).is_none() {
                continue;
            }
            let [a, b] = [i - 1, i].map(|x| s.sel.contains(&Obj::Clip(k.clips[x].id)));
            if a && b {
                inner.push(point(k, i, Edge::Head));
            } else if a || b {
                outer.push(point(k, i, Edge::Head));
            }
        }
    }
    if inner.is_empty() { outer } else { inner }
}
/// Selected edit points, else the nearest one.
pub(super) fn points(s: &Session) -> Vec<Point> {
    let v = selected_points(s);
    if v.is_empty() { nearest_point(s).into_iter().collect() } else { v }
}
/// The cut nearest to the playhead on the target tracks.
pub fn nearest_cut(s: &Session) -> Option<(Id, Edge)> {
    nearest_point(s).and_then(|p| p.home())
}
/// How many cuts these edges are: the two sides of one are one.
pub fn cuts(q: &Sequence, v: &[(Id, Edge)]) -> usize {
    let mut seen: Vec<Point> = vec![];
    for x in v.iter().filter_map(|(c, e)| q.find(*c).map(|(k, i, _)| point(k, i, *e))) {
        if !seen.contains(&x) {
            seen.push(x);
        }
    }
    seen.len()
}
/// The clip edges that are selected, else that of the nearest edit.
pub(super) fn chosen_edges(s: &Session) -> Vec<(Id, Edge)> {
    let mut v: Vec<(Id, Edge)> = vec![];
    let mut seen: Vec<Point> = vec![];
    for o in s.sel.iter() {
        let (Obj::Cut(c, e) | Obj::Transition(c, e)) = o else { continue };
        let Some(p) = s.seq().and_then(|q| q.find(*c).map(|(k, i, _)| point(k, i, *e))) else { continue };
        // both sides of one cut are one edit
        if !seen.contains(&p) {
            seen.push(p);
            v.push((*c, *e));
        }
    }
    if v.is_empty() { nearest_cut(s).into_iter().collect() } else { v }
}
/// Edits of linked partners at the same time.
pub(super) fn linked_points(s: &Session, v: &[Point], linked: bool) -> Vec<Point> {
    let mut out = v.to_vec();
    let Some(q) = s.seq().filter(|_| linked) else { return out };
    for p in v {
        let links: Vec<Id> = [p.left, p.right].into_iter().flatten().filter_map(|i| q.clip(i)).map(|c| c.link).filter(|l| *l != 0).collect();
        for k in q.tracks().filter(|k| k.id != p.track && !k.locked) {
            let i = k.lower_bound(p.t);
            for n in i.saturating_sub(1)..(i + 1).min(k.clips.len()) {
                if !links.contains(&k.clips[n].link) {
                    continue;
                }
                for e in [Edge::Head, Edge::Tail] {
                    let x = point(k, n, e);
                    if x.t == p.t && !out.contains(&x) {
                        out.push(x);
                    }
                }
            }
        }
    }
    out
}
/// Gaps that `gap.close` would close: before each selected clip, else at the playhead on the target tracks. From the last to the first.
/// There is something to close.
fn any_gap(s: &Session) -> bool {
    let Some(q) = s.seq() else { return false };
    if !selected(s) {
        return !gaps(s).is_empty();
    }
    let p = s.picked();
    p.places().any(|(k, t, i)| {
        let Some(t) = q.list(k).get(t).filter(|t| !t.locked) else { return false };
        let Some(c) = t.clips.get(i) else { return false };
        (if i == 0 { Time::ZERO } else { t.clips[i - 1].end() }) < c.start
    })
}
fn gaps(s: &Session) -> Vec<(Id, Time)> {
    let Some(q) = s.seq() else { return vec![] };
    let mut v: Vec<(Id, Time)> = super::gap::chosen(s).iter().filter(|g| q.track(g.track).is_some_and(|k| !k.locked)).map(|g| (g.track, g.from)).collect();
    if !v.is_empty() {
    } else if selected(s) {
        for k in q.tracks().filter(|k| !k.locked) {
            for (i, c) in k.clips.iter().enumerate() {
                if s.sel.contains(&Obj::Clip(c.id)) {
                    let before = if i == 0 { Time::ZERO } else { k.clips[i - 1].end() };
                    if before < c.start {
                        v.push((k.id, before));
                    }
                }
            }
        }
    } else {
        for k in q.tracks().filter(|k| k.target && !k.locked) {
            let i = k.lower_bound(s.f.t);
            if let Some(c) = k.clips.get(i).filter(|c| c.start > s.f.t) {
                let before = if i == 0 { Time::ZERO } else { k.clips[i - 1].end() };
                if before < c.start {
                    v.push((k.id, before));
                }
            }
        }
    }
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    v
}
fn target_labels(q: &Sequence) -> Vec<String> {
    q.tracks().filter(|t| t.target && !t.locked).map(|t| format!("track:{}", q.track_label(t.id))).collect()
}
/// Tracks that track commands act on: the selected ones, else the one of the selected clip, else the target tracks.
fn tracks(s: &Session) -> Vec<TrackRef> {
    let Some(q) = s.seq() else { return vec![] };
    let mut v: Vec<TrackRef> = s.ids(Kind::Track).into_iter().filter_map(|i| q.track(i).cloned()).collect();
    if v.is_empty() && selected(s) {
        for i in s.ids(Kind::Clip).into_iter().take(16) {
            if let Some((k, ..)) = q.find(i) {
                if v.iter().all(|x| x.id != k.id) {
                    v.push(k.clone());
                }
            }
        }
    }
    if v.is_empty() {
        v = q.tracks().filter(|k| k.target).cloned().collect();
    }
    v
}
fn track_names(q: &Sequence, v: &[TrackRef]) -> String {
    match v {
        [k] => q.track_label(k.id),
        _ => trf("tl.n_tracks", &[("n", &v.len().to_string())]),
    }
}
/// What placing commands place (G.0): the selected media items, else the last selected one.
pub enum Part {
    Arg(Value),
    File(PathBuf),
}
fn sources(s: &Session) -> Vec<Part> {
    let v = s.ids(Kind::Media);
    if !v.is_empty() {
        return v.into_iter().map(|i| Part::Arg(json!({"media": format!("media:{i}")}))).collect();
    }
    let t = s.ids(Kind::Timeline);
    let own = s.seq().map_or(0, |q| q.id);
    if let Some(i) = t.into_iter().find(|i| *i != own && s.source.line.as_ref().is_none_or(|l| l.0 != *i)) {
        return vec![Part::Arg(json!({"kind": "compound", "timeline": format!("timeline:{i}")}))];
    }
    if let Some((i, _)) = s.source.line.as_ref().filter(|l| l.0 != own) {
        // the clips between its in and out, as they are
        let (a, b) = s.source_marks();
        let mut x = json!({"kind": "timeline", "timeline": format!("timeline:{i}"), "decompose": true});
        if let Some(a) = a {
            x["in"] = json!(a.secs())
        }
        if let Some(b) = b {
            x["out"] = json!(b.secs())
        }
        return vec![Part::Arg(x)];
    }
    if s.source.reel.is_some() {
        // in and out of a reel are those of the clips that lie between them
        return s.reel_sources().into_iter().map(|(m, a, b)| Part::Arg(json!({"media": format!("media:{m}"), "in": a.secs(), "out": b.secs()}))).collect();
    }
    if let (FILE_ID, Some(f)) = (s.source.media, &s.source.file) {
        return vec![Part::File(PathBuf::from(&f.path))];
    }
    if s.source.media != 0 && s.f.p.media.contains_key(&s.source.media) { vec![Part::Arg(json!({"media": format!("media:{}", s.source.media)}))] } else { vec![] }
}
fn source_name(s: &Session) -> String {
    match &s.ids(Kind::Media)[..] {
        [] => s.source_name(),
        [i] => s.f.p.media.get(i).map(|m| m.name.clone()).unwrap_or_default(),
        v => trf("tl.n_clips", &[("n", &v.len().to_string())]),
    }
}
/// Streams of the source without a target track stay out.
fn lands(s: &Session, a: &mut Value) {
    let Some(q) = s.seq() else { return };
    let first = |k: TrackKind| q.list(k).iter().position(|t| t.target && !t.locked);
    // where somebody said where tracks of a source land, that is the answer
    let patched = |k: TrackKind| q.list(k).iter().any(|t| t.source != 0);
    if patched(TrackKind::Video) || patched(TrackKind::Audio) {
        for (k, key) in [(TrackKind::Video, "track"), (TrackKind::Audio, "audio_track")] {
            if let Some(i) = first(k).filter(|_| !patched(k)) {
                a[key] = json!(format!("{}{}", if k == TrackKind::Audio { "A" } else { "V" }, i + 1));
            }
        }
        return;
    }
    let (v, au) = (first(TrackKind::Video), first(TrackKind::Audio));
    if let Some(i) = v {
        a["track"] = json!(format!("V{}", i + 1));
    }
    if let Some(i) = au {
        a["audio_track"] = json!(format!("A{}", i + 1));
    }
    if let Some(list) = a["sources"].as_array_mut() {
        for x in list.iter_mut().filter(|x| x.is_object()) {
            // a timeline without tracks of the kind gets one
            if v.is_none() && !q.video.is_empty() {
                x["video"] = json!(false);
            }
            if au.is_none() && !q.audio.is_empty() {
                x["audio"] = json!(false);
            }
        }
    }
}
/// The clip that replace acts on: the target clip, else the one under the playhead on the target tracks.
fn victim(s: &Session) -> Option<(String, Time, bool)> {
    let q = s.seq()?;
    let c = if selected(s) { s.target_clip() } else { None };
    let c = c.or_else(|| q.video.iter().rev().chain(&q.audio).filter(|k| k.target && !k.locked).find_map(|k| k.at(s.f.t).map(|x| x.1.clone())))?;
    let (k, ..) = q.find(c.id)?;
    (!k.locked).then(|| (q.track_label(k.id), c.start, k.kind == TrackKind::Audio))
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let q = s.seq().cloned();
    let tl: Why = if q.is_some() { Ok(()) } else { why("reason.no_timeline") };
    let clips = !s.sel.is_empty() && selected(s);
    // only what is selected, or the clip under the playhead (G-05)
    let one = match s.sel.iter().next().map(|o| o.kind()) {
        None | Some(Kind::Clip | Kind::Lut | Kind::Still | Kind::Preset) => s.target_clip(),
        _ => None,
    };
    let target: Why = match (&q, &one) {
        (None, _) => why("reason.no_timeline"),
        (_, None) => Err(s.no_target()),
        (Some(q), Some(c)) if q.find(c.id).is_some_and(|f| f.0.locked) => why("tl.locked"),
        _ => Ok(()),
    };
    let under = under_playhead(s).map(drop);
    for id in ["trim.head", "trim.tail", "trim.headOpen", "trim.tailOpen"] {
        ui.cmds.enable(id, under);
    }
    // a ripple stops where a linked item cannot follow
    if let Some(r) = under_playhead(s).ok().and_then(|v| locked_partner(s, &v)) {
        for id in ["trim.head", "trim.tail"] {
            ui.cmds.enable(id, Err(&r));
        }
    }
    // held, it cuts at the pointer: it is there as long as there are clips
    let some = q.as_ref().is_some_and(|q| q.tracks().any(|k| !k.locked && !k.clips.is_empty()));
    ui.cmds.enable("cut.split", tl.and(if some { Ok(()) } else { why("cut.nothing_under_playhead") }));
    let any = q.as_ref().is_some_and(|q| q.tracks().any(|k| !k.locked && k.at(s.f.t).is_some_and(|x| x.1.start < s.f.t)));
    ui.cmds.enable("cut.splitAll", tl.and(if any { Ok(()) } else { why("cut.nothing_under_playhead") }));
    let pts = points(s);
    let edit = tl.and(if pts.is_empty() { why("cut.no_edit") } else { Ok(()) });
    for id in ["trim.extend", "trim.extendRipple", "trim.extendOpen", "transition.add"] {
        ui.cmds.enable(id, edit);
    }
    ui.cmds.enable("cut.join", edit.and(if pts.iter().any(|p| through(s, p)) { Ok(()) } else { why("cut.no_through") }));
    ui.cmds.enable("gap.close", tl.and(if any_gap(s) { Ok(()) } else { why("cut.no_gap") }));
    for id in ["gap.insert", "track.add", "title.add", "subtitle.add"] {
        ui.cmds.enable(id, tl);
    }
    super::title::update(s, ui);
    let ks = tracks(s);
    let on_tracks: Why = tl.and(if ks.is_empty() { why("cut.no_target_track") } else { Ok(()) });
    for id in ["gap.closeAll", "transition.addAll", "track.lock", "track.positionLock", "track.sync", "track.autoSelect"] {
        ui.cmds.enable(id, on_tracks);
    }
    // (it shows the lanes of tracks that are selected, not of the targets)
    ui.cmds.enable("track.display", tl.and(if s.ids(Kind::Track).is_empty() { why("cut.no_track") } else { Ok(()) }));
    ui.cmds.enable("track.lanes", tl.and(if s.ids(Kind::Track).is_empty() { why("cut.no_track") } else { Ok(()) }));
    let locked = ks.first().is_some_and(|k| k.locked);
    ui.cmds.set_label("track.lock", Some(tr(if locked { "tl.unlock" } else { "tl.lock" }).text));
    ui.cmds.set_on("track.lock", locked);
    ui.cmds.set_on("track.positionLock", ks.first().is_some_and(|k| k.position_lock));
    ui.cmds.enable("timeline.positionLock", tl);
    ui.cmds.set_on("timeline.positionLock", q.as_ref().is_some_and(|q| q.position_lock));
    ui.cmds.enable("timeline.rippleMarkers", tl);
    ui.cmds.set_on("timeline.rippleMarkers", q.as_ref().is_some_and(|q| !q.markers_stay));
    ui.cmds.set_on("track.sync", ks.first().is_some_and(|k| k.sync_lock));
    ui.cmds.set_on("track.autoSelect", ks.first().is_some_and(|k| k.auto_select));
    let range = q.as_ref().is_some_and(|q| q.mark_in.is_some() && q.mark_out.is_some());
    let targets: Why = if q.as_ref().is_some_and(|q| q.tracks().any(|t| t.target && !t.locked)) { Ok(()) } else { why("cut.no_target_track") };
    for id in ["range.remove", "range.removeClose"] {
        ui.cmds.enable(id, tl.and(if range { targets } else { why("cut.no_range") }));
    }
    for id in ["clip.freeze", "clip.reverse", "clip.flipH", "clip.flipV", "clip.compound", "fade.in", "fade.out", "cut.scenes", "cut.scenesHeld"] {
        ui.cmds.enable(id, target);
    }
    let speed = match &one {
        Some(c) if target.is_ok() && !c.has_source() => why("cut.still"),
        _ => target,
    };
    ui.cmds.enable("clip.speed", speed);
    let next = match (&q, &one) {
        (Some(q), Some(c)) => q.find(c.id).is_some_and(|(k, i, _)| k.adjacent_next(i).is_some()),
        _ => false,
    };
    // offered after it could not be made, for the same clips
    let asked = s.whole.as_ref().is_some_and(|(p, v)| std::sync::Arc::ptr_eq(p, &s.app.project()) && self::targets(s).iter().map(|c| c.id).eq(v.iter().copied()));
    ui.cmds.enable("clip.compoundAnyway", target.and(if asked { Ok(()) } else { why("cut.not_asked") }));
    ui.cmds.enable("clip.swap", target.and(if next { Ok(()) } else { why("cut.no_next") }));
    let prev = match (&q, &one) {
        (Some(q), Some(c)) => q.find(c.id).is_some_and(|(k, i, _)| i > 0 && k.clips[i - 1].end() == c.start),
        _ => false,
    };
    ui.cmds.enable("clip.swapPrevious", target.and(if prev { Ok(()) } else { why("cut.no_prev") }));
    let linked = clips && one.as_ref().is_some_and(|c| c.link != 0);
    let many = s.sel.len() > 1 && clips;
    ui.cmds.enable("clip.link", if linked || many { Ok(()) } else { target.and(why("cut.need_two")) });
    let l = tr(if linked { "cut.unlink" } else { "cut.link" }).text;
    ui.cmds.set_label("clip.link", Some(l));
    ui.cmds.enable("clip.decompose", target.and(if one.as_ref().is_some_and(|c| c.is_nested()) { Ok(()) } else { why("cut.not_compound") }));
    ui.cmds.enable("clip.multicam", if s.ids(Kind::Media).len() > 1 { Ok(()) } else { why("cut.need_media") });
    let angles = one.as_ref().filter(|c| c.kind == ClipKind::Multicam).and_then(|c| s.f.p.seq(c.sequence)).map_or(0, |n| n.video.len());
    // (a number is for what carries it; where nothing does it says so. Asked once: in an album of 2,000 chosen photos it is a list of them)
    let carries = !crate::photo_grid::meant(s).is_empty() || !s.ids(Kind::Media).is_empty();
    for n in 1..=9usize {
        let id = format!("angle.{n}");
        if n <= angles {
            ui.cmds.enable(&id, target);
        } else if angles == 0 {
            ui.cmds.enable(&id, target.and(why("cut.not_multicam")));
        } else {
            let r = trf("cut.no_angle", &[("n", &n.to_string())]);
            ui.cmds.enable(&id, Err(&r));
        }
        let why = if carries { None } else { ui.cmds.reason(&format!("angle.{n}")).map(str::to_string) };
        ui.cmds.enable(&format!("number.{n}"), why.as_deref().map_or(Ok(()), Err));
        for k in ["v", "a"] {
            if n > 8 {
                continue;
            }
            let id = format!("target.{k}{n}");
            let list = q.as_ref().map(|q| if k == "v" { &q.video } else { &q.audio });
            match list.and_then(|l| l.get(n - 1)) {
                Some(t) => {
                    ui.cmds.enable(&id, Ok(()));
                    ui.cmds.set_on(&id, t.target);
                }
                None => {
                    let r = trf("cut.no_such_track", &[("n", &format!("{}{n}", k.to_uppercase()))]);
                    ui.cmds.enable(&id, Err(&r));
                }
            }
        }
    }
    let list = sources(s);
    let src: Why = if list.is_empty() { why("reason.no_source") } else { Ok(()) };
    for id in ["place.insert", "place.nearest", "place.overwrite", "place.append", "place.onTop"] {
        ui.cmds.enable(id, src);
    }
    // (of one kind alone: what the source has none of is not offered)
    let items = list.iter().filter_map(|x| match x {
        Part::Arg(a) => a["media"].as_str().and_then(pn_commands::parse_id).and_then(|i| s.f.p.media.get(&i)),
        Part::File(_) => s.source.file.as_ref(),
    });
    let (seen, heard) = items.fold((true, true), |x, m| (x.0 && m.info.has_video(), x.1 && m.info.has_audio()));
    for (ids, there, reason) in [(PICTURE, seen, "cut.no_picture"), (SOUND, heard, "cut.no_sound")] {
        for id in ids {
            ui.cmds.enable(id, src.and(if there { Ok(()) } else { why(reason) }));
        }
    }
    ui.cmds.enable("place.fit", src.and(tl).and(if range { Ok(()) } else { why("cut.no_range") }));
    for id in ["place.replace", "place.rippleOverwrite"] {
        ui.cmds.enable(id, src.and(tl).and(if victim(s).is_some() { Ok(()) } else { why("cut.no_replace") }));
    }
}
/// The left clip simply goes on in the right one.
fn through(s: &Session, p: &Point) -> bool {
    let (Some(q), Some(l), Some(r)) = (s.seq(), p.left, p.right) else { return false };
    match (q.clip(l), q.clip(r)) {
        (Some(a), Some(b)) => crate::timeline::continuous(a, b),
        _ => false,
    }
}
/// Several calls as one step.
pub(crate) fn all(s: &mut Session, ui: &mut Ui, label: String, mut calls: Vec<(&'static str, Value)>) -> Option<Value> {
    if calls.len() == 1 {
        let (tool, mut a) = calls.remove(0);
        a["label"] = json!(label);
        return s.run(ui, tool, a).map(|o| o.json);
    }
    let ops: Vec<Value> = calls.into_iter().map(|(t, a)| json!({"tool": t, "args": a})).collect();
    s.run(ui, "batch", json!({"ops": ops, "label": label})).map(|o| o.json)
}
fn ids(v: &Value) -> Vec<Id> {
    v["clips"].as_array().into_iter().flatten().filter_map(pn_commands::id_of).collect()
}
/// The clips of commands that act on the target.
fn targets(s: &Session) -> Vec<ClipRef> {
    let Some(q) = s.seq() else { return vec![] };
    let mut v = s.target_clips();
    if v.len() < 64 {
        v.retain(|c| q.find(c.id).is_some_and(|f| !f.0.locked));
    }
    v
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if let ("trim.ripple" | "trim.slip" | "trim.slide", CmdPhase::Tap) = (id, phase) {
        // a tap has no meaning here: it says what holding does (G-56)
        let h = format!("{}: {}", ui.cmds.label(id), tr(if id == "trim.ripple" { "cut.hold_edges" } else { "cut.hold" }).text);
        ui.set_hint(&h);
        return true;
    }
    if !acts(phase) {
        return false;
    }
    let Some(q) = s.seq().cloned() else { return id.starts_with("place.") && place(s, ui, id) };
    let now = fr(&q, s.f.t);
    let linked = crate::timeline::linked(ui, s);
    match id {
        "cut.split" => match under_playhead(s) {
            Ok(v) => {
                let l = label(ui, id, &v);
                let single = selected(s) && !s.held;
                let was: Vec<Id> = s.ids(Kind::Clip);
                if let Some(o) = s.run(ui, "edit", json!({"op": "split", "clips": addrs(&v), "at": now, "linked": linked, "label": l})) {
                    let right = ids(&o.json);
                    if single {
                        // the current clip is the one under the playhead
                        match right.first() {
                            Some(r) if !s.chosen_by_hand() => s.follow_clip(*r),
                            Some(r) => s.sel.replace(Obj::Clip(*r)),
                            None => {}
                        }
                    } else if !was.is_empty() {
                        for r in right {
                            s.sel.add(Obj::Clip(r));
                        }
                    }
                }
            }
            Err(e) => ui.set_hint(e),
        },
        "cut.splitAll" => {
            let l = named(ui, id, &q.name);
            s.run(ui, "edit", json!({"op": "split", "at": now, "linked": linked, "label": l}));
        }
        "cut.join" => {
            let v: Vec<Id> = linked_points(s, &points(s), linked).into_iter().filter(|p| through(s, p)).filter_map(|p| p.left).collect();
            if v.is_empty() {
                ui.set_hint(tr("cut.no_through").text);
                return true;
            }
            let names: Vec<ClipRef> = v.iter().filter_map(|i| q.clip(*i).cloned()).take(1).collect();
            let l = label(ui, id, &names);
            let a: Vec<String> = v.iter().map(|i| addr(*i)).collect();
            if s.run(ui, "edit", json!({"op": "join", "clips": a, "label": l})).is_some() {
                s.sel.replace(Obj::Clip(v[0]));
            }
        }
        "trim.head" | "trim.tail" | "trim.headOpen" | "trim.tailOpen" => match under_playhead(s) {
            Ok(v) => {
                let l = label(ui, id, &v);
                let v = with_partners(s, v, linked);
                let edge = if id.starts_with("trim.head") { "head" } else { "tail" };
                let ripple = !id.ends_with("Open");
                let start = v.iter().map(|c| c.start).min().unwrap_or_default();
                let own: Vec<Id> = v.iter().map(|c| c.id).collect();
                let name = ui.cmds.label(id);
                let args = json!({"op": "to_playhead", "clips": addrs(&v), "edge": edge, "at": now, "ripple": ripple, "linked": linked, "label": l});
                let args = crate::timeline::in_sync(s, args, ripple);
                let done = if ripple { rippling(s, ui, &name, &own, |s, ui| s.run(ui, "trim", args).map(|o| o.json)) } else { s.run(ui, "trim", args).map(|o| o.json) };
                if done.is_some() && ripple && edge == "head" {
                    // the time before the playhead is gone: it stays on the same picture
                    s.playback().seek(start, false);
                    s.f.t = s.playback().position();
                }
            }
            Err(e) => ui.set_hint(e),
        },
        "trim.extend" | "trim.extendRipple" | "trim.extendOpen" => {
            let v = chosen_edges(s);
            if v.is_empty() {
                ui.set_hint(tr("cut.no_edit").text);
                return true;
            }
            let c: Vec<ClipRef> = v.iter().filter_map(|x| q.clip(x.0).cloned()).take(1).collect();
            let l = label(ui, id, &c);
            let mode = match id {
                "trim.extend" => "roll",
                "trim.extendRipple" => "ripple",
                _ => "resize",
            };
            let edits: Vec<Value> = v.iter().map(|(c, e)| json!({"clip": addr(*c), "edge": e.id()})).collect();
            let args = json!({"op": "extend", "edits": edits, "to": now, "mode": mode, "linked": linked, "label": l});
            let args = crate::timeline::in_sync(s, args, mode == "ripple");
            let own: Vec<Id> = v.iter().map(|x| x.0).collect();
            let name = ui.cmds.label(id);
            let run = |s: &mut Session, ui: &mut Ui| s.run(ui, "trim", args).map(|o| o.json);
            let done = if mode == "ripple" { rippling(s, ui, &name, &own, run) } else { run(s, ui) };
            let short = done.iter().flat_map(|o| o["edits"].as_array().into_iter().flatten()).filter(|x| x["clamped"] == true).count();
            if short > 0 {
                s.toast(ui, Toast::new(ToastKind::Info, format!("{name} · {}", trf("cut.stopped", &[("n", &short.to_string()), ("of", &v.len().to_string())]))));
            }
        }
        "gap.close" => {
            let v = gaps(s);
            if v.is_empty() {
                ui.set_hint(tr("cut.no_gap").text);
                return true;
            }
            let l = named(ui, id, &q.track_label(v[0].0));
            let calls = v.into_iter().map(|(k, t)| ("edit", json!({"op": "close_gap", "track": format!("track:{}", q.track_label(k)), "at": fr(&q, t)}))).collect();
            let name = ui.cmds.label(id);
            rippling(s, ui, &name, &[], |s, ui| all(s, ui, l, calls));
        }
        "gap.closeAll" => {
            let v: Vec<TrackRef> = tracks(s).into_iter().filter(|k| !k.locked).collect();
            let l = named(ui, id, &track_names(&q, &v));
            let calls: Vec<(&'static str, Value)> = v.iter().map(|k| ("edit", json!({"op": "close_all_gaps", "track": format!("track:{}", q.track_label(k.id))}))).collect();
            if !calls.is_empty() {
                all(s, ui, l, calls);
            }
        }
        "gap.insert" => {
            // as long as in to out when they are marked, else a second
            let d = match (q.mark_in, q.mark_out) {
                (Some(a), Some(b)) => b - a,
                _ => q.rate.from_frame(q.rate.nominal()),
            };
            let l = named(ui, id, &q.name);
            let name = ui.cmds.label(id);
            rippling(s, ui, &name, &[], |s, ui| s.run(ui, "edit", json!({"op": "insert_gap", "at": place_at(s), "dur": fr(&q, d), "label": l})).map(|o| o.json));
        }
        "range.remove" | "range.removeClose" => {
            let (Some(a), Some(b)) = (q.mark_in, q.mark_out) else {
                ui.set_hint(tr("cut.no_range").text);
                return true;
            };
            let t = target_labels(&q);
            if t.is_empty() {
                ui.set_hint(tr("cut.no_target_track").text);
                return true;
            }
            let close = id == "range.removeClose";
            let l = named(ui, id, &q.name);
            let name = ui.cmds.label(id);
            let args = json!({"op": if close { "extract" } else { "lift" }, "from": fr(&q, a), "to": fr(&q, b), "tracks": t, "label": l});
            let done = if close { rippling(s, ui, &name, &[], |s, ui| s.run(ui, "edit", args).map(|o| o.json)) } else { s.run(ui, "edit", args).map(|o| o.json) };
            if done.is_some() && close {
                s.playback().seek(a, false);
                s.f.t = s.playback().position();
            }
        }
        "clip.swap" | "clip.swapPrevious" => {
            if let Some(c) = targets(s).into_iter().next() {
                let other = q.find(c.id).and_then(|(k, i, _)| match id {
                    "clip.swap" => k.adjacent_next(i).cloned(),
                    _ => i.checked_sub(1).map(|i| k.clips[i].clone()).filter(|x| x.end() == c.start),
                });
                if let Some(n) = other {
                    let l = label(ui, id, std::slice::from_ref(&c));
                    s.run(ui, "edit", json!({"op": "swap", "clips": [addr(c.id), addr(n.id)], "linked": linked, "label": l}));
                }
            }
        }
        "clip.link" => {
            let v = targets(s);
            let on = v.first().is_some_and(|c| c.link != 0);
            let l = label(ui, id, &v);
            s.run(ui, "edit", json!({"op": if on { "unlink" } else { "link" }, "clips": addrs(&v), "label": l}));
        }
        "clip.speed" => {
            if let Some(c) = s.target_clip() {
                crate::inspector::type_into(s, ui, &format!("{}.speed", addr(c.id)));
            }
        }
        "clip.freeze" => {
            let v = targets(s);
            let on = v.first().is_some_and(|c| c.freeze);
            let l = label(ui, id, &v);
            let a = if on { json!({"op": "reset", "clips": addrs(&v), "ripple": false, "label": l}) } else { json!({"op": "freeze", "clips": addrs(&v), "at": now, "label": l}) };
            s.run(ui, "speed", a);
        }
        "clip.reverse" => {
            let v = targets(s);
            let on = !v.first().is_some_and(|c| c.reverse);
            let l = label(ui, id, &v);
            s.run(ui, "speed", json!({"op": "set", "clips": addrs(&v), "reverse": on, "ripple": false, "label": l}));
        }
        "clip.compound" | "clip.compoundAnyway" => {
            let v = targets(s);
            let l = label(ui, "clip.compound", &v);
            let name = v.first().map(|c| crate::objects::clip_name(c).to_string()).unwrap_or_default();
            s.whole = Some((s.app.project(), v.iter().map(|c| c.id).collect()));
            if let Some(o) = s.run(ui, "compound", json!({"op": "create", "clips": addrs(&v), "name": name, "force": id != "clip.compound", "label": l})) {
                if let Some(c) = pn_commands::id_of(&o.json["clip"]) {
                    s.sel.replace(Obj::Clip(c));
                    s.held = false;
                }
                s.whole = None;
            }
        }
        "clip.decompose" => {
            let v: Vec<ClipRef> = targets(s).into_iter().filter(|c| c.is_nested()).collect();
            if v.is_empty() {
                ui.set_hint(tr("cut.not_compound").text);
                return true;
            }
            let l = label(ui, id, &v);
            let calls = v.iter().map(|c| ("compound", json!({"op": "decompose", "clip": addr(c.id)}))).collect();
            all(s, ui, l, calls);
        }
        "clip.flipH" | "clip.flipV" => {
            let p = if id == "clip.flipH" { "flip_h" } else { "flip_v" };
            let v = targets(s);
            if s.page == crate::session::Page::Photo {
                let on = s.target_clip().is_some_and(|c| c.video.float(schemas::clip_video(), p, c.key_origin) > 0.5);
                let name = ui.cmds.label(id);
                crate::photo_crop::set(s, ui, json!({p: !on}), &name);
                return true;
            }
            let on = v.first().is_some_and(|c| c.video.float(schemas::clip_video(), p, Time::ZERO) > 0.5);
            let l = label(ui, id, &v);
            s.run(ui, "param_set", json!({"targets": addrs(&v), "values": {p: !on}, "label": l}));
        }
        "fade.in" | "fade.out" => fade(s, ui, &q, id),
        "transition.add" => {
            // several clips: every cut between them, and they stay selected; else the selected edits or the nearest one
            let several = s.sel.len() > 1 && selected(s);
            let own = if several { cuts_between(s) } else { points(s) };
            let v = linked_points(s, &own, linked);
            let calls: Vec<(&'static str, Value)> = v.iter().filter_map(|p| p.home()).map(|(c, e)| ("transition", crate::browser::apply::preferred_on("set", json!([format!("clip:{c}.{}", e.id())]), !s.is_video(c)))).collect();
            let Some((c, e)) = v.first().and_then(|p| p.home()) else {
                ui.set_hint(tr("cut.no_edit").text);
                return true;
            };
            let l = if own.len() > 1 { named(ui, id, &trf("cut.n_cuts", &[("n", &own.len().to_string())])) } else { label(ui, id, &q.clip(c).cloned().into_iter().collect::<Vec<_>>()) };
            if all(s, ui, l, calls).is_some() && !several && own.len() == 1 {
                s.sel.replace(Obj::Transition(c, e));
                s.held = true;
            }
        }
        "transition.addAll" => {
            let l = named(ui, id, &q.name);
            let calls: Vec<(&'static str, Value)> = if selected(s) && s.held {
                let mut v = vec![];
                for k in q.tracks().filter(|k| !k.locked) {
                    for (i, c) in k.clips.iter().enumerate() {
                        if s.sel.contains(&Obj::Clip(c.id)) && k.adjacent_prev(i).is_some() {
                            v.push((k.kind == TrackKind::Audio, format!("clip:{}.head", c.id)));
                        }
                    }
                }
                [false, true]
                    .into_iter()
                    .filter_map(|audio| {
                        let e: Vec<&String> = v.iter().filter(|x: &&(bool, String)| x.0 == audio).map(|x| &x.1).collect();
                        (!e.is_empty()).then(|| ("transition", crate::browser::apply::preferred_on("set", json!(e), audio)))
                    })
                    .collect()
            } else {
                tracks(s).iter().filter(|k| !k.locked && k.kind != TrackKind::Subtitle).map(|k| {
                    let mut a = crate::browser::apply::preferred(k.kind == TrackKind::Audio);
                    (a["op"], a["track"]) = (json!("add_all"), json!(format!("track:{}", q.track_label(k.id))));
                    ("transition", a)
                }).collect()
            };
            if calls.is_empty() { ui.set_hint(tr("cut.no_edit").text) } else { drop(all(s, ui, l, calls)) }
        }
        "track.add" => {
            // beside the selected track, of its kind
            let (kind, index) = match s.sel.lead.as_ref().or(s.sel.iter().last()) {
                Some(Obj::Track(i)) => q.track(*i).map(|k| (k.kind, q.list(k.kind).iter().position(|x| x.id == k.id).map(|n| n + 1))).unwrap_or((TrackKind::Video, None)),
                Some(Obj::Clip(i)) => q.find(*i).map(|f| (f.0.kind, None)).unwrap_or((TrackKind::Video, None)),
                _ => (TrackKind::Video, None),
            };
            let name = ["video", "audio", "subtitle"][kind as usize];
            let l = named(ui, id, &q.name);
            let mut a = json!({"op": "add", "kind": name, "label": l});
            if let Some(i) = index {
                a["index"] = json!(i);
            }
            if let Some(n) = s.run(ui, "track", a).and_then(|o| o.json["id"].as_u64()) {
                s.sel.replace(Obj::Track(n));
                s.sub.clear();
            }
        }
        "timeline.positionLock" => {
            let l = named(ui, id, &q.name);
            s.run(ui, "param_set", json!({"target": format!("timeline:{}", q.id), "values": {"position_lock": !q.position_lock}, "label": l}));
        }
        "timeline.rippleMarkers" => {
            let l = named(ui, id, &q.name);
            s.run(ui, "param_set", json!({"target": format!("timeline:{}", q.id), "values": {"ripple_markers": q.markers_stay}, "label": l}));
        }
        "track.lock" | "track.positionLock" | "track.sync" | "track.autoSelect" => {
            let v = tracks(s);
            let key = match id {
                "track.lock" => "locked",
                "track.positionLock" => "position_lock",
                "track.sync" => "sync_lock",
                _ => "auto_select",
            };
            let on = v.first().is_some_and(|k| match id {
                "track.lock" => k.locked,
                "track.positionLock" => k.position_lock,
                "track.sync" => k.sync_lock,
                _ => k.auto_select,
            });
            let l = named(ui, id, &track_names(&q, &v));
            let calls: Vec<(&'static str, Value)> = v.iter().map(|k| ("track", json!({"op": "set", "track": format!("track:{}", q.track_label(k.id)), "values": {key: !on}}))).collect();
            if !calls.is_empty() {
                all(s, ui, l, calls);
            }
        }
        "title.add" => {
            if let Err(why) = super::title::add(s, ui, None) {
                ui.set_hint(&why);
            }
        }
        "title.picture" => super::title::picture(s, ui),
        "subtitle.add" => {
            let l = named(ui, id, &q.name);
            let d = q.rate.from_frame(q.rate.nominal() * 3);
            if let Some(o) = s.run(ui, "subtitle", json!({"op": "add", "text": tr("cut.subtitle").text, "at": place_at(s), "dur": fr(&q, d), "label": l})) {
                let c = pn_commands::id_of(&o.json["clip"]).or_else(|| ids(&o.json).first().copied());
                let c = c.or_else(|| s.seq().and_then(|n| n.subs.iter().find_map(|k| k.at(s.f.t).map(|x| x.1.id))));
                if let Some(c) = c {
                    crate::timeline::take_clips(s, &[c]);
                    ui.post(EditSubtitle(c));
                }
            }
        }
        "cut.scenes" | "cut.scenesHeld" => {
            let v: Vec<ClipRef> = targets(s).into_iter().filter(|c| c.kind == ClipKind::Media).collect();
            if v.is_empty() {
                ui.set_hint(s.no_target());
                return true;
            }
            let name = ui.cmds.label(id);
            let l = label(ui, id, &v);
            super::grade::background(s, ui, &name, "split", "media_analyze", json!({"op": "split_at_cuts", "clips": addrs(&v), "handles": if id == "cut.scenes" { "open" } else { "freeze" }, "label": l}), |_| None);
        }
        _ if id.starts_with("place.") => return place(s, ui, id),
        _ => {
            if let Some(n) = id.strip_prefix("target.") {
                let name = n.to_uppercase();
                let Some(k) = q.tracks().find(|k| q.track_label(k.id) == name) else {
                    let h = trf("cut.no_such_track", &[("n", &name)]);
                    ui.set_hint(&h);
                    return true;
                };
                let on = !k.target;
                let l = named(ui, id, "");
                s.run(ui, "track", json!({"op": "set", "track": format!("track:{name}"), "values": {"target": on}, "label": l}));
                return true;
            }
            return false;
        }
    }
    ui.repaint();
    true
}
/// A fade up to (or from) the playhead when it is inside the clip, else a second; pressed again it is taken away.
fn fade(s: &mut Session, ui: &mut Ui, q: &Sequence, id: &str) {
    let v = targets(s);
    let out = id == "fade.out";
    let key = if out { "fade_out" } else { "fade_in" };
    let l = label(ui, id, &v);
    let t = s.f.t;
    let calls: Vec<(&'static str, Value)> = v
        .iter()
        .map(|c| {
            let have = if out { c.fade_out } else { c.fade_in };
            let other = if out { c.fade_in } else { c.fade_out };
            let want = if c.start < t && t < c.end() { if out { c.end() - t } else { t - c.start } } else { q.rate.from_frame(q.rate.nominal()) };
            let want = q.rate.snap(want.min(c.dur - other).max(Time::ZERO));
            let d = if have == want { Time::ZERO } else { want };
            ("param_set", json!({"target": addr(c.id), "values": {key: fr(q, d)}}))
        })
        .collect();
    if !calls.is_empty() {
        all(s, ui, l, calls);
    }
}
/// Ids in the result of `place`.
pub fn placed(v: &Value) -> Vec<Id> {
    let list = |v: &Value| -> Vec<Id> { ["video", "audio"].iter().flat_map(|k| v[*k].as_array().cloned().unwrap_or_default()).filter_map(|x| pn_commands::id_of(&x)).collect() };
    match v["placed"].as_array() {
        Some(a) => a.iter().flat_map(list).collect(),
        None => list(v),
    }
}
/// Where a way of placing puts sources: one answer for keys, buttons, the palette and the plates of the viewer. Err = why it cannot.
pub fn aim(s: &Session, mode: &str, sources: Vec<Value>) -> Result<Value, &'static str> {
    // the first placement into an empty project makes the timeline
    let Some(q) = s.seq() else { return Ok(json!({"mode": "append", "sources": sources})) };
    let mut a = json!({"mode": mode, "sources": sources});
    let (i, o) = (q.mark_in, q.mark_out);
    match mode {
        "append" => lands(s, &mut a),
        // the cut that is nearest to the playhead decides, no marks do
        "nearest_insert" => {
            a["at"] = json!(fr(q, q.rate.snap_down(s.f.t)));
            lands(s, &mut a);
        }
        "replace" | "ripple_overwrite" => {
            let Some((track, at, audio)) = victim(s) else { return Err(tr("cut.no_replace").text) };
            a["at"] = json!(fr(q, at));
            a[if audio { "audio_track" } else { "track" }] = json!(track);
            if audio {
                if let Some(x) = a["sources"].as_array_mut() {
                    x.iter_mut().filter(|x| x.is_object()).for_each(|x| x["video"] = json!(false));
                }
            }
        }
        "fit_to_fill" => {
            let (Some(i), Some(o)) = (i, o) else { return Err(tr("cut.no_range").text) };
            a["at"] = json!(fr(q, i));
            a["fill"] = json!(fr(q, o - i));
            lands(s, &mut a);
        }
        _ => {
            // three points: the marks of the timeline count before the playhead and the end of the source; one source goes between them
            let one = a["sources"].as_array().is_some_and(|v| v.len() == 1);
            match super::points::range(q).filter(|_| one) {
                Some(r) => {
                    a["at"] = json!(fr(q, place_time(s, q)));
                    a["range"] = r;
                }
                None => {
                    a["at"] = json!(fr(q, i.unwrap_or_else(|| place_time(s, q))));
                    if let (Some(i), Some(o)) = (i, o) {
                        a["fill"] = json!(fr(q, o - i));
                    }
                }
            }
            lands(s, &mut a);
        }
    }
    Ok(a)
}
/// The source as it is now; None: there is none, or it is a file that is not in the project yet.
pub fn aimed(s: &Session) -> Option<Vec<Value>> {
    let v: Vec<Value> = sources(s).into_iter().map(|p| if let Part::Arg(v) = p { Some(v) } else { None }).collect::<Option<_>>()?;
    (!v.is_empty()).then_some(v)
}
/// The tracks that `place.nearest` would put the source on.
pub fn nearest_on(s: &Session, list: Vec<Value>) -> Vec<Id> {
    let (Some(q), Ok(a)) = (s.seq(), aim(s, "nearest_insert", list)) else { return vec![] };
    let track = |k: &str| a[k].as_str().and_then(|l| q.tracks().find(|t| q.track_label(t.id) == l)).map(|t| t.id);
    let specs: Vec<_> = a["sources"].as_array().into_iter().flatten().filter_map(|x| spec(x)).collect();
    pn_model::edit::lands_on(&s.f.p, q.id, &specs, track("track"), track("audio_track")).unwrap_or_default()
}
fn spec(x: &Value) -> Option<pn_model::edit::SourceSpec> {
    let id = |k: &str| x[k].as_str().and_then(pn_commands::parse_id);
    let mut s = pn_model::edit::SourceSpec { want_video: x["video"] != json!(false), want_audio: x["audio"] != json!(false), ..Default::default() };
    match (id("media"), id("timeline")) {
        (Some(m), _) => (s.kind, s.media) = (ClipKind::Media, m),
        (_, t) => (s.kind, s.sequence) = (ClipKind::Compound, t?),
    }
    Some(s)
}
/// What places only the picture of the source, and only its sound.
pub const PICTURE: [&str; 4] = ["place.insertPicture", "place.overwritePicture", "place.appendPicture", "place.onTopPicture"];
pub const SOUND: [&str; 4] = ["place.insertSound", "place.overwriteSound", "place.appendSound", "place.onTopSound"];
/// Only the picture of the source, or only its sound: the command that places both, and what stays out.
fn alone(id: &str) -> (&str, Option<&'static str>) {
    match (id.strip_suffix("Picture"), id.strip_suffix("Sound")) {
        (Some(id), _) => (id, Some("audio")),
        (_, Some(id)) => (id, Some("video")),
        _ => (id, None),
    }
}
fn place(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    let (both, out) = alone(id);
    let mode = match both {
        "place.insert" => "insert",
        "place.nearest" => "nearest_insert",
        "place.overwrite" => "overwrite",
        "place.append" => "append",
        "place.onTop" => "on_top",
        "place.replace" => "replace",
        "place.fit" => "fit_to_fill",
        "place.rippleOverwrite" => "ripple_overwrite",
        _ => return false,
    };
    let src = sources(s);
    if src.is_empty() {
        ui.set_hint(tr("reason.no_source").text);
        return true;
    }
    let l = named(ui, id, &source_name(s));
    let mut list: Vec<Value> = src.iter().map(|p| if let Part::Arg(v) = p { v.clone() } else { Value::Null }).collect();
    if let Some(k) = out {
        list.iter_mut().for_each(|x| x[k] = json!(false))
    }
    let mut a = match aim(s, mode, list) {
        Ok(a) => a,
        Err(e) => {
            ui.set_hint(e);
            return true;
        }
    };
    a["label"] = json!(l);
    // an insert cuts what is linked to what it falls into, unless links are ignored (G-97 a)
    if matches!(a["mode"].as_str(), Some("insert" | "nearest_insert")) && !crate::timeline::linked(ui, s) {
        a["linked"] = json!(false);
    }
    if src.iter().any(|p| matches!(p, Part::File(_))) {
        let name = format!("{} · {}", ui.cmds.label("media.import"), source_name(s));
        import_then_place(s, ui, name, src, a, None);
        return true;
    }
    if super::points::asks(s, ui, id, &a) {
        return true;
    }
    put(s, ui, id, a, src.len());
    true
}
/// Places what was aimed, and says what that did.
pub fn put(s: &mut Session, ui: &mut Ui, id: &str, a: Value, sources: usize) {
    let name = ui.cmds.label(id);
    let base = s.seq().cloned();
    if let Some(o) = s.run(ui, "place", a) {
        // the media item and its source stay selected: the next one can be placed at once; the toast names the new clip (G-18)
        let made = placed(&o.json);
        let mut text = made.first().map(|i| s.name(&Obj::Clip(*i))).unwrap_or_default();
        if made.len() > 1 && sources > 1 {
            text = crate::timeline::count("clip", sources);
        }
        if let (Some(b), Some(n)) = (base, s.seq().cloned()) {
            let own: std::collections::HashSet<Id> = made.iter().copied().collect();
            let m = crate::timeline::moves(&b, &n, &|i| own.contains(&i), None).stayed(&o.json).text();
            if !m.is_empty() {
                text += &format!(" · {m}");
            }
        }
        // where the page does not show the timeline, the answer of the command adds 显示 (G-14)
        s.toast(ui, Toast::new(ToastKind::Info, format!("{name} · {text}")));
        look_at_placed(s, &made);
    }
}
/// Files come into the project first, in the background; then everything is placed. Two steps in the history.
pub fn import_then_place(s: &Session, ui: &mut Ui, name: String, parts: Vec<Part>, args: Value, new_audio: Option<usize>) -> Ticket<Vec<Id>> {
    let ticket = Ticket::new();
    let (app, t2, here) = (s.app.clone(), ticket.clone(), s.app.here());
    let say = super::media::say_unheard(s, here.clone());
    // both steps are of the project that is open now
    s.tasks.spawn(name, "import", ui.waker(), move |_| app.for_project(&here, || {
        let ctx = Ctx { actor: "person", ..Ctx::none() };
        let mut a = args;
        // streams that stay out were decided when the drop was shown
        let first = a["sources"][0].clone();
        let mut list = vec![];
        for p in parts {
            let mut v = match p {
                Part::Arg(v) => v,
                Part::File(f) => {
                    let o = app.call(&ctx, "media_import", json!({"paths": [f.to_string_lossy()]}))?;
                    say(&o.json);
                    match imported(&o.json) {
                        Some(id) => json!({"media": format!("media:{id}")}),
                        None => continue,
                    }
                }
            };
            for k in ["video", "audio"] {
                if first[k] == json!(false) {
                    v[k] = json!(false);
                }
            }
            list.push(v);
        }
        ensure!(!list.is_empty(), "nothing could be imported");
        a["sources"] = json!(list);
        let o = match new_audio {
            Some(n) => {
                a["audio_track"] = json!(format!("A{n}"));
                let label = a["label"].clone();
                app.call(&ctx, "batch", json!({"ops": [{"tool": "track", "args": {"op": "add", "kind": "audio"}}, {"tool": "place", "args": a}], "label": label}))?.json["results"][1].clone()
            }
            None => app.call(&ctx, "place", a)?.json,
        };
        t2.set(placed(&o));
        Ok(())
    }));
    ticket
}
/// The id of the one item that `media_import` was asked for.
fn imported(v: &Value) -> Option<Id> {
    let new = v["imported"].as_array().and_then(|a| a.first()).and_then(|x| pn_commands::id_of(&x["id"]));
    new.or_else(|| v["existing"].as_array().and_then(|a| a.first()).and_then(pn_commands::id_of))
}

#[cfg(test)]
mod gap_tests {
    use super::*;
    /// `any_gap` (asked in every frame) is whether `gaps` (asked by the command) finds one.
    #[test]
    fn any_gap_is_whether_there_are_gaps() {
        let mut s = crate::params::tests::mixed();
        let q = s.seq().unwrap().clone();
        let ids: Vec<Id> = q.tracks().flat_map(|t| &t.clips).map(|c| c.id).collect();
        let (mut with, mut without) = (0, 0);
        let mut step = |s: &mut Session, ids: &[Id]| {
            s.sel.clear();
            ids.iter().for_each(|i| s.sel.add(Obj::Clip(*i)));
            s.hold();
            let (a, b) = (any_gap(s), !gaps(s).is_empty());
            assert_eq!(a, b, "{ids:?}");
            if a { with += 1 } else { without += 1 }
        };
        for i in &ids {
            step(&mut s, &[*i]);
        }
        for n in [1usize, 3, 9, 30] {
            for at in 0..ids.len() / n {
                step(&mut s, &ids[at * n..(at + 1) * n]);
            }
        }
        step(&mut s, &ids);
        step(&mut s, &[]);
        assert!(with > 10 && without > 10, "{with} {without}");
    }
}
