//! SubRip, with the tags players understand: <i> <b> <u> <s> <font> and {\an8}.
use super::parts::{Look, Rich, hex_color, parse_color, pieces, report_runs};
use super::{BOLD, Cue, CueList, clock, no_empty_lines, parse_clock, report_speakers, report_style, report_weights, set_f, value};
use crate::notes::Notes;
use crate::text;
use pn_base::*;
use pn_model::ParamSet;
use pn_model::rich::TextRun;

pub(super) const TAGGED: [&str; 6] = ["weight", "italic", "color", "position", "align", "valign"];

pub(super) fn read(s: &str, list: &mut CueList, notes: &mut Notes) {
    let lines = text::lines(s);
    let heads: Vec<(usize, Option<(Time, Time, &str)>)> =
        lines.iter().enumerate().filter(|(_, l)| l.contains("-->")).map(|(i, l)| (i, times(l))).collect();
    // the captions of this document have numbers
    let counts = heads.first().is_some_and(|h| h.0 > 0 && is_number(lines[h.0 - 1]));
    for (n, (at, head)) in heads.iter().enumerate() {
        let next = heads.get(n + 1).map_or(lines.len(), |h| h.0);
        // the number of the next caption: alone above its time, after an empty line or (some writers leave those out) right after the text
        let numbered =
            next < lines.len() && next > at + 1 && is_number(lines[next - 1]) && (counts || next < at + 3 || lines[next - 2].trim().is_empty());
        let mut body = &lines[at + 1..if numbered { next - 1 } else { next }];
        // the next number after an empty line, and no time below it: a caption whose time is missing, not text of this one
        let own = at.checked_sub(1).and_then(|i| lines[i].trim().parse::<u64>().ok());
        let lost = own.and_then(|n| (1..body.len()).find(|i| body[i - 1].trim().is_empty() && body[*i].trim().parse::<u64>() == Ok(n + 1)));
        if let Some(i) = lost {
            let line = at + 2 + i;
            notes.dropped("captions without a time", format!("line {line}"));
            list.leave(format!("line {line}"), "has no time (begin --> end)", &body[i + 1..].join(" "));
            body = &body[..i];
        }
        let Some((start, end, rest)) = head else {
            notes.dropped("captions with times that are not times", format!("line {}: {}", at + 1, lines[*at]));
            list.leave(format!("line {}", at + 1), "has a time that cannot be read", lines[*at]);
            continue;
        };
        if end <= start {
            notes.dropped("captions that end before they start", format!("line {}", at + 1));
            list.leave(format!("line {}", at + 1), if end < start { "ends before it begins" } else { "has no length" }, &body.join(" "));
            continue;
        }
        if !rest.trim().is_empty() {
            notes.dropped("SubRip coordinates", format!("line {}", at + 1));
        }
        // a caption may have an empty line; so does one whose number and time are missing, which looks the same
        let blank = |l: &&str| l.trim().is_empty();
        if let Some(gap) = body.iter().skip_while(|l| blank(l)).position(|l| blank(&l)).map(|i| i + body.iter().take_while(|l| blank(l)).count())
            && let Some(i) = (gap..body.len()).find(|i| !body[*i].trim().is_empty())
        {
            notes.assumed("text after an empty line belongs to the caption above it", format!("line {}", at + 2 + i));
        }
        let mut c = Cue { start: *start, end: *end, ..Default::default() };
        markup(&body.join("\n"), &mut c, &format!("line {}", at + 1), notes);
        if c.text.trim().is_empty() {
            notes.dropped("captions without text", format!("line {}", at + 1));
            list.leave(format!("line {}", at + 1), "has no text", lines[*at]);
            continue;
        }
        list.cues.push(c);
    }
}
fn is_number(l: &str) -> bool {
    !l.trim().is_empty() && l.trim().bytes().all(|b| b.is_ascii_digit())
}
/// Start, end and what follows on the line.
fn times(l: &str) -> Option<(Time, Time, &str)> {
    let (a, b) = l.split_once("-->")?;
    let b = b.trim_start();
    let end = b.find(char::is_whitespace).unwrap_or(b.len());
    Some((parse_clock(a)?, parse_clock(&b[..end])?, &b[end..]))
}
/// Text without its tags, whose meaning goes to the style. What is not a known tag is text.
fn markup(s: &str, c: &mut Cue, at: &str, notes: &mut Notes) {
    let mut rich = Rich::default();
    let mut stack: Vec<(String, Look)> = vec![];
    let mut look = Look::default();
    let mut rest = s;
    while let Some(i) = rest.find(['<', '{']) {
        rich.push(&rest[..i], &look);
        let close = if rest.as_bytes()[i] == b'<' { '>' } else { '}' };
        let tag = super::tag(&rest[i + 1..], close);
        let used = match tag {
            Some(t) if close == '>' => html(t, &mut look, &mut stack),
            Some(t) if t.starts_with('\\') => {
                override_tags(t, &mut c.style, at, notes);
                true
            }
            _ => false,
        };
        let skip = if used { tag.map_or(1, |t| t.len() + 2) } else { 1 };
        if !used {
            rich.push(&rest[i..i + 1], &look);
        }
        rest = &rest[i + skip..];
    }
    rich.push(rest, &look);
    rich.finish(c)
}
fn html(tag: &str, look: &mut Look, stack: &mut Vec<(String, Look)>) -> bool {
    let body = tag.trim().trim_end_matches('/');
    let name: String =
        body.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_lowercase();
    if !["i", "b", "u", "s", "em", "strong", "font"].contains(&name.as_str())
        || (name != "font" && body.trim_start_matches('/').trim().len() != name.len())
    {
        return false;
    }
    if body.starts_with('/') {
        // an end tag closes the last one of its name
        if let Some(i) = stack.iter().rposition(|s| s.0 == name) {
            *look = stack[i].1.clone();
            stack.truncate(i);
        }
        return true;
    }
    stack.push((name.clone(), look.clone()));
    match name.as_str() {
        "i" | "em" => look.italic = true,
        "b" | "strong" => look.bold = true,
        "u" => look.underline = true,
        "s" => look.strike = true,
        _ => {
            let attr = |k: &str| {
                let low = body.to_ascii_lowercase();
                let at = low.find(&format!("{k}="))? + k.len() + 1;
                let v = body.get(at..)?;
                Some(match v.chars().next() {
                    Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or("").to_string(),
                    _ => v.split_whitespace().next().unwrap_or("").to_string(),
                })
            };
            if let Some(c) = attr("color").and_then(|c| parse_color(&c)) {
                look.color = Some(c);
            }
            if let Some(f) = attr("face").filter(|f| !f.is_empty()) {
                look.font = Some(f);
            }
        }
    }
    true
}
/// {\an8}, {\i1} and the like, which some SubRip files borrow.
fn override_tags(t: &str, style: &mut ParamSet, at: &str, notes: &mut Notes) {
    for tag in t.split('\\').filter(|x| !x.is_empty()) {
        match tag.strip_prefix("an").and_then(|n| n.trim().parse::<u8>().ok()) {
            Some(n @ 1..=9) => place(n, style),
            _ => {
                notes.dropped(&format!("override tag '\\{}'", tag.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>()), at)
            }
        }
    }
}
/// A part that looks different, in its tags.
fn piece(t: &str, r: &TextRun) -> String {
    let mut t = t.to_string();
    if let Some(c) = &r.color {
        t = format!("<font color=\"#{}\">{t}</font>", hex_color(c));
    }
    for (on, tag) in [(r.weight.is_some_and(|w| w >= BOLD), "b"), (r.italic == Some(true), "i"), (r.underline == Some(true), "u"), (r.strike == Some(true), "s")] {
        if on {
            t = format!("<{tag}>{t}</{tag}>");
        }
    }
    t
}
/// Numeric keypad placement: 2 is the usual place, bottom center.
pub(super) fn place(n: u8, style: &mut ParamSet) {
    let (col, row) = ((n - 1) % 3, (n - 1) / 3);
    if n == 2 {
        return;
    }
    set_f(style, "align", col as f32);
    set_f(style, "valign", (2 - row) as f32);
    let x = [0.05, 0.5, 0.95][col as usize];
    let y = [0.93, 0.5, 0.07][row as usize];
    super::set(style, "position", [x, y, 0.0, 0.0]);
}
/// The keypad number of a style that has a place of its own.
pub(super) fn keypad(s: &ParamSet) -> Option<u8> {
    if s.is_default("position") && s.is_default("valign") && s.is_default("align") {
        return None;
    }
    let row = 2 - value(s, "valign")[0] as u8;
    Some(row * 3 + value(s, "align")[0] as u8 + 1)
}
pub(super) fn write(list: &CueList, plain: bool, notes: &mut Notes) -> String {
    if plain {
        report_style(list, &[], notes);
        report_runs(list, &[], notes);
    } else {
        report_runs(list, &["weight", "italic", "color", "underline", "strike"], notes);
        report_style(list, &TAGGED, notes);
        report_weights(list, true, notes);
        for (c, look) in list.cues.iter().map(|c| (c, list.look(c))).filter(|(_, l)| !l.is_default("position")) {
            let mut back = ParamSet::default();
            place(keypad(&look).unwrap_or(2), &mut back);
            if value(&back, "position") != value(&look, "position") {
                notes.approximated("caption positions: written as one of nine places", c.start.clock());
            }
        }
    }
    report_speakers(list, notes);
    let mut out = String::new();
    for (i, c) in list.cues.iter().enumerate() {
        let parts = if plain || c.runs.is_empty() { c.text.clone() } else { pieces(c).iter().map(|(t, r)| piece(t, r)).collect() };
        let mut text = no_empty_lines(&parts, notes);
        if text.contains("-->") {
            notes.approximated("\"-->\" in a caption: written as an arrow", c.start.clock());
            text = text.replace("-->", "→");
        }
        if !plain {
            text = tagged(&text, &list.look(c));
        }
        out.push_str(&format!("{}\n{} --> {}\n{text}\n\n", i + 1, clock(c.start, ','), clock(c.end, ',')));
    }
    out
}
fn tagged(text: &str, s: &ParamSet) -> String {
    let mut t = text.to_string();
    if !s.is_default("color") {
        t = format!("<font color=\"#{}\">{t}</font>", hex_color(&value(s, "color")));
    }
    if !s.is_default("weight") && value(s, "weight")[0] >= BOLD {
        t = format!("<b>{t}</b>");
    }
    if value(s, "italic")[0] > 0.5 {
        t = format!("<i>{t}</i>");
    }
    if let Some(n) = keypad(s).filter(|n| *n != 2) {
        t = format!("{{\\an{n}}}{t}");
    }
    t
}
