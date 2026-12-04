//! Fonts, shaping, measuring, eliding and wrapping, all cached. Units are points; glyph rasterization lives in the painter.
pub mod ct;
pub mod edit;
pub mod latin;

pub use ct::{Face, Family, Metrics};
use pn_base::hash64;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// Font description. Cheap to copy; resolve through `Text`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Font {
    pub family: Family,
    pub size: f32,
    /// CSS-style weight, 100..900.
    pub weight: u16,
    /// Tabular (monospaced) digits.
    pub tab: bool,
    /// Vertically centered time colon.
    pub colon: bool,
    /// Extra letter spacing in points.
    pub tracking: f32,
    /// Line height and the baseline's distance from the line top, in points.
    pub lh: f32,
    pub bl: f32,
}
impl Font {
    /// Any size; the type scale of the design lives in `theme` (`T11`, `N11`, ...).
    pub const fn ui(size: f32, weight: u16) -> Font {
        // SF metrics: ascent 0.967 em, descent 0.211 em, centered in a 1.4 em line.
        Font { family: Family::Ui, size, weight, tab: false, colon: false, tracking: 0.0, lh: size * 1.4, bl: size * 1.078 }
    }
    pub const fn mono(size: f32, weight: u16) -> Font {
        Font { family: Family::Mono, ..Font::ui(size, weight) }
    }
    pub const fn tabular(self) -> Font {
        Font { tab: true, ..self }
    }
    pub const fn weight(self, weight: u16) -> Font {
        Font { weight, ..self }
    }
    pub const fn tracking(self, tracking: f32) -> Font {
        Font { tracking, ..self }
    }
    fn key(&self) -> u64 {
        let rest = (self.tab as u64) << 60
            | (self.colon as u64) << 59
            | (self.weight as u64 & 0x3ff) << 48
            | ((self.size * 64.0) as u64 & 0xffff) << 16
            | ((self.tracking * 256.0) as i16 as u16 as u64);
        match self.family {
            Family::Ui => rest,
            Family::Mono => 1 << 61 | rest,
            Family::Rounded => 2 << 61 | rest,
            Family::Named(n) => 3 << 61 | hash64(n.as_bytes(), rest) >> 3,
        }
    }
}
/// Which end of a too long string is replaced by an ellipsis.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Elide {
    #[default]
    End,
    Middle,
    Start,
    /// Draw everything (the clip rect cuts it).
    None,
}
#[derive(Copy, Clone, Debug)]
pub struct Glyph {
    pub face: u16,
    pub gid: u16,
    pub x: f32,
    pub y: f32,
}
/// A shaped single line.
pub struct Line {
    pub width: f32,
    pub glyphs: Vec<Glyph>,
    pub text: Box<str>,
    /// Font size.
    pub size: f32,
}
/// Word-wrapped paragraph(s).
pub struct Para {
    pub lines: Vec<ParaLine>,
    pub width: f32,
    pub height: f32,
    pub line_height: f32,
}
pub struct ParaLine {
    /// Byte range in the source text, without the line break itself.
    pub range: Range<usize>,
    pub line: Rc<Line>,
}
struct FontRec {
    face: Face,
    m: Metrics,
}
struct Cached<T> {
    v: T,
    text: Box<str>,
    used: u64,
}

/// Fast hasher for the already well-mixed u64 keys used by the UI caches.
#[derive(Default, Clone, Copy)]
pub struct KeyHasher(u64);
impl std::hash::Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        self.0 = hash64(b, self.0)
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(26)
    }
    fn write_u32(&mut self, v: u32) {
        self.write_u64(v as u64)
    }
    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64)
    }
}
pub type KeyMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<KeyHasher>>;

