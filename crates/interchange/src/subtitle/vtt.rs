//! WebVTT: cue settings, the standard classes, simple `::cue` styles, voices.
use super::parts::{Look, Rich, hex_color, parse_color, pieces, report_runs};
use super::{BOLD, Cue, CueList, clock, no_empty_lines, parse_clock, report_style, report_weights, set, set_f, value};
use crate::notes::Notes;
use crate::text;
use pn_base::*;
use pn_model::ParamSet;
use std::collections::BTreeMap;

const CARRIED: [&str; 6] = ["weight", "italic", "color", "position", "align", "valign"];
const CLASSES: [(&str, &str); 8] = [
    ("white", "ffffff"),
    ("lime", "00ff00"),
    ("cyan", "00ffff"),
    ("red", "ff0000"),
    ("yellow", "ffff00"),
    ("magenta", "ff00ff"),
    ("blue", "0000ff"),
    ("black", "000000"),
];
/// Height of one line when `line` counts lines.
const LINE: f32 = 1.0 / 15.0;

pub(super) fn read(s: &str, list: &mut CueList, notes: &mut Notes) -> Result<()> {
    let lines = text::lines(s);
    let first = lines.first().copied().unwrap_or("");
    ensure!(first == "WEBVTT" || first.starts_with("WEBVTT ") || first.starts_with("WEBVTT\t"), "the first line is not WEBVTT");
    list.title = first[6..].trim().trim_start_matches('-').trim().to_string();
    let mut styles: BTreeMap<String, Look> = BTreeMap::new();
    // the header ends at the first empty line or where a cue begins
    let mut i = (1..lines.len()).find(|n| lines[*n].trim().is_empty() || lines[*n].contains("-->")).unwrap_or(lines.len());
    for l in &lines[1..i] {
        match l.split_once([':', '=']) {
            Some(("Language", v)) => list.language = v.trim().into(),
            Some(("Kind", _)) => {}
            Some(("X-TIMESTAMP-MAP", _)) => notes.dropped("timestamp map of a stream segment", l),
            _ => notes.dropped("unknown header lines", l),
        }
    }
    while i < lines.len() {
        if lines[i].trim().is_empty() {
            i += 1;
            continue;
        }
        let end = (i..lines.len()).find(|n| lines[*n].trim().is_empty()).unwrap_or(lines.len());
        let block = &lines[i..end];
        i = end;
        let head = block.iter().position(|l| l.contains("-->"));
        match (block[0], head) {
            (l, None) if l == "STYLE" || l.starts_with("STYLE ") => css(&block[1..].join("\n"), &mut styles, notes),
            (l, None) if l.starts_with("NOTE") => {}
            (l, None) if l == "REGION" || l.starts_with("REGION ") => notes.dropped("WebVTT regions", l),
            (l, None) => notes.dropped("blocks that are not captions", l),
            (_, Some(n)) if n <= 1 => cue(&block[n..], &styles, list, notes),
            (l, Some(_)) => notes.dropped("blocks that are not captions", l),
        }
    }
    if let Some(l) = styles.remove("") {
        if l.italic {
            set_f(&mut list.style, "italic", 1.0);
        }
        if l.bold || l.weight.is_some() {
            set_f(&mut list.style, "weight", l.weight.unwrap_or(BOLD));
        }
        if let Some(c) = l.color {
            set(&mut list.style, "color", c);
        }
    }
    Ok(())
}
fn cue(block: &[&str], styles: &BTreeMap<String, Look>, list: &mut CueList, notes: &mut Notes) {
    let Some((a, b)) = block[0].split_once("-->") else { return };
    let b = b.trim_start();
    let cut = b.find(char::is_whitespace).unwrap_or(b.len());
    let (Some(start), Some(end)) = (parse_clock(a), parse_clock(&b[..cut])) else {
        notes.dropped("captions with times that are not times", block[0]);
        return;
    };
    let at = start.clock();
    if end <= start {
        notes.dropped("captions that end before they start", &at);
        return;
    }
    let mut c = Cue { start, end, ..Default::default() };
    settings(&b[cut..], &mut c.style, &at, notes);
    payload(&block[1..].join("\n"), styles, &mut c, &at, notes);
    if c.text.is_empty() {
        notes.dropped("captions without text", &at);
        return;
    }
    list.cues.push(c);
}
fn percent(s: &str) -> Option<f32> {
    s.trim().strip_suffix('%')?.parse::<f32>().ok().filter(|v| (0.0..=100.0).contains(v)).map(|v| v / 100.0)
}
fn settings(s: &str, style: &mut ParamSet, at: &str, notes: &mut Notes) {
    let (mut x, mut y, mut valign) = (None, None, None);
    for word in s.split_whitespace() {
        let Some((k, v)) = word.split_once(':') else { continue };
        let first = v.split(',').next().unwrap_or("");
        match k {
            "align" => match v {
                "start" | "left" => set_f(style, "align", 0.0),
                "end" | "right" => set_f(style, "align", 2.0),
                _ => {}
            },
            "position" => x = percent(first),
            "line" => {
                let anchor = v.split(',').nth(1).unwrap_or("start");
                if let Some(p) = percent(first) {
                    y = Some(p);
                    valign = Some(match anchor {
                        "center" => 1.0,
                        "end" => 2.0,
                        _ => 0.0,
                    });
                } else if let Ok(n) = first.parse::<f32>() {
                    // line numbers count from the top, negative ones from the bottom
                    if n != -1.0 && n.abs() <= 100.0 {
                        notes.approximated("caption lines counted in lines: placed by height", at);
                        (y, valign) = if n < 0.0 { (Some(1.0 + (n + 1.0) * LINE), Some(2.0)) } else { (Some(n * LINE), Some(0.0)) };
                    }
                }
            }
            "size" if v == "100%" => {}
            _ => notes.dropped(&format!("cue setting '{k}'"), at),
        }
    }
    if x.is_some() || y.is_some() {
        set_f(style, "valign", valign.unwrap_or(2.0));
        set(style, "position", [x.unwrap_or(0.5), y.unwrap_or(0.93), 0.0, 0.0]);
    }
}
fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", "\u{a0}")
        .replace("&lrm;", "\u{200e}")
        .replace("&rlm;", "\u{200f}")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}
