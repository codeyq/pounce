//! Styled text inside a cue. Pounce styles a whole caption, so what holds for all of it becomes title parameters and the rest is reported.
use super::{BOLD, set_f, state};
use crate::notes::Notes;
use pn_model::ParamSet;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Look {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<[f32; 4]>,
    pub font: Option<String>,
    /// pt at 1080 lines.
    pub size: Option<f32>,
}
#[derive(Debug, Default)]
pub(super) struct Rich {
    pub text: String,
    runs: Vec<Look>,
}
impl Rich {
    pub fn push(&mut self, s: &str, look: &Look) {
        self.text.push_str(s);
        if !s.trim().is_empty() && self.runs.last() != Some(look) {
            self.runs.push(look.clone());
        }
    }
    pub fn any(&self, f: fn(&Look) -> bool) -> bool {
        self.runs.iter().any(f)
    }
    /// Adds what all runs agree on to `style`; returns the trimmed text.
    pub fn finish(self, style: &mut ParamSet, at: &str, notes: &mut Notes) -> String {
        let all = |f: fn(&Look) -> bool| !self.runs.is_empty() && self.runs.iter().all(f);
        let any = |f: fn(&Look) -> bool| self.any(f);
        let first = self.runs.first().cloned().unwrap_or_default();
        if all(|l| l.bold) {
            set_f(style, "weight", BOLD);
        }
        if all(|l| l.italic) {
            set_f(style, "italic", 1.0);
        }
        let same = |f: fn(&Look, &Look) -> bool| self.runs.iter().all(|r| f(r, &first));
        if let Some(c) = first.color.filter(|_| same(|a, b| a.color == b.color)) {
            state(style, "color", c);
        }
        if let Some(f) = first.font.as_deref().filter(|_| same(|a, b| a.font == b.font)) {
            style.set_text("font", f);
        }
        if let Some(s) = first.size.filter(|_| same(|a, b| a.size == b.size)) {
            set_f(style, "size", s);
        }
        let partial = (any(|l| l.bold) && !all(|l| l.bold))
            || (any(|l| l.italic) && !all(|l| l.italic))
            || !same(|a, b| (&a.color, &a.font, a.size) == (&b.color, &b.font, b.size));
        if partial {
            notes.dropped("styles of parts of a caption", at);
        }
        for (on, what) in [(any(|l| l.underline), "underlined captions"), (any(|l| l.strike), "struck out captions")] {
            if on {
                notes.dropped(what, at);
            }
        }
        // lines keep their inner spaces, not those at their ends
        let lines: Vec<&str> = self.text.split('\n').map(|l| l.trim_end_matches([' ', '\t', '\r'])).collect();
        lines.join("\n").trim_matches('\n').trim_end().to_string()
    }
}
/// "#rgb", "#rrggbb", "#rrggbbaa", "rgb(r, g, b)", "rgba(…)" or one of the basic names.
pub(super) fn parse_color(s: &str) -> Option<[f32; 4]> {
    let s = s.trim().trim_matches(['"', '\'']).to_ascii_lowercase();
    if let Some(h) = s.strip_prefix('#') {
        return hex(h);
    }
    if let Some(list) = s.strip_prefix("rgba(").or(s.strip_prefix("rgb(")).and_then(|l| l.strip_suffix(')')) {
        let v: Vec<f32> = list.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let byte = |x: f32| (x / 255.0).clamp(0.0, 1.0);
        return match v[..] {
            [r, g, b] => Some([byte(r), byte(g), byte(b), 1.0]),
            // TTML counts alpha to 255, CSS to 1
            [r, g, b, a] => Some([byte(r), byte(g), byte(b), if a > 1.0 { byte(a) } else { a.max(0.0) }]),
            _ => None,
        };
    }
    let rgb = match s.as_str() {
        "white" => "ffffff",
        "black" => "000000",
        "red" => "ff0000",
        "lime" => "00ff00",
        "green" => "008000",
        "blue" => "0000ff",
        "yellow" => "ffff00",
        "cyan" | "aqua" => "00ffff",
        "magenta" | "fuchsia" => "ff00ff",
        "silver" => "c0c0c0",
        "gray" | "grey" => "808080",
        "orange" => "ffa500",
        "transparent" => "00000000",
        s if s.len() == 6 => s,
        _ => return None,
    };
    hex(rgb)
}
fn hex(h: &str) -> Option<[f32; 4]> {
    if !h.is_ascii() {
        return None;
    }
    let wide: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.into() };
    let byte = |i: usize| u8::from_str_radix(wide.get(i..i + 2)?, 16).ok().map(|b| b as f32 / 255.0);
    match wide.len() {
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 1.0]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}
/// "rrggbb", with "aa" when not opaque.
pub(super) fn hex_color(c: &[f32; 4]) -> String {
    let b = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
    if b[3] == 255 { format!("{:02x}{:02x}{:02x}", b[0], b[1], b[2]) } else { format!("{:02x}{:02x}{:02x}{:02x}", b[0], b[1], b[2], b[3]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colors() {
        for (s, want) in [
            ("#ff8000", Some("ff8000")),
            ("#f80", Some("ff8800")),
            ("\"Yellow\"", Some("ffff00")),
            ("rgba(255, 0, 0, 128)", Some("ff000080")),
            ("rgb(1,2,3)", Some("010203")),
            ("ff0000", Some("ff0000")),
            ("#ééé", None),
            ("nonsense", None),
            ("", None),
        ] {
            assert_eq!(parse_color(s).map(|c| hex_color(&c)).as_deref(), want, "{s}");
        }
    }
    #[test]
    fn whole_and_partial() {
        let (mut s, mut n) = (ParamSet::default(), Notes::default());
        let mut r = Rich::default();
        let i = Look { italic: true, ..Default::default() };
        r.push("a ", &i);
        r.push("\n", &Look::default());
        r.push(" b  ", &i);
        assert_eq!(r.finish(&mut s, "", &mut n), "a\n b");
        assert!(!s.is_default("italic") && n.into_vec().is_empty());
        let (mut s, mut n) = (ParamSet::default(), Notes::default());
        let mut r = Rich::default();
        r.push("a", &Look { bold: true, underline: true, ..Default::default() });
        r.push("b", &Look::default());
        r.finish(&mut s, "", &mut n);
        assert!(s.is_empty());
        assert_eq!(n.into_vec().len(), 2);
    }
}