/// Owns every font, shaped line and wrapped paragraph of one UI.
pub struct Text {
    fonts: KeyMap<u64, u16>,
    recs: Vec<FontRec>,
    pub(crate) faces: Vec<Face>,
    face_ids: HashMap<Face, u16>,
    lines: KeyMap<u64, Cached<Rc<Line>>>,
    elided: KeyMap<u64, Cached<Rc<Line>>>,
    paras: KeyMap<u64, Cached<Rc<Para>>>,
    carets: KeyMap<u64, Cached<Rc<[(usize, f32)]>>>,
    frame: u64,
    last_font: (u64, u16),
    /// How large letters are beside all else (`UiOpts::letters`).
    letters: f32,
    /// For tests: every text that did not fit, as it should have been.
    pub cut: Option<Vec<String>>,
}
impl Default for Text {
    fn default() -> Self {
        Text {
            fonts: Default::default(),
            recs: vec![],
            faces: vec![],
            face_ids: Default::default(),
            lines: Default::default(),
            elided: Default::default(),
            paras: Default::default(),
            carets: Default::default(),
            frame: 0,
            last_font: (u64::MAX, 0),
            letters: 1.0,
            cut: None,
        }
    }
}

const LANG: &str = "zh-Hans";

/// Fonts that the first picture of the interface is written in, and CoreText itself, made ready on a thread of their own: the thread that will draw it has
/// other things to do meanwhile.
pub fn ahead() -> std::thread::JoinHandle<()> {
    use crate::theme::*;
    pn_base::sys::spawn("pounce.fonts", pn_base::sys::Qos::UserInteractive, || {
        let plain = [T10, T11, T12, T13, T15, T20, N10, N11, N13, N18, N28, MONO];
        let bold = [T10, T11, T12].into_iter().flat_map(|f| [f.weight(500), f.weight(600)]);
        for (i, f) in plain.into_iter().chain(bold).enumerate() {
            let face = ct::face(f.family, f.size, f.weight, f.tab, f.colon);
            face.metrics();
            // (the fonts for Chinese and what draws a letter are loaded with the first one)
            for r in ct::shape("Ag 0:1 敏", &face, f.tracking, LANG).runs.iter().filter(|_| i < 2) {
                for g in r.glyphs.iter().take(1) {
                    ct::raster(&r.font, g.gid, 2.0, 0.0, 3, true);
                }
            }
        }
    })
}

