//! Subtitles of a reel: the SubtitleReel of SMPTE ST 428-7:2014 (in a timed text track file, ST 429-5) and the DCSubtitle of an Interop
//! package (version 1.0, a file of its own beside its font); of a master IMSC 1.1 text. Each with its place, size, colour and slant (`Line`,
//! `Span`), one Text element a line, at most six (ST 429-2 8.5.5). A cinema has one font, loaded once (ST 429-2 8.5.2); a master names it.
use crate::Id;
use crate::xml::{Writer, escape};

/// Where the x of a line is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}
/// Words of a line that look alike.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub italic: bool,
    pub bold: bool,
    pub underline: bool,
    /// Red, green, blue and opacity, as sRGB (ST 429-2 8.5.3).
    pub colour: [u8; 4],
    /// An em, of the picture's height.
    pub size: f64,
    /// More room between its letters, in ems.
    pub spacing: f64,
    /// How it is read: smaller, above it (of a column: at its right).
    pub ruby: String,
}
impl Span {
    /// White, 42 points (ST 428-7 4.2.2: a picture is 792 of them high).
    pub fn plain(text: &str) -> Span {
        Span { text: text.into(), italic: false, bold: false, underline: false, colour: [255; 4], size: 42.0 / POINTS, spacing: 0.0, ruby: String::new() }
    }
    fn looks_like(&self, o: &Span) -> bool {
        (self.italic, self.bold, self.underline, self.colour, points(self.size), self.spacing) == (o.italic, o.bold, o.underline, o.colour, points(o.size), o.spacing)
    }
}
/// A line of a subtitle: its place in parts of the picture's width and height, from the left and from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub spans: Vec<Span>,
    pub align: Align,
    pub x: f64,
    /// Its baseline; of a column its top.
    pub y: f64,
    /// A column, from top to bottom: `x` is its middle.
    pub vertical: bool,
}
impl Line {
    fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}
/// A shadow of letters: its colour, how far it lies to the right and down, and how soft it is, in ems.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub colour: [u8; 4],
    pub offset: [f64; 2],
    pub blur: f64,
}
/// A subtitle of a reel: frames from the beginning of the reel, its lines from top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub from: i64,
    pub to: i64,
    pub lines: Vec<Line>,
    /// The line around its letters: colour, thickness in ems.
    pub border: Option<([u8; 4], f64)>,
    /// A cinema shows one where there is no border (ST 428-7 Table 9: one or the other).
    pub shadow: Option<Shadow>,
    /// Frames that it takes to come and to go.
    pub fade: (i64, i64),
    /// The family of its font; "": any without serifs.
    pub font: String,
    /// A field behind its letters.
    pub field: Option<[u8; 4]>,
}
/// Points of a picture's height (ST 428-7 4.2.2).
pub const POINTS: f64 = 792.0;
/// Where plain subtitles stand: the lowest baseline, and the distance of two, in parts of the picture's height.
const BOTTOM: f64 = 0.92;
const LINE: f64 = 0.06;
impl Cue {
    /// White text with a black border at the bottom of the picture.
    pub fn plain(from: i64, to: i64, text: &str) -> Cue {
        let ls: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(6).collect();
        let n = ls.len();
        let line = |(i, l): (usize, &&str)| Line {
            spans: vec![Span::plain(l)],
            align: Align::Center,
            x: 0.5,
            y: BOTTOM - LINE * (n - 1 - i) as f64,
            vertical: false,
        };
        Cue {
            from,
            to,
            lines: ls.iter().enumerate().map(line).collect(),
            border: Some(([0, 0, 0, 255], 0.05)),
            shadow: None,
            fade: (0, 0),
            font: String::new(),
            field: None,
        }
    }
    /// The part of it in frames `at .. at + frames`, counted from there. It comes where it begins and goes where it ends: where it stands over the end of a reel it
    /// does neither.
    pub fn within(&self, at: i64, frames: i64) -> Cue {
        let (from, to) = ((self.from - at).max(0), (self.to - at).min(frames));
        let long = (to - from).max(0);
        let fade = match (self.from >= at, self.to <= at + frames) {
            (true, true) => self.fade,
            (begins, ends) => (if begins { self.fade.0.min(long as _) } else { 0 }, if ends { self.fade.1.min(long as _) } else { 0 }),
        };
        Cue { from, to, fade, ..self.clone() }
    }
}
/// The namespace of ST 428-7:2014 (its schema, DCDMSubtitle-2014).
pub const NAMESPACE: &str = "http://www.smpte-ra.org/schemas/428-7/2014/DCST";

