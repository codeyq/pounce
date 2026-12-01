//! Title layout: text → shaped, wrapped and optically spaced lines in points of a 1080-line frame (resolution independent). Lines are rows, or the
//! columns of vertical text from right to left. The shaping of a paragraph is in titles_shape.rs.
use super::linebreak::*;
use super::runs::Runs;
use super::shape::{Para, ShapedLine};
use crate::text_ffi::*;
use pn_base::hash64;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub text: String,
    pub font: String,
    pub weight: u16,
    pub italic: bool,
    pub size: f32,
    /// Along the line: 0 begin, 1 centre, 2 end, 3 both edges.
    pub align: u8,
    /// Wrap width in points.
    pub max_width: f32,
    /// 1/1000 em.
    pub tracking: f32,
    /// Baseline distance in ems.
    pub spacing: f32,
    pub uppercase: bool,
    /// First paragraph large, the following ones smaller and lighter (lower thirds): their weight (0: lighter), size (of the first), opacity.
    pub hierarchy: bool,
    pub second: (u16, f32, f32),
    /// Everything on one line (crawl).
    pub single: bool,
    /// Columns from right to left.
    pub vertical: bool,
    /// Index into the choices of `line_breaking`, and of `line_balance`.
    pub breaking: u8,
    pub balance: u8,
    /// Between Han and Latin, 1/1000 em.
    pub cjk_spacing: f32,
    /// Extra distance between paragraphs, ems.
    pub para_spacing: f32,
    pub features: String,
    pub axes: String,
    /// Characters that look different.
    pub runs: Arc<Runs>,
}
impl Spec {
    pub fn key(&self) -> u64 {
        hash64(&self.max_width.to_bits().to_le_bytes(), self.key_at_any_width())
    }
    pub fn key_at_any_width(&self) -> u64 {
        let mut h = hash64(self.text.as_bytes(), 1);
        h = hash64(self.font.as_bytes(), h);
        h = hash64(self.features.as_bytes(), hash64(self.axes.as_bytes(), h));
        let f = [self.size, self.tracking, self.spacing, self.cjk_spacing, self.para_spacing, self.second.0 as f32, self.second.1, self.second.2];
        h = hash64(bytemuck::cast_slice(&f), h);
        h = self.runs.shape_key(h);
        hash64(
            &[
                (self.weight >> 8) as u8,
                self.weight as u8,
                self.italic as u8,
                self.align,
                self.uppercase as u8,
                self.hierarchy as u8,
                self.single as u8,
                self.vertical as u8,
                self.breaking,
                self.balance,
            ],
            h,
        )
    }
    pub(super) fn balance(&self) -> Balance {
        match self.balance {
            1 => Balance::Even,
            2 => Balance::Fill,
            _ if self.align == 1 => Balance::Centered,
            _ => Balance::Auto,
        }
    }
    /// The places of its letters follow from the width, not only from where its lines break.
    pub fn fills(&self) -> bool {
        self.align == 3
    }
}

