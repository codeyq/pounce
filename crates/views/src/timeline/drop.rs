//! Drops from the browser and from other applications (6.8, G-36, G-37): what would happen is worked out by the same command that the drop runs,
//! on a draft, and drawn before the button is released.
use super::Timeline;
use super::clip::Cx;
use super::drag::{dur_text, timecode};
use super::film::Film;
use super::geom::{Geom, Lane, Parts, letter};
use super::gfx::Batch;
use super::ghost;
use super::jobs::Latest;
use super::prelude::*;
use super::snap::{self, Field, Offer, Snap};
use super::trans::Trans;
use super::wave::Waves;
use crate::verbs::cut::{Part, import_then_place, placed};
use pn_commands::{Ctx, bound::Here};
use serde_json::{Value, json};
use std::path::PathBuf;

/// One dragged thing that becomes clips.
#[derive(Clone)]
struct Source {
    /// Argument for `place`; a file has none before it is imported.
    arg: Option<Value>,
    path: Option<PathBuf>,
    name: String,
    /// Duration as far as it is known without asking the engine.
    dur: Time,
    video: bool,
    audio: usize,
}
#[derive(Clone, PartialEq)]
enum Act {
    /// Clips: the track they go to, None = a new one of the kind.
    Place { kind: TrackKind, index: Option<usize>, insert: bool },
    Transition { clip: Id, edge: Edge, kind: String },
    /// Effect, look or grade on clips.
    Apply { clips: Vec<Id>, tool: &'static str, args: Value },
    /// Effect on a track.
    Track { track: Id, args: Value },
    Nothing,
}
struct Live {
    base: SequenceRef,
    sources: Vec<Source>,
    act: Act,
    at: Time,
    snap: Option<Snap>,
    track: Id,
    /// Command that makes it so, and what it gave on a draft.
    call: Option<(&'static str, Value)>,
    result: Option<SequenceRef>,
    made: Vec<Id>,
    out: Value,
    err: Option<String>,
    note: String,
}
#[derive(Default)]
pub struct Drops {
    live: Option<Live>,
    probe: Option<Latest<PathBuf, (), Option<Arc<MediaItem>>>>,
    files: HashMap<PathBuf, Option<Arc<MediaItem>>>,
    /// Clips of an import that ran in the background.
    placed: Option<(Ticket<Vec<Id>>, Here, Vec<Obj>)>,
}
/// First open target track of a kind.
fn target(seq: &Sequence, k: TrackKind) -> Option<usize> {
    seq.list(k).iter().position(|t| t.target && !t.locked)
}
/// What `place` is given for something that becomes clips; None: it becomes none, or is a file that is not in the project yet.
pub(crate) fn arg_of(s: &Session, o: &Obj) -> Option<Value> {
    Some(match o {
        Obj::Media(id) => s.f.p.media.get(id).map(|_| json!({"media": format!("media:{id}")}))?,
        Obj::Timeline(id) => s.f.p.seq(*id).map(|_| json!({"kind": "compound", "timeline": format!("timeline:{id}")}))?,
        Obj::Preset(x) => {
            let (base, values) = crate::browser::apply::resolve(x);
            let (k, id) = base.split_once(':')?;
            let mut arg = match k {
                "title" => json!({"kind": "title", "preset": id}),
                "generator" if id == "adjustment" => json!({"kind": "adjustment"}),
                "generator" => json!({"kind": "generator", "generator": id}),
                "adjustment" => json!({"kind": "adjustment"}),
                _ => return None,
            };
            arg["name"] = json!(crate::browser::apply::preset_title(&base));
            if !values.is_empty() {
                arg["params"] = Value::Object(values);
            }
            arg
        }
        _ => return None,
    })
}
impl Drops {
    pub fn base(&self) -> Option<SequenceRef> {
        self.live.as_ref().filter(|l| l.inserts() && l.result.is_some()).map(|l| l.base.clone())
    }
    /// The state that is drawn under the ghosts.
    pub fn shown(&self, seq: &SequenceRef) -> SequenceRef {
        match &self.live {
            Some(l) if l.inserts() => l.result.clone().unwrap_or_else(|| seq.clone()),
            _ => seq.clone(),
        }
    }
    /// Clips that are drawn as ghosts.
    pub fn made(&self) -> HashSet<Id> {
        self.live.as_ref().filter(|l| l.inserts()).map(|l| l.made.iter().copied().collect()).unwrap_or_default()
    }
    fn source(&mut self, ui: &Ui, s: &Session, o: &Obj) -> Option<Source> {
        let p = &s.f.p;
        Some(match o {
            Obj::Media(id) => {
                let m = p.media.get(id)?;
                Source { arg: arg_of(s, o), path: None, name: m.name.clone(), dur: marked(m), video: m.info.has_video(), audio: m.info.heard().len() }
            }
            Obj::Timeline(id) => {
                let q = p.seq(*id)?;
                Source { arg: arg_of(s, o), path: None, name: q.name.clone(), dur: q.duration(), video: true, audio: q.audio.iter().any(|t| !t.clips.is_empty()) as usize }
            }
            Obj::Preset(_) => Source { arg: Some(arg_of(s, o)?), path: None, name: s.name(o), dur: Time::SECOND * 5, video: true, audio: 0 },
            Obj::File(f) => self.file(ui, PathBuf::from(&**f)),
            _ => return None,
        })
    }
    fn file(&mut self, ui: &Ui, path: PathBuf) -> Source {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let probe = self.probe.get_or_insert_with(|| {
            Latest::new("pounce.drop", 2, ui.waker(), |k: &PathBuf, _| {
                let m = pn_media::probe(k).ok()?;
                Some(Arc::new(MediaItem { path: k.to_string_lossy().to_string(), info: m, ..Default::default() }))
            })
        });
        for (k, m) in probe.results() {
            self.files.insert(k, m);
        }
        match self.files.get(&path) {
            Some(Some(m)) => Source { arg: None, dur: marked(m), video: m.info.has_video(), audio: m.info.heard().len(), path: Some(path), name },
            Some(None) => Source { arg: None, dur: Time::ZERO, video: false, audio: 0, path: Some(path), name },
            None => {
                probe.submit(vec![(path.clone(), ())]);
                Source { arg: None, dur: Time::SECOND * 5, video: true, audio: 0, path: Some(path), name }
            }
        }
    }
}
fn marked(m: &MediaItem) -> Time {
    if m.info.is_still() {
        return Time::SECOND * 5;
    }
    let d = m.info.duration.max(m.info.video.first().map(|v| v.duration).unwrap_or_default());
    (m.mark_out.unwrap_or(d) - m.mark_in.unwrap_or_default()).max(Time::ZERO)
}
impl Live {
    fn inserts(&self) -> bool {
        matches!(self.act, Act::Place { insert: true, .. })
    }
    /// Blocks to draw: the clip, its kind, its track index, its start.
    fn ghosts(&self) -> Vec<(ClipRef, TrackKind, i32, Time)> {
        let Act::Place { kind, index, .. } = &self.act else { return vec![] };
        if let Some(r) = &self.result {
            return self
                .made
                .iter()
                .filter_map(|id| {
                    let (t, _, c) = r.find(*id)?;
                    let i = r.list(t.kind).iter().position(|x| x.id == t.id)?;
                    Some((c.clone(), t.kind, i as i32, c.start))
                })
                .collect();
        }
        // files are not known to the engine yet: where they would lie by their own lengths
        let mut out = vec![];
        let mut at = self.at;
        for s in &self.sources {
            let mk = |k: TrackKind| Arc::new(Clip { id: 0, name: s.name.clone(), dur: self.base.rate.snap(s.dur).max(self.base.rate.frame_dur()), start: at, label: LabelColor::None, kind: if k == TrackKind::Audio { ClipKind::Media } else { ClipKind::Generator }, ..Default::default() });
            let lane = |k: TrackKind| if *kind == k { index.map_or(self.base.list(k).len() as i32, |i| i as i32) } else { target(&self.base, k).map_or(-1, |i| i as i32) };
            if s.video && lane(TrackKind::Video) >= 0 {
                out.push((mk(TrackKind::Video), TrackKind::Video, lane(TrackKind::Video), at));
            }
            for k in 0..s.audio as i32 {
                if lane(TrackKind::Audio) >= 0 {
                    out.push((mk(TrackKind::Audio), TrackKind::Audio, lane(TrackKind::Audio) + k, at));
                }
            }
            at += s.dur;
        }
        out
    }
}
impl Timeline {
    /// Looks at what is dragged over the tracks.
    pub(super) fn drops(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        let mut d = std::mem::take(&mut self.drop);
        if let Some((ids, here, was)) = d.placed.as_ref().and_then(|(t, h, was)| Some((t.poll()?, h.clone(), was.clone()))) {
            d.placed = None;
            // (dropped a while ago: who chose something else meanwhile keeps that)
            if here.is(&s.app.engine.doc) {
                s.when_free(ui, move |s, _| {
                    if (s.sel.is_empty() || s.sel.to_vec() == was || s.clip_follows()) && here.is(&s.app.engine.doc) {
                        arrived(s, &ids)
                    }
                })
            }
        }
        let area = g.tracks();
        let heads = rect(g.video_head.x, g.video.y, g.video_head.w, area.h);
        let mut dropped = false;
        let mut over = false;
        let mut objs: Vec<Obj> = vec![];
        if let Some(x) = ui.drop_target::<ObjDrag>(Rect::from_points(vec2(heads.x, heads.y), vec2(area.r(), area.b())), accepts) {
            if x.over {
                (over, dropped) = (true, x.dropped);
                objs = x.payload.0.clone();
            }
        } else if let Some(f) = ui.files_over(area) {
            crate::browser::take_files(ui);
            (over, dropped) = (true, f.dropped);
            objs = f.paths.iter().map(|p| Obj::File(p.to_string_lossy().as_ref().into())).collect();
        }
        if !over {
            if d.live.take().is_some() {
                ui.relayout();
            }
            self.drop = d;
            return;
        }
        self.aim(ui, s, g, &mut d, &objs);
        if dropped {
            if let Some(l) = d.live.take() {
                self.commit(ui, s, &mut d, l);
            }
        }
        self.drop = d;
    }
    /// What is called when these are let go here.
    pub(super) fn drop_at(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, d: &mut Drops, objs: &[Obj], p: Vec2) -> Option<(&'static str, Value)> {
        let was = std::mem::replace(&mut ui.input.mouse, p);
        self.aim(ui, s, g, d, objs);
        ui.input.mouse = was;
        d.live.as_ref().filter(|l| l.err.is_none()).and_then(|l| l.call.clone())
    }
    /// Works out what a drop here would do.
    fn aim(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, d: &mut Drops, objs: &[Obj]) {
        let Some(seq) = s.seq().cloned() else { return };
        let p = ui.input.mouse;
        let lane: Option<Lane> = g.lane_with(p).map(|i| g.lanes[i].clone());
        let old = d.live.take();
        let mut l = Live {
            base: seq.clone(),
            sources: vec![],
            act: Act::Nothing,
            at: Time::ZERO,
            snap: old.as_ref().and_then(|o| o.snap.clone()),
            track: lane.as_ref().map_or(0, |l| l.id),
            call: None,
            result: None,
            made: vec![],
            out: Value::Null,
            err: None,
            note: String::new(),
        };
        // a preset of one's own is what it is made from, with its values
        let preset = objs.first().and_then(|o| if let Obj::Preset(x) = o { Some(crate::browser::apply::resolve(x)) } else { None });
        match (objs.first(), &preset) {
            (Some(Obj::Preset(_)), Some((x, _))) if x.starts_with("transition:") => self.aim_transition(s, g, &seq, lane.as_ref(), p, &x[11..], &mut l),
            (Some(Obj::Preset(_)), Some((x, _))) if x.starts_with("fx:") || x.starts_with("afx:") => self.aim_fx(s, g, &seq, lane.as_ref(), p, x.split_once(':').map_or("", |x| x.1), &mut l),
            (Some(Obj::Lut(x)), _) => self.aim_look(s, g, &seq, lane.as_ref(), p, "lut", json!({"op": "apply", "lut": &**x, "mix": pn_engine::library::shelf().mix(x)}), &mut l),
            (Some(Obj::Still(x)), _) => self.aim_look(s, g, &seq, lane.as_ref(), p, "still", json!({"op": "apply", "id": format!("still:{x}")}), &mut l),
            _ => {
                l.sources = objs.iter().filter_map(|o| d.source(ui, s, o)).collect();
                self.aim_clips(ui, s, g, &seq, lane.as_ref(), &mut l);
            }
        }
        let one = objs.first().and_then(|o| if let Obj::Preset(x) = o { pn_engine::library::shelf().own(x).map(|o| o.key()) } else { None });
        if let (Some((tool @ ("fx" | "transition"), a)), Some((_, v)), Some(key)) = (&mut l.call, preset, one) {
            match *tool {
                // with its keyframes, outlines and the rest of its stack
                "fx" => a["type"] = json!(key),
                _ if v.is_empty() => {}
                _ => a["values"] = Value::Object(v),
            }
            if let Act::Apply { args, .. } | Act::Track { args, .. } = &mut l.act {
                *args = a.clone();
            }
        }
        // the engine is asked again only when something changed
        if let Some((tool, args)) = &made_by(&l) {
            match old.filter(|o| o.call == l.call && Arc::ptr_eq(&o.base, &l.base)) {
                Some(o) => (l.result, l.made, l.out, l.err) = (o.result, o.made, o.out, o.err),
                None if l.sources.iter().any(|s| s.arg.is_none()) => {}
                None => match s.app.draft_call(&Ctx { actor: "person", ..Ctx::none() }, tool, args.clone()) {
                    Ok((o, pr)) => {
                        l.made = placed(answer(tool, &o.json));
                        l.out = o.json;
                        l.result = pr.seq(seq.id).cloned();
                    }
                    Err(e) => l.err = Some(crate::said::plate(&format!("{e:#}"))),
                },
            }
        }
        d.live = Some(l);
    }
    fn aim_clips(&mut self, ui: &mut Ui, s: &Session, g: &Geom, seq: &SequenceRef, lane: Option<&Lane>, l: &mut Live) {
        let p = ui.input.mouse;
        if l.sources.is_empty() {
            return;
        }
        let total: Time = l.sources.iter().fold(Time::ZERO, |a, x| a + x.dur);
        let exact = Time((g.ax.frame_at(p.x.max(g.video.x)) * g.ax.fd) as i64).max(Time::ZERO);
        // both ends may land somewhere
        let f = Field { s, seq, g, moving: &|_| false, home: &[], playhead: true, keys: &[] };
        let offers = [Offer { t: exact }, Offer { t: exact + seq.rate.snap(total) }];
        let m = ui.input.mods;
        l.snap = if grammar::stepped(m) {
            f.land(&offers)
        } else if s.toggles.snap && !grammar::careful(m) {
            f.snap(&offers, l.snap.as_ref())
        } else {
            None
        };
        l.at = seq.rate.snap((exact + l.snap.as_ref().map_or(Time::ZERO, |k| k.by)).max(Time::ZERO));
        let any_video = l.sources.iter().any(|x| x.video);
        let (kind, index) = match lane {
            Some(k) if k.kind != TrackKind::Subtitle => (k.kind, Some(k.index)),
            Some(_) => {
                l.act = Act::Nothing;
                l.err = Some(tr("tl.wrong_kind").text.into());
                return;
            }
            None if p.y < g.divider.cy() => (TrackKind::Video, None),
            None => (TrackKind::Audio, None),
        };
        if kind == TrackKind::Audio && l.sources.iter().all(|x| x.audio == 0) || kind == TrackKind::Video && !any_video && index.is_none() {
            l.err = Some(tr("tl.wrong_kind").text.into());
            return;
        }
        if lane.is_some_and(|k| k.track.locked) {
            l.err = Some(tr("tl.locked").text.into());
        }
        let insert = lane.is_some_and(|k| k.insert_band(p.y));
        l.act = Act::Place { kind, index, insert };
        // the other kind goes to its own target tracks, or stays out
        let (tv, ta) = (target(seq, TrackKind::Video), target(seq, TrackKind::Audio));
        // (links are ignored while ⇧N is held: only the kind of the track comes in)
        let alone = ui.quasimode("toggle.linked");
        let video = if kind == TrackKind::Video { index.or(Some(seq.video.len())) } else { tv.filter(|_| !alone) };
        let audio = if kind == TrackKind::Audio { index.or(Some(seq.audio.len())) } else { ta.filter(|_| !alone) };
        let sources: Vec<Value> = l
            .sources
            .iter()
            .map(|x| {
                let mut a = x.arg.clone().unwrap_or(Value::Null);
                if a.is_object() {
                    if video.is_none() {
                        a["video"] = json!(false);
                    }
                    if audio.is_none() {
                        a["audio"] = json!(false);
                    }
                }
                a
            })
            .collect();
        if l.sources.iter().any(|x| x.video) && video.is_none() || l.sources.iter().any(|x| x.audio > 0) && audio.is_none() {
            l.note = tr(match (alone, video.is_none()) {
                (true, true) => "menu.sound_only",
                (true, false) => "menu.picture_only",
                (_, true) => "tl.video_out",
                _ => "tl.audio_out",
            })
            .text
            .into();
        }
        let mut args = json!({"sources": sources, "mode": if insert { "insert" } else { "overwrite" }, "at": format!("{}f", seq.rate.to_frame_round(l.at))});
        match (kind, index) {
            // above everything: a new track, nothing is touched
            (TrackKind::Video, None) => {
                args["mode"] = json!("on_top");
                args["track"] = json!(format!("V{}", seq.video.len()));
            }
            (TrackKind::Audio, None) => {}
            _ => {
                if let Some(i) = video.filter(|_| any_video) {
                    args["track"] = json!(format!("V{}", i + 1));
                }
            }
        }
        if let Some(i) = audio.filter(|i| *i < seq.audio.len()) {
            args["audio_track"] = json!(format!("A{}", i + 1));
        }
        args["label"] = json!(format!("{} · {}", tr(if insert { "tl.insert" } else { "tl.overwrite" }), what(&l.sources)));
        if insert && !super::drag::linked(ui, s) {
            args["linked"] = json!(false);
        }
        l.call = Some(("place", args));
    }
    fn aim_transition(&self, s: &Session, g: &Geom, seq: &SequenceRef, lane: Option<&Lane>, p: Vec2, kind: &str, l: &mut Live) {
        let Some(k) = lane.filter(|k| k.kind != TrackKind::Subtitle) else { return };
        let exact = Time((g.ax.frame_at(p.x) * g.ax.fd) as i64);
        let Some((i, c)) = k.track.at(exact).or_else(|| {
            let i = k.track.lower_bound(exact);
            k.track.clips.get(i).map(|c| (i, c))
        }) else {
            return;
        };
        let head = exact < c.start + c.dur / 2;
        let (clip, edge) = if head {
            (c.id, Edge::Head)
        } else {
            match k.track.adjacent_next(i) {
                Some(n) => (n.id, Edge::Head),
                None => (c.id, Edge::Tail),
            }
        };
        if k.track.locked {
            l.err = Some(tr("tl.locked").text.into());
        }
        let kind = if k.kind == TrackKind::Audio { "audio_fade" } else { kind };
        l.act = Act::Transition { clip, edge, kind: kind.into() };
        let o = Obj::Preset(format!("transition:{kind}").into());
        let label = format!("{} · {} · {}", crate::verbs::object::put(&o), s.name(&o), seq.clip(clip).map(|c| crate::objects::clip_name(c)).unwrap_or_default());
        l.call = crate::browser::apply::transition(s, kind, Some((clip, edge))).map(|(tool, mut a)| {
            a["label"] = json!(label);
            (tool, a)
        });
    }
    /// The clip under the pointer, with the other selected clips when it is one of them.
    fn clips_at(&self, s: &Session, g: &Geom, lane: &Lane, p: Vec2) -> Vec<Id> {
        let exact = Time((g.ax.frame_at(p.x) * g.ax.fd) as i64);
        let Some((_, c)) = lane.track.at(exact) else { return vec![] };
        let sel = s.ids(Kind::Clip);
        if sel.contains(&c.id) {
            let seq = s.seq();
            sel.into_iter().filter(|i| seq.is_some_and(|q| q.find(*i).is_some_and(|f| f.0.kind == lane.kind))).collect()
        } else {
            vec![c.id]
        }
    }
    fn aim_fx(&self, s: &Session, g: &Geom, _seq: &SequenceRef, lane: Option<&Lane>, p: Vec2, kind: &str, l: &mut Live) {
        let audio = schemas::audio_fx(kind).is_some();
        let Some(k) = lane else { return };
        if (k.kind == TrackKind::Audio) != audio || k.kind == TrackKind::Subtitle {
            l.err = Some(tr("tl.wrong_kind").text.into());
            return;
        }
        if k.track.locked {
            l.err = Some(tr("tl.locked").text.into());
        }
        let o = Obj::Preset(format!("fx:{kind}").into());
        let name = format!("{} · {}", crate::verbs::object::put(&o), s.name(&o));
        if p.x < g.video.x {
            let args = json!({"op": "add", "target": format!("track:{}", k.label()), "type": kind, "label": format!("{name} · {}", k.label())});
            l.call = Some(("fx", args.clone()));
            l.act = Act::Track { track: k.id, args };
            return;
        }
        let clips = self.clips_at(s, g, k, p);
        if clips.is_empty() {
            return;
        }
        let a: Vec<String> = clips.iter().map(|i| format!("clip:{i}")).collect();
        let args = json!({"op": "add", "clips": a, "type": kind, "label": format!("{name} · {}", many(s, &clips))});
        l.call = Some(("fx", args.clone()));
        l.act = Act::Apply { clips, tool: "fx", args };
    }
    fn aim_look(&self, s: &Session, g: &Geom, _seq: &SequenceRef, lane: Option<&Lane>, p: Vec2, tool: &'static str, mut args: Value, l: &mut Live) {
        let Some(k) = lane.filter(|k| k.kind == TrackKind::Video && p.x >= g.video.x) else {
            l.err = lane.map(|_| tr("tl.wrong_kind").text.into());
            return;
        };
        let clips = self.clips_at(s, g, k, p);
        if clips.is_empty() {
            return;
        }
        if k.track.locked {
            l.err = Some(tr("tl.locked").text.into());
        }
        args["clips"] = json!(clips.iter().map(|i| format!("clip:{i}")).collect::<Vec<_>>());
        args["label"] = json!(format!("{} · {}", tr("tl.apply"), many(s, &clips)));
        l.call = Some((tool, args.clone()));
        l.act = Act::Apply { clips, tool, args };
    }
    fn commit(&mut self, ui: &mut Ui, s: &mut Session, d: &mut Drops, l: Live) {
        ui.relayout();
        if l.err.is_some() && !matches!(l.act, Act::Place { .. }) || l.act == Act::Nothing {
            match l.err {
                Some(e) => {
                    ui.held_back(e.as_str());
                    s.toast(ui, Toast::new(ToastKind::Info, e));
                }
                None => ui.held_back("there is nothing at that place that takes what is dragged"),
            }
            return;
        }
        let Some((tool, args)) = made_by(&l) else { return };
        match &l.act {
            Act::Place { kind, index, .. } => {
                if let Some(e) = l.err {
                    ui.held_back(e.as_str());
                    s.toast(ui, Toast::new(ToastKind::Info, e));
                    return;
                }
                if l.sources.iter().any(|x| x.arg.is_none()) {
                    let Some((_, args)) = l.call.clone() else { return };
                    self.import(ui, s, d, &l, args, *kind, *index);
                    return;
                }
                if let Some(o) = s.run(ui, tool, args) {
                    take_clips(s, &placed(answer(tool, &o.json)));
                }
            }
            Act::Transition { clip, edge, .. } => {
                if s.run(ui, tool, args).is_some() {
                    s.sel.replace(Obj::Transition(*clip, *edge));
                    s.held = true;
                }
            }
            Act::Apply { clips, .. } => {
                if s.run(ui, tool, args).is_some() {
                    take_clips(s, clips);
                }
            }
            Act::Track { track, .. } => {
                if s.run(ui, tool, args).is_some() {
                    s.sel.replace(Obj::Track(*track));
                }
            }
            Act::Nothing => {}
        }
    }
    /// Files are brought into the project first, in the background; then they are placed where they were dropped.
    fn import(&mut self, ui: &mut Ui, s: &mut Session, d: &mut Drops, l: &Live, args: Value, kind: TrackKind, index: Option<usize>) {
        let new_audio = (kind == TrackKind::Audio && index.is_none()).then_some(l.base.audio.len() + 1);
        let name = format!("{} · {}", ui.cmds.label("media.import"), what(&l.sources));
        let parts = l.sources.iter().filter_map(|x| x.arg.clone().map(Part::Arg).or_else(|| x.path.clone().map(Part::File))).collect();
        d.placed = Some((import_then_place(s, ui, name, parts, args, new_audio), s.app.here(), s.sel.to_vec()));
    }
}
/// The command that makes it so: below everything the new track first, both as one step.
fn made_by(l: &Live) -> Option<(&'static str, Value)> {
    let (tool, args) = l.call.clone()?;
    if !matches!(l.act, Act::Place { kind: TrackKind::Audio, index: None, .. }) {
        return Some((tool, args));
    }
    let mut a = args;
    a["audio_track"] = json!(format!("A{}", l.base.audio.len() + 1));
    let label = a["label"].clone();
    Some(("batch", json!({"ops": [{"tool": "track", "args": {"op": "add", "kind": "audio"}}, {"tool": "place", "args": a}], "label": label})))
}
/// What `place` answered in it.
fn answer<'a>(tool: &str, o: &'a Value) -> &'a Value {
    if tool == "batch" { &o["results"][1] } else { o }
}
fn what(v: &[Source]) -> String {
    match v {
        [one] => one.name.clone(),
        _ => trf("tl.n_clips", &[("n", &v.len().to_string())]),
    }
}
fn many(s: &Session, ids: &[Id]) -> String {
    match ids {
        [one] => s.name(&Obj::Clip(*one)),
        _ => trf("tl.n_clips", &[("n", &ids.len().to_string())]),
    }
}
/// What a thread placed is selected: it may have been placed after this frame looked at the project.
fn arrived(s: &mut Session, ids: &[Id]) {
    s.renew();
    take_clips(s, ids);
}
/// What was made is selected.
pub fn take_clips(s: &mut Session, ids: &[Id]) {
    let mut links = HashSet::new();
    let mut v = vec![];
    if let Some(q) = s.seq() {
        // a picture stands for its sound too, as after a press (G-03)
        let one = |c: &&ClipRef| !s.toggles.linked || c.link == 0 || links.insert(c.link);
        v.extend(ids.iter().filter_map(|i| q.clip(*i)).filter(one).map(|c| Obj::Clip(c.id)));
    }
    if v.is_empty() {
        return;
    }
    s.choose_clip();
    s.held = v.len() > 1;
    s.sel.lead = v.first().cloned();
    s.sel.anchor = v.first().cloned();
    s.sel.set(v);
    s.sub.clear();
}
fn accepts(o: &ObjDrag) -> bool {
    matches!(o.0.first(), Some(Obj::Media(_) | Obj::File(_) | Obj::Timeline(_) | Obj::Preset(_) | Obj::Lut(_) | Obj::Still(_)))
}
impl Drops {
    pub fn paint(&self, ui: &mut Ui, cx: &Cx, film: &mut Film, w: &mut Waves, b: &mut Batch) {
        let Some(l) = &self.live else { return };
        let g = cx.g;
        let t = ui.theme;
        let mut text = String::new();
        let bad = l.err.is_some();
        match &l.act {
            Act::Place { insert, kind, .. } => {
                let list = l.ghosts();
                let (mut covers, mut lanes) = (0, HashSet::new());
                if !insert && !bad {
                    for (c, k, i, start) in &list {
                        let Some(tk) = usize::try_from(*i).ok().and_then(|i| l.base.list(*k).get(i)) else { continue };
                        let (a, e) = (*start, *start + c.dur);
                        for o in tk.clips[tk.lower_bound(a)..].iter().take_while(|o| o.start < e) {
                            covers += 1;
                            lanes.insert(tk.id);
                            if let Some(ln) = g.lane_of(tk.id) {
                                ui.draw.push_clip(g.part(ln.kind));
                                ui.draw.rect(g.span(ln.r, o.start.max(a), o.end().min(e)), veil(0.75));
                                ui.draw.pop_clip();
                            }
                        }
                    }
                }
                for (c, k, i, start) in &list {
                    let lane = g.lanes.iter().position(|l| l.kind == *k && l.index as i32 == *i);
                    let n = l.base.list(*k).len() as i32;
                    let r = match lane {
                        Some(li) => g.lanes[li].r,
                        None if *i >= n => {
                            let r = ghost::new_lane(g, &l.base, *k, *i);
                            ghost::ghost_lane(ui, g, r, *k, *i);
                            r
                        }
                        None => continue,
                    };
                    let r = g.span(r, *start, *start + c.dur);
                    // drawn at its future place: the clip is in the draft, its media are known
                    ghost::ghost(ui, cx, c, *k, r, lane, bad, film, w, b);
                }
                if *insert && !bad {
                    ghost::insert_mark(ui, g, l.at);
                }
                // what the bands do in words; above and below all tracks nothing is covered
                let l0 = l.base.list(*kind).len() as i32;
                let made = list.iter().filter(|x| x.1 == *kind && x.2 >= l0).map(|x| x.2).max();
                let verb = match made {
                    Some(i) => trf("tl.on_new_track", &[("t", &format!("{}{}", letter(*kind), i + 1))]),
                    None => tr(if *insert { "tl.insert" } else { "tl.overwrite" }).text.to_string(),
                };
                text = format!("{verb}  {}", timecode(&l.base, l.at));
                let total = list.iter().map(|x| x.3 + x.0.dur).max().unwrap_or(l.at) - l.at;
                if total.0 > 0 {
                    text += &format!("  {}", dur_text(&l.base, total));
                }
                if *insert {
                    if let Some(r) = &l.result {
                        // a clip that an insert divides stays where it is: only what moves and what stays is said
                        let m = super::ripple::moves(&l.base, r, &|i| l.made.contains(&i), Some(g)).stayed(&l.out);
                        let m = super::ripple::Moves { cut: 0, cut_tracks: 0, ..m }.text();
                        if !m.is_empty() {
                            text += &format!("  {m}");
                        }
                    }
                } else if covers > 0 {
                    text += &format!("  {}", super::ripple::covers(covers, lanes.len()));
                }
                if !l.note.is_empty() {
                    text += &format!("  {}", l.note);
                }
                if let Some(k) = &l.snap {
                    snap::paint(ui, g, k, Some(l.track));
                }
            }
            Act::Transition { clip, edge, .. } => {
                let shown = l.result.as_ref().unwrap_or(&l.base);
                if let Some((tk, i, _)) = shown.find(*clip) {
                    if let (Some(ln), Some(x)) = (g.lane_of(tk.id), Trans::of(cx.p, tk, i, *edge)) {
                        let r = x.rect(g, ln);
                        ui.draw.push_clip(g.part(ln.kind));
                        ui.draw.rect(r, t.accent_24.alpha(0.6));
                        ui.draw.stroke(r, 0.0, 1.0, if bad { t.err } else { t.accent });
                        ui.draw.pop_clip();
                        text = dur_text(shown, x.dur);
                    }
                }
            }
            Act::Apply { clips, .. } => {
                for ln in &g.lanes {
                    ui.draw.push_clip(g.part(ln.kind));
                    for c in ln.track.clips.iter().filter(|c| clips.contains(&c.id)) {
                        let r = g.span(ln.r, c.start, c.end());
                        ui.draw.rect(Parts::of(r, false).body, t.accent_24.alpha(0.6));
                        ui.draw.stroke(r, R2, 1.0, if bad { t.err } else { t.accent });
                    }
                    ui.draw.pop_clip();
                }
                let on = match clips.as_slice() {
                    [c] => l.base.clip(*c).map(|c| crate::objects::clip_name(c).to_string()).unwrap_or_default(),
                    v => trf("tl.n_clips", &[("n", &v.len().to_string())]),
                };
                text = trf("shots.apply_here", &[("name", &on)]);
            }
            Act::Track { track, .. } => {
                if let Some(ln) = g.lane_of(*track) {
                    ui.drop_mark(ln.head);
                    text = format!("{}{}", letter(ln.kind), ln.index + 1);
                }
            }
            Act::Nothing => {}
        }
        if let Some(e) = &l.err {
            text = e.clone();
        }
        if !text.is_empty() {
            ui.drag_plate(&text, bad);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Files are placed on a thread: what it placed after a frame looked at the project is selected all the same.
    #[test]
    fn what_arrived_after_the_frame_looked_is_selected() {
        let mut s = crate::params::tests::session();
        let mut new = 0;
        s.app
            .engine
            .doc
            .edit("placed", "", |p| {
                let (id, seq) = (p.new_id(), p.active_sequence);
                let t = Arc::make_mut(&mut p.seq_mut(seq)?.video[0]);
                let c = t.clips.last().unwrap();
                let c = Clip { id, kind: c.kind, media: c.media, start: c.end(), dur: c.dur, ..Default::default() };
                t.clips.push(Arc::new(c));
                new = id;
                Ok(())
            })
            .unwrap();
        assert!(s.seq().unwrap().clip(new).is_none(), "the frame has not seen it");
        arrived(&mut s, &[new]);
        assert_eq!(s.sel.to_vec(), [Obj::Clip(new)]);
    }
}
