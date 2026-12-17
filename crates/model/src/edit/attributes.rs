//! Attributes of clips, by groups: pasted from the copied clip, or removed, on many clips; with their keyframes, the keyframes alone, or without.
use super::clipboard::{Payload, apply};
use super::transaction::{all_or_nothing, in_place};
use super::{PasteAttrs, set_remap, set_speed};
use crate::model::*;
use crate::params::{ParamSchema, ParamSet};
use crate::schemas;
use pn_base::*;
use serde_json::Value;
use std::sync::Arc;

/// Keyframes of the groups that are chosen.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum KeyGroups {
    #[default]
    With,
    /// Only what is animated: where it is pasted everything else stays; where it is removed the value stays.
    Only,
    /// Values without keyframes (what they are at the head of the copied clip).
    Without,
}
/// What of a clip is pasted or removed. `attrs.transform` is all of the picture's settings, `groups` are single groups of settings of picture
/// (transform, crop, composite, lens, stabilization) and sound (volume, pitch, fades).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attributes {
    pub attrs: PasteAttrs,
    pub groups: Vec<String>,
    /// Lengths of the fades, with their curves.
    pub fades: bool,
    /// How the recording is read.
    pub input: bool,
    pub keys: KeyGroups,
}
/// Groups of settings that can be chosen one by one.
pub fn attribute_groups(sound: bool) -> Vec<&'static str> {
    let s = if sound { schemas::clip_audio() } else { schemas::clip_video() };
    let mut v: Vec<&'static str> = vec![];
    for d in s.defs.iter().filter(|d| d.group != "fades") {
        if !v.contains(&d.group) {
            v.push(d.group)
        }
    }
    v
}
/// Ids of a schema's parameters that belong to one of the groups.
fn ids(s: &'static ParamSchema, groups: &[String]) -> Vec<&'static str> {
    s.defs.iter().filter(|d| groups.iter().any(|g| g == d.group)).map(|d| d.id).collect()
}
/// The parameters of `from` that are chosen, as they are.
fn part(from: &ParamSet, chosen: &[&str]) -> ParamSet {
    let mut p = from.clone();
    let rest: Vec<String> = from.iter().map(|v| v.id.to_string()).filter(|i| !chosen.contains(&i.as_str())).collect();
    rest.iter().for_each(|i| p.reset(i));
    p
}
/// The parameters that have keyframes.
fn animated(from: &ParamSet) -> ParamSet {
    let mut p = from.clone();
    let still: Vec<String> = from.iter().filter(|v| v.keys.is_none()).map(|v| v.id.to_string()).collect();
    still.iter().for_each(|i| p.reset(i));
    p
}
/// Every set of parameters of a clip with its schema (None: one that is not known here).
fn sets(c: &mut Clip, what: &Attributes, f: &mut dyn FnMut(Option<&'static ParamSchema>, &mut ParamSet)) {
    let a = &what.attrs;
    if a.transform {
        f(Some(schemas::clip_video()), &mut c.video);
    }
    if a.audio {
        f(Some(schemas::clip_audio()), &mut c.audio);
    }
    for (on, list, schema) in [(a.fx, &mut c.fx, schemas::video_fx as fn(&str) -> Option<&'static ParamSchema>), (a.afx, &mut c.afx, schemas::audio_fx)] {
        for x in list.iter_mut().filter(|_| on) {
            f(schema(&x.kind), &mut x.params);
            f(Some(schemas::window()), &mut x.mask_params);
        }
    }
    if a.grade {
        if let Some(g) = &mut c.grade {
            for n in &mut Arc::make_mut(g).nodes {
                let s = n.schema();
                f(Some(s), &mut n.params);
                n.windows.iter_mut().for_each(|w| f(Some(schemas::window()), &mut w.params));
            }
        }
    }
    if a.title_style && c.kind == ClipKind::Title {
        f(Some(schemas::title()), &mut c.gen_params);
    }
}
/// No keyframes: each value is what it is at `t` (time of the clip).
fn still(set: &mut ParamSet, s: Option<&'static ParamSchema>, t: Time) {
    let Some(s) = s else { return };
    let v: Vec<String> = set.iter().filter(|v| v.keys.is_some()).map(|v| v.id.to_string()).collect();
    v.iter().for_each(|i| set.clear_keys(s, i, t));
}
/// Puts attributes of the first copied video (audio) clip onto the given video (audio) clips. Keyframes keep their distance from the head.
pub fn paste_chosen(p: &mut Project, seq: Id, payload: &Value, clips: &[Id], what: &Attributes) -> Result<()> {
    let load = Payload::parse(payload, p)?;
    crate::own_spaces::remember(p, &load.spaces);
    let first = |sound: bool| {
        let c = if sound { load.first(true) } else { load.picture(p, seq, clips) };
        c.map(|mut c| {
            // (the numbers of another project say nothing here: what a file holds does)
            if load.project != p.uuid {
                crate::samples::renamed(&mut c.afx, &mut |_| None, &mut |_| None);
            }
            if what.keys == KeyGroups::Without {
                let t = c.key_origin;
                let all = Attributes { attrs: PasteAttrs { grade: true, transform: true, fx: true, audio: true, afx: true, speed: false, pipeline: false, title_style: true }, ..Default::default() };
                sets(&mut c, &all, &mut |s, set| still(set, s, t));
            }
            c
        })
    };
    let (video, audio) = (first(false), first(true));
    all_or_nothing(p, |p| {
        if what.keys == KeyGroups::Only {
            return paste_keys(p, seq, &video, &audio, clips, what);
        }
        // the whole attributes first (it says when there is nothing to take them from)
        let retime = apply(p, seq, &video, &audio, clips, &what.attrs)?;
        single(p, seq, &video, &audio, clips, what)?;
        for (id, speed, reverse) in retime {
            set_speed(p, seq, id, speed, reverse, false, true, false)?;
        }
        Ok(())
    })
}
/// Single groups of settings, and fades.
fn single(p: &mut Project, seq: Id, video: &Option<Clip>, audio: &Option<Clip>, clips: &[Id], what: &Attributes) -> Result<()> {
    if what.groups.is_empty() && !what.fades && !what.input {
        return Ok(());
    }
    in_place(p, seq, |e| {
        for s in e.select(clips, false)? {
            let sound = s.tr.0 == TrackKind::Audio;
            let Some(from) = (if sound { audio } else { video }) else { continue };
            crate::copies::onto(&from.by_ai, s.id);
            let schema = if sound { schemas::clip_audio() } else { schemas::clip_video() };
            let chosen = ids(schema, &what.groups);
            let mut n = e.c(s.tr, s.i).clone();
            let shift = n.key_origin - from.key_origin;
            let (own, theirs) = if sound { (&mut n.audio, &from.audio) } else { (&mut n.video, &from.video) };
            let mut some = part(theirs, &chosen);
            some.map_key_times(|t| t + shift);
            chosen.iter().for_each(|i| own.reset(i));
            own.merge(&some);
            if what.fades {
                // (as long as they are seen there; whole ones)
                n.set_fade_in(from.fade_in.min(n.dur));
                n.set_fade_out(from.fade_out.min(n.dur - n.fade_in));
                let curves: &[&str] = if sound { &["fade_in_curve", "fade_out_curve"] } else { &["fade_curve"] };
                let (own, theirs) = if sound { (&mut n.audio, &from.audio) } else { (&mut n.video, &from.video) };
                curves.iter().for_each(|i| own.reset(i));
                own.merge(&part(theirs, curves));
            }
            if what.input && !sound && [n.kind, from.kind] == [ClipKind::Media; 2] {
                n.input = from.input.clone();
            }
            if n != *e.c(s.tr, s.i) {
                e.tm(s.tr).clips[s.i] = Arc::new(n);
            }
        }
        Ok(())
    })
}
/// The keyframes alone: each animated parameter of the chosen groups. Effects and nodes are matched by their type and their order.
fn paste_keys(p: &mut Project, seq: Id, video: &Option<Clip>, audio: &Option<Clip>, clips: &[Id], what: &Attributes) -> Result<()> {
    in_place(p, seq, |e| {
        let mut hit = false;
        for s in e.select(clips, false)? {
            let sound = s.tr.0 == TrackKind::Audio;
            let Some(from) = (if sound { audio } else { video }) else { continue };
            hit = true;
            crate::copies::onto(&from.by_ai, s.id);
            let mut n = e.c(s.tr, s.i).clone();
            let shift = n.key_origin - from.key_origin;
            let put = |own: &mut ParamSet, theirs: ParamSet| {
                let mut k = animated(&theirs);
                k.map_key_times(|t| t + shift);
                own.merge(&k);
            };
            let a = &what.attrs;
            if sound {
                let all = a.audio;
                let chosen = ids(schemas::clip_audio(), &what.groups);
                put(&mut n.audio, if all { from.audio.clone() } else { part(&from.audio, &chosen) });
            } else {
                let chosen = ids(schemas::clip_video(), &what.groups);
                put(&mut n.video, if a.transform { from.video.clone() } else { part(&from.video, &chosen) });
            }
            for (on, own, theirs) in [(a.fx, &mut n.fx, &from.fx), (a.afx, &mut n.afx, &from.afx)] {
                if !on {
                    continue;
                }
                let mut used = vec![false; own.len()];
                for x in theirs {
                    let Some(i) = own.iter().enumerate().position(|(i, o)| !used[i] && o.kind == x.kind) else { continue };
                    used[i] = true;
                    put(&mut own[i].params, x.params.clone());
                    put(&mut own[i].mask_params, x.mask_params.clone());
                }
            }
            if let (true, Some(g), Some(h)) = (a.grade, &mut n.grade, &from.grade) {
                let g = Arc::make_mut(g);
                for (o, x) in g.nodes.iter_mut().zip(&h.nodes).filter(|(o, x)| o.kind == x.kind && o.fx == x.fx) {
                    put(&mut o.params, x.params.clone());
                    if x.params.animated(crate::shapes::CURVES) {
                        o.shapes = x.shapes.clone()
                    }
                    for (w, v) in o.windows.iter_mut().zip(&x.windows).filter(|(w, v)| w.kind == v.kind) {
                        put(&mut w.params, v.params.clone());
                        if v.params.animated(crate::shapes::POINTS) {
                            w.shapes = v.shapes.clone()
                        }
                    }
                }
            }
            if a.title_style && from.kind == ClipKind::Title && n.kind == ClipKind::Title {
                put(&mut n.gen_params, from.gen_params.clone());
            }
            if n != *e.c(s.tr, s.i) {
                e.tm(s.tr).clips[s.i] = Arc::new(n);
            }
        }
        ensure!(hit, "the copied clips have no {} to take attributes from", if video.is_some() { "audio" } else { "video" });
        Ok(())
    })
}
/// Takes attributes away: they become what a new clip has. With `KeyGroups::Only` just their keyframes go and each value stays what it is at `t`
/// (a time of the timeline; outside of a clip: at its head).
pub fn remove_attributes(p: &mut Project, seq: Id, clips: &[Id], what: &Attributes, t: Time) -> Result<()> {
    all_or_nothing(p, |p| {
        let mut slow = vec![];
        in_place(p, seq, |e| {
            for s in e.select(clips, false)? {
                let sound = s.tr.0 == TrackKind::Audio;
                let c = e.c(s.tr, s.i).clone();
                let mut n = c.clone();
                let a = &what.attrs;
                let schema = if sound { schemas::clip_audio() } else { schemas::clip_video() };
                let chosen = ids(schema, &what.groups);
                if what.keys == KeyGroups::Only {
                    let at = if t >= c.start && t < c.end() { t - c.start + c.key_origin } else { c.key_origin };
                    sets(&mut n, what, &mut |s, set| still(set, s, at));
                    let own = if sound { &mut n.audio } else { &mut n.video };
                    chosen.iter().filter(|i| own.animated(i)).copied().collect::<Vec<_>>().iter().for_each(|i| own.clear_keys(schema, i, at));
                } else {
                    if sound {
                        if a.audio {
                            (n.audio, n.channel_mode, n.channel_order) = (ParamSet::default(), 0, vec![]);
                        }
                        if a.afx {
                            n.afx = vec![];
                        }
                    } else {
                        if a.transform {
                            n.video = ParamSet::default();
                        }
                        if a.fx {
                            n.fx = vec![];
                        }
                        if (a.grade || a.pipeline) && n.grade.is_some() {
                            let mut g = n.grade.as_ref().map(|g| Grade::clone(g)).unwrap_or_default();
                            if a.grade {
                                // (what covers somebody stays)
                                let own = g;
                                g = Grade { pipeline: own.pipeline.clone(), ..Default::default() };
                                super::keep_covers(&mut g, &own)
                            }
                            if a.pipeline {
                                g.pipeline = Default::default();
                            }
                            n.grade = (g != Grade::default()).then(|| Arc::new(g));
                        }
                        if what.input {
                            n.input = Default::default();
                        }
                        if a.title_style && n.kind == ClipKind::Title {
                            let text = n.gen_params.text("text").to_string();
                            n.gen_params = ParamSet::default();
                            n.gen_params.set_text("text", &text);
                            n.runs = vec![];
                        }
                    }
                    if what.fades {
                        n.set_fade_in(Time::ZERO);
                        n.set_fade_out(Time::ZERO);
                    }
                    let own = if sound { &mut n.audio } else { &mut n.video };
                    chosen.iter().for_each(|i| own.reset(i));
                    if what.fades {
                        let curves: &[&str] = if sound { &["fade_in_curve", "fade_out_curve"] } else { &["fade_curve"] };
                        curves.iter().for_each(|i| own.reset(i));
                    }
                    if a.speed && (n.speed != 1.0 || n.reverse || n.freeze || n.remap.len() > 1) && n.has_source() {
                        slow.push((s.id, n.remap.len() > 1));
                    }
                }
                if n != c {
                    e.tm(s.tr).clips[s.i] = Arc::new(n);
                }
            }
            Ok(())
        })?;
        for (id, ramp) in slow {
            if ramp {
                set_remap(p, seq, id, vec![], false)?;
            }
            // the clip keeps its length where its media is long enough
            let keeps = set_speed(p, seq, id, 1.0, false, false, true, false);
            if keeps.is_err() {
                set_speed(p, seq, id, 1.0, false, false, false, false)?;
            }
        }
        Ok(())
    })
}