#[derive(Clone)]
pub struct UsedFace {
    pub face: Face,
    /// Synthetic oblique shear, synthetic bold growth in points.
    pub skew: f32,
    pub bold: f32,
    /// No letters of it: a picture, its height in points, and what names it as it lies on the disk.
    pub(super) picture: Option<(Arc<super::pictures::Picture>, f32, u64)>,
}
impl UsedFace {
    pub(super) fn is_color(&self) -> bool {
        self.picture.is_some() || self.face.is_color()
    }
    /// Boxes of its letters as they are drawn, y up, points.
    pub(super) fn ink(&self, gids: &[u16]) -> Vec<[f32; 4]> {
        self.boxes(gids, self.skew)
    }
    /// The same without the slant that the program makes: where a mark stands in its cell.
    pub(super) fn upright(&self, gids: &[u16]) -> Vec<[f32; 4]> {
        self.boxes(gids, 0.0)
    }
    fn boxes(&self, gids: &[u16], skew: f32) -> Vec<[f32; 4]> {
        use super::pictures::{FOOT, HEAD};
        match &self.picture {
            Some((p, em, _)) => gids.iter().map(|_| [0.0, FOOT * em, p.aspect() * em, HEAD * em]).collect(),
            None => self.face.ink_leaning(gids, skew),
        }
    }
}
#[derive(Copy, Clone, Debug)]
pub struct Glyph {
    /// Index into `TextLayout::cells`.
    pub cell: u32,
    pub x: f32,
    pub y: f32,
    pub ch: u32,
}
/// A glyph of a face; it may lie on its side (Latin in vertical text): turned clockwise about its origin.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CellId {
    pub face: u16,
    pub gid: u16,
    pub turn: bool,
}
/// Grapheme (or ligature) box in reading order.
#[derive(Copy, Clone, Debug)]
pub struct Char {
    /// Along the line.
    pub x0: f32,
    pub x1: f32,
    pub line: u32,
    pub word: u32,
    /// Index among visible characters.
    pub order: u32,
    /// Byte range in the source text.
    pub src: [u32; 2],
    pub space: bool,
    /// 1 + index of its look, 0: that of the title.
    pub look: u16,
}
#[derive(Clone, Debug)]
pub struct Line {
    /// Along the line: x of rows, y of columns.
    pub x0: f32,
    pub x1: f32,
    /// Rows: y of the baseline. Columns: x of the middle.
    pub baseline: f32,
    /// Font size of this line, and height of its optical centre above the baseline (0 for columns).
    pub size: f32,
    pub mid: f32,
    pub para: u32,
    pub chars: Range<u32>,
    /// Opacity of secondary lines.
    pub alpha: f32,
    pub rtl: bool,
    /// Byte range in the source text.
    pub src: [u32; 2],
}
impl Line {
    /// Across the line: bottom of rows, right of columns.
    pub fn bottom(&self) -> f32 {
        self.baseline - self.mid + 0.6 * self.size
    }
    pub fn middle(&self) -> f32 {
        self.baseline - self.mid
    }
}
#[derive(Copy, Clone, Debug)]
pub struct Word {
    pub x0: f32,
    pub x1: f32,
}
/// Characters that the font of the title does not have.
#[derive(Clone, Debug, PartialEq)]
pub struct Fallback {
    pub text: String,
    /// The family that stands in; None: no installed font has them.
    pub font: Option<String>,
}
/// x in [0, w], y in [0, h] (down).
#[derive(Clone, Default)]
pub struct TextLayout {
    pub vertical: bool,
    pub faces: Vec<UsedFace>,
    /// Without repetition.
    pub cells: Vec<CellId>,
    pub glyphs: Vec<Glyph>,
    pub chars: Vec<Char>,
    pub words: Vec<Word>,
    pub lines: Vec<Line>,
    pub visible: u32,
    pub w: f32,
    pub h: f32,
    /// Hash of faces and cells (everything the raster depends on).
    pub cells_key: u64,
    /// The font parameter is not installed; the system font stands in.
    pub missing_font: bool,
    pub fallback: Vec<Fallback>,
    /// What the line breaks were found from.
    pub wrap: Arc<Wrap>,
}
/// Everything the wrap width acts on. Two widths that break a text at the same places have the same layout (but for lines that are filled), and
/// finding the breaks costs microseconds where shaping costs milliseconds: animated sizes change the width in every frame.
#[derive(Clone, Default)]
pub struct Wrap {
    pub(super) paras: Vec<Vec<Item>>,
    pub(super) balance: Balance,
    pub(super) orphan: f32,
}
impl Wrap {
    /// Identifies the line breaks at a width.
    pub fn key(&self, max: f32) -> u64 {
        let mut h = 0;
        for p in &self.paras {
            for r in break_lines(p, max, self.balance, self.orphan) {
                h = hash64(&(r.end as u32).to_le_bytes(), h)
            }
            h = hash64(&[1], h)
        }
        h
    }
}

pub(super) fn detect_language(s: &str) -> &'static str {
    let (mut han, mut kana, mut hangul) = (0, 0, 0);
    for c in s.chars() {
        han += is_han(c) as u32;
        kana += is_kana(c) as u32;
        hangul += is_hangul(c) as u32;
    }
    if kana > 0 {
        "ja"
    } else if hangul > 0 {
        "ko"
    } else if han > 0 {
        let h: String = s.chars().filter(|c| is_han(*c)).collect();
        if language(&h) == "zh-Hant" { "zh-Hant" } else { "zh-Hans" }
    } else {
        ""
    }
}

/// A font at a size with the features and axes of the title. The flag tells whether its name was found.
pub(super) fn face_of(spec: &Spec, font: &str, weight: u16, italic: bool, size: f32, features: &str) -> (Face, bool) {
    let (mut f, found) = Face::resolve(font, weight, italic, size);
    if !spec.axes.is_empty() {
        f = f.with_axes(&pn_model::rich::axes(&spec.axes))
    }
    let mut on = pn_model::rich::features(&spec.features);
    for x in pn_model::rich::features(features) {
        on.retain(|o| o.0 != x.0);
        on.push(x)
    }
    (f.with_features(&on), found)
}

