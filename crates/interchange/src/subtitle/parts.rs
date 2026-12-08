//! Styled text inside a cue: what holds for all of it becomes title parameters, what parts of it have becomes runs.
use super::{BOLD, Cue, CueList, set, set_f, state, value};
use crate::notes::Notes;
use pn_model::rich::TextRun;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Look {
    pub bold: bool,
    /// A number, where one was said for all captions.
    pub weight: Option<f32>,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<[f32; 4]>,
    pub font: Option<String>,
    /// pt at 1080 lines.
    pub size: Option<f32>,
    /// What is behind the letters.
    pub back: Option<[f32; 4]>,
    /// How they are read.
    pub ruby: String,
}
#[derive(Debug, Default)]
pub(super) struct Rich {
    pub text: String,
    /// Where (in bytes) the text begins to look like this; spaces look like what is before them.
    runs: Vec<(usize, Look)>,
}
impl Rich {
    pub fn push(&mut self, s: &str, look: &Look) {
        if !s.trim().is_empty() && self.runs.last().map(|r| &r.1) != Some(look) {
            self.runs.push((self.text.len(), look.clone()));
        }
        self.text.push_str(s);
    }
    pub fn any(&self, f: fn(&Look) -> bool) -> bool {
        self.runs.iter().any(|r| f(&r.1))
    }
    /// Adds what all of it has to the style of the cue, and what parts of it have to its runs; its text is trimmed.
    pub fn finish(self, c: &mut Cue) {
        self.over(&Look::default(), c)
    }
    /// The same over a style that is slanted or bold already.
    pub fn over(self, base: &Look, c: &mut Cue) {
        let all = |f: fn(&Look) -> bool| !self.runs.is_empty() && self.runs.iter().all(|r| f(&r.1));
        let (bold, italic) = (all(|l| l.bold), all(|l| l.italic));
        if bold {
            set_f(&mut c.style, "weight", BOLD);
        }
        if italic {
            set_f(&mut c.style, "italic", 1.0);
        }
        // of what has more than two values, the cue has that of most of its letters
        let long = |k: usize| self.text[self.runs[k].0..self.runs.get(k + 1).map_or(self.text.len(), |n| n.0)].chars().filter(|c| !c.is_whitespace()).count();
        let most = |same: fn(&Look, &Look) -> bool| {
            let sum = |k: usize| (0..self.runs.len()).filter(|i| same(&self.runs[*i].1, &self.runs[k].1)).map(long).sum::<usize>();
            (0..self.runs.len()).rev().max_by_key(|k| sum(*k)).map(|k| self.runs[k].1.clone()).unwrap_or_default()
        };
        let (colour, font, size, back) = (most(|a, b| a.color == b.color).color, most(|a, b| a.font == b.font).font, most(|a, b| a.size == b.size).size, most(|a, b| a.back == b.back).back);
        if let Some(x) = colour {
            state(&mut c.style, "color", x);
        }
        if let Some(f) = &font {
            c.style.set_text("font", f);
        }
        if let Some(s) = size {
            set_f(&mut c.style, "size", s);
        }
        if let Some(b) = back {
            set_f(&mut c.style, "box", 1.0);
            set(&mut c.style, "box_color", b);
        }
        let points = value(&c.style, "size")[0].max(1.0);
        let run = |l: &Look| TextRun {
            weight: (!bold && l.bold != base.bold).then_some(if l.bold { BOLD } else { 400.0 }),
            italic: (!italic && l.italic != base.italic).then_some(l.italic),
            color: (l.color != colour).then(|| l.color.unwrap_or([1.0; 4])),
            font: l.font.clone().filter(|_| l.font != font).unwrap_or_default(),
            size: (l.size != size).then(|| (l.size.unwrap_or(points) / points).clamp(0.1, 10.0)).filter(|k| (k - 1.0).abs() > 0.004),
            underline: l.underline.then_some(true),
            strike: l.strike.then_some(true),
            highlight: l.back.filter(|_| l.back != back),
            ruby: l.ruby.clone(),
            ..Default::default()
        };
        // lines keep their inner spaces, not those at their ends
        let mut kept: Vec<(usize, char)> = vec![];
        for (at, ch) in self.text.char_indices() {
            if ch == '\n' {
                while kept.last().is_some_and(|x| matches!(x.1, ' ' | '\t' | '\r')) {
                    kept.pop();
                }
            }
            if !(ch == '\n' && kept.is_empty()) {
                kept.push((at, ch));
            }
        }
        while kept.last().is_some_and(|x| x.1.is_whitespace()) {
            kept.pop();
        }
        c.text = kept.iter().map(|x| x.1).collect();
        for (k, (from, l)) in self.runs.iter().enumerate() {
            let at = |b: usize| kept.partition_point(|x| x.0 < b) as u32;
            let (a, z) = (if k == 0 { 0 } else { at(*from) }, self.runs.get(k + 1).map_or(kept.len() as u32, |n| at(n.0)));
            let r = TextRun { from: a, to: z, ..run(l) };
            if a < z && !r.is_plain() {
                c.runs.push(r);
            }
        }
    }
}
/// The pieces of a cue that look different from each other, with what makes them so.
pub(super) fn pieces(c: &Cue) -> Vec<(String, TextRun)> {
    let chars: Vec<char> = c.text.chars().collect();
    let n = chars.len() as u32;
    let runs = pn_model::rich::normal(&c.runs, n);
    let mut cuts: Vec<u32> = runs.iter().flat_map(|r| [r.from.min(n), r.to.min(n)]).chain([0, n]).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let piece = |w: &[u32]| (chars[w[0] as usize..w[1] as usize].iter().collect(), pn_model::rich::look_at(&runs, w[0]));
    cuts.windows(2).map(piece).collect()
}
/// What of the looks of parts a format has no word for. `carried`: those that it has.
pub(super) fn report_runs(list: &CueList, carried: &[&str], notes: &mut Notes) {
    for c in &list.cues {
        for r in &c.runs {
            let has = [
                ("weight", r.weight.is_some()),
                ("italic", r.italic.is_some()),
                ("color", r.color.is_some()),
                ("font", !r.font.is_empty()),
                ("size", r.size.is_some()),
                ("underline", r.underline == Some(true)),
                ("strike", r.strike == Some(true)),
                ("highlight", r.highlight.is_some()),
                ("ruby", !r.ruby.is_empty()),
                ("", r.stroke_color.is_some() || r.tracking.is_some() || r.baseline.is_some() || !r.features.is_empty() || r.emphasis == Some(true) || r.combine == Some(true) || !r.image.is_empty()),
            ];
            for (what, _) in has.into_iter().filter(|h| h.1 && !carried.contains(&h.0)) {
                notes.dropped(
                    match what {
                        "underline" => "underlined captions",
                        "strike" => "struck out captions",
                        _ => "styles of parts of a caption",
                    },
                    c.start.clock(),
                );
            }
        }
    }
}
/// "#rgb", "#rrggbb", "#rrggbbaa", "rgb(r, g, b)", "rgba(…)" or one of the names of TTML 1, 8.3.10 (those of HTML 4, with two more for cyan and magenta), and orange.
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
        "maroon" => "800000",
        "purple" => "800080",
        "olive" => "808000",
        "navy" => "000080",
        "teal" => "008080",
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
        let mut c = Cue::default();
        let mut r = Rich::default();
        let i = Look { italic: true, ..Default::default() };
        r.push("a ", &i);
        r.push("\n", &Look::default());
        r.push(" b  ", &i);
        r.finish(&mut c);
        assert_eq!(c.text, "a\n b");
        assert!(!c.style.is_default("italic") && c.runs.is_empty());
        let mut c = Cue::default();
        let mut r = Rich::default();
        r.push("\n  plain ", &Look::default());
        r.push("slanted ", &i);
        r.push("red", &Look { color: Some([1.0, 0.0, 0.0, 1.0]), underline: true, ..Default::default() });
        r.push("  \n", &Look::default());
        r.finish(&mut c);
        assert_eq!((c.text.as_str(), c.style.is_empty()), ("  plain slanted red", true));
        let got: Vec<(String, Option<bool>, Option<bool>, bool)> = pieces(&c).into_iter().map(|(t, r)| (t, r.italic, r.underline, r.color.is_some())).collect();
        assert_eq!(got, [("  plain ".into(), None, None, false), ("slanted ".into(), Some(true), None, false), ("red".into(), None, Some(true), true)]);
    }
}
