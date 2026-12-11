//! `generator op=flight`: what a drone wrote of its flight, as numbers and a line over the picture.
use super::graphics::Build;
use super::*;
use pn_media::flight::{self, Flight};
use pn_model::edit as ed;
use pn_model::vector::{self, VShape};
use pn_model::{Interp, Keyframe};
use std::sync::Arc;

pub(super) const UNITS: &[&str] = &["metric", "imperial"];
pub(super) const SHOW: &[&str] = &["height", "speed", "distance", "route"];
/// What they are called where nothing is said.
const NAMES: [&str; 3] = ["Height", "Speed", "Distance"];
/// How often the numbers change, a second.
const RATE: f64 = 5.0;
/// Metres: nothing smaller is drawn as a way.
const SMALLEST: f32 = 15.0;
const ACCENT: &str = "#ffc400";

/// A number: what it is in one unit, decimals, the unit.
fn unit(k: usize, imperial: bool) -> (f64, i32, &'static str) {
    match (k, imperial) {
        (1, false) => (3.6, 0, " km/h"),
        (1, true) => (2.236_936, 0, " mph"),
        (0, false) => (1.0, 1, " m"),
        (_, false) => (1.0, 0, " m"),
        (_, true) => (3.280_84, 0, " ft"),
    }
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let chosen: Vec<Id> = match a.get("clips") {
        Some(_) => a.need_clips("clips", app, &seq)?,
        None => seq.video.iter().filter(|t| !t.muted).flat_map(|t| t.clips.iter().map(|c| c.id)).collect(),
    };
    super::comp::pictures(&seq, &chosen)?;
    let show = a.strings("show");
    if let Some(x) = show.iter().find(|x| !SHOW.contains(&x.as_str())) {
        bail!("show: '{x}' is none of {}", SHOW.join(", "))
    }
    let shows = |x: &str| show.is_empty() || show.iter().any(|s| s == x);
    let words = a.strings("words");
    ensure!(matches!(words.len(), 0 | 3), "words are three: what height, speed and distance are called");
    let imperial = a.str("units") == Some("imperial");
    let mut known: std::collections::HashMap<Id, Option<Arc<Flight>>> = Default::default();
    let (mut shots, mut left): (Vec<(ClipRef, Arc<Flight>)>, Vec<Value>) = (vec![], vec![]);
    for id in chosen {
        let Some(x) = seq.clip(id).filter(|x| x.kind == ClipKind::Media) else { continue };
        let Some(m) = p.media.get(&x.media) else { continue };
        match known.entry(x.media).or_insert_with(|| flight::of(std::path::Path::new(&m.path)).map(Arc::new)) {
            Some(f) => shots.push((x.clone(), f.clone())),
            None => left.push(json!({"clip": cid(id), "why": "has no flight data beside its file"})),
        }
    }
    ensure!(!shots.is_empty(), "none of these clips has flight data: a drone writes it in a .SRT file beside the recording, when Video Subtitles are on in its app");
    let (made, info) = app.mutate(a, "Flight data", |p| {
        let mut made = vec![];
        for (x, f) in &shots {
            let seen = |k: usize| shows(SHOW[k]) && [!f.height.is_empty(), !f.speed.is_empty(), !f.way.is_empty()][k];
            let numbers: Vec<usize> = (0..3).filter(|k| seen(*k)).collect();
            let (comp, way) = built(p, &seq, x, f, &numbers, &words, imperial, shows("route"))?;
            if numbers.is_empty() && !way {
                left.push(json!({"clip": cid(x.id), "why": "does not say this of its flight"}));
                continue;
            }
            let spec = ed::SourceSpec { kind: ClipKind::Comp, comp, src_in: Some(Time::ZERO), src_out: Some(x.dur), name: Some("Flight data".into()), ..Default::default() };
            let r = ed::place(p, seq.id, &spec, ed::PlaceMode::PlaceOnTop, x.start, None, None, None)?;
            let id = *r.video.first().context("nothing was placed")?;
            let shown: Vec<&str> = numbers.iter().map(|k| SHOW[*k]).chain(way.then_some("route")).collect();
            made.push(json!({"clip": cid(id), "of": cid(x.id), "comp": format!("comp:{comp}"), "params": format!("generator:{id}"), "shows": shown}))
        }
        ensure!(!made.is_empty(), "these clips do not say this of their flight");
        Ok(made)
    })?;
    let mut o = json!({"made": made});
    if !left.is_empty() {
        o["left"] = json!(left)
    }
    Ok(with(info, o).into())
}
/// The composition of one clip; whether the way is in it.
#[allow(clippy::too_many_arguments)]
fn built(p: &mut Project, seq: &Sequence, x: &Clip, f: &Flight, numbers: &[usize], words: &[String], imperial: bool, route: bool) -> Result<(Id, bool)> {
    // when, in the recording, what is seen then was taken
    let n = (x.dur.secs() * RATE).ceil().max(1.0) as usize;
    let when: Vec<(f64, f64)> = (0..n).map(|i| i as f64 / RATE).map(|t| (t, p.shown(x, TrackKind::Video, x.start + Time::from_secs(t)).t.secs())).collect();
    let id = ed::new_comp(p, "Flight data");
    ed::mutate_comp(p, id, |_, c| {
        c.nodes.clear();
        c.output = 0;
        Ok(())
    })?;
    let (w, h) = (seq.width.max(1) as f64, seq.height.max(1) as f64);
    // (sizes are pixels of a picture whose shorter side has 1080)
    let px = |v: f64| v * w.min(h) / 1080.0;
    let upright = h > w;
    let bottom = if upright { 0.8 } else { 0.935 };
    let b = &mut Build::new(p, id);
    let mut parts: Vec<Id> = vec![];
    if !numbers.is_empty() {
        let c = b.node("control", "Flight", json!({}))?;
        let mut first = 0;
        for (i, k) in numbers.iter().enumerate() {
            let (times, decimals, name) = unit(*k, imperial);
            let v = [&f.height, &f.speed, &f.way][*k];
            let from = if *k == 2 { Flight::value(v, when[0].1).unwrap_or(0.0) } else { 0.0 };
            let round = 10f64.powi(decimals);
            let param = ["a", "b", "c"][*k];
            // the number stays until it is another one
            let mut keys: Vec<Keyframe> = vec![];
            for (t, at) in &when {
                let y = (((Flight::value(v, *at).unwrap_or(0.0) - from) as f64 * times * round).round() / round) as f32;
                // (backwards nothing is flown)
                let y = if *k == 2 { y.abs() } else { y };
                if keys.last().is_none_or(|l| l.v[0] != y) {
                    keys.push(Keyframe { interp: Interp::Hold, ..Keyframe::new(Time::from_secs(*t), y) })
                }
            }
            if keys.len() > 1 { b.change(c, |p, s| p.set_keys(s, param, keys))? } else { b.change(c, |p, s| p.set_f(s, param, keys[0].v[0]))? }
            let at = (if upright { 0.06 } else { 0.045 }) + i as f64 * px(if upright { 300.0 } else { 290.0 }) / w;
            let common = json!({"align": "left", "valign": "bottom", "shadow": true, "shadow_blur": 14.0, "max_width": 1.0});
            let t = b.node("text", NAMES[*k], with(common.clone(), json!({"size": 56.0, "weight": 700, "features": "tnum", "position": [at, bottom]})))?;
            b.link(t, "text", format!("text(@comp/{c}.{param}, {decimals}, 0) & \"{name}\""))?;
            let said = words.get(*k).map(String::as_str).filter(|x| !x.trim().is_empty()).unwrap_or(NAMES[*k]);
            let l = b.node("text", "Name", with(common, json!({"size": 25.0, "weight": 500, "text": said, "position": [at, bottom - px(68.0) / h]})))?;
            if first == 0 { first = t } else { b.link(t, "color", format!("@comp/{first}.color"))? }
            b.link(l, "color", format!("@comp/{first}.color"))?;
            parts.extend([t, l])
        }
        let published: Vec<(&str, &str)> = numbers.iter().map(|k| (["a", "b", "c"][*k], NAMES[*k])).collect();
        b.publish(c, &published)?;
        b.publish(first, &[("color", "Text Colour")])?
    }
    let line = if route { way(&when, f) } else { None };
    if let Some((points, keys)) = &line {
        // a square at the right, as high as a quarter of the picture; over the numbers where there is no place beside them
        let side = 0.25 * w.min(h);
        let (right, low) = (w * 0.955, if w < h * 1.3 && !numbers.is_empty() { h * bottom - px(140.0) } else { h * bottom });
        let ext = points.iter().fold([f32::MAX, f32::MIN, f32::MAX, f32::MIN], |e, q| [e[0].min(q[0]), e[1].max(q[0]), e[2].min(q[1]), e[3].max(q[1])]);
        let k = side / (ext[1] - ext[0]).max(ext[3] - ext[2]) as f64;
        // (north is up)
        let pts: Vec<[f32; 2]> = points.iter().map(|q| [((right - (ext[1] - q[0]) as f64 * k) / w) as f32, ((low - (q[1] - ext[2]) as f64 * k) / h) as f32]).collect();
        let shape = |b: &mut Build, name: &str, v: Value| -> Result<Id> {
            let n = b.node("shape", name, with(json!({"type": "path", "fill": false, "stroke": true, "cap": "round", "join": "round", "stroke_color": "#ffffff"}), v))?;
            let s = VShape { open: true, ..VShape::new(b.p.new_id(), vector::smoothed(&pts, true)) };
            ed::mutate_comp(b.p, b.id, |_, c| {
                c.find_mut(n).context("node")?.shapes = vec![Arc::new(s)];
                Ok(())
            })?;
            Ok(n)
        };
        let all = shape(b, "Route", json!({"stroke_width": 5.0, "stroke_opacity": 40}))?;
        let flown = shape(b, "Flown", json!({"stroke_width": 5.0}))?;
        let here = shape(b, "Drone", json!({"stroke_width": 20.0, "stroke_color": ACCENT}))?;
        let keys: Vec<Keyframe> = keys.iter().map(|(t, v)| Keyframe { interp: Interp::Linear, ..Keyframe::new(Time::from_secs(*t), *v) }).collect();
        b.change(flown, |p, s| p.set_keys(s, "trim_end", keys))?;
        b.link(here, "trim_end", format!("max(@comp/{flown}.trim_end, 0.05)"))?;
        b.link(here, "trim_start", format!("max(@comp/{flown}.trim_end, 0.05) - 0.05"))?;
        b.publish(here, &[("stroke_color", "Colour")])?;
        parts.extend([all, flown, here])
    }
    let mut parts = parts.into_iter();
    if let Some(mut under) = parts.next() {
        for over in parts {
            let m = b.node("merge", "", json!({}))?;
            b.wire(under, m, "bg")?;
            b.wire(over, m, "fg")?;
            under = m
        }
        b.wire(under, 0, "")?
    }
    Ok((id, line.is_some()))
}
/// Points of what was flown, metres east and north, and how much of it there is when, per cent. None: it stood in the air.
#[allow(clippy::type_complexity)]
fn way(when: &[(f64, f64)], f: &Flight) -> Option<(Vec<[f32; 2]>, Vec<(f64, f32)>)> {
    let every = when.len().div_ceil(160).max(1);
    let all: Vec<(f64, [f32; 2])> = when.iter().enumerate().filter(|(i, _)| i % every == 0 || *i + 1 == when.len()).filter_map(|(_, (t, at))| Some((*t, Flight::at(&f.place, *at)?))).collect();
    let far = |k: usize| all.iter().fold((f32::MAX, f32::MIN), |e, q| (e.0.min(q.1[k]), e.1.max(q.1[k])));
    let (x, y) = (far(0), far(1));
    let size = (x.1 - x.0).max(y.1 - y.0);
    if all.len() < 3 || size < SMALLEST {
        return None;
    }
    let (mut points, mut keys, mut long): (Vec<[f32; 2]>, Vec<(f64, f32)>, f32) = (vec![all[0].1], vec![], 0.0);
    for (t, q) in &all {
        let l = points[points.len() - 1];
        let d = (q[0] - l[0]).hypot(q[1] - l[1]);
        // (what is as good as the same place is one)
        if d > size * 0.01 {
            points.push(*q);
            long += d
        }
        keys.push((*t, long))
    }
    if points.len() < 2 {
        return None;
    }
    keys.iter_mut().for_each(|k| k.1 = k.1 / long * 100.0);
    Some((points, keys))
}