fn payload(s: &str, styles: &BTreeMap<String, Look>, c: &mut Cue, at: &str, notes: &mut Notes) {
    let mut rich = Rich::default();
    let mut stack: Vec<Look> = vec![];
    let mut look = Look::default();
    let (mut rest, mut voices, mut quiet) = (s, vec![], false);
    loop {
        let i = rest.find('<').unwrap_or(rest.len());
        if !quiet {
            rich.push(&unescape(&rest[..i]), &look);
        }
        let Some(tag) = rest.get(i + 1..) else { break };
        // a tag without an end runs to the end of the cue
        let n = tag.find('>').unwrap_or(tag.len());
        let t = &tag[..n];
        rest = tag.get(n + 1..).unwrap_or("");
        if let Some(name) = t.strip_prefix('/') {
            quiet &= name != "rt";
            if name != "rt" && name != "ruby" {
                look = stack.pop().unwrap_or_default();
            }
            continue;
        }
        let name: String = t.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        if name.is_empty() {
            notes.dropped("times inside a caption", at);
            continue;
        }
        match name.as_str() {
            "ruby" => notes.dropped("ruby annotations", at),
            "rt" => quiet = true,
            _ => stack.push(look.clone()),
        }
        match name.as_str() {
            "i" => look.italic = true,
            "b" => look.bold = true,
            "u" => look.underline = true,
            "v" => voices.push(t.split_once(char::is_whitespace).map_or("", |v| v.1).trim().to_string()),
            _ => {}
        }
        for class in t.split_whitespace().next().unwrap_or("").split('.').skip(1) {
            if let Some((_, hex)) = CLASSES.iter().find(|k| k.0 == class) {
                look.color = parse_color(hex);
            } else if let Some(l) = styles.get(class) {
                look = Look { bold: look.bold || l.bold, italic: look.italic || l.italic, color: l.color.or(look.color), ..look };
            } else {
                notes.dropped(&format!("caption class '{class}'"), at);
            }
        }
    }
    voices.dedup();
    if voices.len() > 1 {
        notes.approximated("several speakers in one caption: the first is kept", at);
    }
    c.speaker = voices.into_iter().next().map(|v| unescape(&v)).unwrap_or_default();
    rich.finish(c)
}
/// `::cue { … }` and `::cue(.class) { … }`.
fn css(s: &str, styles: &mut BTreeMap<String, Look>, notes: &mut Notes) {
    for rule in s.split('}').filter(|r| !r.trim().is_empty()) {
        let Some((selector, body)) = rule.split_once('{') else { continue };
        for sel in selector.split(',').map(str::trim) {
            let class = match sel.strip_prefix("::cue") {
                Some("") => "",
                Some(x) => match x.strip_prefix("(.").and_then(|x| x.strip_suffix(')')) {
                    Some(c) => c,
                    None => {
                        notes.dropped("style rules that do not select a class", sel);
                        continue;
                    }
                },
                None => continue,
            };
            let l = styles.entry(class.to_string()).or_default();
            for decl in body.split(';') {
                let Some((k, v)) = decl.split_once(':') else { continue };
                match (k.trim(), v.trim()) {
                    ("color", v) => l.color = parse_color(v),
                    ("font-style", v) => l.italic = v == "italic",
                    ("font-weight", v) => {
                        l.weight = v.parse::<f32>().ok().filter(|w| (1.0..=1000.0).contains(w));
                        l.bold = v == "bold" || l.weight.is_some_and(|w| w >= BOLD)
                    }
                    (k, _) => notes.dropped(&format!("style property '{k}'"), sel),
                }
            }
        }
    }
}
pub(super) fn write(list: &CueList, plain: bool, notes: &mut Notes) -> String {
    report_style(list, if plain { &[] } else { &CARRIED }, notes);
    report_runs(list, if plain { &[] } else { &["weight", "italic", "color", "underline"] }, notes);
    if !plain {
        report_weights(list, false, notes);
    }
    let mut out = String::from("WEBVTT");
    if !list.title.is_empty() {
        out.push_str(&format!(" - {}", list.title.replace(['\n', '\r'], " ").replace("-->", "→")));
    }
    out.push_str("\n\n");
    // colors without a standard class get one of their own
    let mut own: Vec<String> = vec![];
    if !plain {
        let whole = list.cues.iter().filter(|c| !c.style.is_default("color")).map(|c| hex_color(&value(&c.style, "color")));
        let colors = whole.chain(list.cues.iter().flat_map(|c| &c.runs).filter_map(|r| r.color.as_ref()).map(hex_color));
        for c in colors.filter(|c| CLASSES.iter().all(|k| k.1 != c)) {
            if !own.contains(&c) {
                own.push(c);
            }
        }
        let mut css: Vec<String> = vec![];
        let base: Vec<String> = [
            (!list.style.is_default("color")).then(|| format!("color: #{}", hex_color(&value(&list.style, "color")))),
            (value(&list.style, "italic")[0] > 0.5).then(|| "font-style: italic".into()),
            Some(value(&list.style, "weight")[0]).filter(|w| *w != value(&ParamSet::default(), "weight")[0]).map(|w| if w == BOLD { "font-weight: bold".into() } else { format!("font-weight: {w}") }),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !base.is_empty() {
            css.push(format!("::cue {{ {} }}", base.join("; ")));
        }
        css.extend(own.iter().enumerate().map(|(i, c)| format!("::cue(.c{}) {{ color: #{c} }}", i + 1)));
        if !css.is_empty() {
            out.push_str(&format!("STYLE\n{}\n\n", css.join("\n")));
        }
    }
    for c in &list.cues {
        let s = &c.style;
        let mut head = format!("{} --> {}", clock(c.start, '.'), clock(c.end, '.'));
        let escaped = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let class = |hex: &str| CLASSES.iter().find(|k| k.1 == hex).map(|k| k.0.to_string()).or_else(|| own.iter().position(|o| o == hex).map(|i| format!("c{}", i + 1)));
        let mut text = if plain || c.runs.is_empty() {
            escaped(&no_empty_lines(&c.text, notes))
        } else {
            let piece = |(t, r): &(String, pn_model::rich::TextRun)| {
                let mut t = escaped(t);
                if let Some(class) = r.color.as_ref().and_then(|c| class(&hex_color(c))) {
                    t = format!("<c.{class}>{t}</c>");
                }
                for (on, tag) in [(r.weight.is_some_and(|w| w >= BOLD), "b"), (r.italic == Some(true), "i"), (r.underline == Some(true), "u")] {
                    if on {
                        t = format!("<{tag}>{t}</{tag}>");
                    }
                }
                t
            };
            no_empty_lines(&pieces(c).iter().map(piece).collect::<String>(), notes)
        };
        if !plain {
            let pct = |v: f32| (v as f64 * 1e4).round() / 100.0;
            // colors and faces of all captions are in the style block, places are not
            let look = list.look(c);
            if !look.is_default("position") || !look.is_default("valign") {
                let p = value(&look, "position");
                // (a place is a part of the picture: WebVTT, 3.5, percentages)
                if p[..2].iter().any(|v| !(0.0..=1.0).contains(v)) {
                    notes.approximated("caption positions outside of the picture: written at its edge", c.start.clock());
                }
                let p = [p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0)];
                let anchor = ["start", "center", "end"][value(&look, "valign")[0] as usize % 3];
                head.push_str(&format!(" line:{}%,{anchor} position:{}%", pct(p[1]), pct(p[0])));
            }
            match value(&look, "align")[0] as u8 {
                0 => head.push_str(" align:left"),
                2 => head.push_str(" align:right"),
                _ => {}
            }
            if !s.is_default("color") {
                if let Some(class) = class(&hex_color(&value(s, "color"))) {
                    text = format!("<c.{class}>{text}</c>");
                }
            }
            if !s.is_default("weight") && value(s, "weight")[0] >= BOLD {
                text = format!("<b>{text}</b>");
            }
            if value(s, "italic")[0] > 0.5 {
                text = format!("<i>{text}</i>");
            }
        }
        if !c.speaker.is_empty() {
            let name = c.speaker.replace(['\n', '>'], " ").replace('&', "&amp;").replace('<', "&lt;");
            text = format!("<v {name}>{text}</v>");
        }
        out.push_str(&format!("{head}\n{text}\n\n"));
    }
    out
}
