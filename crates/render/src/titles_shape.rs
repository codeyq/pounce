//! One paragraph: text → shaped lines. CJK details handled here: phrase-aware balanced line breaking with kinsoku, full-width punctuation
//! squeezing and hanging, curly quotes and dashes taken from the CJK face next to Han text, spacing between Han and Latin, readings, dots of
//! emphasis, vertical text.
use super::layout::{Char, Fallback, Spec, TextLayout, detect_language, face_of};
use super::linebreak::*;
use super::vertical;
use crate::text_ffi::*;
use std::ops::Range;
use std::sync::Arc;

/// Style of a paragraph.
pub(super) struct Para {
    pub face: Face,
    pub size: f32,
    pub weight: u16,
    pub mid: f32,
    pub alpha: f32,
    pub tracking: f32,
    /// The font parameter names this exact face: no synthetic styles.
    pub exact: bool,
    pub lang: &'static str,
}
pub(super) struct ShapedGlyph {
    pub face: u16,
    pub gid: u16,
    /// Along the line, and across it: up, or right in columns.
    pub x: f32,
    pub y: f32,
    /// Index into `ShapedLine::chars`.
    pub ch: u32,
    pub turn: bool,
}
pub(super) struct ShapedLine {
    pub glyphs: Vec<ShapedGlyph>,
    /// Segment-relative char boxes; word = token index.
    pub chars: Vec<Char>,
    /// Advance without trailing blanks, and the parts that hang outside on each side.
    pub w: f32,
    pub hang: [f32; 2],
    pub rtl: bool,
    pub src: [u32; 2],
    /// Room that readings and dots need above and below the line.
    pub room: [f32; 2],
}
/// A cluster: a grapheme, a ligature, or digits side by side.
struct Cl {
    r16: Range<usize>,
    r8: Range<usize>,
    ch: char,
    adv: f32,
    /// Room in front of it and behind it.
    pre: f32,
    gap: f32,
    space: bool,
    /// Glyph used for punctuation metrics.
    glyph: Option<(Face, u16)>,
    /// Font size, baseline shift, look (1 + index).
    em: f32,
    shift: f32,
    look: u16,
    weight: u16,
    italic: bool,
    emphasis: bool,
    /// Vertical text: its glyphs relative to its place, along and across.
    own: Vec<Placed>,
    /// A picture in its place: how long it is along the line, its height, its file.
    picture: Option<(f32, f32, String)>,
}
#[derive(Clone)]
struct Placed {
    face: Face,
    gid: u16,
    x: f32,
    y: f32,
    turn: bool,
}
struct RubyShape {
    /// Clusters it stands over.
    over: Range<usize>,
    glyphs: Vec<Placed>,
    /// Index of the part each glyph belongs to, and the number of parts.
    part: Vec<usize>,
    parts: usize,
    w: f32,
    size: f32,
    /// Characters of the reading are set apart to the width of their base.
    spread: bool,
}
/// Size of readings and dots, in ems of their base.
const RUBY: f32 = 0.5;
const DOT: f32 = 0.2;

fn latin(c: char) -> bool {
    c.is_alphanumeric() && !is_cjk(c) && !is_hangul(c) && (c as u32) < 0x2E80
}

