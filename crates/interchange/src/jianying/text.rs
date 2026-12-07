//! Titles and captions of a draft: what they say, and how it looks.
use super::{flag, hex, keyed, list, num, str};
use crate::build::TrackDraft;
use crate::notes::Notes;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// Points (of 1080 lines of the shorter side) of a size of 1 there: an estimate.
const POINTS: f64 = 12.0;
const PLAIN: f64 = 15.0;
/// Letters of one text that are read.
const LONGEST: usize = 20_000;

/// Both sides scaled alike and not over time: it is the size of the letters.
fn scaled(v: &Value) -> Option<f64> {
    let s = v.get("clip")?.get("scale")?;
    let (x, y) = (num(s, "x")?, num(s, "y")?);
    let moves = keyed(v).keys().any(|k| k == "UNIFORM_SCALE" || k.starts_with("KFTypeScale"));
    ((x - y).abs() < 1e-6 && x > 0.0 && !moves).then_some(x)
}
/// The clip without the scale that its letters have taken.
pub(super) fn unscaled(v: &Value) -> Value {
    let mut v = v.clone();
    if scaled(&v).is_some() {
        v["clip"]["scale"] = json!({"x": 1.0, "y": 1.0});
    }
    v
}
/// A part of a text that looks one way.
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    size: Option<f64>,
    color: Option<[f32; 4]>,
    bold: bool,
    italic: bool,
    underline: bool,
    stroke: Option<([f32; 4], f64)>,
    font: String,
}
/// What a text says, and its looks: characters from, to.
#[derive(Debug, Default, PartialEq)]
struct Said {
    text: String,
    looks: Vec<(usize, usize, Look)>,
}
fn solid(v: &Value) -> Option<[f32; 4]> {
    let s = v.get("solid").or_else(|| v.get("content")?.get("solid"))?;
    let c: Vec<f32> = list(s, "color").iter().filter_map(Value::as_f64).map(|x| x.clamp(0.0, 1.0) as f32).collect();
    let a = num(s, "alpha").or(num(v, "alpha")).unwrap_or(1.0).clamp(0.0, 1.0) as f32;
    match c[..] {
        [r, g, b] | [r, g, b, _] => Some([r, g, b, a]),
        _ => None,
    }
}
/// Characters before so many units of UTF-16.
fn chars(text: &str, units: usize) -> usize {
    let mut n = 0;
    text.chars().take_while(|c| { n += c.len_utf16(); n <= units }).count()
}
fn styled(v: &Value) -> Said {
    let text = str(v, "text").replace("\r\n", "\n").replace(['\r', '\u{2028}'], "\n");
    let all = text.chars().count();
    let styles = list(v, "styles");
    let mut looks = vec![];
    for s in styles.iter().take(2000) {
        let r: Vec<usize> = list(s, "range").iter().filter_map(Value::as_f64).map(|x| x.max(0.0) as usize).collect();
        let (from, to) = match r[..] {
            // (one that is for all of it says so in one unit or another)
            [a, b] if styles.len() > 1 => (chars(&text, a), chars(&text, b)),
            _ => (0, all),
        };
        let stroke = list(s, "strokes").first().and_then(|x| Some((solid(x)?, num(x, "width").unwrap_or(0.08))));
        let font = s.get("font").map_or("", |f| super::place::name(str(f, "path"))).to_string();
        let look = Look {
            size: num(s, "size").filter(|x| *x > 0.0),
            color: s.get("fill").and_then(solid),
            bold: flag(s, "bold") == Some(true),
            italic: flag(s, "italic") == Some(true),
            underline: flag(s, "underline") == Some(true),
            stroke,
            font,
        };
        if to > from {
            looks.push((from, to, look))
        }
    }
    Said { text, looks }
}
/// The form before: `<size=15><color=(1,1,1,1)>[words]</color></size>`.
fn marked(s: &str) -> Said {
    let (mut text, mut look) = (String::new(), Look::default());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        text.push_str(&rest[..i]);
        // (a sign of less than is none)
        if !rest[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') {
            text.push('<');
            rest = &rest[i + 1..];
            continue;
        }
        let Some(n) = rest[i..].find('>') else {
            rest = &rest[i..];
            break;
        };
        let tag = &rest[i + 1..i + n];
        rest = &rest[i + n + 1..];
        let value = tag.split_once('=').map_or("", |x| x.1);
        match tag.split(['=', ' ']).next().unwrap_or("") {
            "size" => look.size = value.trim().parse().ok().filter(|x: &f64| x.is_finite() && *x > 0.0),
            "color" => {
                let c: Vec<f32> = value.trim_matches(['(', ')', ' ']).split(',').filter_map(|x| x.trim().parse::<f32>().ok()).map(|x| x.clamp(0.0, 1.0)).collect();
                if let [r, g, b, ..] = c[..] {
                    look.color = Some([r, g, b, c.get(3).copied().unwrap_or(1.0)])
                }
            }
            "b" => look.bold = true,
            "i" => look.italic = true,
            _ => {}
        }
    }
    text.push_str(rest);
    let t = text.trim();
    let t = t.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(t).to_string();
    let n = t.chars().count();
    Said { text: t, looks: vec![(0, n, look)] }
}
fn said(m: &Value) -> Said {
    let c = str(m, "content");
    match c.trim_start().starts_with('{').then(|| serde_json::from_str::<Value>(c).ok()).flatten() {
        Some(v) if v.get("text").is_some() => styled(&v),
        _ => marked(c),
    }
}
/// Words and look of a title or caption; false: it says nothing.
pub(super) fn read(of: &[&Value], v: &Value, c: &mut Clip, caption: bool, notes: &mut Notes) -> bool {
    let all: Vec<Said> = of.iter().map(|m| said(m)).filter(|s| !s.text.trim().is_empty()).collect();
    let (Some(first), Some(m)) = (all.first(), of.first()) else { return false };
    let text: String = all.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join("\n").chars().take(LONGEST).collect();
    let sch = schemas::title();
    c.gen_params.set_text("text", &text);
    c.name = crate::notes::clip(&text, 60);
    let mut base = first.looks.first().map(|l| l.2.clone()).unwrap_or_default();
    base.size = base.size.or(num(m, "font_size")).filter(|x| *x > 0.0);
    base.color = base.color.or_else(|| hex(str(m, "text_color")));
    base.bold |= num(m, "bold_width").is_some_and(|w| w > 0.0);
    let stroke = base.stroke.or_else(|| hex(str(m, "border_color")).zip(num(m, "border_width").filter(|w| *w > 0.0)));
    let size = (base.size.unwrap_or(PLAIN) * POINTS * scaled(v).unwrap_or(1.0)).clamp(1.0, 2000.0);
    let mut set = |id: &str, v: [f32; 4]| {
        let _ = c.gen_params.set(sch, id, v, None);
    };
    let one = super::one;
    set("size", one(size));
    set("weight", one(if base.bold { 700.0 } else { 400.0 }));
    if base.italic {
        set("italic", one(1.0));
    }
    set("color", base.color.unwrap_or([1.0; 4]));
    if let Some((color, w)) = stroke {
        set("stroke_width", one((w * size).clamp(0.0, 100.0)));
        set("stroke_color", color);
    }
    if flag(m, "has_shadow") == Some(true) {
        set("shadow", one(1.0));
        if let Some(mut x) = hex(str(m, "shadow_color")) {
            x[3] = num(m, "shadow_alpha").unwrap_or(0.8).clamp(0.0, 1.0) as f32;
            set("shadow_color", x);
        }
    }
    let alpha = num(m, "background_alpha").unwrap_or(1.0).clamp(0.0, 1.0);
    if let Some(mut x) = hex(str(m, "background_color")).filter(|_| alpha > 0.0 && num(m, "background_style").is_some_and(|s| s > 0.0)) {
        x[3] = alpha as f32;
        set("box", one(1.0));
        set("box_color", x);
    }
    if let Some(t) = num(m, "letter_spacing").filter(|t| *t != 0.0) {
        set("tracking", one((t * 1000.0).clamp(-200.0, 1000.0)));
    }
    if let Some(w) = num(m, "line_max_width").filter(|w| (0.05..=1.0).contains(w)) {
        set("max_width", one(w));
    }
    if num(m, "typesetting") == Some(1.0) {
        set("direction", one(1.0));
    }
    if caption {
        let t = v.get("clip").and_then(|t| t.get("transform"));
        let at = |k: &str| t.and_then(|t| num(t, k)).unwrap_or(0.0);
        let y = if t.is_some() { at("y") } else { -0.8 };
        set("valign", one(1.0));
        set("position", [(0.5 + at("x") / 2.0) as f32, (0.5 - y / 2.0) as f32, 0.0, 0.0]);
    }
    if all.len() == 1 {
        c.runs = runs(first, &base);
    }
    // estimated: its size; another: its letters, and lines that do not stand in the middle
    notes.approximated("title font and layout", &c.name);
    true
}
/// What parts of a text have that its beginning has not.
fn runs(s: &Said, base: &Look) -> Vec<rich::TextRun> {
    let mut out: Vec<rich::TextRun> = vec![];
    for (from, to, l) in s.looks.iter().skip(1) {
        let mut r = rich::TextRun { from: *from as u32, to: *to as u32, ..Default::default() };
        let plain = rich::TextRun { from: r.from, to: r.to, ..Default::default() };
        if let (Some(a), Some(b)) = (l.size, base.size) {
            r.size = (a != b).then_some((a / b).clamp(0.1, 10.0) as f32);
        }
        r.color = l.color.filter(|x| Some(*x) != base.color);
        r.weight = (l.bold != base.bold).then_some(if l.bold { 700.0 } else { 400.0 });
        r.italic = (l.italic != base.italic).then_some(l.italic);
        r.underline = (l.underline != base.underline).then_some(l.underline);
        // (they do not cover one another)
        if r != plain && out.last().is_none_or(|x| x.to <= r.from) {
            out.push(r)
        }
    }
    out
}
/// The look of its captions is that of the track; what is different stays with each.
pub(super) fn share(t: &mut TrackDraft, size: (u32, u32)) {
    let Some(first) = t.clips.first() else { return };
    let sch = schemas::title();
    let common: Vec<String> = first.gen_params.iter().map(|p| p.id.to_string()).filter(|id| id != "text").collect();
    let mut style = schemas::subtitle_style(size.0, size.1);
    let mut own = first.gen_params.clone();
    own.reset("text");
    style.merge(&own);
    for c in &mut t.clips {
        for id in &common {
            if c.gen_params.find(id).is_some() && c.gen_params.value(sch, id, Time::ZERO) == own.value(sch, id, Time::ZERO) {
                c.gen_params.reset(id)
            }
        }
    }
    t.track.style = style;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_forms_of_text() {
        let old = marked("<font path=\"/x/a.ttf\"><color=(1.0, 0.5, 0, 1)><size=8>[一二 <3]</size></color></font>");
        assert_eq!((old.text.as_str(), old.looks[0].2.size, old.looks[0].2.color), ("一二 <3", Some(8.0), Some([1.0, 0.5, 0.0, 1.0])));
        assert_eq!(marked("plain").text, "plain");
        assert_eq!(marked("a < b").text, "a < b");
        let m = json!({"content": "{\"text\":\"好a😀b\",\"styles\":[{\"range\":[0,2],\"size\":10,\"fill\":{\"content\":{\"solid\":{\"color\":[1,0,0]}}}},{\"range\":[2,5],\"size\":20,\"bold\":true}]}"});
        let s = said(&m);
        assert_eq!(s.text, "好a😀b");
        assert_eq!(s.looks.iter().map(|l| (l.0, l.1)).collect::<Vec<_>>(), [(0, 2), (2, 4)]);
        let r = runs(&s, &s.looks[0].2);
        assert_eq!((r.len(), r[0].from, r[0].to, r[0].size, r[0].weight), (1, 2, 4, Some(2.0), Some(700.0)));
    }
}
