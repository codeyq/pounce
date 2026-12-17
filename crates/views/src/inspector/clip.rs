//! Sections of clips: picture, speed, effects, sound, transitions, nodes, notes and what is known about the media (ED4).
use super::fx;
use super::grid::{Grid, Head, Tab, pinned};
use super::{nodes, title};
use crate::objects::{Edge, Obj};
use crate::params::{Params, Table};
use crate::session::Session;
use pn_base::{Id as ObjId, Time};
use pn_commands::tools::objects as own;
use pn_commands::tools::params::Target;
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("clip.speed_ramp", "Speed ramp", "变速曲线"),
    ("clip.ramp_points", "{n} speed points", "{n} 个变速点"),
    ("clip.stretch", "Stretch {n}", "第 {n} 段"),
    ("clip.stretch_still", "The picture stands still here", "此段画面静止"),
    ("clip.duration", "Duration", "时长"),
    ("clip.source_range", "Source range", "源范围"),
    ("clip.ramped", "The speed follows its ramp", "速度由变速曲线决定"),
    ("clip.head", "Head", "片段头"),
    ("clip.tail", "Tail", "片段尾"),
    ("clip.analysed", "Analysed", "已分析"),
    ("clip.not_analysed", "Not analysed", "未分析"),
    ("clip.missing", "Missing", "缺失"),
    ("clip.linked_sound", "Linked clip {name}", "链接的片段 {name}"),
    ("clip.open_media", "Media item", "媒体项"),
    ("clip.colour", "Camera colour", "摄影机色彩"),
];

