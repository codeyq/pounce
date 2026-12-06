//! Advanced SubStation Alpha (and SSA v4 on reading). A play resolution 1080 lines high makes its pixels Pounce's points.
use super::parts::{pieces, report_runs, Look, Rich};
use super::{BOLD, Cue, CueList, parse_clock, set, set_f, state, value};
use crate::notes::Notes;
use crate::text;
use pn_base::*;
use pn_model::*;
use std::collections::HashMap;

/// Generic family: our "no font chosen".
const NO_FONT: &str = "sans-serif";
/// Keeps a backslash in the text from starting a tag.
const JOINER: char = '\u{2060}';
/// Fades that a caption can have, by title animation choice.
const FADE: f32 = 1.0;

// ---- reading
#[derive(Clone, Default)]
struct Style {
    params: ParamSet,
    margins: [f32; 3],
    place: u8,
}
#[derive(Copy, Clone)]
struct Canvas {
    w: f32,
    h: f32,
}
impl Canvas {
    /// Script pixels to points at 1080 lines.
    fn pt(&self, v: f32) -> f32 {
        v * 1080.0 / self.h
    }
}
pub(super) fn read(s: &str, list: &mut CueList, notes: &mut Notes) -> Result<()> {
    let mut section = String::new();
    let mut canvas = Canvas { w: 384.0, h: 288.0 };
    let (mut style_cols, mut event_cols): (Vec<String>, Vec<String>) = (vec![], vec![]);
    let mut raw_styles: Vec<HashMap<String, String>> = vec![];
    let mut events: Vec<(usize, HashMap<String, String>)> = vec![];
    let mut v4 = false;
    let columns = |l: &str| l.split(',').map(|c| c.trim().to_ascii_lowercase()).collect::<Vec<_>>();
    for (i, line) in text::lines(s).into_iter().enumerate() {
        let l = line.trim();
        if l.starts_with('[') && l.ends_with(']') {
            section = l.to_ascii_lowercase();
            v4 |= section == "[v4 styles]";
            continue;
        }
        let Some((key, v)) = l.split_once(':').filter(|_| !l.starts_with(';') && !l.starts_with('!')) else { continue };
        let (key, v) = (key.trim().to_ascii_lowercase(), v.trim_start());
        match (section.as_str(), key.as_str()) {
            ("[script info]", "playresx") => {
                canvas.w = v.trim().parse().ok().filter(|x: &f32| (1.0..=100_000.0).contains(x)).unwrap_or(canvas.w)
            }
            ("[script info]", "playresy") => {
                canvas.h = v.trim().parse().ok().filter(|x: &f32| (1.0..=100_000.0).contains(x)).unwrap_or(canvas.h)
            }
            ("[script info]", "title") => list.title = v.trim().into(),
            ("[script info]", "language") => list.language = v.trim().into(),
            ("[v4+ styles]" | "[v4 styles]", "format") => style_cols = columns(v),
            ("[v4+ styles]" | "[v4 styles]", "style") => raw_styles.push(row(&style_cols, v)),
            ("[events]", "format") => event_cols = columns(v),
            ("[events]", "dialogue") => events.push((i + 1, row(&event_cols, v))),
            ("[events]", "picture" | "sound" | "movie" | "command") => {
                notes.dropped(&format!("ASS event '{key}'"), format!("line {}", i + 1))
            }
            _ => {}
        }
    }
    ensure!(!event_cols.is_empty() || events.is_empty(), "no Format line in [Events]");
    let styles: HashMap<String, Style> = raw_styles
        .iter()
        .map(|r| (r.get("name").map_or("", |n| n.trim_start_matches('*')).to_string(), style(r, canvas, v4, notes)))
        .collect();
    // the style most captions use is the style of the track
    let name = |e: &HashMap<String, String>| e.get("style").map_or("Default", |n| n.trim_start_matches('*')).to_string();
    let mut uses: HashMap<String, usize> = HashMap::new();
    for (_, e) in &events {
        *uses.entry(name(e)).or_default() += 1;
    }
    let base = styles
        .keys()
        .max_by_key(|k| (uses.get(*k).copied().unwrap_or(0), *k == "Default", std::cmp::Reverse((*k).clone())))
        .cloned()
        .unwrap_or_default();
    let base = styles.get(&base).cloned().unwrap_or(Style { place: 2, ..Default::default() });
    list.style = base.params.clone();
    for (line, e) in &events {
        let at = format!("line {line}");
        let time = |k: &str| e.get(k).and_then(|t| parse_clock(t));
        let (Some(start), Some(end)) = (time("start"), time("end")) else {
            notes.dropped("captions with times that are not times", &at);
            continue;
        };
        if end <= start {
            notes.dropped("captions that end before they start", &at);
            continue;
        }
        let own = styles.get(&name(e)).unwrap_or(&base);
        let mut c = Cue { start, end, speaker: e.get("name").or(e.get("actor")).cloned().unwrap_or_default(), ..Default::default() };
        if e.get("effect").is_some_and(|x| !x.trim().is_empty()) {
            notes.dropped("scroll and banner effects", &at);
        }
        let margins: [f32; 3] = ["marginl", "marginr", "marginv"].map(|k| e.get(k).and_then(|m| m.trim().parse().ok()).unwrap_or(0.0));
        if dialogue(e.get("text").map_or("", |t| t), &mut c, own, margins, canvas, &at, notes).is_some() {
            // what the named style has on top of the track's
            let mut s = own.params.clone();
            s.merge(&c.style);
            c.style = difference(&list.style, &s);
            list.cues.push(c);
        }
    }
    Ok(())
}
/// Cells by column; the last column takes the rest, commas included.
fn row(cols: &[String], v: &str) -> HashMap<String, String> {
    cols.iter().cloned().zip(v.splitn(cols.len().max(1), ',').map(|c| c.trim().to_string())).collect()
}
/// Parameters of `full` that `base` does not give already; what `base` changes and `full` has at its default is stated as that default.
fn difference(base: &ParamSet, full: &ParamSet) -> ParamSet {
    let mut out = ParamSet::default();
    for p in full.iter().filter(|p| base.find(&p.id) != Some(p)) {
        match &p.text {
            Some(t) => out.set_text(&p.id, t),
            None => state(&mut out, &p.id, p.v),
        }
    }
    for p in base.iter().filter(|p| full.is_default(&p.id) && p.text.is_none()) {
        state(&mut out, &p.id, value(&ParamSet::default(), &p.id));
    }
    out
}
/// &HAABBGGRR or a decimal number; alpha counts transparency.
fn color(s: &str) -> Option<[f32; 4]> {
    let t = s.trim().trim_end_matches('&');
    let n = match t.strip_prefix("&H").or(t.strip_prefix("&h")) {
        Some(h) => u32::from_str_radix(h.get(h.len().saturating_sub(8)..)?, 16).ok()?,
        None => t.parse::<i64>().ok()? as u32,
    };
    let [r, g, b, a] = n.to_le_bytes();
    Some([r, g, b, 255 - a].map(|x| x as f32 / 255.0))
}
fn style(r: &HashMap<String, String>, canvas: Canvas, v4: bool, notes: &mut Notes) -> Style {
    let num = |k: &str| r.get(k).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite());
    let name = r.get("name").cloned().unwrap_or_default();
    let mut s = Style { place: 2, ..Default::default() };
    let p = &mut s.params;
    if let Some(f) = r.get("fontname").filter(|f| *f != NO_FONT) {
        p.set_text("font", f.trim_start_matches('@'));
    }
    if let Some(v) = num("fontsize").filter(|v| *v > 0.0) {
        set_f(p, "size", canvas.pt(v));
    }
    if let Some(w) = num("bold") {
        set_f(p, "weight", weight(w));
    }
    set_f(p, "italic", num("italic").is_some_and(|i| i != 0.0) as u8 as f32);
    if let Some(c) = r.get("primarycolour").and_then(|c| color(c)) {
        set(p, "color", c);
    }
    let (outline, back) =
        (r.get("outlinecolour").or(r.get("tertiarycolour")).and_then(|c| color(c)), r.get("backcolour").and_then(|c| color(c)));
    let width = num("outline").unwrap_or(0.0);
    if num("borderstyle").is_some_and(|b| b == 3.0) {
        set_f(p, "box", 1.0);
        set_f(p, "stroke_width", 0.0);
        if let Some(c) = outline {
            set(p, "box_color", c);
        }
        let pad = canvas.pt(width);
        set(p, "box_pad", [pad, pad, 0.0, 0.0]);
        set_f(p, "box_radius", 0.0);
    } else {
        set_f(p, "stroke_width", canvas.pt(width.max(0.0)));
        if let Some(c) = outline.filter(|_| width > 0.0) {
            set(p, "stroke_color", c);
        }
    }
    let depth = num("shadow").filter(|d| *d > 0.0);
    set_f(p, "shadow", depth.is_some() as u8 as f32);
    if let Some(d) = depth {
        set(p, "shadow_offset", [canvas.pt(d), canvas.pt(d), 0.0, 0.0]);
        set_f(p, "shadow_blur", 0.0);
        if let Some(c) = back {
            set(p, "shadow_color", c);
        }
    }
    if let (Some(v), Some(size)) = (num("spacing").filter(|v| *v != 0.0), num("fontsize").filter(|s| *s > 0.0)) {
        set_f(p, "tracking", v / size * 1000.0);
    }
    for (k, rest) in [("underline", 0.0), ("strikeout", 0.0), ("angle", 0.0), ("scalex", 100.0), ("scaley", 100.0)] {
        if num(k).is_some_and(|v| v != rest) {
            notes.dropped(&format!("ASS style field '{k}'"), &name);
        }
    }
    s.margins = ["marginl", "marginr", "marginv"].map(|k| num(k).unwrap_or(0.0));
    let n = num("alignment").unwrap_or(2.0).clamp(0.0, 11.0) as u8;
    s.place = if v4 { legacy(n) } else { n.clamp(1, 9) };
    let (place, margins) = (s.place, s.margins);
    anchor(p, place, margins, canvas);
    s
}
fn weight(w: f32) -> f32 {
    match w as i32 {
        -1 | 1 => 700.0,
        0 => 400.0,
        n if (100..=900).contains(&n) => n as f32,
        _ => 400.0,
    }
}
/// SSA v4: 1–3 bottom, +4 top, +8 middle.
fn legacy(n: u8) -> u8 {
    let col = n & 3;
    let row = if n & 4 != 0 { 2 } else { u8::from(n & 8 != 0) };
    row * 3 + col.max(1)
}
/// Keypad place and margins as alignment and position.
fn anchor(p: &mut ParamSet, n: u8, m: [f32; 3], canvas: Canvas) {
    let (col, row) = ((n - 1) % 3, (n - 1) / 3);
    set_f(p, "align", col as f32);
    set_f(p, "valign", 2.0 - row as f32);
    let (l, r) = (m[0] / canvas.w, 1.0 - m[1] / canvas.w);
    let x = [l, (l + r) / 2.0, r][col as usize];
    let y = [1.0 - m[2] / canvas.h, 0.5, m[2] / canvas.h][row as usize];
    // margins are whole pixels: the nearest to where captions are anyway is that place
    let usual = value(&ParamSet::default(), "position");
    let near = (x - usual[0]).abs() * canvas.w <= 0.51 && (y - usual[1]).abs() * canvas.h <= 0.51;
    set(p, "position", if near { usual } else { [x, y, 0.0, 0.0] });
    let width = (r - l).clamp(0.05, 4.0);
    let usual = value(&ParamSet::default(), "max_width")[0];
    set_f(p, "max_width", if (width - usual).abs() * canvas.w <= 1.01 { usual } else { width });
}
/// Text of a dialogue line; its override tags go to the cue's style. None = nothing to show.
fn dialogue(raw: &str, c: &mut Cue, own: &Style, margins: [f32; 3], canvas: Canvas, at: &str, notes: &mut Notes) -> Option<()> {
    let mut rich = Rich::default();
    let (mut n, mut pos) = (own.place, None);
    // a caption's own switches count against its style
    let base = Look { bold: value(&own.params, "weight")[0] >= BOLD, italic: value(&own.params, "italic")[0] > 0.5, ..Default::default() };
    let mut look = base.clone();
    let mut rest = raw;
    while let Some((i, t)) = rest.find('{').and_then(|i| Some((i, super::tag(&rest[i + 1..], '}')?))) {
        rich.push(&plain(&rest[..i]), &look);
        // an escaped brace is a brace
        if rest[..i].ends_with('\\') {
            rich.text.pop();
            rich.push("{", &look);
            rest = &rest[i + 1..];
            continue;
        }
        for tag in t.split('\\').skip(1) {
            tags(tag.trim(), c, &mut look, &mut n, &mut pos, canvas, at, notes)?;
        }
        rest = &rest[i + t.len() + 2..];
    }
    rich.push(&plain(rest), &look);
    let mut own_look = Cue::default();
    // what the style has and the whole caption switches off
    let off = |on: bool, f: fn(&Look) -> bool| on && !rich.any(f);
    let (light, upright) = (off(base.bold, |l| l.bold), off(base.italic, |l| l.italic));
    rich.over(&base, &mut own_look);
    let mut over = own_look.style;
    (c.text, c.runs) = (own_look.text, own_look.runs);
    // the weight of the style stays what it is
    if base.bold {
        over.reset("weight");
    }
    c.style.merge(&over);
    if light && c.style.is_default("weight") {
        state(&mut c.style, "weight", [400.0, 0.0, 0.0, 0.0]);
    }
    if upright {
        state(&mut c.style, "italic", [0.0; 4]);
    }
    if c.text.trim().is_empty() {
        notes.dropped("captions without text", at);
        return None;
    }
    // margins of the line replace those of the style
    let m: [f32; 3] = std::array::from_fn(|i| if margins[i] != 0.0 { margins[i] } else { own.margins[i] });
    if n != own.place || m != own.margins {
        anchor(&mut c.style, n, m, canvas);
    }
    if let Some((x, y)) = pos {
        set_f(&mut c.style, "align", ((n - 1) % 3) as f32);
        set_f(&mut c.style, "valign", 2.0 - ((n - 1) / 3) as f32);
        set(&mut c.style, "position", [x / canvas.w, y / canvas.h, 0.0, 0.0]);
    }
    Some(())
}
fn plain(s: &str) -> String {
    s.replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", "\u{a0}")
        .replace("\\{", "{")
        .replace("\\}", "}")
        .replace(&format!("\\{JOINER}"), "\\")
}
/// One override tag without its backslash. None = the line is a drawing.
fn tags(
    t: &str,
    c: &mut Cue,

    look: &mut Look,
    n: &mut u8,
    pos: &mut Option<(f32, f32)>,
    canvas: Canvas,
    at: &str,
    notes: &mut Notes,
) -> Option<()> {
    let number = |v: &str| v.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    let list = |v: &str| -> Vec<f32> { v.trim_start_matches('(').trim_end_matches(')').split(',').filter_map(number).collect() };
    let starts = |p: &str| t.strip_prefix(p);
    if let Some(v) = starts("an") {
        if let Some(k) = number(v).filter(|k| (1.0..=9.0).contains(k)) {
            *n = k as u8;
        }
    } else if let Some(v) = starts("pos") {
        if let [x, y] = list(v)[..] {
            *pos = Some((x, y));
        }
    } else if let Some(v) = starts("fad(") {
        if let [a, b] = list(v)[..] {
            for (kind, dur, ms) in [("anim_in", "anim_in_dur", a), ("anim_out", "anim_out_dur", b)] {
                if ms > 0.0 {
                    set_f(&mut c.style, kind, FADE);
                    set_f(&mut c.style, dur, (ms / 1000.0).clamp(0.02, 10.0));
                }
            }
        }
    } else if let Some(v) = starts("fn") {
        look.font = Some(v.trim().to_string()).filter(|f| !f.is_empty() && f != NO_FONT);
    } else if t == "fs" {
        look.size = None;
    } else if t == "c" || t == "1c" {
        look.color = None;
    } else if let Some(v) = starts("fsp").and_then(number) {
        let size = value(&c.style, "size")[0].max(1.0);
        set_f(&mut c.style, "tracking", canvas.pt(v) / size * 1000.0);
    } else if let Some(v) = starts("fs").and_then(number) {
        look.size = Some(canvas.pt(v)).filter(|v| *v >= 1.0);
    } else if let Some(v) = starts("bord").and_then(number) {
        set_f(&mut c.style, "stroke_width", canvas.pt(v).max(0.0));
    } else if let Some(v) = starts("1c").or(starts("c&")).or(starts("c").filter(|v| v.starts_with(['&', 'H']))) {
        look.color = color(&format!("&H{}", v.trim_start_matches('&').trim_start_matches(['H', 'h'])));
    } else if let Some(v) = starts("3c") {
        if let Some(k) = color(v) {
            set(&mut c.style, "stroke_color", k);
        }
    } else if let Some(v) = starts("i").and_then(number) {
        look.italic = v != 0.0;
    } else if let Some(v) = starts("b").and_then(number) {
        look.bold = v != 0.0 && v >= 1.0 && (v == 1.0 || v >= 600.0);
        if v > 1.0 && v != 700.0 {
            set_f(&mut c.style, "weight", weight(v));
        }
    } else if let Some(v) = starts("u").and_then(number) {
        look.underline = v != 0.0;
    } else if let Some(v) = starts("s").and_then(number) {
        look.strike = v != 0.0;
    } else if let Some(v) = starts("a").and_then(number) {
        *n = legacy(v.clamp(1.0, 11.0) as u8);
    } else if starts("p").and_then(number).is_some_and(|v| v > 0.0) {
        notes.dropped("vector drawings", at);
        return None;
    } else if starts("p").and_then(number).is_none() && !t.is_empty() {
        let name: String = t.chars().take_while(|c| c.is_ascii_alphabetic() || c.is_ascii_digit()).take(8).collect();
        let name = name.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
        notes.dropped(&format!("override tag '\\{name}'"), at);
    }
    Some(())
}