impl Text {
    pub fn new() -> Text {
        Text::default()
    }
    /// Call once per frame: ages caches.
    pub fn next_frame(&mut self) {
        self.frame += 1;
        if self.frame.is_multiple_of(256) {
            let old = self.frame.saturating_sub(600);
            fn trim<T>(m: &mut KeyMap<u64, Cached<T>>, max: usize, old: u64) {
                if m.len() > max {
                    m.retain(|_, c| c.used >= old);
                }
            }
            trim(&mut self.lines, 4096, old);
            trim(&mut self.elided, 1024, old);
            trim(&mut self.paras, 256, old);
            trim(&mut self.carets, 64, old);
        }
    }
    pub(crate) fn letters(&self) -> f32 {
        self.letters
    }
    /// Letters of another size in the same places. (What was shaped is known by the number of its font, and these are new ones.)
    pub(crate) fn set_letters(&mut self, k: f32) {
        let k = k.clamp(0.5, 2.0);
        if k == self.letters {
            return;
        }
        self.letters = k;
        self.last_font = (u64::MAX, 0);
        self.fonts.clear();
    }
    pub(crate) fn font_id(&mut self, f: Font) -> u16 {
        let k = f.key();
        if self.last_font.0 == k {
            return self.last_font.1;
        }
        let id = match self.fonts.get(&k) {
            Some(i) => *i,
            None => {
                let face = ct::face(f.family, f.size * self.letters, f.weight, f.tab, f.colon);
                let id = self.recs.len() as u16;
                self.recs.push(FontRec { m: face.metrics(), face });
                self.fonts.insert(k, id);
                id
            }
        };
        self.last_font = (k, id);
        id
    }
    pub fn metrics(&mut self, f: Font) -> Metrics {
        let i = self.font_id(f);
        self.recs[i as usize].m
    }
    fn intern(&mut self, f: &Face) -> u16 {
        if let Some(i) = self.face_ids.get(f) {
            return *i;
        }
        let i = self.faces.len() as u16;
        self.faces.push(f.clone());
        self.face_ids.insert(f.clone(), i);
        i
    }
    /// Shape a single line (cached). Line breaks and tabs are drawn as spaces.
    pub fn line(&mut self, s: &str, f: Font) -> Rc<Line> {
        let id = self.font_id(f);
        let key = hash64(s.as_bytes(), (id as u64) << 32 | ((f.tracking * 256.0) as i16 as u16 as u64) | 1 << 63);
        if let Some(c) = self.lines.get_mut(&key) {
            if &*c.text == s {
                c.used = self.frame;
                return c.v.clone();
            }
        }
        let l = Rc::new(self.shape(s, id, f.tracking, f.size * self.letters));
        self.lines.insert(key, Cached { v: l.clone(), text: s.into(), used: self.frame });
        l
    }
    fn shape(&mut self, s: &str, id: u16, tracking: f32, size: f32) -> Line {
        if s.is_empty() {
            return Line { width: 0.0, glyphs: vec![], text: "".into(), size: 0.0 };
        }
        let clean;
        let s = if s.bytes().any(|b| b < 0x20) {
            clean = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
            &clean
        } else {
            s
        };
        let raw = ct::shape(s, &self.recs[id as usize].face, tracking, LANG);
        let mut glyphs = Vec::with_capacity(raw.runs.iter().map(|r| r.glyphs.len()).sum());
        for r in &raw.runs {
            let face = self.intern(&r.font);
            glyphs.extend(r.glyphs.iter().map(|g| Glyph { face, gid: g.gid, x: g.x, y: -g.y }));
        }
        Line { width: raw.width, glyphs, text: s.into(), size }
    }
    pub fn width(&mut self, s: &str, f: Font) -> f32 {
        self.line(s, f).width
    }
    /// Shape `s`, replacing what does not fit into `max` points by an ellipsis (cached).
    pub fn elide(&mut self, s: &str, f: Font, max: f32, how: Elide) -> Rc<Line> {
        let full = self.line(s, f);
        if full.width <= max + 0.01 || how == Elide::None {
            return full;
        }
        if let Some(v) = &mut self.cut {
            v.push(s.into())
        }
        let id = self.font_id(f);
        let key = hash64(
            s.as_bytes(),
            (id as u64) << 40
                | (how as u64) << 36
                | ((max * 4.0).max(0.0) as u64 & 0xf_ffff) << 8
                | ((f.tracking * 256.0) as i16 as u16 as u64 & 0xff),
        );
        if let Some(c) = self.elided.get_mut(&key) {
            if &*c.text == s {
                c.used = self.frame;
                return c.v.clone();
            }
        }
        let t = self.elide_text(s, f, max, how);
        let l = self.line(&t, f);
        self.elided.insert(key, Cached { v: l.clone(), text: s.into(), used: self.frame });
        l
    }
    fn elide_text(&mut self, s: &str, f: Font, max: f32, how: Elide) -> String {
        let ell = self.width("…", f);
        if max < ell {
            return String::new();
        }
        let car = self.caret_stops(s, f);
        let total = car.last().map_or(0.0, |c| c.1);
        let room = max - ell;
        let head = |w: f32| car.iter().rev().find(|c| c.1 <= w).map_or(0, |c| c.0);
        let tail = |w: f32| car.iter().find(|c| total - c.1 <= w).map_or(s.len(), |c| c.0);
        let mut slack = 0.0;
        loop {
            let t = match how {
                Elide::Start => format!("…{}", s[tail(room - slack)..].trim_start()),
                Elide::Middle => {
                    let h = head((room - slack) * 0.55);
                    let hx = car.iter().find(|c| c.0 == h).map_or(0.0, |c| c.1);
                    format!("{}…{}", s[..h].trim_end(), s[tail(room - slack - hx)..].trim_start())
                }
                _ => format!("{}…", s[..head(room - slack)].trim_end()),
            };
            // Kerning against the ellipsis can add a fraction of a point.
            if self.width(&t, f) <= max + 0.01 || slack > room {
                return t;
            }
            slack += 1.0;
        }
    }
    /// (byte offset, x) for every grapheme boundary of a single line (cached).
    pub fn caret_stops(&mut self, s: &str, f: Font) -> Rc<[(usize, f32)]> {
        let id = self.font_id(f);
        let key = hash64(s.as_bytes(), (id as u64) << 32 | ((f.tracking * 256.0) as i16 as u16 as u64));
        if let Some(c) = self.carets.get_mut(&key) {
            if &*c.text == s {
                c.used = self.frame;
                return c.v.clone();
            }
        }
        let v: Rc<[(usize, f32)]> =
            if s.is_empty() { Rc::new([(0, 0.0)]) } else { ct::carets(s, &self.recs[id as usize].face, f.tracking, LANG).into() };
        self.carets.insert(key, Cached { v: v.clone(), text: s.into(), used: self.frame });
        v
    }
    /// Word-wrap to `width` (cached). Hard line breaks start new lines.
    pub fn wrap(&mut self, s: &str, f: Font, width: f32) -> Rc<Para> {
        let id = self.font_id(f);
        let key = hash64(
            s.as_bytes(),
            (id as u64) << 40 | ((width * 4.0).max(0.0) as u64 & 0xff_ffff) << 8 | ((f.tracking * 256.0) as i16 as u16 as u64 & 0xff),
        );
        if let Some(c) = self.paras.get_mut(&key) {
            if &*c.text == s {
                c.used = self.frame;
                return c.v.clone();
            }
        }
        let lh = f.lh;
        let mut lines = vec![];
        let mut w = 0f32;
        let mut at = 0;
        for part in s.split('\n') {
            let face = self.recs[id as usize].face.clone();
            let ranges = if self.width(part, f) <= width {
                std::iter::once(0..part.len()).collect()
            } else {
                ct::wrap(part, &face, f.tracking, LANG, width)
            };
            for r in ranges {
                let l = self.line(part[r.clone()].trim_end_matches(' '), f);
                w = w.max(l.width);
                lines.push(ParaLine { range: at + r.start..at + r.end, line: l });
            }
            at += part.len() + 1;
        }
        let p = Rc::new(Para { height: lines.len() as f32 * lh, lines, width: w, line_height: lh });
        self.paras.insert(key, Cached { v: p.clone(), text: s.into(), used: self.frame });
        p
    }
    /// Wrapped lines limited to `max_lines`, the last one elided when text remains.
    pub fn wrap_limited(&mut self, s: &str, f: Font, width: f32, max_lines: usize) -> Rc<Para> {
        let p = self.wrap(s, f, width);
        if p.lines.len() <= max_lines || max_lines == 0 {
            return p;
        }
        let key = hash64(s.as_bytes(), (f.key() ^ ((width * 4.0) as u64)) ^ (max_lines as u64) << 56 ^ 0x5bd1);
        if let Some(c) = self.paras.get_mut(&key) {
            if &*c.text == s {
                c.used = self.frame;
                return c.v.clone();
            }
        }
        let start = p.lines[max_lines - 1].range.start;
        let rest: String = s[start..].lines().next().unwrap_or("").into();
        let more = format!("{}{}", rest, if start + rest.len() < s.len() { "…" } else { "" });
        let last = if self.width(&more, f) <= width { self.line(&more, f) } else { self.elide(&rest, f, width, Elide::End) };
        let mut lines: Vec<ParaLine> =
            p.lines[..max_lines - 1].iter().map(|l| ParaLine { range: l.range.clone(), line: l.line.clone() }).collect();
        lines.push(ParaLine { range: start..s.len(), line: last });
        let w = lines.iter().fold(0f32, |a, l| a.max(l.line.width));
        let q = Rc::new(Para { height: lines.len() as f32 * p.line_height, lines, width: w, line_height: p.line_height });
        self.paras.insert(key, Cached { v: q.clone(), text: s.into(), used: self.frame });
        q
    }
    pub fn cached_lines(&self) -> usize {
        self.lines.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const F: Font = crate::theme::T12;
    #[test]
    fn measure_is_additive_and_cached() {
        let mut t = Text::new();
        let a = t.width("Color", F);
        assert!(a > 20.0 && a < 40.0, "{a}");
        assert_eq!(t.width("Color", F), a);
        assert!(t.width("Color page", F) > a);
        assert_eq!(t.width("", F), 0.0);
        let d = F.tabular();
        assert_eq!(t.width("111111", d), t.width("888888", d));
        assert!(t.width("颜色", F) > 20.0);
    }
    /// The thread that draws the first picture finds the fonts of the interface made.
    #[test]
    fn fonts_are_made_ahead() {
        use crate::theme::*;
        ahead().join().unwrap();
        let before = ct::faces_made();
        let mut t = Text::new();
        for f in [T10, T11, T12, T13, T15, T20, N10, N11, N13, N18, N28, MONO, T11.weight(500), T11.weight(600), T12.weight(600)] {
            assert!(t.metrics(f).ascent > 0.0 && t.width("Color 颜色", f) > 10.0);
        }
        assert_eq!(ct::faces_made(), before);
        // another one is made, once for every `Text`
        for _ in 0..2 {
            Text::new().metrics(Font::ui(37.25, 400));
        }
        assert_eq!(ct::faces_made(), before + 1);
    }
    #[test]
    fn measured_advances_match_the_design() {
        use crate::theme::*;
        let mut t = Text::new();
        for (f, digit, colon, tc) in [
            (N10, 6.57, 3.27, 62.36),
            (N11, 7.16, 3.53, 67.89),
            (N13, 8.31, 4.03, 78.56),
            (N18, 11.15, 5.16, 104.71),
            (N28, 17.74, 6.66, 161.95),
        ] {
            for s in ["0", "1", "8", "−", "+"] {
                assert!((t.width(s, f) - digit).abs() < 0.02, "{} {s} {}", f.size, t.width(s, f));
            }
            assert!((t.width(":", f) - colon).abs() < 0.05, "{} colon {}", f.size, t.width(":", f));
            assert!((t.width("01:00:12:08", f) - tc).abs() < 0.15, "{} {}", f.size, t.width("01:00:12:08", f));
        }
    }
    #[test]
    fn elision_fits() {
        let mut t = Text::new();
        let s = "A_very_long_clip_name_shot_042_take_7.mov";
        for how in [Elide::End, Elide::Middle, Elide::Start] {
            for w in [5.0, 13.0, 40.0, 100.0, 171.5] {
                assert!(t.elide(s, F, w, how).width <= w + 0.5, "{how:?} {w}");
            }
        }
        assert!(t.elide_text(s, F, 120.0, Elide::Middle).ends_with("mov"));
        assert!(t.elide_text(s, F, 120.0, Elide::End).starts_with("A_very"));
        assert_eq!(t.elide("ok", F, 100.0, Elide::End).width, t.width("ok", F));
    }
    #[test]
    fn wrapping() {
        let mut t = Text::new();
        let s = "Lift, gamma and gain 调整阴影、中间调和高光，保持自然。\nSecond paragraph.";
        let p = t.wrap(s, F, 120.0);
        assert!(p.lines.len() >= 4);
        assert!(p.lines.iter().all(|l| l.line.width <= 120.5));
        assert_eq!(&s[p.lines.last().unwrap().range.clone()], "Second paragraph.");
        let q = t.wrap_limited(s, F, 120.0, 2);
        assert_eq!(q.lines.len(), 2);
        assert!(q.lines[1].line.width <= 120.5);
    }
    #[test]
    fn carets_monotonic() {
        let mut t = Text::new();
        let c = t.caret_stops("a颜👩‍👩‍👧b", F);
        assert_eq!(c.len(), 5);
        assert!(c.windows(2).all(|w| w[0].1 < w[1].1 && w[0].0 < w[1].0));
    }
}