/// How the pictures of these clips are read; alpha where all of them have it.
pub(crate) fn input(s: &Session, video: &[Obj], keep: impl Fn(&ParamDef) -> bool) -> Option<Params> {
    let alpha = video.iter().filter_map(|o| s.clip_of(o)).all(|c| own::get(&s.f.p, None, &Target::Media(c.media), "alpha").is_some());
    if video.is_empty() { None } else { Params::own(s, video, |d| keep(d) && (d.group == "raw" || d.group == "input" && (d.id != "alpha" || alpha))) }
}
fn clips<'a>(s: &'a Session, objs: &'a [Obj]) -> impl Iterator<Item = &'a ClipRef> {
    objs.iter().filter_map(|o| if let Obj::Clip(i) = o { s.clip_ref(*i) } else { None })
}
fn on_audio(s: &Session, i: ObjId) -> bool {
    s.track_of(i).is_some_and(|f| f.0.kind == TrackKind::Audio)
}
/// The picture and the sound of a target.
#[derive(Default)]
pub struct Parts {
    pub video: Vec<Obj>,
    /// The clips that carry its sound: itself on an audio track, else what is linked to it.
    pub audio: Vec<Obj>,
}
/// The parts of the last large target, kept while neither it nor the timeline changes: several panels ask in every frame.
#[derive(Default)]
pub struct Kept(Option<(SequenceRef, Vec<Obj>, std::rc::Rc<Parts>)>);
pub fn parts(s: &Session, objs: &[Obj]) -> std::rc::Rc<Parts> {
    let Some(q) = s.seq() else { return Default::default() };
    let large = objs.len() > 8;
    if large {
        if let Some((_, _, p)) = s.parts.borrow().0.as_ref().filter(|k| std::sync::Arc::ptr_eq(&k.0, q) && k.1 == objs) {
            return p.clone();
        }
    }
    let picked = s.picked();
    let p = if large && picked.is(objs) {
        let video = picked.video().map(|c| Obj::Clip(c.id)).collect();
        std::rc::Rc::new(Parts { video, audio: sound_of(s, &picked) })
    } else {
        let video = objs.iter().filter(|o| matches!(o, Obj::Clip(i) if s.is_video(*i))).cloned().collect();
        std::rc::Rc::new(Parts { video, audio: audio_clips(s, objs) })
    };
    if large {
        s.parts.borrow_mut().0 = Some((q.clone(), objs.to_vec(), p.clone()));
    }
    p
}
/// `audio_clips` of what is selected.
fn sound_of(s: &Session, p: &crate::session::Picked) -> Vec<Obj> {
    let mut seen = std::collections::HashSet::<ObjId, crate::session::IdBuild>::default();
    let mut v = vec![];
    for (k, c) in &p.clips {
        match k {
            TrackKind::Audio => v.extend(seen.insert(c.id).then_some(Obj::Clip(c.id))),
            _ if c.link != 0 => s.each_sound(c.link, |i| v.extend(seen.insert(i).then_some(Obj::Clip(i)))),
            _ => {}
        }
    }
    v
}
pub fn audio_clips(s: &Session, objs: &[Obj]) -> Vec<Obj> {
    let (mut v, mut seen) = (vec![], std::collections::HashSet::new());
    let mut add = |i: ObjId| {
        if seen.insert(i) {
            v.push(Obj::Clip(i));
        }
    };
    for c in clips(s, objs) {
        if on_audio(s, c.id) {
            add(c.id);
        } else if c.link != 0 {
            s.each_sound(c.link, &mut add);
        }
    }
    v
}
pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let parts = parts(s, objs);
    let (video, audio) = (&parts.video, &parts.audio);
    let only_audio = video.is_empty() && objs.iter().all(|o| matches!(o, Obj::Clip(i) if on_audio(s, *i)));
    let mut own = Params::own(s, objs, |_| true);
    let mut pic = Params::table(s, video, Table::Main, |_| true);
    let mut text = Params::table(s, objs, Table::Content, |_| true);
    let mut snd = Params::table(s, audio, Table::Audio, |_| true);
    // the sound of a linked clip is another object with its own fades
    let mut sound = if only_audio { None } else { Params::own(s, audio, |d| matches!(d.group, "volume" | "fades")) };
    let mut input = input(s, video, |_| true);
    let targets = s.target_nodes();
    let mut node = if crate::params::pins::all(ui).iter().any(|p| p.0 == "node") { Params::of(s, &targets, false, |_| true) } else { None };
    for p in [&mut own, &mut pic, &mut text, &mut snd, &mut sound, &mut node, &mut input].into_iter().flatten() {
        p.with_ui(ui);
    }
    let mut sets: Vec<&mut Params> = [&mut pic, &mut text, &mut own, &mut snd, &mut sound, &mut node].into_iter().flatten().collect();
    pinned(g, ui, s, &mut sets);
    drop(sets);
    if text.is_none() && pic.is_none() && snd.is_none() && own.is_none() {
        let r = ui.alloc_fill(160.0);
        g.shown += 1;
        EmptyState { icon: "sliders", text: tr("inspector.no_common").text, hint: "", cmds: &[] }.show(ui, r);
        return;
    }
    super::multicam::clip(g, ui, s, objs);
    if g.on(Tab::Video) {
        if let Some(p) = &mut text {
            title::show(g, ui, s, p, objs);
        }
        super::zones::show(g, ui, s, objs);
        super::slots::show(g, ui, s, objs);
        if let Some(p) = &mut own {
            if p.index("generator").is_some() {
                g.plain_group(ui, s, p, "generator", Head::new("clip/generator"));
                if let Some(k) = objs.first().and_then(|o| s.clip_of(o)).map(|c| c.generator.clone()) {
                    g.undrawn(ui, &k);
                    let same = |o: &&Obj| s.clip_of(o).is_some_and(|c| c.generator == k);
                    let of: Vec<String> = objs.iter().filter(same).filter_map(|o| Some(format!("generator:{}", s.clip_of(o)?.id))).collect();
                    fx::presses(g, ui, s, (&k, pn_model::plug::Kind::Generator), &of, schemas::generator(&k).map_or(&k, |s| s.en))
                }
            }
        }
        if let Some(p) = &mut pic {
            g.plain_group(ui, s, p, "transform", Head::new("clip/transform"));
            g.group(ui, s, p, "composite", Head::new("clip/composite"), &["fade_curve"], |_, _, _, _| {});
            g.plain_group(ui, s, p, "crop", Head::new("clip/crop").closed());
            g.plain_group(ui, s, p, "input_sizing", Head::new("clip/input_sizing").closed());
        }
    }
    if (g.on(Tab::Video) || g.on(Tab::Audio) && only_audio) && own.is_some() {
        if let Some(p) = &mut own {
            speed(g, ui, s, p, objs);
        }
    }
    if g.on(Tab::Video) {
        if !video.is_empty() {
            fx::video(g, ui, s, video);
            colour(g, ui, s, video);
            crate::trims::section(g, ui, s, video);
            if let Some(p) = &mut input {
                g.plain_group(ui, s, p, "input", Head::new("clip/input").closed());
                // (of camera RAW alone)
                g.plain_group(ui, s, p, "raw", Head::new("clip/raw").closed());
            }
        }
        if !only_audio {
            if let Some(p) = &mut own {
                // the curve of the picture's fades belongs to its picture
                let curve = pic.as_mut();
                g.group(ui, s, p, "fades", Head::new("clip/fades").closed(), &[], |g, ui, s, _| {
                    if let Some(p) = curve {
                        if let Some(i) = p.index("fade_curve").filter(|i| g.rows(p, "composite", &[]).contains(i)) {
                            g.shown += 1;
                            g.row(ui, s, p, i, None);
                        }
                    }
                });
            }
        }
        if let Some(p) = &mut pic {
            stabilisation(g, ui, s, p, own.as_mut(), video);
            // (the second term of the lens below the first)
            let mut lens = g.rows(p, "lens", &[]);
            if let (Some(a), Some(b)) = (lens.iter().position(|i| p.def(*i).id == "distort"), lens.iter().position(|i| p.def(*i).id == "distort_edge")) {
                let e = lens.remove(b);
                lens.insert(a + usize::from(a < b), e)
            }
            g.listed(ui, s, p, &["lens"], lens, Head::new("clip/lens").closed(), |_, _, _, _| {});
            g.plain_group(ui, s, p, "upscale", Head::new("clip/upscale").closed());
            // of pictures that show everything around, of both eyes, with depth: where there are such (`applies`)
            for (group, section) in [("sphere", "clip/sphere"), ("eyes", "clip/eyes"), ("cinematic", "clip/cinematic")] {
                if p.groups().contains(&group) {
                    g.plain_group(ui, s, p, group, Head::new(section));
                }
            }
        }
    }
    if g.on(Tab::Audio) {
        let own = if only_audio { own.as_mut() } else { sound.as_mut() };
        sound_sections(g, ui, s, snd.as_mut(), own, audio, only_audio);
    }
    if g.on(Tab::Video) && !video.is_empty() {
        super::formulas::show(g, ui, s);
    }
    if g.on(Tab::Video) || g.on(Tab::Audio) && only_audio {
        transitions(g, ui, s, objs);
    }
    if g.on(Tab::Nodes) && !video.is_empty() {
        crate::comp::inspector(g, ui, s);
        nodes::show(g, ui, s, video);
    }
    if g.on(Tab::Metadata) {
        if let Some(p) = &mut own {
            g.plain_group(ui, s, p, "general", Head::new("clip/general").closed());
            g.plain_group(ui, s, p, "notes", Head::new("clip/notes").closed());
        }
        media(g, ui, s, objs);
    }
    for p in [own, pic, text, snd, sound, node, input].into_iter().flatten() {
        p.apply(ui, s);
    }
}
/// A keyframe of anything: of the clip, of what it is made of, of an effect or of its grade.
fn has_keys(c: &pn_model::Clip) -> bool {
    let of = |e: &pn_model::Effect| e.params.any_animated();
    c.video.any_animated()
        || c.audio.any_animated()
        || c.gen_params.any_animated()
        || c.fx.iter().chain(&c.afx).any(of)
        || c.grade.iter().any(|g| g.nodes.iter().any(|n| n.params.any_animated() || n.windows.iter().any(|w| w.params.any_animated())))
}
/// Speed, direction, interpolation; the ramp is edited as a lane of the keyframe editor.
fn speed(g: &mut Grid, ui: &mut Ui, s: &mut Session, p: &mut Params, objs: &[Obj]) {
    let lead = clips(s, &objs[..1]).next().cloned();
    let ramp = lead.as_ref().map_or(0, |c| c.remap.len());
    let skip = without(s, objs);
    g.group(ui, s, p, "retime", Head::new("clip/speed"), &skip, |g, ui, s, _| {
        let Some(c) = lead else { return };
        super::length::row(g, ui, s, objs);
        if objs.len() == 1 {
            if c.kind == ClipKind::Media {
                let (a, b) = c.source_range();
                g.fact(ui, "range", tr("clip.source_range").text, &format!("{} – {}", source_tc(s, &c, a), source_tc(s, &c, b)));
            }
        }
        if ramp > 1 {
            g.hint(ui, tr("clip.ramped").text, ui.theme.text_3);
        }
        if g.plain(tr("clip.speed_ramp").text) {
            g.shown += 1;
            let mut r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
            let b = Button::new(tr("clip.speed_ramp")).icon("rate_stretch").at(r.cut_l(116.0)).show(ui);
            if ramp > 0 {
                r.cut_l(8.0);
                let t = ui.theme;
                ui.draw.text_elided(r, &trf("clip.ramp_points", &[("n", &ramp.to_string())]), T11, t.text_3, Align::Left, Elide::End);
            }
            if b.clicked {
                crate::keyframes::open_ramp(ui, s, c.id);
            }
        }
        if ramp > 1 && objs.len() == 1 {
            stretches(g, ui, s, &c);
        }
    });
}
/// What of the speed of these clips is not shown: it would be of no use to them.
pub(crate) fn without(s: &Session, objs: &[Obj]) -> Vec<&'static str> {
    // sound has no frames to interpolate
    let sound = objs.iter().all(|o| matches!(o, Obj::Clip(i) if on_audio(s, *i)));
    // how motion is estimated is of optical flow
    let flows = clips(s, objs).any(|c| matches!(c.retime, pn_model::RetimeMode::OpticalFlow | pn_model::RetimeMode::Ml));
    let mut skip: Vec<&'static str> = match (sound, flows) {
        (true, _) => vec!["retime", "flow_range", "flow_quality", "freeze"],
        (_, false) => vec!["flow_range", "flow_quality"],
        _ => vec![],
    };
    // what keyframes go with is asked where there are any (or where it was said)
    if !clips(s, objs).any(|c| has_keys(&c) || c.keys_go != Default::default()) {
        skip.push("keys_go")
    }
    skip
}
/// The speed of each stretch of a ramp in percent: typed, pulled, put back to 100 %; what follows moves (`speed op=stretch`).
fn stretches(g: &mut Grid, ui: &mut Ui, s: &mut Session, c: &Clip) {
    if !g.plain(tr("clip.speed_ramp").text) {
        return;
    }
    let (from, to) = (c.key_origin, c.key_origin + c.dur);
    let on = |t: Time| c.start + (t - c.key_origin);
    let rate = s.rate();
    let tc = |t: Time| rate.timecode(rate.to_frame_round(t), false);
    let list: Vec<(usize, Time, Time, f64)> = c
        .remap
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0].t < to && w[1].t > from && w[1].t > w[0].t)
        .map(|(i, w)| (i, w[0].t, w[1].t, (w[1].src - w[0].src).0 as f64 / (w[1].t - w[0].t).0 as f64))
        .take(24)
        .collect();
    for (n, (i, a, b, speed)) in list.into_iter().enumerate() {
        g.shown += 1;
        let name = trf("clip.stretch", &[("n", &(n + 1).to_string())]);
        let id = format!("stretch{i}");
        let addr = format!("clip:{}.{id}", c.id);
        let still = tr("clip.stretch_still").text;
        let reason = g.reason.clone().or_else(|| (speed == 0.0).then(|| still.to_string()));
        let help = format!("{} – {}", tc(on(a.max(from)) - c.start), tc(on(b.min(to)) - c.start));
        let d = ParamDesc { name: &name, unit: "%", decimals: Some(1), min: 1.0, max: 10_000.0, smin: 1.0, smax: 400.0, help: &help, ..ParamDesc::float(&id, "").def(100.0) };
        // (backwards it is as fast: a stretch keeps its direction)
        let v = ParamVal { addr: &addr, reason: reason.as_deref(), ..ParamVal::scalar((speed.abs() * 100.0) as f32) };
        let label = format!("{name} · {}", crate::objects::clip_name(c));
        // its beginning does not move when it is made faster or slower
        let at = on(a.max(from)).secs();
        let args = |x: f32| json!({"op": "stretch", "clip": format!("clip:{}", c.id), "at": at, "percent": (x as f64 * 10.0).round() / 10.0});
        for act in ui.param_row(&d, &v) {
            match act {
                ParamAct::Set { v, phase, .. } => s.set(ui, phase, &label, "speed", args(v[0])),
                ParamAct::Reset => {
                    let mut a = args(100.0);
                    a["label"] = json!(label);
                    s.run(ui, "speed", a);
                }
                _ => {}
            }
        }
    }
}
fn source_tc(s: &Session, c: &Clip, t: Time) -> String {
    match s.f.p.media.get(&c.media) {
        Some(m) => {
            // (counted at the rate of its timecode: that of sound is not that of the timeline)
            let r = m.tc_rate().unwrap_or(s.rate());
            r.timecode(r.to_frame(t) + m.info.start_tc.unwrap_or(0), m.info.drop_frame)
        }
        None => s.rate().timecode(s.rate().to_frame(t), false),
    }
}
/// Stabilisation: what is corrected and how, the measuring of the camera, and what is missing.
fn stabilisation(g: &mut Grid, ui: &mut Ui, s: &mut Session, p: &mut Params, own: Option<&mut Params>, video: &[Obj]) {
    use crate::verbs::vision;
    let v: Vec<ClipRef> = clips(s, video).filter(|c| c.kind == ClipKind::Media).cloned().collect();
    let state: Vec<Option<bool>> = v.iter().map(|c| vision::steady(s, c)).collect();
    let missing = state.contains(&Some(false));
    let task = v.iter().find_map(|c| vision::measuring(ui, c.id));
    let on = !state.is_empty() && state.iter().all(Option::is_some);
    let note = if missing { tr("clip.missing") } else if on { tr("clip.analysed") } else { tr("clip.not_analysed") };
    let head = Head { note: note.text, ..Head::new("clip/stabilization").closed() };
    let title = crate::params::group_name("stabilization");
    g.group(ui, s, p, "stabilization", head, &[], |g, ui, s, _| {
        if let Some(p) = own.filter(|_| on) {
            for i in g.rows(p, "stabilization", &[]) {
                g.shown += 1;
                g.row(ui, s, p, i, None);
            }
        } else if task.is_some() && g.plain(title) {
            // the place of what the measurement makes adjustable
            let n = pn_commands::tools::objects::clip().defs.iter().filter(|d| d.group == "stabilization").count();
            ui.space(n as f32 * dim::ROW);
        }
        // whether the measurement is on this Mac is known a little later: the line is there all the same
        if state.iter().any(Option::is_some) {
            let (text, ink) = if missing { (tr("vision.missing_motion"), ui.theme.warn) } else { (tr("clip.analysed"), ui.theme.text_3) };
            g.hint(ui, text.text, ink);
        }
        match &task {
            Some(t) => {
                let r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
                vision::progress(ui, t, r);
            }
            None => g.buttons(ui, &["clip.stabilize", "clip.stabilizeRecorded", "clip.stabilizeFilm", "clip.unstabilize"]),
        }
    });
}
fn sound_sections(g: &mut Grid, ui: &mut Ui, s: &mut Session, snd: Option<&mut Params>, own: Option<&mut Params>, audio: &[Obj], only: bool) {
    let Some(Obj::Clip(lead)) = audio.first().cloned() else { return };
    let name = s.seq().and_then(|q| q.find(lead)).map(|(t, _, c)| trf("clip.linked_sound", &[("name", &format!("{} {}", s.seq().map(|q| q.track_label(t.id)).unwrap_or_default(), crate::objects::clip_name(c)))])).unwrap_or_default();
    let note = if only { "" } else { name.as_str() };
    let clips: Vec<ClipRef> = audio.iter().filter_map(|o| if let Obj::Clip(i) = o { s.clip_ref(*i).cloned() } else { None }).filter(|c| crate::audio::section::audible(&s.f.p, c)).collect();
    let (mut snd, mut own) = (snd, own);
    if let Some(p) = snd.as_deref_mut() {
        let addrs: Vec<String> = clips.iter().map(|c| format!("clip:{}", c.id)).collect();
        let mut rows = g.rows(p, "volume", &[]);
        rows.extend(g.rows(p, "pitch", &[]));
        let channels = own.as_deref_mut();
        g.listed(ui, s, p, &["volume", "pitch"], rows, Head { note, ..Head::new("clip/volume") }, |g, ui, s, _| {
            if let Some(p) = channels {
                for i in g.rows(p, "volume", &[]) {
                    g.shown += 1;
                    g.row(ui, s, p, i, None);
                }
            }
            if !clips.is_empty() && g.find.is_empty() && !g.modified {
                crate::audio::section::loudness(ui, s, &clips, &addrs);
                crate::audio::section::repair(ui, s, &clips, &addrs);
            }
        });
    }
    // a recording of a sound field: how it is turned; any other sound: where it is in one
    if let Some(p) = snd.as_deref_mut().filter(|p| !clips.is_empty() && p.groups().contains(&"field")) {
        let used = clips.iter().any(|c| pn_audio::recorded_field(&s.f.p, c) || pn_audio::put_into_field(&s.f.p, c));
        g.plain_group(ui, s, p, "field", Head { closed: !used, ..Head::new("clip/field") });
    }
    if let Some(p) = own {
        let curves = snd;
        g.group(ui, s, p, "fades", Head { title: tr("inspector.sound_fades").text, ..Head::new("clip/sound_fades").closed() }, &[], |g, ui, s, _| {
            if let Some(p) = curves {
                for i in g.rows(p, "fades", &[]) {
                    g.shown += 1;
                    g.row(ui, s, p, i, None);
                }
            }
        });
    }
    fx::audio(g, ui, s, audio);
}
/// Transitions at both ends.
fn transitions(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    for e in [Edge::Head, Edge::Tail] {
        let v: Vec<Obj> = clips(s, objs).filter(|c| if e == Edge::Head { c.head.is_some() } else { c.tail.is_some() }).map(|c| Obj::Transition(c.id, e)).collect();
        if !v.is_empty() {
            super::transition::show(g, ui, s, &v, true);
        }
    }
}
/// How the camera's values reach the screen: the settings of the media and of its camera.
fn colour(g: &mut Grid, ui: &mut Ui, s: &mut Session, video: &[Obj]) {
    use crate::browser::colour;
    let mut ids: Vec<ObjId> = vec![];
    for c in clips(s, video).filter(|c| c.media != 0) {
        if !ids.contains(&c.media) {
            ids.push(c.media);
        }
    }
    let sub = colour::Subject::Items(ids);
    let title = tr("clip.colour").text;
    if !g.plain(title) && !g.plain(tr("colour.input").text) || colour::Model::of(&s.f.p, &sub).is_none() {
        return;
    }
    let space = match &sub {
        colour::Subject::Items(v) => v.first().and_then(|i| s.f.p.media.get(i)).map(|m| pn_engine::looks::short_space(m.color_space())).unwrap_or_default(),
        _ => String::new(),
    };
    let o = g.head(ui, &Head { key: "clip/colour", title, note: &space, closed: true, ..Default::default() }, false);
    g.shown += 1;
    if o.open {
        let lib = s.app.engine.looks.library(&s.f.p);
        let w = (ui.avail().w - 2.0 * dim::PAD).max(120.0);
        let h = colour::height(s, &sub, lib.as_deref(), w);
        let r = ui.alloc_fill(h + 6.0).inset2(dim::PAD, 0.0);
        ui.scope("colour", |ui| colour::panel(ui, s, r, &sub));
    }
}
/// What is known about the media of a clip.
fn media(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let ids: Vec<ObjId> = clips(s, objs).map(|c| c.media).filter(|m| *m != 0).collect();
    let Some(m) = ids.first().and_then(|i| s.f.p.media.get(i)).cloned() else { return };
    if ids.iter().any(|i| *i != m.id) {
        return;
    }
    super::item::facts(g, ui, &m, true);
    if g.plain(tr("clip.open_media").text) {
        g.shown += 1;
        let r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
        let b = Button::new(tr("clip.open_media")).icon("match_frame").at(r.left_strip(116.0)).show(ui);
        if b.clicked {
            s.click(Obj::Media(m.id), None);
            ui.relayout();
        }
    }
}