// ---- writing
fn ass_color(c: [f32; 4]) -> String {
    let b = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("&H{:02X}{:02X}{:02X}{:02X}", 255 - b[3], b[2], b[1], b[0])
}
fn stamp(t: Time) -> String {
    let cs = t.to_scale(100).max(0);
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}
const CARRIED: [&str; 22] = [
    "font",
    "size",
    "weight",
    "italic",
    "color",
    "align",
    "valign",
    "position",
    "max_width",
    "tracking",
    "stroke_width",
    "stroke_color",
    "shadow",
    "shadow_offset",
    "shadow_color",
    "box",
    "box_color",
    "box_pad",
    "anim_in",
    "anim_in_dur",
    "anim_out",
    "anim_out_dur",
];
/// Parameters that make a style; the place and the fades of single captions are tags.
fn style_key(look: &ParamSet) -> ParamSet {
    let mut k = look.clone();
    for id in ["position", "align", "valign", "max_width", "anim_in", "anim_in_dur", "anim_out", "anim_out_dur", "text"] {
        k.reset(id);
    }
    k
}
pub(super) fn write(list: &CueList, notes: &mut Notes) -> String {
    let (w, h) = (list.size.0.max(1) as f64 * 1080.0 / list.size.1.max(1) as f64, 1080.0);
    let w = w.round();
    super::report_style(list, &[&CARRIED[..], &["shadow_blur", "box_radius"]].concat(), notes);
    report_runs(list, &["weight", "italic", "color", "underline", "strike", "size", "font"], notes);
    let mut styles: Vec<ParamSet> = vec![style_key(&list.style)];
    let mut events = String::new();
    for c in &list.cues {
        let look = list.look(c);
        let key = style_key(&look);
        let n = styles.iter().position(|s| *s == key).unwrap_or_else(|| {
            styles.push(key.clone());
            styles.len() - 1
        });
        let mut tags = String::new();
        let placed = ["position", "align", "valign"].iter().any(|id| !c.style.is_default(id));
        if placed {
            let p = value(&look, "position");
            tags.push_str(&format!("\\an{}\\pos({},{})", number(&look), p[0] as f64 * w, p[1] as f64 * h));
        }
        let fade = |kind: &str, dur: &str| if value(&look, kind)[0] == FADE { (value(&look, dur)[0] as f64 * 1000.0).round() } else { 0.0 };
        let (a, b) = (fade("anim_in", "anim_in_dur"), fade("anim_out", "anim_out_dur"));
        for k in ["anim_in", "anim_out"] {
            if ![0.0, FADE].contains(&value(&look, k)[0]) {
                notes.dropped("caption animations other than fades", c.start.clock());
            }
        }
        if a > 0.0 || b > 0.0 {
            tags.push_str(&format!("\\fad({a},{b})"));
        }
        let escaped = |t: &str| t.replace('\\', &format!("\\{JOINER}")).replace('{', "\\{").replace('}', "\\}").replace('\n', "\\N");
        let mut text = if c.runs.is_empty() { escaped(&c.text) } else { pieces(c).iter().map(|(t, r)| switched(&escaped(t), r, &look)).collect() };
        if !tags.is_empty() {
            text = format!("{{{tags}}}{text}");
        }
        let name = if n == 0 { "Default".to_string() } else { format!("Style {n}") };
        let who = c.speaker.replace([',', '\n'], " ");
        events.push_str(&format!("Dialogue: 0,{},{},{name},{who},0,0,0,,{text}\n", stamp(c.start), stamp(c.end)));
    }
    let mut out = format!(
        "[Script Info]\n; Pounce\nTitle: {}\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n",
        list.title.replace(['\n', '\r'], " ")
    );
    if !list.language.is_empty() {
        out.push_str(&format!("Language: {}\n", list.language));
    }
    out.push_str("\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    for (i, s) in styles.iter().enumerate() {
        let mut full = s.clone();
        for id in ["position", "align", "valign", "max_width"] {
            if let Some(p) = list.style.find(id) {
                set(&mut full, id, p.v);
            }
        }
        let name = if i == 0 { "Default".into() } else { format!("Style {i}") };
        out.push_str(&style_line(&name, &full, w, h, notes));
    }
    out.push_str("\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    out.push_str(&events);
    out
}
/// A part that looks different: switched on before it, off behind it.
fn switched(t: &str, r: &pn_model::rich::TextRun, look: &ParamSet) -> String {
    let (mut on, mut off) = (String::new(), String::new());
    let mut tag = |a: String, b: &str| {
        on.push_str(&a);
        off.push_str(b);
    };
    let flag = |x: bool| x as u8;
    if let Some(w) = r.weight {
        tag(format!("\\b{}", flag(w >= BOLD)), if value(look, "weight")[0] >= BOLD { "\\b1" } else { "\\b0" });
    }
    if let Some(i) = r.italic {
        tag(format!("\\i{}", flag(i)), if value(look, "italic")[0] > 0.5 { "\\i1" } else { "\\i0" });
    }
    if r.underline == Some(true) {
        tag("\\u1".into(), "\\u0");
    }
    if r.strike == Some(true) {
        tag("\\s1".into(), "\\s0");
    }
    if let Some(c) = r.color {
        tag(format!("\\c{}&", ass_color([c[0], c[1], c[2], 1.0]).replace("&H00", "&H")), "\\c");
    }
    if let Some(k) = r.size {
        tag(format!("\\fs{}", (value(look, "size")[0] * k * 100.0).round() / 100.0), "\\fs");
    }
    if !r.font.is_empty() {
        tag(format!("\\fn{}", r.font), "\\fn");
    }
    if on.is_empty() { t.to_string() } else { format!("{{{on}}}{t}{{{off}}}") }
}
fn number(s: &ParamSet) -> u8 {
    (2 - value(s, "valign")[0] as u8) * 3 + value(s, "align")[0] as u8 + 1
}
fn style_line(name: &str, s: &ParamSet, w: f64, h: f64, notes: &mut Notes) -> String {
    let f = |id: &str| value(s, id)[0] as f64;
    let on = |id: &str| value(s, id)[0] > 0.5;
    let boxed = on("box");
    let bold = match f("weight") as i32 {
        400 => "0".to_string(),
        700 => "-1".into(),
        n => n.to_string(),
    };
    if boxed && f("stroke_width") > 0.0 {
        notes.dropped("strokes of captions with a background", name);
    }
    let o = value(s, "shadow_offset");
    if on("shadow") && (o[0] != o[1] || f("shadow_blur") != 0.0) {
        notes.approximated("caption shadows: written as an even, hard offset", name);
    }
    if boxed && (value(s, "box_pad")[0] != value(s, "box_pad")[1] || f("box_radius") != 0.0) {
        notes.approximated("caption backgrounds: written as a plain box with even padding", name);
    }
    let pos = value(s, "position");
    let (x, y, half) = (pos[0] as f64, pos[1] as f64, f("max_width") / 2.0);
    let (l, r) = match f("align") as u8 {
        0 => (x, 1.0 - (x + 2.0 * half).min(1.0)),
        2 => ((x - 2.0 * half).max(0.0), 1.0 - x),
        _ => (x - half, 1.0 - x - half),
    };
    let v = match f("valign") as u8 {
        0 => y,
        2 => 1.0 - y,
        _ => 0.0,
    };
    let margin = |v: f64, size: f64| (v * size).round().clamp(0.0, size);
    if [l, r, v].iter().any(|m| *m < 0.0) || (f("valign") == 1.0 && y != 0.5) {
        notes.approximated("place of the caption style: moved to where margins can put it", name);
    }
    let font = s.text("font");
    let primary = ass_color(value(s, "color"));
    let outline = ass_color(value(s, if boxed { "box_color" } else { "stroke_color" }));
    let width = if boxed { value(s, "box_pad")[0] as f64 } else { f("stroke_width") };
    let shadow = if on("shadow") { o[0].abs().max(o[1].abs()) as f64 } else { 0.0 };
    format!(
        "Style: {name},{},{},{primary},&H000000FF,{outline},{},{bold},{},0,0,100,100,{},0,{},{width},{shadow},{},{},{},{},1\n",
        if font.is_empty() { NO_FONT } else { font },
        f("size"),
        ass_color(value(s, "shadow_color")),
        if on("italic") { -1 } else { 0 },
        f("tracking") * f("size") / 1000.0,
        if boxed { 3 } else { 1 },
        number(s),
        margin(l, w),
        margin(r, w),
        margin(v, h),
    )
}
