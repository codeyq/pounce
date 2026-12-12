//! `generator op=chapters`: a bar along an edge of the picture that says how far the film is, and in which chapter.
use super::graphics::Build;
use super::*;
use pn_model::edit as ed;
use pn_model::{Interp, Keyframe};

pub(super) const EDGES: &[&str] = &["bottom", "top"];
/// What the clip is called: a timeline has one.
const NAME: &str = "Chapter bar";
/// Pixels of a picture whose shorter side has 1080: a bar with names, one without, and the letters.
const HIGH: f64 = 46.0;
const THIN: f64 = 12.0;
const LETTERS: f64 = 23.0;
const ACCENT: &str = "#ffc400";
/// More names than this are not read.
const MOST: usize = 24;

/// A name that is not longer than its place, in widths of a letter.
fn fitted(name: &str, wide: f64) -> String {
    let width = |c: char| if (c as u32) < 0x2e80 { 0.56 } else { 1.0 };
    if name.chars().map(width).sum::<f64>() <= wide {
        return name.to_string();
    }
    let (mut out, mut at) = (String::new(), 0.8);
    for c in name.chars() {
        at += width(c);
        if at > wide {
            break;
        }
        out.push(c)
    }
    // (a letter or two say nothing)
    if out.trim().chars().count() < 2 { String::new() } else { format!("{}…", out.trim_end()) }
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let (from, to) = super::audio::range_of(app, a, &seq)?;
    let top = a.str("edge") == Some("top");
    let mut list: Vec<(Time, String)> = ed::chapters(&seq, from, to).into_iter().map(|c| (c.t, c.title.trim().to_string())).collect();
    ensure!(list.len() <= MOST, "there are {} chapters: at most {MOST} have room", list.len());
    // what comes before the first one is a part too
    if list.first().is_some_and(|c| c.0 > from) {
        list.insert(0, (from, String::new()))
    }
    let names = a.bool("names").unwrap_or(true) && list.iter().any(|c| !c.1.is_empty());
    let (w, h) = (seq.width.max(1) as f64, seq.height.max(1) as f64);
    let unit = w.min(h) / 1080.0;
    let high = if names { HIGH } else { THIN };
    let y = { let e = high / 2.0 * unit / h; if top { e } else { 1.0 - e } };
    let long = (to - from).secs();
    let part = |t: Time| (t - from).secs() / long;
    let (id, info) = app.mutate(a, NAME, |p| {
        // another one comes in its place
        let old: Vec<Id> = p.seq(seq.id).context("timeline")?.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Comp && c.name == NAME).map(|c| c.id).collect();
        if !old.is_empty() {
            ed::remove_clips(p, seq.id, &old, false, false)?
        }
        let comp = ed::new_comp(p, NAME);
        ed::mutate_comp(p, comp, |_, c| {
            c.nodes.clear();
            c.output = 0;
            Ok(())
        })?;
        let b = &mut Build::new(p, comp);
        let all = w / unit;
        let back = b.node("shape", "Back", json!({"type": "rectangle", "size": [all, high], "center": [0.5, y], "fill": true, "fill_color": "#000000", "fill_opacity": 50}))?;
        let bar = b.node("shape", "Progress", json!({"type": "line", "size": [all, 0], "center": [0.5, y], "fill": false, "stroke": true, "stroke_width": high, "stroke_color": ACCENT, "stroke_opacity": if names { 80 } else { 100 }, "cap": "butt"}))?;
        let keys = [(0.0, 0.0), (long, 100.0)].map(|(t, v)| Keyframe { interp: Interp::Linear, ..Keyframe::new(Time::from_secs(t), v) });
        b.change(bar, |p, s| p.set_keys(s, "trim_end", keys.to_vec()))?;
        b.publish(bar, &[("stroke_color", "Colour")])?;
        b.publish(back, &[("fill_color", "Background"), ("fill_opacity", "Background Opacity")])?;
        let mut parts = vec![back, bar];
        for c in &list[1.min(list.len())..] {
            parts.push(b.node("shape", "Edge", json!({"type": "rectangle", "size": [3, high], "center": [part(c.0), y], "fill": true, "fill_color": "#ffffff", "fill_opacity": 85}))?)
        }
        let mut first = 0;
        for (i, (t, name)) in list.iter().enumerate().filter(|x| names && !x.1.1.is_empty()) {
            let end = list.get(i + 1).map_or(to, |c| c.0);
            let share = part(end) - part(*t);
            let name = fitted(name, share * all / LETTERS - 0.8);
            if name.is_empty() {
                continue;
            }
            let x = b.node("text", "Name", json!({"text": name, "size": LETTERS, "weight": 600, "align": "center", "valign": "middle", "position": [part(*t) + share / 2.0, y], "max_width": 1.0, "color": "#ffffff", "shadow": true, "shadow_blur": 6}))?;
            if first == 0 {
                first = x;
                b.publish(x, &[("font", "Font"), ("color", "Text Colour")])?
            } else {
                b.link(x, "font", format!("@comp/{first}.font"))?;
                b.link(x, "color", format!("@comp/{first}.color"))?
            }
            parts.push(x)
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
        let spec = ed::SourceSpec { kind: ClipKind::Comp, comp, src_in: Some(Time::ZERO), src_out: Some(to - from), name: Some(NAME.into()), ..Default::default() };
        let r = ed::place(p, seq.id, &spec, ed::PlaceMode::PlaceOnTop, from, None, None, None)?;
        r.video.first().copied().context("nothing was placed")
    })?;
    let chapters = list.iter().filter(|c| !c.1.is_empty()).count();
    let mut o = with(info, json!({"clip": cid(id), "params": format!("generator:{id}"), "chapters": chapters}));
    if chapters == 0 {
        o["note"] = json!("The timeline has no chapters: the bar says how far the film is. Markers with a name are chapters.")
    }
    Ok(o.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_fit_into_their_place() {
        assert_eq!(fitted("Intro", 10.0), "Intro");
        assert_eq!(fitted("The beginning of everything", 6.0), "The begin…");
        assert_eq!(fitted("第一章：从头说起", 5.0), "第一章：…");
        assert_eq!((fitted("第一章", 1.2).as_str(), fitted("", 3.0).as_str()), ("", ""));
    }
}