impl TextLayout {
    /// Lines of one segment (no hard breaks inside). `src` maps bytes of the normalized text to the source.
    pub(super) fn shape(&mut self, text: &str, at: usize, src: &[u32], st: &Para, spec: &Spec, max: f32) -> Vec<ShapedLine> {
        let lang = if text.is_empty() { "" } else { st.lang };
        let g16 = graphemes(text);
        let map = utf16_map(text);
        let spans = spans(text, at, src, st, spec, lang);
        let tracked = spec.tracking != 0.0 || spec.runs.looks.iter().any(|r| r.tracking.is_some());
        let ts = Typeset::new(text, &st.face, &spans, lang, !tracked);
        // clusters in logical order with their advances
        let mut cl: Vec<Cl> = g16
            .windows(2)
            .map(|w| {
                let r8 = map[w[0]] as usize..map[w[1]] as usize;
                let ch = text[r8.clone()].chars().next().unwrap_or(' ');
                let look = spec.runs.find(src[at + r8.start]);
                let k = look.map_or(1.0, |l| l.1.size);
                Cl {
                    r16: w[0]..w[1],
                    r8,
                    ch,
                    adv: 0.0,
                    pre: 0.0,
                    gap: 0.0,
                    space: ch.is_whitespace(),
                    glyph: None,
                    em: st.size * k,
                    shift: look.map_or(0.0, |l| l.1.baseline) * st.size,
                    look: look.map_or(0, |l| l.0 as u16 + 1),
                    weight: look.and_then(|l| l.1.weight).unwrap_or(st.weight),
                    italic: look.and_then(|l| l.1.italic).unwrap_or(spec.italic),
                    emphasis: look.is_some_and(|l| l.1.emphasis),
                    own: vec![],
                    picture: look.filter(|l| !l.1.image.is_empty()).map(|l| (0.0, st.size * k, l.1.image.clone())),
                }
            })
            .collect();
        let find = |cl: &[Cl], idx: u32| cl.partition_point(|c| c.r16.start <= idx as usize).saturating_sub(1);
        let full = ts.line(0..ts.len16);
        let mut seen = vec![false; cl.len()];
        for r in &full.runs {
            for g in &r.glyphs {
                let i = find(&cl, g.idx);
                cl[i].adv += g.adv;
                seen[i] = true;
                if cl[i].glyph.is_none() && (OPENING.contains(cl[i].ch) || CLOSING.contains(cl[i].ch)) {
                    cl[i].glyph = Some((r.face.clone(), g.gid));
                }
            }
        }
        // ligatures: graphemes without a glyph of their own join the previous cluster
        let mut k = 0;
        while k < cl.len() {
            if k > 0 && !seen[k] && !cl[k].space {
                let (e16, e8) = (cl[k].r16.end, cl[k].r8.end);
                cl[k - 1].r16.end = e16;
                cl[k - 1].r8.end = e8;
                cl.remove(k);
                seen.remove(k);
            } else {
                k += 1;
            }
        }
        self.note_fallbacks(text, &cl, &full, st, spec);
        // characters of one picture are one
        for k in (1..cl.len()).rev() {
            if cl[k].picture.is_some() && cl[k].look == cl[k - 1].look {
                let c = cl.remove(k);
                (cl[k - 1].r16.end, cl[k - 1].r8.end) = (c.r16.end, c.r8.end);
                cl[k - 1].adv += c.adv
            }
        }
        if spec.vertical {
            stand_up(text, at, src, &mut cl, &full, &spans, st, spec, lang)
        }
        for c in &mut cl {
            let Some((len, em, path)) = &mut c.picture else { continue };
            let wide = super::pictures::get(path).aspect();
            // in columns a picture stands, no wider than they are
            if spec.vertical {
                *em = *em / wide.max(1.0);
                *len = *em
            } else {
                *len = *em * wide
            }
            (c.adv, c.space, c.emphasis) = (*len, false, false);
            // it is neither a letter nor a mark: a line may end on either side of it
            c.ch = '\u{FFFC}';
            c.glyph = None;
            c.own.clear()
        }
        // blank before and after the ink of punctuation
        let ink: Vec<Option<[f32; 2]>> = cl.iter().map(|c| blanks(c, spec.vertical)).collect();
        // gaps: tracking, Han-Latin spacing, punctuation squeezing
        for i in 0..cl.len() {
            let tracking = spec
                .runs
                .looks
                .get((cl[i].look as usize).wrapping_sub(1))
                .and_then(|r| r.tracking)
                .map_or(st.tracking, |t| t / 1000.0 * cl[i].em);
            let mut gap = if is_joining(cl[i].ch) { 0.0 } else { tracking };
            if let Some(nx) = cl.get(i + 1) {
                let (a, b) = (cl[i].ch, nx.ch);
                if is_ideo(a) && latin(b) || latin(a) && is_ideo(b) {
                    gap += spec.cjk_spacing / 1000.0 * st.size;
                }
                if let (Some(p), Some(q)) = (ink[i], ink[i + 1]) {
                    let em = cl[i].em.min(nx.em);
                    let (ac, ao, bc, bo) = (CLOSING.contains(a), OPENING.contains(a), CLOSING.contains(b), OPENING.contains(b));
                    let tail = if p[1] > 0.38 * em { p[1] } else { 0.0 };
                    let lead = if q[0] > 0.38 * em { q[0] } else { 0.0 };
                    let cut = if ac && bc {
                        (tail - 0.1 * em).max(0.0)
                    } else if ac && bo {
                        (tail + lead - 0.55 * em).max(0.0)
                    } else if ao && bo {
                        (lead - 0.1 * em).max(0.0)
                    } else {
                        0.0
                    };
                    gap -= cut.min(0.5 * em);
                }
            }
            cl[i].gap = gap;
        }
        let rubies = self.rubies(at, src, &mut cl, st, spec);
        // break opportunities
        let items = items(text, &cl, &rubies, spec, lang);
        let tok = tokens(text, Unit::LineBreak, lang);
        let word_of = |u: usize| tok.partition_point(|r| r.end <= u) as u32;
        let ranges = break_lines(&items, max, spec.balance(), self.wrap.orphan);
        let n = ranges.len();
        let ctx = Ctx { text, at, src, st, spec, ts: &ts, cl: &cl, ink: &ink, rubies: &rubies, word_of: &word_of };
        let lines = ranges
            .into_iter()
            .enumerate()
            .map(|(i, r)| self.shape_line(&ctx, r, (spec.fills() && i + 1 < n && max.is_finite()).then_some(max)))
            .collect();
        if max.is_finite() {
            Arc::make_mut(&mut self.wrap).paras.push(items)
        }
        lines
    }
    /// Characters that the font of the title does not have.
    fn note_fallbacks(&mut self, text: &str, cl: &[Cl], full: &RawLine, st: &Para, spec: &Spec) {
        let own = st.face.family_name();
        // the system font is many fonts by design; characters with a font of their own are not in that of the title
        let named = !own.starts_with('.') && spec.runs.looks.iter().all(|l| l.font.is_empty());
        for r in full.runs.iter().filter(|r| !r.face.is_color()) {
            let (lost, fam) = (r.face.is_last_resort(), r.face.family_name());
            for g in &r.glyphs {
                let gone = lost || g.gid == 0;
                if !gone && (!named || fam == own) {
                    continue;
                }
                let Some(c) = cl.get(cl.partition_point(|c| c.r16.start <= g.idx as usize).saturating_sub(1)) else { continue };
                let s = &text[c.r8.clone()];
                if s.trim().is_empty() || c.picture.is_some() {
                    continue;
                }
                let font = (!gone).then(|| fam.clone());
                match self.fallback.iter_mut().find(|f| f.font == font) {
                    Some(f) if f.text.contains(s) || f.text.chars().count() >= 40 => {}
                    Some(f) => f.text.push_str(s),
                    None => self.fallback.push(Fallback { text: s.into(), font }),
                }
            }
        }
    }
    /// Readings over the clusters, which make room for them.
    fn rubies(&mut self, at: usize, src: &[u32], cl: &mut [Cl], st: &Para, spec: &Spec) -> Vec<RubyShape> {
        let mut out = vec![];
        for r in &spec.runs.rubies {
            let inside = |c: &Cl| {
                let s = src[at + c.r8.start];
                r.src[0] <= s && s < r.src[1]
            };
            let Some(a) = cl.iter().position(inside) else { continue };
            let b = a + cl[a..].iter().take_while(|c| inside(c)).count();
            let em = cl[a..b].iter().map(|c| c.em).fold(0.0, f32::max);
            let size = RUBY * em;
            let lang = detect_language(&r.text);
            let face = face_of(spec, &spec.font, st.weight.min(600), false, size, "").0;
            let (glyphs, part, parts, w) = stand_alone(&r.text, &face, lang, spec.vertical);
            // readings in letters do not touch each other
            let w = if lang.is_empty() { w + 0.3 * size } else { w };
            let base: f32 = cl[a..b].iter().map(|c| c.adv).sum::<f32>() + cl[a..b - 1].iter().map(|c| c.gap).sum::<f32>();
            if w > base {
                // the base makes room: whole steps between its characters, half a step at its ends
                let step = (w - base) / (b - a) as f32;
                cl[a].pre += 0.5 * step;
                for c in &mut cl[a..b - 1] {
                    c.gap += step
                }
                cl[b - 1].gap += 0.5 * step;
            }
            out.push(RubyShape { over: a..b, glyphs, part, parts, w, size, spread: !lang.is_empty() });
        }
        out
    }
    fn shape_line(&mut self, x: &Ctx, r: Range<usize>, fill: Option<f32>) -> ShapedLine {
        let (cl, st, spec) = (x.cl, x.st, x.spec);
        let (mut a, mut b) = (r.start, r.end);
        while b > a && cl[b - 1].space {
            b -= 1;
        }
        while a < b && cl[a].space && r.start > 0 {
            a += 1;
        }
        let sb = |p: usize| x.src[x.at + p];
        if b <= a {
            let p = if r.start < cl.len() { sb(cl[r.start].r8.start) } else { sb(x.text.len()) };
            return ShapedLine { glyphs: vec![], chars: vec![], w: 0.0, hang: [0.0; 2], rtl: false, src: [p, p], room: [0.0; 2] };
        }
        let line = &cl[a..b];
        let find = |idx: u32| line.partition_point(|c| c.r16.start <= idx as usize).saturating_sub(1);
        let mut x0 = vec![f32::INFINITY; line.len()];
        let mut x1 = vec![f32::NEG_INFINITY; line.len()];
        struct Tmp {
            face: u16,
            gid: u16,
            x: f32,
            y: f32,
            c: usize,
            turn: bool,
        }
        let mut tmp: Vec<Tmp> = vec![];
        let (mut rtl_glyphs, mut n_glyphs) = (0usize, 0usize);
        if spec.vertical {
            let mut pen = 0.0;
            for (c, k) in line.iter().enumerate() {
                (x0[c], x1[c]) = (pen, pen + k.adv);
                if let Some((len, em, path)) = &k.picture {
                    use super::pictures::{HEAD, get};
                    let face = self.picture_index(&st.face, path, *em);
                    let wide = get(path).aspect() * em;
                    tmp.push(Tmp { face, gid: 0, x: pen + HEAD * em + 0.5 * (len - em), y: k.shift - 0.5 * wide, c, turn: false });
                }
                for g in &k.own {
                    let face = self.face_index(&g.face, k.weight, st.exact, k.italic);
                    tmp.push(Tmp { face, gid: g.gid, x: pen + g.x, y: g.y + k.shift, c, turn: g.turn });
                }
                pen += k.adv;
            }
        } else {
            for run in &x.ts.line(line[0].r16.start..line[line.len() - 1].r16.end).runs {
                for g in &run.glyphs {
                    let c = find(g.idx);
                    if line[c].picture.is_some() {
                        (x0[c], x1[c]) = (x0[c].min(g.x), x1[c].max(g.x + g.adv));
                        rtl_glyphs += run.rtl as usize;
                        continue;
                    }
                    let face = self.face_index(&run.face, line[c].weight, st.exact, line[c].italic);
                    x0[c] = x0[c].min(g.x);
                    x1[c] = x1[c].max(g.x + g.adv);
                    tmp.push(Tmp { face, gid: g.gid, x: g.x, y: g.y + line[c].shift, c, turn: false });
                    rtl_glyphs += run.rtl as usize;
                }
                n_glyphs += run.glyphs.len();
            }
        }
        let rtl = rtl_glyphs * 2 > n_glyphs;
        // a picture is as long as it is, whatever stood for it: what comes behind it along the line is moved
        let mut more = vec![0f32; line.len()];
        for c in 0..line.len() {
            let Some((len, em, path)) = line[c].picture.as_ref().filter(|_| !spec.vertical && x0[c].is_finite()) else { continue };
            more[c] = len - (x1[c] - x0[c]);
            x1[c] = x0[c] + len;
            let face = self.picture_index(&st.face, path, *em);
            tmp.push(Tmp { face, gid: 0, x: x0[c], y: line[c].shift, c, turn: false });
        }
        // extra spacing accumulates in visual order
        let mut vis: Vec<usize> = (0..line.len()).filter(|&c| x0[c].is_finite()).collect();
        vis.sort_by(|p, q| x0[*p].total_cmp(&x0[*q]).then(p.cmp(q)));
        let mut off = vec![0f32; line.len()];
        let gap_after = |k: usize| -> f32 {
            let (c, Some(&n)) = (vis[k], vis.get(k + 1)) else { return 0.0 };
            more[c]
                + if n == c + 1 {
                    line[c].gap + line[n].pre
                } else if c == n + 1 {
                    line[n].gap + line[c].pre
                } else {
                    st.tracking
                }
        };
        let place = |off: &mut [f32], more: &dyn Fn(usize) -> f32| -> f32 {
            let mut acc = vis.first().map_or(0.0, |c| line[*c].pre);
            for k in 0..vis.len() {
                off[vis[k]] = acc;
                acc += gap_after(k) + more(k);
            }
            vis.iter().map(|&c| x1[c] + off[c]).fold(0.0, f32::max)
        };
        let mut w = place(&mut off, &|_| 0.0);
        // full-width punctuation at the edges hangs its blank half outside. CoreText may have made it narrow there already: lines that fill the width
        // have to know exactly; for others that puts the whole mark outside, which is how lines have always been centred
        let blank = |lay: &TextLayout, c: usize| -> Option<[f32; 2]> {
            if spec.vertical || fill.is_none() {
                return x.ink[a + c];
            }
            let t = tmp.iter().find(|t| t.c == c)?;
            let b = lay.faces[t.face as usize].upright(&[t.gid])[0];
            Some([t.x + b[0] - x0[c], x1[c] - t.x - b[2]])
        };
        let mut hang = [0.0; 2];
        if let (Some(&f), Some(&l)) = (vis.first(), vis.last()) {
            if OPENING.contains(line[f].ch)
                && let Some(i) = blank(self, f)
                && i[0] > 0.38 * line[f].em
            {
                hang[0] = i[0] - 0.08 * line[f].em;
            }
            if CLOSING.contains(line[l].ch)
                && let Some(i) = blank(self, l)
                && i[1] > 0.38 * line[l].em
            {
                hang[1] = i[1] - 0.08 * line[l].em;
            }
        }
        if let Some(max) = fill {
            let slack = max - (w - hang[0] - hang[1]);
            let spaces = vis.iter().filter(|c| line[**c].space).count();
            let stretch = |k: usize| -> bool {
                let Some(&n) = vis.get(k + 1) else { return false };
                let c = vis[k];
                if spaces > 0 && !line.iter().any(|c| is_cjk(c.ch)) {
                    line[c].space
                } else {
                    line[c].space || is_cjk(line[c].ch) || is_cjk(line[n].ch) || is_hangul(line[c].ch)
                }
            };
            let n = (0..vis.len()).filter(|k| stretch(*k)).count();
            // a line that is much too short is not torn apart
            if n > 0 && slack > 0.0 && slack < 0.4 * max {
                let each = slack / n as f32;
                w = place(&mut off, &|k| if stretch(k) { each } else { 0.0 });
            }
        }
        let mut glyphs: Vec<ShapedGlyph> = tmp
            .into_iter()
            .map(|t| ShapedGlyph { face: t.face, gid: t.gid, x: t.x + off[t.c], y: t.y, ch: t.c as u32, turn: t.turn })
            .collect();
        let span = |c: usize| (x0[c] + off[c], x1[c] + off[c]);
        let mut room = [0f32; 2];
        for r in x.rubies.iter().filter(|r| r.over.start >= a && r.over.end <= b) {
            let over: Vec<usize> = (r.over.start - a..r.over.end - a).filter(|c| x0[*c].is_finite()).collect();
            if over.is_empty() || r.glyphs.is_empty() {
                continue;
            }
            let (lo, hi) = over.iter().map(|c| span(*c)).fold((f32::INFINITY, f32::NEG_INFINITY), |p, q| (p.0.min(q.0), p.1.max(q.1)));
            let free = (hi - lo - r.w).max(0.0);
            let lead = if r.spread { 0.0 } else { 0.15 * r.size };
            let (begin, step) = if r.spread { (0.5 * free / r.parts as f32, free / r.parts as f32) } else { (0.5 * free, 0.0) };
            let begin = begin + lead + if hi - lo < r.w { 0.5 * (hi - lo - r.w) } else { 0.0 };
            let em = over.iter().map(|c| line[*c].em).fold(0.0, f32::max);
            let mid = st.mid * em / st.size;
            // bottom of its box on the top of the base
            let rise = if spec.vertical { 0.54 * em + 0.5 * r.size } else { mid + 0.54 * em + if r.spread { 0.12 } else { 0.22 } * r.size };
            room[0] = room[0].max(0.54 * em + r.size * 1.05 - 0.5 * em);
            for (g, part) in r.glyphs.iter().zip(&r.part) {
                let face = self.face_index(&g.face, st.weight.min(600), st.exact, false);
                let gx = lo + begin + step * *part as f32 + g.x;
                // a reading moves with the character it stands over
                let c = over
                    .iter()
                    .copied()
                    .min_by(|p, q| (span(*p).0 + span(*p).1 - 2.0 * gx).abs().total_cmp(&(span(*q).0 + span(*q).1 - 2.0 * gx).abs()));
                glyphs.push(ShapedGlyph { face, gid: g.gid, x: gx, y: rise + g.y, ch: c.unwrap_or(0) as u32, turn: g.turn });
            }
        }
        // dots: below in Chinese, above in Japanese, at the right of columns
        let above = st.lang == "ja";
        for c in (0..line.len()).filter(|c| line[*c].emphasis && x0[*c].is_finite() && !line[*c].space && !is_wide_punct(line[*c].ch)) {
            let em = line[c].em;
            let dot = Face::ui(400, em * DOT).fallback("●", "");
            let t = Typeset::new("●", &dot, &[], "", true).line(0..1);
            let Some((f, gid)) = t.runs.first().and_then(|r| r.glyphs.first().map(|g| (r.face.clone(), g.gid))) else { continue };
            let ink = f.ink(&[gid])[0];
            let (p, q) = span(c);
            let mid = st.mid * em / st.size;
            let far = 0.62 * em;
            let across = if spec.vertical {
                far
            } else if above {
                mid + far
            } else {
                mid - far
            };
            let (cx, cy) = ((ink[0] + ink[2]) * 0.5, (ink[1] + ink[3]) * 0.5);
            let face = self.face_index(&f, 400, true, false);
            let along = (p + q) * 0.5;
            let (gx, gy) = if spec.vertical { (along + cy, across - cx) } else { (along - cx, across - cy) };
            glyphs.push(ShapedGlyph { face, gid, x: gx, y: gy, ch: c as u32, turn: false });
            let k = if above || spec.vertical { 0 } else { 1 };
            room[k] = room[k].max(0.24 * em);
        }
        let chars = (0..line.len())
            .map(|c| {
                let (p, q) = if x0[c].is_finite() { span(c) } else { (0.0, 0.0) };
                Char {
                    x0: p,
                    x1: q,
                    line: 0,
                    word: (x.word_of)(line[c].r16.start),
                    order: 0,
                    src: [sb(line[c].r8.start), sb(line[c].r8.end)],
                    space: line[c].space,
                    look: line[c].look,
                }
            })
            .collect();
        ShapedLine { glyphs, chars, w, hang, rtl, src: [sb(line[0].r8.start), sb(line[line.len() - 1].r8.end)], room }
    }
}
struct Ctx<'a> {
    text: &'a str,
    at: usize,
    src: &'a [u32],
    st: &'a Para,
    spec: &'a Spec,
    ts: &'a Typeset,
    cl: &'a [Cl],
    ink: &'a [Option<[f32; 2]>],
    rubies: &'a [RubyShape],
    word_of: &'a dyn Fn(usize) -> u32,
}
/// Faces of the parts of a text that are not in the face of the paragraph (UTF-16 ranges).
fn spans(text: &str, at: usize, src: &[u32], st: &Para, spec: &Spec, lang: &str) -> Vec<(Range<usize>, Face)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out: Vec<(Range<usize>, Face)> = vec![];
    let mut faces: Vec<(usize, Face)> = vec![];
    let mut last: Option<usize> = None;
    let mut u = 0;
    for (b, c) in &chars {
        let n = c.len_utf16();
        let run = spec.runs.find(src.get(at + b).copied().unwrap_or(u32::MAX)).filter(|r| r.1.shapes());
        if let Some((i, r)) = run {
            let face = match faces.iter().find(|f| f.0 == i) {
                Some(f) => f.1.clone(),
                None => {
                    let of = |font: &str| {
                        face_of(spec, font, r.weight.unwrap_or(st.weight), r.italic.unwrap_or(spec.italic), st.size * r.size, &r.features)
                    };
                    let (face, found) = of(if r.font.is_empty() { &spec.font } else { &r.font });
                    // a font that is not installed leaves the characters in the font of the title
                    let face = if found || r.font.is_empty() { face } else { of(&spec.font).0 };
                    faces.push((i, face.clone()));
                    face
                }
            };
            match out.last_mut() {
                Some(o) if last == Some(i) && o.0.end == u => o.0.end = u + n,
                _ => out.push((u..u + n, face)),
            }
        }
        last = run.map(|r| r.0);
        u += n
    }
    // curly quotes, dashes, ellipses next to CJK come from the CJK face; they come last and win
    if !lang.is_empty() && lang != "ko" {
        let near = |mut it: Box<dyn Iterator<Item = char> + '_>| it.find(|c| !c.is_whitespace() && !is_ambiguous(*c)).is_some_and(is_cjk);
        let mut cjk: Vec<(Face, Face)> = vec![];
        let mut add = vec![];
        let mut u = 0;
        for (k, (_, c)) in chars.iter().enumerate() {
            if is_ambiguous(*c)
                && (near(Box::new(chars[..k].iter().rev().map(|x| x.1))) || near(Box::new(chars[k + 1..].iter().map(|x| x.1))))
            {
                let base = out.iter().find(|s| s.0.contains(&u)).map_or(&st.face, |s| &s.1).clone();
                let f = match cjk.iter().find(|f| f.0 == base) {
                    Some(f) => f.1.clone(),
                    None => {
                        let f = base.fallback(if lang == "ja" { "あ" } else { "中" }, lang);
                        cjk.push((base.clone(), f.clone()));
                        f
                    }
                };
                if f != base {
                    add.push((u..u + 1, f))
                }
            }
            u += c.len_utf16();
        }
        out.extend(add)
    }
    out
}
/// Blank in front of and behind the ink of a full-width punctuation mark, along the line.
fn blanks(c: &Cl, vertical: bool) -> Option<[f32; 2]> {
    if vertical {
        if !(OPENING.contains(c.ch) || CLOSING.contains(c.ch)) {
            return None;
        }
        let g = c.own.first().filter(|g| !g.turn)?;
        let b = g.face.ink(&[g.gid])[0];
        return (b[3] > b[1]).then(|| [g.x - b[3], c.adv - (g.x - b[1])]);
    }
    let (f, g) = c.glyph.as_ref()?;
    let b = f.ink(&[*g])[0];
    Some([b[0], c.adv - b[2]])
}
/// Glyphs of a text by itself, along and across its line: glyphs, part of each, number of parts, length.
fn stand_alone(text: &str, face: &Face, lang: &str, vertical: bool) -> (Vec<Placed>, Vec<usize>, usize, f32) {
    let g16 = graphemes(text);
    let parts = g16.len().saturating_sub(1).max(1);
    let part_of = |i: u32| g16.partition_point(|g| *g <= i as usize).saturating_sub(1);
    let standing = vertical && text.chars().any(super::vertical::upright);
    let ts = if standing {
        Typeset::with_vertical(text, face, &[], lang, true, std::slice::from_ref(&(0..text.encode_utf16().count())))
    } else {
        Typeset::new(text, face, &[], lang, true)
    };
    let line = ts.line(0..ts.len16);
    let (mut out, mut part) = (vec![], vec![]);
    if !vertical {
        for r in &line.runs {
            for g in &r.glyphs {
                out.push(Placed { face: r.face.clone(), gid: g.gid, x: g.x, y: g.y, turn: false });
                part.push(part_of(g.idx))
            }
        }
        return (out, part, parts, line.width);
    }
    let mut pen = 0.0;
    for r in &line.runs {
        let ids: Vec<u16> = r.glyphs.iter().map(|g| g.gid).collect();
        let m = r.face.metrics();
        if standing {
            for ((g, o), adv) in r.glyphs.iter().zip(r.face.vertical_origins(&ids)).zip(r.face.vertical_advances(&ids)) {
                out.push(Placed { face: r.face.clone(), gid: g.gid, x: pen - o[1], y: o[0], turn: false });
                part.push(part_of(g.idx));
                pen += adv
            }
        } else {
            for g in &r.glyphs {
                out.push(Placed { face: r.face.clone(), gid: g.gid, x: g.x, y: -0.5 * (m.ascent - m.descent), turn: true });
                part.push(part_of(g.idx))
            }
            pen = line.width
        }
    }
    (out, part, parts, pen)
}
/// Vertical text: glyphs of the clusters and how far down they reach.
fn stand_up(
    text: &str,
    at: usize,
    src: &[u32],
    cl: &mut Vec<Cl>,
    full: &RawLine,
    spans: &[(Range<usize>, Face)],
    st: &Para,
    spec: &Spec,
    lang: &str,
) {
    // digits side by side become one cluster
    let chars: Vec<char> = cl.iter().map(|c| if c.r8.len() == c.ch.len_utf8() { c.ch } else { '\u{FFFD}' }).collect();
    let says = |i: usize| (cl[i].look > 0).then(|| spec.runs.looks[cl[i].look as usize - 1].combine).flatten();
    let groups = if lang.is_empty() { vec![] } else { vertical::side_by_side(&chars, &says) };
    // quotes and dashes that came from a CJK face stand; alone in Latin text they lie
    let from_cjk = |c: &Cl| spans.iter().any(|s| s.0.contains(&c.r16.start));
    let upright = |c: &Cl| vertical::upright(c.ch) || is_ambiguous(c.ch) && from_cjk(c);
    let ups: Vec<Range<usize>> = cl.iter().filter(|c| upright(c)).map(|c| c.r16.clone()).collect();
    let tv = Typeset::with_vertical(text, &st.face, spans, lang, false, &ups);
    let standing = tv.line(0..tv.len16);
    let find = |cl: &[Cl], idx: u32| cl.partition_point(|c| c.r16.start <= idx as usize).saturating_sub(1);
    let mut own: Vec<Vec<Placed>> = vec![vec![]; cl.len()];
    let mut adv = vec![0f32; cl.len()];
    for r in &standing.runs {
        let ids: Vec<u16> = r.glyphs.iter().map(|g| g.gid).collect();
        for ((g, o), a) in r.glyphs.iter().zip(r.face.vertical_origins(&ids)).zip(r.face.vertical_advances(&ids)) {
            let i = find(cl, g.idx);
            if upright(&cl[i]) {
                own[i].push(Placed { face: r.face.clone(), gid: g.gid, x: adv[i] - o[1], y: o[0], turn: false });
                // emoji and symbols without vertical metrics take their width
                adv[i] += if a > 0.0 { a } else { cl[i].em };
            }
        }
    }
    let mut first: Vec<Option<f32>> = vec![None; cl.len()];
    for r in &full.runs {
        let m = r.face.metrics();
        let drop = -0.5 * (m.ascent - m.descent);
        for g in &r.glyphs {
            let i = find(cl, g.idx);
            if upright(&cl[i]) {
                continue;
            }
            let x = *first[i].get_or_insert(g.x);
            own[i].push(Placed { face: r.face.clone(), gid: g.gid, x: g.x - x, y: drop + g.y, turn: true });
            adv[i] += g.adv;
        }
    }
    for (i, c) in cl.iter_mut().enumerate() {
        c.own = std::mem::take(&mut own[i]);
        if adv[i] > 0.0 {
            c.adv = adv[i]
        }
    }
    for g in groups.into_iter().rev() {
        let (a, b) = (g.start, g.end);
        let part = &text[cl[a].r8.start..cl[b - 1].r8.end];
        let em = cl[a].em;
        let face = |size: f32| {
            let look = spec.runs.looks.get((cl[a].look as usize).wrapping_sub(1));
            let font = look.map(|l| l.font.as_str()).filter(|f| !f.is_empty()).unwrap_or(&spec.font);
            face_of(spec, font, cl[a].weight, cl[a].italic, size, look.map_or("", |l| &l.features)).0
        };
        let set = |size: f32| {
            let t = Typeset::new(part, &face(size), &[], lang, true);
            t.line(0..t.len16)
        };
        let mut size = em;
        let mut l = set(size);
        if l.width > 1.02 * em {
            size = em * em / l.width;
            l = set(size)
        }
        let cap = l.runs.first().map_or(0.7 * size, |r| r.face.metrics().cap);
        let own: Vec<Placed> = l
            .runs
            .iter()
            .flat_map(|r| {
                r.glyphs.iter().map(|g| Placed {
                    face: r.face.clone(),
                    gid: g.gid,
                    x: 0.5 * em + 0.5 * cap - g.y,
                    y: g.x - 0.5 * l.width,
                    turn: false,
                })
            })
            .collect();
        let (e16, e8) = (cl[b - 1].r16.end, cl[b - 1].r8.end);
        let c = &mut cl[a];
        (c.r16.end, c.r8.end, c.adv, c.own) = (e16, e8, em, own);
        // it behaves like an ideograph: no extra space on its sides
        c.ch = '〇';
        cl.drain(a + 1..b);
    }
    let _ = (at, src);
}
/// What may break where.
fn items(text: &str, cl: &[Cl], rubies: &[RubyShape], spec: &Spec, lang: &str) -> Vec<Item> {
    let phrase: Vec<usize> = tokens(text, Unit::LineBreak, lang).iter().map(|r| r.end).collect();
    let words: Vec<usize> = if lang.starts_with("zh") || lang == "ja" {
        tokens(text, Unit::Word, lang).iter().flat_map(|r| [r.start, r.end]).collect()
    } else {
        vec![]
    };
    let (strict, loose, anywhere) = (spec.breaking == 1, spec.breaking == 2, spec.breaking == 3);
    let no_start = |c: char| NO_START.contains(c) && !(loose && LOOSE_START.contains(c));
    let no_end = |c: char| NO_END.contains(c);
    // the digits that end at `i` are a number, not the end of a name (A7R5)
    let number = |i: usize| {
        let letter = cl[..=i].iter().rev().map(|c| c.ch).find(|c| !c.is_ascii_digit());
        cl[i].ch.is_ascii_digit() && !letter.is_some_and(|c| c.is_ascii_alphabetic())
    };
    (0..cl.len())
        .map(|i| {
            let c = &cl[i];
            let mut brk = f32::INFINITY;
            if let Some(nx) = cl.get(i + 1)
                && !nx.space
            {
                let (a, b, end) = (c.ch, nx.ch, c.r16.end);
                let last = text[c.r8.clone()].chars().last().unwrap_or(a);
                if c.space || phrase.binary_search(&end).is_ok() {
                    brk = 0.0;
                } else if is_cjk(a) && is_cjk(b) && !no_start(b) && !no_end(a) {
                    brk = if words.binary_search(&end).is_ok() { 0.02 } else { 0.06 };
                } else if matches!(last, '-' | '/' | '–' | '—') && b.is_alphabetic() && i > 0 && cl[i - 1].ch.is_alphabetic() {
                    brk = 0.02;
                }
                if brk == 0.0 && !c.space && (no_start(b) || no_end(a)) {
                    brk = f32::INFINITY;
                }
                // a Latin word with digits is one word: the system parts HDR and 10 in Japanese
                if last.is_ascii_alphanumeric() && b.is_ascii_alphanumeric() {
                    brk = f32::INFINITY
                }
                // a number stays with its unit, a pair of dashes or dots together
                if strict
                    && (number(i) && (is_ideo(b) || matches!(b, '%' | '℃' | '°'))
                        || a == b && matches!(a, '—' | '…'))
                {
                    brk = f32::INFINITY
                }
                if anywhere {
                    brk = if c.space { 0.0 } else { 0.01 }
                }
                if rubies.iter().any(|r| r.over.contains(&i) && r.over.contains(&(i + 1))) {
                    brk = f32::INFINITY
                }
            }
            // (and what closes behind it)
            let ends = |c: char| matches!(c, '，' | '。' | '；' | '：' | '？' | '！' | '、' | '…');
            let clause = ends(c.ch) || matches!(c.ch, '”' | '’' | '」' | '』' | '）') && i > 0 && ends(cl[i - 1].ch);
            Item { w: c.pre + c.adv + c.gap, gap: c.gap, space: c.space, brk, clause }
        })
        .collect()
}