/// HH:MM:SS:EE at a whole time code rate (ST 428-7 5.4.3: edit units of TimeCodeRate).
fn timecode(frames: i64, rate: u32) -> String {
    let r = rate.max(1) as i64;
    let f = frames.max(0);
    format!("{:02}:{:02}:{:02}:{:02}", f / r / 3600, f / r / 60 % 60, f / r % 60, f % r)
}
/// Ticks of 4 ms (the DCSubtitle of Interop).
fn ticks_of(frames: i64, rate: (u32, u32)) -> i64 {
    (frames.max(0) as i128 * 250 * rate.1 as i128 / rate.0.max(1) as i128) as i64
}
/// HH:MM:SS:TTT in those.
fn ticks(frames: i64, rate: (u32, u32)) -> String {
    let t = ticks_of(frames, rate);
    format!("{:02}:{:02}:{:02}:{:03}", t / 250 / 3600, t / 250 / 60 % 60, t / 250 % 60, t % 250)
}
/// Whole points, as the schemas have them.
fn points(size: f64) -> i64 {
    ((size * POINTS).round() as i64).clamp(1, 792)
}
fn argb(c: [u8; 4]) -> String {
    format!("{:02X}{:02X}{:02X}{:02X}", c[3], c[0], c[1], c[2])
}
fn percent(v: f64) -> String {
    let s = format!("{:.2}", v.clamp(-100.0, 100.0));
    s.trim_end_matches('0').trim_end_matches('.').replace("-0", if v > -0.005 { "0" } else { "-0" })
}
/// The cues of a reel that are shown: those with text and a time, at most six lines of each.
pub fn shown(cues: &[Cue]) -> Vec<Cue> {
    cues.iter()
        .map(|c| Cue { lines: c.lines.iter().filter(|l| !l.text().trim().is_empty()).take(6).cloned().collect(), ..c.clone() })
        .filter(|c| c.to > c.from && !c.lines.is_empty())
        .collect()
}
/// What a reel of subtitles says of itself.
pub struct Reel<'a> {
    pub id: Id,
    pub title: &'a str,
    pub number: u32,
    /// RFC 5646.
    pub language: &'a str,
    /// Frames a second, as a fraction (a whole number of them in a DCP: ST 429-2 8.2).
    pub rate: (u32, u32),
    pub issued: &'a str,
    pub cues: &'a [Cue],
    /// Frames of the reel.
    pub duration: i64,
}
/// Attributes of a Font element (ST 428-7 6.4) for a piece of text; `smpte`: the names of SMPTE, else those of Interop.
fn look(s: &Span, smpte: bool) -> Vec<(&'static str, String)> {
    let yes = |b: bool| if b { "yes" } else { "no" }.to_string();
    let mut v = vec![
        ("Size", points(s.size).to_string()),
        ("Color", argb(s.colour)),
        ("Italic", yes(s.italic)),
        (if smpte { "Underline" } else { "Underlined" }, yes(s.underline)),
        ("Weight", if s.bold { "bold" } else { "normal" }.into()),
    ];
    // (the documents of Interop do not know it)
    if smpte {
        v.push(("Spacing", format!("{:.3}", s.spacing.max(-1.0))));
    }
    v
}
/// A piece of text in its element, with what is different about it: a reading (ST 428-7 6.5: straight inside of the Text), a Font, or the words themselves.
fn piece(s: &Span, first: &Span, smpte: bool) -> String {
    let t = escape(&s.text);
    match () {
        _ if !s.ruby.is_empty() => format!("<Ruby><Rb>{t}</Rb><Rt>{}</Rt></Ruby>", escape(&s.ruby)),
        _ if s.looks_like(first) => t,
        _ => {
            let a: String = look(s, smpte).iter().map(|(k, v)| format!(" {k}=\"{v}\"")).collect();
            format!("<Font{a}>{t}</Font>")
        }
    }
}
/// The list of subtitles of a cinema: a Font element around those that look alike, a Text element a line, a Font element inside of it where words
/// look different.
fn list(w: &mut Writer, r: &Reel, smpte: bool) {
    let mut open: Option<Vec<(&'static str, String)>> = None;
    for (k, c) in shown(r.cues).iter().enumerate() {
        let first = c.lines.iter().flat_map(|l| &l.spans).max_by_key(|s| s.text.chars().count()).cloned().unwrap_or_else(|| Span::plain(""));
        let mut font = vec![(if smpte { "ID" } else { "Id" }, "font".to_string())];
        font.extend(look(&first, smpte));
        let (effect, colour, thick) = match (c.border, c.shadow) {
            (Some((colour, thick)), _) => ("border", colour, thick),
            (None, Some(s)) => ("shadow", s.colour, s.offset[0].abs().max(s.offset[1].abs())),
            _ => ("none", [0, 0, 0, 255], 0.0),
        };
        font.extend([("Effect", effect.to_string()), ("EffectColor", argb(colour))]);
        // (the documents of Interop do not know it)
        if smpte {
            font.push(("EffectSize", format!("{:.3}", thick.clamp(0.0, 1.0))));
        }
        if open.as_ref() != Some(&font) {
            if open.is_some() {
                w.close();
            }
            let a: Vec<(&str, &str)> = font.iter().map(|x| (x.0, x.1.as_str())).collect();
            w.open("Font", &a);
            open = Some(font);
        }
        let tc = (r.rate.0 / r.rate.1.max(1)).max(1);
        let spot = (k + 1).to_string();
        let time = |f: i64| if smpte { timecode(f, tc) } else { ticks(f, r.rate) };
        // (both halves of a short one at most)
        let fade = |f: i64| {
            let f = f.clamp(0, (c.to - c.from) / 2);
            if smpte { timecode(f, tc) } else { ticks_of(f, r.rate).min(249).to_string() }
        };
        let (tin, tout, up, down) = (time(c.from), time(c.to), fade(c.fade.0), fade(c.fade.1));
        w.open("Subtitle", &[("SpotNumber", &spot), ("TimeIn", &tin), ("TimeOut", &tout), ("FadeUpTime", &up), ("FadeDownTime", &down)]);
        for l in &c.lines {
            // ST 428-7 Tables 4 and 6: from the edge that is nearer
            let em = first.size;
            let y = if l.vertical { l.y + 0.88 * em } else { l.y };
            let (valign, v) = if y < 0.5 || l.vertical { ("top", y) } else { ("bottom", 1.0 - y) };
            let (halign, h) = match l.align {
                _ if l.vertical => ("center", l.x - 0.5),
                Align::Left => ("left", l.x),
                Align::Center => ("center", l.x - 0.5),
                Align::Right => ("right", 1.0 - l.x),
            };
            let (v, h) = (percent(v.max(0.0) * 100.0), percent(h * 100.0));
            let n = if smpte { ["Valign", "Vposition", "Halign", "Hposition"] } else { ["VAlign", "VPosition", "HAlign", "HPosition"] };
            let mut a = vec![(n[0], valign), (n[1], &*v), (n[2], halign), (n[3], &*h)];
            match (smpte, l.vertical) {
                (true, true) => a.push(("Direction", "ttb")),
                (true, false) => a.push(("Direction", "ltr")),
                (false, true) => a.push(("Direction", "vertical")),
                _ => {}
            }
            w.line("Text", &a, &l.spans.iter().map(|s| piece(s, &first, smpte)).collect::<String>());
        }
        w.close();
    }
    if open.is_some() {
        w.close();
    }
}
/// ST 428-7:2014: the document whose font is the resource `font` of its track file.
pub fn smpte(r: &Reel, font: Id) -> String {
    let tc = (r.rate.0 / r.rate.1.max(1)).max(1);
    let mut w = Writer::default();
    w.open("SubtitleReel", &[("xmlns", NAMESPACE)]);
    w.leaf("Id", &r.id.urn());
    w.leaf("ContentTitleText", r.title);
    // (without its zone: what libdcp's verifier asks of the IssueDate of subtitles)
    w.leaf("IssueDate", r.issued.trim_end_matches("+00:00"));
    w.leaf("ReelNumber", &r.number.to_string());
    w.leaf("Language", r.language);
    w.leaf("EditRate", &format!("{} {}", r.rate.0, r.rate.1));
    w.leaf("TimeCodeRate", &tc.to_string());
    w.leaf("StartTime", "00:00:00:00");
    w.leaf("DisplayType", "MainSubtitle");
    w.leaf_with("LoadFont", &[("ID", "font")], &font.urn());
    w.open("SubtitleList", &[]);
    list(&mut w, r, true);
    w.finish()
}
/// The DCSubtitle of Interop, whose font is the file `font_file` beside it.
pub fn interop(r: &Reel, font_file: &str) -> String {
    let mut w = Writer::default();
    w.open("DCSubtitle", &[("Version", "1.0")]);
    w.leaf("SubtitleID", &r.id.to_string());
    w.leaf("MovieTitle", r.title);
    w.leaf("ReelNumber", &r.number.to_string());
    w.leaf("Language", r.language);
    w.leaf_with("LoadFont", &[("Id", "font"), ("URI", font_file)], "");
    list(&mut w, r, false);
    w.finish()
}

/// The profile of IMSC 1.1 text (W3C TTML Profiles for Internet Media Subtitles and Captions 1.1).
pub const IMSC: &str = "http://www.w3.org/ns/ttml/profile/imsc1.1/text";
/// Rows of cells that a picture is high: a font of 100 % is one of them (TTML2 tts:fontSize).
const CELLS: f64 = 24.0;
/// Baselines of two lines apart, in ems, where a subtitle has one line alone.
const LEADING: f64 = 1.25;
/// Subtitles as IMSC 1.1 text: times in frames; a region for every place, in which the lines stand from its nearer edge (tts:displayAlign); lines
/// break where they do on the timeline (tts:wrapOption).
pub fn imsc(cues: &[Cue], rate: (u32, u32), language: &str, title: &str) -> String {
    // (a rate of 1001 is a whole one with a multiplier)
    let (whole, multiplier) = if rate.1 == 1001 { (rate.0 / 1000, "1000 1001") } else { (rate.0 / rate.1.max(1), "1 1") };
    let cues = shown(cues);
    let mut w = Writer::default();
    w.open(
        "tt",
        &[
            ("xmlns", "http://www.w3.org/ns/ttml"),
            ("xmlns:ttm", "http://www.w3.org/ns/ttml#metadata"),
            ("xmlns:ttp", "http://www.w3.org/ns/ttml#parameter"),
            ("xmlns:tts", "http://www.w3.org/ns/ttml#styling"),
            ("xml:lang", language),
            ("ttp:contentProfiles", IMSC),
            ("ttp:timeBase", "media"),
            ("ttp:frameRate", &whole.to_string()),
            ("ttp:frameRateMultiplier", multiplier),
            ("ttp:cellResolution", "40 24"),
        ],
    );
    w.open("head", &[]);
    w.open("metadata", &[]);
    w.leaf("ttm:title", title);
    w.close();
    w.open("layout", &[]);
    let mut regions: Vec<Vec<(&'static str, String)>> = vec![];
    let mut of = vec![];
    for c in &cues {
        let r = region(c);
        let k = regions.iter().position(|x| *x == r).unwrap_or_else(|| {
            regions.push(r);
            regions.len() - 1
        });
        of.push(format!("r{}", k + 1));
    }
    for (k, r) in regions.iter().enumerate() {
        let id = format!("r{}", k + 1);
        let mut a: Vec<(&str, &str)> = vec![("xml:id", &id)];
        a.extend(r.iter().map(|x| (x.0, x.1.as_str())));
        w.leaf_with("region", &a, "");
    }
    w.close();
    w.close();
    w.open("body", &[]);
    w.open("div", &[]);
    for (c, region) in cues.iter().zip(&of) {
        let first = &c.lines[0].spans[0];
        let family = match c.font.as_str() {
            "" => "proportionalSansSerif".to_string(),
            f => format!("'{}', proportionalSansSerif", f.replace(['\'', '\\'], "")),
        };
        let size = format!("{}%", percent_of(first.size * CELLS));
        // (the distance of its baselines)
        let apart = match c.lines[..] {
            [ref a, ref b, ..] if !a.vertical => (b.y - a.y) / first.size,
            [ref a, ref b, ..] => (a.x - b.x).abs() * 16.0 / 9.0 / first.size,
            _ => LEADING,
        };
        let height = format!("{}%", percent_of(apart.clamp(0.8, 4.0)));
        let (begin, end) = (format!("{}f", c.from.max(0)), format!("{}f", c.to));
        w.open(
            "p",
            &[
                ("begin", &begin),
                ("end", &end),
                ("region", region),
                ("tts:fontFamily", &family),
                ("tts:fontSize", &size),
                ("tts:lineHeight", &height),
                ("tts:wrapOption", "noWrap"),
            ],
        );
        for (i, l) in c.lines.iter().enumerate() {
            if i > 0 {
                w.leaf("br", "");
            }
            for s in &l.spans {
                let mut a = vec![("tts:color", css(s.colour))];
                // (IMSC 1.1: an outline of at most 10 % of the font's size)
                if let Some((colour, thick)) = c.border {
                    a.push(("tts:textOutline", format!("{} {}%", css(colour), percent_of(thick.clamp(0.0, 0.1)))));
                }
                if let Some(x) = c.shadow {
                    let [r, d] = x.offset.map(percent_of);
                    a.push(("tts:textShadow", format!("{r}% {d}% {}% {}", percent_of(x.blur.max(0.0)), css(x.colour))));
                }
                if s.italic {
                    a.push(("tts:fontStyle", "italic".into()));
                }
                if s.bold {
                    a.push(("tts:fontWeight", "bold".into()));
                }
                if s.underline {
                    a.push(("tts:textDecoration", "underline".into()));
                }
                if (s.size - first.size).abs() > 1e-4 {
                    a.push(("tts:fontSize", format!("{}%", percent_of(s.size / first.size))));
                }
                if let Some(f) = c.field {
                    a.push(("tts:backgroundColor", css(f)));
                }
                let a: Vec<(&str, &str)> = a.iter().map(|x| (x.0, x.1.as_str())).collect();
                // (IMSC 1.1 has the ruby of TTML2: a container with what is read and how)
                let inner = match s.ruby.as_str() {
                    "" => escape(&s.text),
                    r => format!("<span tts:ruby=\"container\"><span tts:ruby=\"base\">{}</span><span tts:ruby=\"text\">{}</span></span>", escape(&s.text), escape(r)),
                };
                w.line("span", &a, &inner);
            }
        }
        w.close();
    }
    w.finish()
}
fn css(c: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
}
fn percent_of(part: f64) -> String {
    percent_free(part * 100.0)
}
fn percent_free(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
/// The region that a subtitle stands in: as wide as its alignment lets it be, its lowest line on the region's bottom, or its highest on the top.
fn region(c: &Cue) -> Vec<(&'static str, String)> {
    let size = c.lines[0].spans[0].size;
    let (a, b) = (&c.lines[0], &c.lines[c.lines.len() - 1]);
    let pair = |x: f64, y: f64| format!("{}% {}%", percent_of(x.clamp(0.0, 1.0)), percent_of(y.clamp(0.0, 1.0)));
    if a.vertical {
        // (columns from right to left, from their top on)
        let (l, r) = ((b.x - 0.6 * size).max(0.0), (a.x + 0.6 * size).min(1.0));
        return vec![
            ("tts:origin", pair(l, a.y)),
            ("tts:extent", pair(r - l, 1.0 - a.y)),
            ("tts:displayAlign", "before".into()),
            ("tts:textAlign", "start".into()),
            ("tts:writingMode", "tbrl".into()),
        ];
    }
    let (x, w, align) = match a.align {
        Align::Left => (a.x, 1.0 - a.x, "left"),
        Align::Right => (0.0, a.x, "right"),
        Align::Center => {
            let half = a.x.min(1.0 - a.x);
            (a.x - half, 2.0 * half, "center")
        }
    };
    // a line of 1.25 em: what is under its baseline is a quarter of an em and half of what the line has over its letters
    let low = b.y > 0.5;
    let (y, h) = if low {
        let bottom = (b.y + 0.3 * size).min(1.0);
        (0.0, bottom)
    } else {
        let top = (a.y - 0.95 * size).max(0.0);
        (top, 1.0 - top)
    };
    vec![
        ("tts:origin", pair(x, y)),
        ("tts:extent", pair(w, h)),
        ("tts:displayAlign", if low { "after" } else { "before" }.into()),
        ("tts:textAlign", align.into()),
    ]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_are_of_their_rate() {
        assert_eq!(timecode(24 * 3661 + 5, 24), "01:01:01:05");
        // (25 frames: 40 ms, ten ticks of 4 ms)
        assert_eq!(ticks(25 * 61 + 1, (25, 1)), "00:01:01:010");
        assert_eq!(ticks(48 * 2 + 47, (48, 1)), "00:00:02:244");
    }
    fn styled() -> Cue {
        let red = Span { colour: [255, 64, 0, 255], italic: true, size: 0.05, ..Span::plain("Red") };
        let white = Span { size: 0.05, ..Span::plain(" and white") };
        Cue {
            lines: vec![
                Line { spans: vec![Span { size: 0.05, bold: true, ..Span::plain("Top left, in bold letters") }], align: Align::Left, x: 0.1, y: 0.2, vertical: false },
                Line { spans: vec![red, white], align: Align::Left, x: 0.1, y: 0.26, vertical: false },
            ],
            border: None,
            shadow: Some(Shadow { colour: [0, 0, 64, 128], offset: [0.02, 0.08], blur: 0.1 }),
            fade: (6, 12),
            font: "Times".into(),
            field: Some([0, 0, 0, 102]),
            ..Cue::plain(24, 72, "")
        }
    }
    /// ST 428-7 6.3 and 6.4: points of a picture of 792, the place from the nearer edges, colour with its opacity first, slant and weight of the words
    /// that have them, the effect, how it comes and goes. The same in Interop with its names and ticks.
    #[test]
    fn a_cinema_gets_the_look() {
        let c = [styled()];
        let r = Reel { id: Id([1; 16]), title: "T", number: 1, language: "en", rate: (24, 1), issued: "2026-12-03T00:00:00+00:00", cues: &c, duration: 240 };
        let x = smpte(&r, Id([2; 16]));
        for want in [
            r#"<Font ID="font" Size="40" Color="FFFFFFFF" Italic="no" Underline="no" Weight="bold" Spacing="0.000" Effect="shadow" EffectColor="80000040" EffectSize="0.080">"#,
            r#"TimeIn="00:00:01:00" TimeOut="00:00:03:00" FadeUpTime="00:00:00:06" FadeDownTime="00:00:00:12">"#,
            r#"<Text Valign="top" Vposition="20" Halign="left" Hposition="10" Direction="ltr">Top left, in bold letters</Text>"#,
            r#"<Text Valign="top" Vposition="26" Halign="left" Hposition="10" Direction="ltr"><Font Size="40" Color="FFFF4000" Italic="yes" Underline="no" Weight="normal" Spacing="0.000">Red</Font><Font Size="40" Color="FFFFFFFF" Italic="no" Underline="no" Weight="normal" Spacing="0.000"> and white</Font></Text>"#,
        ] {
            assert!(x.contains(want), "{want}\n{x}");
        }
        let x = interop(&r, "f.ttf");
        for want in [r#"<Font Id="font" Size="40""#, r#"Underlined="no""#, r#"FadeUpTime="62" FadeDownTime="125""#, r#"VAlign="top" VPosition="20" HAlign="left" HPosition="10">"#] {
            assert!(x.contains(want), "{want}\n{x}");
        }
    }
    /// Readings above characters (拼音, ふりがな), and letters further apart: ST 428-7 6.5 and 6.4.11, TTML2 tts:ruby.
    #[test]
    fn readings_stand_over_what_is_read() {
        let mut c = Cue::plain(0, 24, "x");
        let s = |t: &str, ruby: &str| Span { ruby: ruby.into(), spacing: 0.05, ..Span::plain(t) };
        c.lines[0].spans = vec![s("富士", "ふじ"), s("&山", "")];
        let c = [c];
        let r = Reel { id: Id([1; 16]), title: "T", number: 1, language: "ja", rate: (24, 1), issued: "", cues: &c, duration: 24 };
        let x = smpte(&r, Id([2; 16]));
        assert!(x.contains("><Ruby><Rb>富士</Rb><Rt>ふじ</Rt></Ruby>&amp;山</Text>") && x.contains("Spacing=\"0.050\""), "{x}");
        let x = imsc(&c, (24, 1), "ja", "T");
        assert!(x.contains("<span tts:ruby=\"container\"><span tts:ruby=\"base\">富士</span><span tts:ruby=\"text\">ふじ</span></span></span>"), "{x}");
    }
    /// A column of characters: Direction ttb, its middle and the baseline of its first character (Table 6).
    #[test]
    fn columns_stand_where_they_do() {
        let mut c = Cue::plain(0, 24, "直排");
        c.lines[0] = Line { spans: vec![Span { size: 0.05, ..Span::plain("直排") }], align: Align::Left, x: 0.9, y: 0.1, vertical: true };
        let c = [c];
        let r = Reel { id: Id([1; 16]), title: "T", number: 1, language: "zh", rate: (24, 1), issued: "", cues: &c, duration: 240 };
        let x = smpte(&r, Id([2; 16]));
        assert!(x.contains(r#"<Text Valign="top" Vposition="14.4" Halign="center" Hposition="40" Direction="ttb">直排</Text>"#), "{x}");
        let x = imsc(&c, (24, 1), "zh", "T");
        assert!(x.contains(r#"tts:writingMode="tbrl""#) && x.contains(r#"tts:origin="87% 10%" tts:extent="6% 90%""#), "{x}");
    }
    /// IMSC 1.1: the region that the place is, the font's family and size in cells, colours, slant and weight of the words, shadow and field.
    #[test]
    fn a_master_gets_the_look() {
        let x = imsc(&[styled(), Cue::plain(80, 100, "Plain")], (24, 1), "en", "T");
        for want in [
            r#"<region xml:id="r1" tts:origin="10% 15.25%" tts:extent="90% 84.75%" tts:displayAlign="before" tts:textAlign="left"/>"#,
            r#"tts:displayAlign="after" tts:textAlign="center"/>"#,
            r#"<p begin="24f" end="72f" region="r1" tts:fontFamily="&apos;Times&apos;, proportionalSansSerif" tts:fontSize="120%" tts:lineHeight="120%" tts:wrapOption="noWrap">"#,
            r##"<span tts:color="#ff4000ff" tts:textShadow="2% 8% 10% #00004080" tts:fontStyle="italic" tts:backgroundColor="#00000066">Red</span>"##,
            r##"tts:textOutline="#000000ff 5%">Plain</span>"##,
            r#"region="r2" tts:fontFamily="proportionalSansSerif""#,
        ] {
            assert!(x.contains(want), "{want}\n{x}");
        }
    }
    /// The plain look is where it has always been: 42 points, 8 % from the bottom, a line 6 % above the next.
    #[test]
    fn plain_subtitles_are_at_the_bottom() {
        let c = [Cue::plain(0, 24, "One\n\n Two ")];
        let r = Reel { id: Id([1; 16]), title: "T", number: 1, language: "en", rate: (24, 1), issued: "", cues: &c, duration: 24 };
        let x = smpte(&r, Id([2; 16]));
        for want in [r#"Size="42""#, r#"Valign="bottom" Vposition="14" Halign="center" Hposition="0" Direction="ltr">One<"#, r#"Vposition="8" Halign="center" Hposition="0" Direction="ltr">Two<"#] {
            assert!(x.contains(want), "{want}\n{x}");
        }
    }
}