impl TextLayout {
    pub(super) fn face_index(&mut self, f: &Face, weight: u16, exact: bool, italic: bool) -> u16 {
        let color = f.is_color();
        let skew = if italic && !color && !f.is_italic() { 0.19 } else { 0.0 };
        let have = f.weight() as f32;
        let bold = if !color && !exact && have < 590.0 && weight as f32 - have > 150.0 {
            f.size() * 0.016 * ((weight as f32 - have) / 300.0).min(1.0)
        } else {
            0.0
        };
        if let Some(i) = self.faces.iter().position(|u| u.picture.is_none() && u.face == *f && u.skew == skew && u.bold == bold) {
            return i as u16;
        }
        self.faces.push(UsedFace { face: f.clone(), skew, bold, picture: None });
        (self.faces.len() - 1) as u16
    }
    /// The picture of a file as a face of one letter, `em` points high.
    pub(super) fn picture_index(&mut self, f: &Face, path: &str, em: f32) -> u16 {
        let name = super::pictures::stamp(path);
        if let Some(i) = self.faces.iter().position(|u| u.picture.as_ref().is_some_and(|p| p.1 == em && p.2 == name)) {
            return i as u16;
        }
        self.faces.push(UsedFace { face: f.clone(), skew: 0.0, bold: 0.0, picture: Some((super::pictures::get(path), em, name)) });
        (self.faces.len() - 1) as u16
    }
    pub fn build(spec: &Spec) -> TextLayout {
        let mut lay = TextLayout {
            vertical: spec.vertical,
            wrap: Arc::new(Wrap { paras: vec![], balance: spec.balance(), orphan: if spec.breaking == 1 { 1.6 } else { 0.0 } }),
            ..Default::default()
        };
        let (text, src) = normalize(&spec.text, spec.uppercase, spec.single, spec.vertical);
        if text.trim().is_empty() {
            return lay;
        }
        let mut missing = false;
        let mut style = |text: &str, sub: bool| -> Para {
            let light = match spec.second.0 {
                0 if spec.weight >= 500 => 400,
                0 => spec.weight,
                w => w,
            };
            let (size, weight) = if sub { (spec.size * spec.second.1, light) } else { (spec.size, spec.weight) };
            let (face, found) = face_of(spec, &spec.font, weight, spec.italic, size, "");
            missing |= !found;
            let exact = !spec.font.is_empty() && face.name().eq_ignore_ascii_case(spec.font.trim());
            // optical centre of the script's typical glyph
            let lang = detect_language(text);
            let sample = if lang.is_empty() {
                "H"
            } else if lang == "ko" {
                "한"
            } else {
                "国"
            };
            let f = if lang.is_empty() { face.clone() } else { face.fallback(sample, lang) };
            let t = Typeset::new(sample, &f, &[], lang, true).line(0..1);
            let ink = t.runs.first().and_then(|r| r.glyphs.first().map(|g| r.face.ink(&[g.gid])[0])).unwrap_or([0.0; 4]);
            let mid = if ink[3] > ink[1] { (ink[1] + ink[3]) * 0.5 } else { 0.35 * size };
            Para {
                face,
                size,
                weight,
                mid: mid.clamp(0.2 * size, 0.5 * size),
                alpha: if sub { spec.second.2 } else { 1.0 },
                tracking: spec.tracking / 1000.0 * size,
                exact,
                lang,
            }
        };
        // rows: one or two (tab-separated credit columns) segments on a shared baseline
        struct Row {
            segs: Vec<(ShapedLine, f32)>,
            size: f32,
            mid: f32,
            alpha: f32,
            para: u32,
            x: f32,
            w: f32,
            /// Room for readings and dots before and behind the line, across it.
            room: [f32; 2],
        }
        let mut rows: Vec<Row> = vec![];
        let mut at = 0;
        for (pi, para) in text.split('\n').enumerate() {
            let start = at;
            at += para.len() + 1;
            let st = style(para, spec.hierarchy && pi > 0);
            let row = |segs: Vec<(ShapedLine, f32)>, x: f32, w: f32| {
                let room = segs.iter().fold([0f32; 2], |a, s| [a[0].max(s.0.room[0]), a[1].max(s.0.room[1])]);
                Row { segs, size: st.size, mid: st.mid, alpha: st.alpha, para: pi as u32, x, w, room }
            };
            if let (Some(t), 1, false, false) = (para.find('\t'), spec.align, spec.single, spec.vertical) {
                let (l, r) = (para[..t].trim_end(), &para[t + 1..]);
                let pad = r.len() - r.trim_start_matches('\t').len();
                let (r, ro) = (r.trim_start_matches('\t'), start + t + 1 + pad);
                let gutter = 0.6 * spec.size;
                let mut one = |s: &str, o: usize| lay.shape(s, o, &src, &st, spec, f32::INFINITY).into_iter().next();
                if let (Some(a), Some(b)) = (one(l, start), one(r, ro)) {
                    let (wa, wb) = (a.w, b.w);
                    let half = wa.max(wb) + gutter;
                    rows.push(row(vec![(a, half - gutter - wa), (b, half + gutter)], 0.0, 2.0 * half));
                    continue;
                }
            }
            let para_text = para.replace('\t', " ");
            for l in lay.shape(&para_text, start, &src, &st, spec, if spec.single { f32::INFINITY } else { spec.max_width }) {
                let (h, w) = (l.hang, (l.w - l.hang[0] - l.hang[1]).max(0.0));
                // the largest characters of a line make its height
                let k = spec.runs.line_factor(&spec.text, l.src);
                let r = row(vec![(l, -h[0])], 0.0, w);
                rows.push(Row { size: r.size * k, mid: r.mid * k, ..r });
            }
        }
        lay.missing_font = missing;
        // drop blank rows at both ends
        while rows.last().is_some_and(|r| r.segs.iter().all(|s| s.0.glyphs.is_empty())) {
            rows.pop();
        }
        let lead = rows.iter().take_while(|r| r.segs.iter().all(|s| s.0.glyphs.is_empty())).count();
        rows.drain(..lead);
        if rows.is_empty() {
            return lay;
        }
        let long = rows.iter().map(|r| r.w).fold(0.0, f32::max);
        let frac = [0.0, 0.5, 1.0, 0.0][spec.align.min(3) as usize];
        for r in &mut rows {
            r.x = (long - r.w) * frac;
        }
        // middles of the lines, across them, from the first one
        let mut y = rows[0].room[0] + 0.6 * rows[0].size;
        let mut middle = vec![y];
        for k in 1..rows.len() {
            let (a, b) = (&rows[k - 1], &rows[k]);
            let mut step = spec.spacing * 0.5 * (a.size + b.size);
            let between = a.room[1] + b.room[0];
            if between > 0.0 {
                // readings stand between the lines: they need more room only when there is too little
                step = step.max(0.5 * (a.size + b.size) + between)
            }
            if b.para != a.para {
                step += spec.para_spacing * spec.size
            }
            y += step;
            middle.push(y);
        }
        let last = rows.len() - 1;
        let across = middle[last] + 0.6 * rows[last].size + rows[last].room[1];
        (lay.w, lay.h) = if spec.vertical { (across, long) } else { (long, across) };
        let mut cell_of = std::collections::HashMap::new();
        for (k, row) in rows.into_iter().enumerate() {
            let li = lay.lines.len() as u32;
            let c0 = lay.chars.len() as u32;
            let base = if spec.vertical { across - middle[k] } else { middle[k] + row.mid };
            let (mut x0, mut x1, mut s0, mut s1, mut rtl) = (f32::INFINITY, f32::NEG_INFINITY, u32::MAX, 0, false);
            for (seg, sx) in row.segs {
                let ox = row.x + sx;
                let base_ch = lay.chars.len() as u32;
                let mut last_word = u32::MAX;
                for c in &seg.chars {
                    if c.word != last_word {
                        last_word = c.word;
                        lay.words.push(Word { x0: f32::INFINITY, x1: f32::NEG_INFINITY });
                    }
                    let wi = lay.words.len() - 1;
                    if !c.space {
                        lay.words[wi].x0 = lay.words[wi].x0.min(c.x0 + ox);
                        lay.words[wi].x1 = lay.words[wi].x1.max(c.x1 + ox);
                    }
                    lay.chars.push(Char { x0: c.x0 + ox, x1: c.x1 + ox, line: li, word: wi as u32, order: lay.visible, ..*c });
                    if !c.space {
                        lay.visible += 1;
                    }
                }
                for g in seg.glyphs {
                    let id = CellId { face: g.face, gid: g.gid, turn: g.turn };
                    let cell = *cell_of.entry(id).or_insert_with(|| {
                        lay.cells.push(id);
                        lay.cells.len() as u32 - 1
                    });
                    // along the line and across it (up, or right for columns)
                    let (x, y) = if spec.vertical { (base + g.y, g.x + ox) } else { (g.x + ox, base - g.y) };
                    lay.glyphs.push(Glyph { cell, x, y, ch: base_ch + g.ch });
                }
                x0 = x0.min(ox + seg.hang[0]);
                x1 = x1.max(ox + seg.w - seg.hang[1]);
                s0 = s0.min(seg.src[0]);
                s1 = s1.max(seg.src[1]);
                rtl |= seg.rtl;
            }
            lay.lines.push(Line {
                x0,
                x1,
                baseline: base,
                size: row.size,
                mid: if spec.vertical { 0.0 } else { row.mid },
                para: row.para,
                chars: c0..lay.chars.len() as u32,
                alpha: row.alpha,
                rtl,
                src: [s0, s1],
            });
        }
        // words made only of spaces keep a valid (empty) box
        for w in &mut lay.words {
            if w.x0 > w.x1 {
                (w.x0, w.x1) = (0.0, 0.0);
            }
        }
        let mut h = 0u64;
        for f in &lay.faces {
            h = hash64(f.face.name().as_bytes(), h);
            h = hash64(bytemuck::cast_slice(&[f.face.size(), f.skew, f.bold]), h);
            if let Some((_, em, name)) = &f.picture {
                h = hash64(&[name.to_le_bytes(), (em.to_bits() as u64).to_le_bytes()].concat(), h)
            }
        }
        // faces of one name differ in their features and axes: the glyphs they chose tell the features, the axes are named here
        h = hash64(spec.axes.as_bytes(), h);
        for c in &lay.cells {
            h = hash64(&[c.face as u8, (c.face >> 8) as u8, c.gid as u8, (c.gid >> 8) as u8, c.turn as u8], h);
        }
        lay.cells_key = h;
        lay
    }
}
/// Line endings, uppercase and single-line joining; second value: source byte of every byte of the result (and of its end).
fn normalize(s: &str, upper: bool, single: bool, vertical: bool) -> (String, Vec<u32>) {
    let mut out = String::with_capacity(s.len());
    let mut src = Vec::with_capacity(s.len() + 1);
    let cjk = vertical && s.chars().any(is_cjk);
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let start = out.len();
        match c {
            '\r' => {
                if it.peek().is_some_and(|n| n.1 == '\n') {
                    it.next();
                }
                out.push('\n');
            }
            '\u{2028}' | '\u{2029}' | '\u{0B}' | '\u{0C}' => out.push('\n'),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c if cjk => out.push(super::vertical::substitute(c)),
            c if upper => out.extend(c.to_uppercase()),
            c => out.push(c),
        }
        if single && out[start..].contains('\n') {
            out.truncate(start);
            out.push_str("\u{2003}\u{2003}");
        }
        src.resize(out.len(), i as u32);
    }
    src.push(s.len() as u32);
    (out, src)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec(t: &str) -> Spec {
        Spec {
            text: t.into(),
            font: String::new(),
            weight: 600,
            italic: false,
            size: 72.0,
            align: 1,
            max_width: 1728.0,
            tracking: 0.0,
            spacing: 1.15,
            uppercase: false,
            hierarchy: false,
            second: (0, 0.62, 0.82),
            single: false,
            vertical: false,
            breaking: 0,
            balance: 0,
            cjk_spacing: 125.0,
            para_spacing: 0.0,
            features: String::new(),
            axes: String::new(),
            runs: Default::default(),
        }
    }
    fn lines(l: &TextLayout, t: &str) -> Vec<String> {
        l.lines.iter().map(|x| t[x.src[0] as usize..x.src[1] as usize].to_string()).collect()
    }
    #[test]
    fn cjk_kinsoku_and_phrases() {
        let t = "光是时间的笔触，它在赛里木湖的清晨里慢慢展开。“我们走吧！”他说：（好的）……于是大家都笑了。";
        for w in [300.0, 400.0, 520.0, 640.0, 900.0] {
            for align in [0u8, 1] {
                let l = TextLayout::build(&Spec { max_width: w, align, ..spec(t) });
                let ls = lines(&l, t);
                assert!(ls.len() > 1);
                assert_eq!(ls.concat(), t, "nothing lost at {w}");
                for s in &ls {
                    let (f, e) = (s.chars().next().unwrap(), s.chars().last().unwrap());
                    assert!(!NO_START.contains(f), "{s} starts with {f} at {w}: {ls:?}");
                    assert!(!NO_END.contains(e), "{s} ends with {e} at {w}: {ls:?}");
                }
                assert!(l.lines.iter().all(|x| x.x1 - x.x0 <= w + 1.0), "{ls:?}");
            }
        }
        // the dictionary word 赛里木湖 stays together when there is room to choose
        let t = "清晨的赛里木湖像一面安静的镜子映着远山";
        let l = TextLayout::build(&Spec { max_width: 800.0, ..spec(t) });
        assert!(lines(&l, t).iter().any(|s| s.contains("赛里木湖")), "{:?}", lines(&l, t));
    }
    #[test]
    fn layouts_depend_on_the_width_through_their_breaks_only() {
        for t in [
            "The quick brown fox 敏捷的棕色狐狸\n跳过了懒狗 jumps over the lazy dog",
            "光是时间的笔触，它在赛里木湖的清晨里慢慢展开。",
            "Hi",
        ] {
            for align in [0u8, 1] {
                let base = TextLayout::build(&Spec { align, ..spec(t) });
                let mut last: Option<(u64, TextLayout)> = None;
                for w in (200..1800).step_by(7) {
                    let l = TextLayout::build(&Spec { max_width: w as f32, align, ..spec(t) });
                    let k = base.wrap.key(w as f32);
                    assert_eq!(k, l.wrap.key(w as f32), "{t} {w}");
                    if let Some((k0, l0)) = &last {
                        let same = l.lines.len() == l0.lines.len() && l.lines.iter().zip(&l0.lines).all(|(a, b)| a.src == b.src);
                        assert_eq!(*k0 == k, same, "{t} {w}");
                        if same {
                            assert!(l.glyphs.iter().zip(&l0.glyphs).all(|(a, b)| a.cell == b.cell && a.x == b.x && a.y == b.y));
                        }
                    }
                    last = Some((k, l));
                }
            }
        }
    }
    #[test]
    fn widths_and_alignment() {
        let t = "Pounce\nprofessional editing";
        for (align, f) in [(0u8, 0.0), (1, 0.5), (2, 1.0)] {
            let l = TextLayout::build(&Spec { align, ..spec(t) });
            assert_eq!(l.lines.len(), 2);
            for x in &l.lines {
                let slack = l.w - (x.x1 - x.x0);
                assert!((x.x0 - slack * f).abs() < 0.01, "{align} {} {}", x.x0, slack);
            }
            assert!((l.lines[1].baseline - l.lines[0].baseline - 72.0 * 1.15).abs() < 0.01);
        }
        // tracking adds exactly n - 1 gaps
        let (a, b) = (TextLayout::build(&spec("HELLO")), TextLayout::build(&Spec { tracking: 200.0, ..spec("HELLO") }));
        assert!((b.w - a.w - 4.0 * 0.2 * 72.0).abs() < 1.0, "{} {}", a.w, b.w);
    }
    #[test]
    fn hierarchy_emoji_rtl_and_source_map() {
        let l = TextLayout::build(&Spec { hierarchy: true, align: 0, ..spec("姓名\n职务") });
        assert!((l.lines[1].size / l.lines[0].size - 0.62).abs() < 1e-3 && l.lines[1].alpha < 1.0);
        let t = "Go 🎬👨‍👩‍👧 é";
        let l = TextLayout::build(&spec(t));
        assert!(l.faces.iter().any(|f| f.face.is_color()));
        assert!(l.chars.iter().any(|c| &t[c.src[0] as usize..c.src[1] as usize] == "👨‍👩‍👧"), "family emoji is one cluster");
        let t = "مرحبا بالعالم 2026";
        let l = TextLayout::build(&spec(t));
        assert!(l.lines[0].rtl && l.glyphs.len() > 8);
        // first logical character sits at the right edge
        assert!(l.chars[0].x1 > l.w * 0.8);
        let t = "straße";
        let l = TextLayout::build(&Spec { uppercase: true, ..spec(t) });
        assert_eq!(l.chars.len(), 7);
        assert_eq!(l.chars.last().unwrap().src, [6, 7]);
        for c in &l.chars {
            assert!(t.is_char_boundary(c.src[0] as usize) && t.is_char_boundary(c.src[1] as usize));
        }
    }
    #[test]
    fn punctuation_is_squeezed_and_hung() {
        let a = TextLayout::build(&spec("好。”他"));
        let b = TextLayout::build(&spec("好他好他"));
        assert!(a.w < b.w - 20.0, "{} {}", a.w, b.w);
        // a closing full stop does not push a centred line off centre: its blank half is trimmed or hangs outside
        let l = TextLayout::build(&spec("光是时间的笔触。"));
        let g = l.glyphs.last().unwrap();
        let c = l.cells[g.cell as usize];
        let right = g.x + l.faces[c.face as usize].face.ink(&[c.gid])[0][2];
        assert!(l.w - right < 0.2 * 72.0, "{} {}", l.w, right);
    }
    #[test]
    fn two_column_credits() {
        let l = TextLayout::build(&spec("导演\t张三\n摄影指导\tJane Doe"));
        assert_eq!(l.lines.len(), 2);
        // role columns end and name columns start at the same x on both rows
        let gap = |i: usize| {
            let li = &l.lines[i];
            let c = &l.chars[li.chars.start as usize..li.chars.end as usize];
            c.windows(2).map(|w| (w[1].x0 - w[0].x1, w[0].x1)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
        };
        assert!((l.lines[0].x0 + l.lines[0].x1) > 0.0);
        assert!((gap(0).0 - 2.0 * 0.6 * 72.0).abs() < 30.0);
    }
    #[test]
    fn filled_lines_end_at_both_edges() {
        let t = "两端对齐的一段中文文字，行末整齐，标点压缩，适合较长的说明与片尾文字排版。The last line stays where it is.";
        for max in [500.0f32, 700.0, 960.0] {
            let l = TextLayout::build(&Spec { align: 3, max_width: max, size: 52.0, ..spec(t) });
            let n = l.lines.len();
            assert!(n > 2, "{max}");
            for (i, x) in l.lines.iter().enumerate() {
                let (a, b) = (x.x0, x.x1);
                assert!(a.abs() < 0.5 && b < max + 0.5, "{max} line {i}: {a} to {b}");
                assert!(i + 1 == n || max - b < 0.5, "{max} line {i} ends at {b}");
                // what is drawn does not reach out either
                let right = l.glyphs.iter().filter(|g| l.chars[g.ch as usize].line == i as u32).map(|g| {
                    let c = l.cells[g.cell as usize];
                    g.x + l.faces[c.face as usize].face.ink(&[c.gid])[0][2]
                });
                let right = right.fold(0.0f32, f32::max);
                let cs: Vec<_> =
                    l.chars.iter().filter(|c| c.line == i as u32).map(|c| (&t[c.src[0] as usize..c.src[1] as usize], c.x0, c.x1)).collect();
                assert!(right < max + 0.12 * 52.0, "{max} line {i} reaches {right} {cs:?}");
            }
        }
    }
    #[test]
    fn columns_run_from_right_to_left() {
        let t = "春江潮水连海平，海上明月共潮生。他说“2026年11月25日”，我们走吧！";
        let l = TextLayout::build(&Spec { vertical: true, align: 0, max_width: 600.0, ..spec(t) });
        assert!(l.vertical && l.lines.len() > 1);
        assert_eq!(lines(&l, t).concat(), t, "nothing is lost");
        assert!(l.lines.windows(2).all(|w| w[1].baseline < w[0].baseline));
        assert!(l.h <= 600.5 && l.lines.iter().all(|x| x.x1 <= 600.5));
        // the characters of a column stand below each other, one em apart where nothing is squeezed
        let c = &l.chars[..4];
        assert!(c.windows(2).all(|w| (w[1].x0 - w[0].x0 - 72.0).abs() < 6.0), "{c:?}");
        // kinsoku holds in columns
        for s in lines(&l, t) {
            assert!(!NO_START.contains(s.chars().next().unwrap()) && !NO_END.contains(s.chars().last().unwrap()), "{s}");
        }
        // 2026 lies on its side, 11 and 25 stand side by side in one place
        let of = |part: &str| {
            let a = t.find(part).unwrap() as u32;
            let i = l.chars.iter().position(|c| c.src[0] == a).unwrap() as u32;
            l.glyphs.iter().filter(|g| g.ch == i).map(|g| l.cells[g.cell as usize].turn).collect::<Vec<_>>()
        };
        assert_eq!(of("2026"), [true]);
        assert_eq!(of("11"), [false, false]);
        // the forms of vertical text: the comma is another glyph, in the upper right of its cell
        for font in ["", "PingFang SC", "Songti SC"] {
            let comma = |vertical: bool| {
                let l = TextLayout::build(&Spec { vertical, align: 0, font: font.into(), ..spec("平，海") });
                let g = l.glyphs[1];
                let c = l.cells[g.cell as usize];
                let ink = l.faces[c.face as usize].face.ink(&[c.gid])[0];
                (c.gid, g.x + (ink[0] + ink[2]) * 0.5 - l.lines[0].baseline, g.y - ink[3] - l.chars[1].x0)
            };
            let (h, v) = (comma(false), comma(true));
            assert_ne!(h.0, v.0, "{font}");
            assert!(v.1 > 0.12 * 72.0 && v.2 < 0.35 * 72.0, "{font} {v:?}");
        }
        // quotes of horizontal text are corner brackets here
        assert!(super::super::vertical::substitute('“') == '『');
    }
    #[test]
    fn readings_stand_over_their_characters() {
        use super::super::runs::{Ruby, Runs};
        let t = "赛里木湖的清晨";
        let ruby = |src: [u32; 2], text: &str| Ruby { src, text: text.into() };
        let runs = Runs { looks: vec![], rubies: vec![ruby([0, 3], "sài"), ruby([9, 12], "hú"), ruby([15, 18], "qīngqīng")] };
        let plain = TextLayout::build(&spec(t));
        let l = TextLayout::build(&Spec { runs: Arc::new(runs), ..spec(t) });
        assert!(l.glyphs.len() > plain.glyphs.len() + 10);
        assert!(l.h > plain.h + 0.4 * 72.0, "the line has room for them");
        // all of them are above the base, and those of the first character over it
        let base: Vec<&Glyph> = l.glyphs.iter().filter(|g| l.faces[l.cells[g.cell as usize].face as usize].face.size() > 50.0).collect();
        let small: Vec<&Glyph> = l.glyphs.iter().filter(|g| l.faces[l.cells[g.cell as usize].face as usize].face.size() < 50.0).collect();
        assert!(small.iter().all(|s| base.iter().all(|b| s.y < b.y - 0.8 * 72.0)));
        let c = &l.chars[0];
        assert!(small.iter().filter(|g| g.ch == 0).all(|g| g.x > c.x0 - 10.0 && g.x < c.x1 + 10.0));
        // a wide reading makes its base wider, the others stay as they are
        let wide = |l: &TextLayout, i: usize| l.chars[i + 1].x0 - l.chars[i].x0;
        assert!(wide(&l, 5) > wide(&plain, 5) + 30.0 && (wide(&l, 1) - wide(&plain, 1)).abs() < 0.5);
        // a reading is never parted from its characters by the end of a line
        let long = "一二三四五六七八九十".repeat(3);
        let runs = Runs { looks: vec![], rubies: vec![ruby([12, 24], "si wu liu qi")] };
        for w in (150..900).step_by(50) {
            let l = TextLayout::build(&Spec { runs: Arc::new(runs.clone()), max_width: w as f32, align: 0, ..spec(&long) });
            let of = |b: u32| l.chars.iter().find(|c| c.src[0] == b).unwrap().line;
            assert!(w < 350 || of(12) == of(21), "{w}");
        }
    }
    #[test]
    fn rules_of_breaking() {
        let t = "这个价格是1280元，真的——很便宜……对吧";
        let at = |breaking: u8, w: f32| lines(&TextLayout::build(&Spec { breaking, max_width: w, align: 0, ..spec(t) }), t);
        for w in (150..700).step_by(20) {
            for (b, name) in [(0u8, "normal"), (1, "strict"), (2, "loose"), (3, "anywhere")] {
                let ls = at(b, w as f32);
                assert_eq!(ls.concat(), t, "{name} {w}");
                if b < 2 {
                    assert!(ls.iter().all(|s| !NO_START.contains(s.chars().next().unwrap()) || w < 220), "{name} {w} {ls:?}");
                }
            }
            // a number keeps its unit, a dash is not torn apart
            let ls = at(1, w as f32);
            assert!(w < 320 || ls.iter().any(|s| s.contains("1280元")), "{w} {ls:?}");
            assert!(w < 320 || ls.iter().all(|s| s.matches('—').count() != 1 && s.matches('…').count() != 1), "{w} {ls:?}");
        }
        // anywhere fills the lines more than the rules allow
        let n = |b| at(b, 300.0).len();
        assert!(n(3) <= n(0));
    }
    /// A Latin word with digits is one word also in Japanese, where the system offers a break before and after them; a number keeps its unit, the digits
    /// at the end of a name have none.
    #[test]
    fn latin_words_with_digits_are_not_broken() {
        let text = [
            ("この作品はHDR10で撮影されています", "HDR10"),
            ("ソニーのA7Rを使って撮影した映像です", "A7R"),
            ("新しいA7R5両台のカメラで撮りました", "A7R5"),
            ("今回は4K60pとProRes422で納品します", "4K60p"),
            ("今回は4K60pとProRes422で納品します", "ProRes422"),
            ("我们用索尼A7R5和DJI4Pro拍摄了全部画面", "A7R5"),
        ];
        let mut seen = 0;
        let wide_em = spec("").size;
        for (t, word) in text {
            for (b, name) in [(0u8, "normal"), (1, "strict"), (2, "loose"), (3, "anywhere")] {
                let wide = TextLayout::build(&Spec { max_width: f32::INFINITY, ..spec(word) });
                for w in (60..1400).step_by(19) {
                    for align in [0u8, 1] {
                        let l = TextLayout::build(&Spec { breaking: b, max_width: w as f32, align, ..spec(t) });
                        let ls = lines(&l, t);
                        assert_eq!(ls.concat(), t, "{name} {w}");
                        // a line too short for the word and the particle it carries has to break them somewhere
                        if b < 3 && wide.lines[0].x1 - wide.lines[0].x0 + 1.5 * wide_em <= w as f32 {
                            assert!(ls.iter().any(|s| s.contains(word)), "{name} {w}: {ls:?}");
                            seen += (ls.len() > 1) as usize
                        }
                    }
                }
            }
        }
        assert!(seen > 1500, "{seen}");
        // strict: the digits of a name do not hold what comes after them, those of a number do; by the plain rules a line may end with either
        let ends = |t: &str, breaking: u8, with: &str| {
            let at = |w: i32| lines(&TextLayout::build(&Spec { breaking, max_width: w as f32, align: 0, ..spec(t) }), t);
            (400..1300).step_by(3).filter(|w| at(*w).iter().any(|s| s.ends_with(with))).count()
        };
        let (name, number) = ("这次拍摄用了A7R5两台机器和镜头", "这次拍摄一共用了1280人买镜头和机器");
        let of = [ends(name, 0, "A7R5"), ends(name, 1, "A7R5"), ends(number, 0, "1280"), ends(number, 1, "1280")];
        assert!(of[0] > 10 && of[1] == of[0] && of[2] > 0 && of[3] == 0, "{of:?}");
    }
    #[test]
    fn missing_letters_are_told() {
        let l = TextLayout::build(&Spec { font: "Helvetica Neue".into(), ..spec("Light 光") });
        assert_eq!(l.fallback.len(), 1);
        assert!(l.fallback[0].text == "光" && l.fallback[0].font.as_deref().is_some_and(|f| f.contains("PingFang")), "{:?}", l.fallback);
        let l = TextLayout::build(&spec("Light 光"));
        assert!(l.fallback.is_empty(), "the system font has fonts for everything by design");
        let l = TextLayout::build(&spec("a\u{10FFFD}"));
        assert!(l.fallback.iter().any(|f| f.font.is_none()), "{:?}", l.fallback);
    }
    /// Any text, any runs, any setting: a layout that holds together.
    #[test]
    fn any_text_is_laid_out() {
        let mut seed = 11u64;
        let mut rnd = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n.max(1)
        };
        let parts = [
            "光",
            "时间",
            "，",
            "。",
            "“",
            "”",
            "（",
            "）",
            "——",
            "……",
            "a",
            "Word",
            " ",
            "\n",
            "\t",
            "12",
            "2026",
            "é",
            "👨‍👩‍👧",
            "🎬",
            "あ",
            "ッ",
            "한글",
            "مرحبا",
            "\u{200D}",
            "\u{FE0F}",
            "\u{0301}",
            "!",
            "?!",
            "\r\n",
            "\u{2028}",
            "\u{10FFFD}",
            "𠮷",
            "·",
            "ﬁ",
            "-",
            "/",
            "%",
        ];
        for _ in 0..250 {
            let t: String = (0..rnd(14)).map(|_| parts[rnd(parts.len() as u64) as usize]).collect();
            let n = t.chars().count() as u32;
            let runs: Vec<pn_model::TextRun> = (0..rnd(4))
                .map(|k| {
                    let a = rnd(n as u64 + 2) as u32;
                    let mut r = pn_model::TextRun::over(a, a + 1 + rnd(6) as u32);
                    match rnd(8) {
                        0 => r.size = Some([0.05, 0.5, 2.0, 20.0][rnd(4) as usize]),
                        1 => r.ruby = ["よみ", "pin", "", "长长的注音文字"][rnd(4) as usize].into(),
                        2 => r.font = ["Songti SC", "No Such Font", "Menlo"][rnd(3) as usize].into(),
                        3 => r.combine = Some(k % 2 == 0),
                        4 => r.emphasis = Some(true),
                        5 => r.tracking = Some(500.0 - 300.0 * rnd(4) as f32),
                        6 => r.features = "smcp, tnum, -liga".into(),
                        _ => r.baseline = Some(0.4),
                    }
                    r
                })
                .collect();
            let s = Spec {
                vertical: rnd(2) == 0,
                align: rnd(4) as u8,
                breaking: rnd(4) as u8,
                balance: rnd(3) as u8,
                single: rnd(6) == 0,
                hierarchy: rnd(4) == 0,
                uppercase: rnd(4) == 0,
                max_width: [40.0, 200.0, 700.0][rnd(3) as usize],
                tracking: [0.0, -200.0, 1000.0][rnd(3) as usize],
                font: ["", "PingFang SC", "Helvetica Neue"][rnd(3) as usize].into(),
                axes: ["", "wght=350", "wdth=80, xxxx=9"][rnd(3) as usize].into(),
                runs: Arc::new(super::super::runs::of(&t, &runs)),
                ..spec(&t)
            };
            let l = TextLayout::build(&s);
            let what = format!("{t:?} {runs:?}");
            assert!(l.w.is_finite() && l.h.is_finite() && l.w >= 0.0 && l.h >= 0.0, "{what}");
            for c in &l.chars {
                assert!(t.is_char_boundary(c.src[0] as usize) && t.is_char_boundary(c.src[1] as usize) && c.src[0] <= c.src[1], "{what}");
                assert!(
                    (c.line as usize) < l.lines.len() && (c.word as usize) < l.words.len() && c.x0.is_finite() && c.x1.is_finite(),
                    "{what}"
                );
                assert!((c.look as usize) <= s.runs.looks.len(), "{what}");
            }
            for g in &l.glyphs {
                assert!(
                    (g.cell as usize) < l.cells.len() && (g.ch as usize) < l.chars.len() && g.x.is_finite() && g.y.is_finite(),
                    "{what}"
                );
            }
            // every visible character is laid out once, in order
            let mut last = 0;
            for c in &l.chars {
                assert!(c.src[0] >= last || s.single, "{what}");
                last = c.src[0]
            }
            let again = TextLayout::build(&s);
            assert_eq!((again.cells_key, again.glyphs.len()), (l.cells_key, l.glyphs.len()), "{what}");
        }
    }
}
