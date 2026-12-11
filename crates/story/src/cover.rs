//! Covers: which picture of a film stands for it, and where words go on it.
use pn_base::*;
use pn_vision::frames::{Picture, Pixels};
use pn_vision::geom::Box2;
use pn_vision::quality::{self, Flaw, FrameQuality, QualityOptions};
use pn_vision::reframe::{self, Interest, Kind};
use pn_vision::{apple, search};

/// Cells of the map of what is restless in a picture.
const CELLS: (usize, usize) = (32, 18);

/// A picture, looked at.
#[derive(Clone, Debug)]
pub struct Seen {
    /// How well it stands for the film: 0 not at all, 1 and a little more: hardly better.
    pub score: f32,
    pub quality: FrameQuality,
    pub faces: usize,
    /// Height of the largest face, of the picture.
    pub face: f32,
    /// How colourful it is, 0..1.
    pub colour: f32,
    /// A picture that is for use and not for looking at (a page, a screen).
    pub utility: bool,
    pub interests: Vec<Interest>,
    pub print: Vec<f32>,
    /// The picture without black bars at its sides, 0..1.
    pub inner: Box2,
    /// Where things are small and many, cell by cell, 0..1.
    busy: Vec<f32>,
}
impl Seen {
    pub fn flaws(&self) -> Vec<Flaw> {
        self.quality.flaws()
    }
    /// What speaks for it and against it, in a few words.
    pub fn why(&self) -> String {
        let mut v: Vec<String> = vec![];
        match self.faces {
            0 => {}
            1 => v.push("one face".into()),
            n => v.push(format!("{n} faces")),
        }
        if self.quality.eyes.is_some_and(|e| e >= 0.45) {
            v.push("eyes open".into())
        }
        let sharp = self.quality.face_sharpness.unwrap_or(self.quality.sharpness.score);
        if sharp >= 0.6 {
            v.push("sharp".into())
        }
        if self.colour >= 0.5 {
            v.push("colourful".into())
        }
        for f in self.flaws() {
            v.push(
                match f {
                    Flaw::Blurred => "out of focus",
                    Flaw::MotionBlurred => "blurred by motion",
                    Flaw::Underexposed => "dark",
                    Flaw::Overexposed => "too bright",
                    Flaw::Shaky => "shaky",
                    Flaw::EyesClosed => "eyes closed",
                    Flaw::Empty => "nothing in it",
                }
                .into(),
            )
        }
        if self.utility {
            v.push("looks like a page or a screen".into())
        }
        v.join(", ")
    }
    /// How alike two pictures are: 0 the same.
    pub fn apart(&self, o: &Seen) -> f32 {
        if self.print.len() != o.print.len() || self.print.is_empty() {
            return 1.0;
        }
        let (mut d, mut a, mut b) = (0.0f32, 0.0f32, 0.0f32);
        for (x, y) in self.print.iter().zip(&o.print) {
            (d, a, b) = (d + x * y, a + x * x, b + y * y)
        }
        1.0 - d / (a.sqrt() * b.sqrt()).max(1e-9)
    }
    /// What a frame that shows less has to hold: the faces; where there are none the people; else what catches the eye.
    fn held(&self) -> Vec<(Box2, f32)> {
        for k in [Kind::Face, Kind::Person, Kind::Object, Kind::Salient] {
            let v: Vec<(Box2, f32)> = self.interests.iter().filter(|i| i.kind == k).map(|i| (i.bounds, (i.bounds.w * i.bounds.h).sqrt() * i.weight.max(0.1))).collect();
            if !v.is_empty() {
                // (a person is looked at in the upper part)
                return if k == Kind::Person { v.into_iter().map(|(b, w)| (Box2 { h: b.h * 0.5, ..b }, w)).collect() } else { v };
            }
        }
        vec![]
    }
}
/// How colourful a picture is (Hasler and Süsstrunk, 2003), 0 grey, 1 very.
fn colour(p: &Picture) -> f32 {
    let (mut n, mut s) = (0.0f64, [0.0f64; 4]);
    for c in p.bgra.as_chunks::<4>().0.iter().step_by(7) {
        let [b, g, r] = [c[0], c[1], c[2]].map(f64::from);
        let (rg, yb) = (r - g, 0.5 * (r + g) - b);
        n += 1.0;
        s = [s[0] + rg, s[1] + yb, s[2] + rg * rg, s[3] + yb * yb];
    }
    if n < 1.0 {
        return 0.0;
    }
    let m = [s[0] / n, s[1] / n];
    let d = ((s[2] / n - m[0] * m[0]).max(0.0) + (s[3] / n - m[1] * m[1]).max(0.0)).sqrt();
    ((d + 0.3 * (m[0] * m[0] + m[1] * m[1]).sqrt()) / 90.0).clamp(0.0, 1.0) as f32
}
fn busy(p: &Picture) -> Vec<f32> {
    let g = p.luma();
    let (cw, ch) = CELLS;
    let mut v = vec![0.0f32; cw * ch];
    let mut n = vec![0.0f32; cw * ch];
    for y in 0..g.h.saturating_sub(1) {
        for x in 0..g.w.saturating_sub(1) {
            let i = y * g.w + x;
            let d = g.px[i].abs_diff(g.px[i + 1]) as f32 + g.px[i].abs_diff(g.px[i + g.w]) as f32;
            let c = y * ch / g.h * cw + x * cw / g.w;
            v[c] += d;
            n[c] += 1.0;
        }
    }
    // (a step of a tenth of the range in every pixel is as restless as it gets)
    v.iter().zip(&n).map(|(d, n)| (d / n.max(1.0) / 6500.0).min(1.0)).collect()
}
fn smooth(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Looks at a picture as it is displayed.
pub fn see(whole: &Picture) -> Result<Seen> {
    let inner = pn_vision::mask::photo::inside_bars(whole).unwrap_or(Box2 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 });
    let cut = (inner.w < 1.0 || inner.h < 1.0).then(|| whole.crop(&inner));
    let p = cut.as_ref().unwrap_or(whole);
    let k = (p.w.max(p.h) as usize).div_ceil(256).max(1);
    let (w, sw, sh) = (p.w as usize, p.w as usize / k, p.h as usize / k);
    let at = |x: usize, y: usize| {
        let c = &p.bgra[(y * w + x) * 4..];
        [c[2], c[1], c[0]].map(|v| v as f32 / 255.0)
    };
    let px = Pixels { w: sw as u32, h: sh as u32, px: (0..sw * sh).map(|i| at(i % sw * k + k / 2, i / sw * k + k / 2)).collect() };
    let mut q = quality::judge(0, &p.luma(), &px, Some(p), pn_color::space("srgb"), &QualityOptions { step: 1, faces: true, aesthetics: false, prints: false })?;
    let (taste, utility) = apple::aesthetics(p)?;
    q.aesthetics = Some(taste);
    let mut interests = reframe::look(p)?;
    let faces: Vec<&Interest> = interests.iter().filter(|i| i.kind == Kind::Face).collect();
    let face = faces.iter().map(|f| f.bounds.h).fold(0.0, f32::max);
    let print = search::describe(0, 0, p, false)?.print;
    let n = faces.len();
    for i in &mut interests {
        let b = &mut i.bounds;
        *b = Box2 { x: inner.x + b.x * inner.w, y: inner.y + b.y * inner.h, w: b.w * inner.w, h: b.h * inner.h }
    }
    let mut s = Seen { score: 0.0, faces: n, face, colour: colour(p), utility, print, inner, busy: busy(whole), quality: q, interests };
    s.score = score(&s);
    Ok(s)
}
fn score(s: &Seen) -> f32 {
    let mut v = s.quality.total(0.0);
    // somebody who is seen well, and does not fill the picture
    v += 0.2 * smooth(s.face, 0.05, 0.25) * (1.0 - smooth(s.face, 0.6, 0.9));
    v += 0.12 * s.colour;
    // Vision's judgement of what people like to look at counts here more than for a shot that goes by
    v += 0.15 * s.quality.aesthetics.unwrap_or(0.0).clamp(-1.0, 1.0);
    for f in s.flaws() {
        v -= match f {
            Flaw::Blurred | Flaw::MotionBlurred | Flaw::EyesClosed => 0.3,
            Flaw::Underexposed | Flaw::Overexposed => 0.2,
            Flaw::Shaky => 0.0,
            Flaw::Empty => 0.35,
        }
    }
    if s.utility {
        v -= 0.2
    }
    v.clamp(0.0, 1.5)
}
/// Which pictures are offered: the best ones that differ, at most `n`. `of`: which shot each is from.
pub fn choose(seen: &[(usize, Seen)], n: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..seen.len()).collect();
    order.sort_by(|a, b| seen[*b].1.score.total_cmp(&seen[*a].1.score).then(a.cmp(b)));
    let mut out: Vec<usize> = vec![];
    // (one of a shot first; then others of the same shots, when they are much different; then shots that look like others)
    for (same, apart) in [(false, 0.06), (true, 0.12), (false, -1.0)] {
        for i in &order {
            if out.len() >= n {
                return out;
            }
            let other = out.iter().all(|o| o != i && (same || seen[*o].0 != seen[*i].0) && seen[*o].1.apart(&seen[*i].1) > apart);
            if other {
                out.push(*i)
            }
        }
    }
    out
}
// ------------------------------------------------------------------ the frame of a cover
/// The part of a picture that fills a frame of another shape, 0..1 of the picture: around what one looks at, without bars. `pic`, `frame`: their shapes.
pub fn part(pic: f64, frame: f64, s: &Seen) -> Box2 {
    let i = &s.inner;
    let own = pic * i.w as f64 / i.h as f64;
    let (w, h) = if own > frame { ((frame / own) as f32 * i.w, i.h) } else { (i.w, (own / frame) as f32 * i.h) };
    let held = s.held();
    // (heads belong into the upper part of a frame)
    let x = along(&held.iter().map(|(b, k)| (b.x, b.w, *k)).collect::<Vec<_>>(), i.x, i.w, w, 0.5);
    let y = along(&held.iter().map(|(b, k)| (b.y, b.h, *k)).collect::<Vec<_>>(), i.y, i.h, h, 0.42);
    Box2 { x, y, w, h }
}
/// Where a stretch of `len` begins in `from..from + all`, so that it holds as much as it can of what there is (start, length, weight), and that is at `mid` of it.
fn along(of: &[(f32, f32, f32)], from: f32, all: f32, len: f32, mid: f32) -> f32 {
    let room = (all - len).max(0.0);
    if of.is_empty() || room <= 0.0 {
        return from + room * 0.5;
    }
    let worth = |at: f32| {
        let (mut v, mut c, mut n) = (0.0f32, 0.0f32, 0.0f32);
        for (a, l, k) in of {
            let inside = ((a + l).min(at + len) - a.max(at)).max(0.0) / l.max(1e-6);
            // (half a face at the edge is worse than none)
            v += k * if inside > 0.98 { 1.0 } else if inside > 0.05 { 0.4 * inside - 0.2 } else { 0.0 };
            if inside > 0.5 {
                (c, n) = (c + k * (a + l * 0.5), n + k)
            }
        }
        let off = if n > 0.0 { ((c / n - at) / len - mid).abs() } else { 0.5 };
        v - 0.15 * of.iter().map(|x| x.2).sum::<f32>() * off
    };
    (0..=60).map(|i| from + room * i as f32 / 60.0).max_by(|a, b| worth(*a).total_cmp(&worth(*b)).then(b.total_cmp(a))).unwrap_or(from + room * 0.5)
}
/// A place for words: how they are aligned, and the point they hang at, 0..1 of the frame.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Spot {
    /// 0 left, 1 middle, 2 right.
    pub align: u8,
    /// 0 top, 1 middle, 2 bottom.
    pub valign: u8,
    pub at: [f32; 2],
    /// Of the width of the frame, at most.
    pub width: f32,
    /// Of its height, at most.
    pub height: f32,
    pub lines: usize,
    /// How much less it is liked than the others.
    pub less: f32,
}
/// Places for words in a frame of this shape. `side`: top, middle, bottom, left, right; none: all.
pub fn spots(aspect: f64, side: Option<&str>) -> Vec<Spot> {
    let s = |align: u8, valign: u8, x: f32, y: f32, width: f32, height: f32, lines: usize, less: f32| Spot { align, valign, at: [x, y], width, height, lines, less };
    let v = if aspect >= 1.2 {
        // (the lower right corner of a wide cover is where platforms write how long the film is)
        vec![
            s(1, 2, 0.5, 0.92, 0.88, 0.4, 2, 0.0),
            s(0, 2, 0.06, 0.92, 0.66, 0.5, 2, 0.02),
            s(0, 1, 0.06, 0.5, 0.48, 0.7, 4, 0.03),
            s(2, 1, 0.94, 0.5, 0.48, 0.7, 4, 0.04),
            s(1, 0, 0.5, 0.08, 0.88, 0.4, 2, 0.04),
            s(1, 1, 0.5, 0.5, 0.88, 0.5, 2, 0.1),
        ]
    } else if aspect >= 0.65 {
        vec![
            s(1, 2, 0.5, 0.93, 0.88, 0.42, 3, 0.0),
            s(1, 0, 0.5, 0.07, 0.88, 0.42, 3, 0.0),
            s(1, 1, 0.5, 0.5, 0.88, 0.42, 3, 0.1),
        ]
    } else {
        // (a tall cover is shown as its middle in lists: 3 to 4)
        vec![
            s(1, 0, 0.5, 0.15, 0.86, 0.34, 3, 0.0),
            s(1, 2, 0.5, 0.83, 0.86, 0.34, 3, 0.0),
            s(1, 1, 0.5, 0.5, 0.86, 0.34, 3, 0.1),
        ]
    };
    let fits = |x: &Spot| match side {
        Some("top") => x.valign == 0,
        Some("middle") => x.valign == 1 && x.align == 1,
        Some("bottom") => x.valign == 2,
        Some("left") => x.align == 0 && x.valign == 1,
        Some("right") => x.align == 2,
        _ => true,
    };
    let some: Vec<Spot> = v.iter().copied().filter(fits).collect();
    // (a narrow frame has no sides)
    if some.is_empty() { v } else { some }
}
/// How wide letters are, about, in widths of a Chinese character.
fn wide(s: &str) -> f32 {
    s.trim().chars().map(|c| if c == ' ' { 0.28 } else if c.is_ascii() { 0.56 } else { 1.0 }).sum()
}
/// Words in `n` lines, none of them much longer than the others; None: there are not so many words. `starts`: where words begin, in bytes.
pub fn lines(text: &str, starts: &[usize], n: usize) -> Option<String> {
    const CLINGS: &str = "的了吗呢吧地得着过啊呀嘛么们，。！？、；：,.!?;:)]}）】》”’…";
    const OPENS: &str = "([{（【《“‘#@¥$";
    let mut cuts: Vec<usize> = starts.iter().copied().filter(|i| *i > 0 && *i < text.len() && text.is_char_boundary(*i)).collect();
    cuts.retain(|i| {
        let (before, after) = text.split_at(*i);
        let mut a = after.chars();
        let (first, then) = (a.next().unwrap_or(' '), a.next().unwrap_or(' '));
        // (a word of one letter that belongs to the one before it; one that begins so does not)
        let clings = CLINGS.contains(first) && (first.is_ascii_punctuation() || !first.is_alphanumeric() || starts.contains(&(*i + first.len_utf8())) || then == ' ' || after.len() == first.len_utf8());
        // (a number and what it counts: 六个月)
        let number = |c: char| c.is_ascii_digit() || "一二三四五六七八九十百千万两几半第".contains(c);
        let counts = before.ends_with(number) || before.strip_suffix('个').is_some_and(|b| b.ends_with(number));
        !clings && !counts && !before.trim_end().ends_with(|c| OPENS.contains(c))
    });
    cuts.sort_unstable();
    cuts.dedup();
    if n <= 1 {
        return Some(text.trim().into());
    }
    if cuts.len() + 1 < n {
        return None;
    }
    let ends: Vec<usize> = cuts.iter().copied().chain([text.len()]).collect();
    // the longest line as short as can be, for so many lines up to each end; of equal ones the first lines are the longer
    let mut best: Vec<Vec<Option<(f32, usize)>>> = vec![vec![None; ends.len()]; n + 1];
    for (j, e) in ends.iter().enumerate() {
        best[1][j] = Some((wide(&text[..*e]), usize::MAX));
        for k in 2..=n {
            for i in 0..j {
                let Some((w, _)) = best[k - 1][i] else { continue };
                let w = w.max(wide(&text[ends[i]..*e]));
                if best[k][j].is_none_or(|b| w <= b.0) {
                    best[k][j] = Some((w, i))
                }
            }
        }
    }
    let (mut k, mut j, mut out) = (n, ends.len() - 1, vec![]);
    while k > 1 {
        let (_, i) = best[k][j]?;
        out.push(text[ends[i]..ends[j]].trim());
        (k, j) = (k - 1, i)
    }
    out.push(text[..ends[j]].trim());
    out.reverse();
    (out.iter().all(|l| !l.is_empty())).then(|| out.join("\n"))
}
/// What words in `r` (0..1 of the frame) would lie on: faces above all, then people and what catches the eye, then what is restless. `part`: what the frame shows of the picture.
pub fn cost(s: &Seen, part: &Box2, r: &Box2) -> f32 {
    let o = Box2 { x: part.x + r.x * part.w, y: part.y + r.y * part.h, w: r.w * part.w, h: r.h * part.h };
    let both = |b: &Box2| ((b.x + b.w).min(o.x + o.w) - b.x.max(o.x)).max(0.0) * ((b.y + b.h).min(o.y + o.h) - b.y.max(o.y)).max(0.0);
    let mut v = 0.0f32;
    for i in &s.interests {
        // (with the hair above it and the chin below it)
        let b = match i.kind {
            Kind::Face => Box2 { x: i.bounds.x - i.bounds.w * 0.1, y: i.bounds.y - i.bounds.h * 0.25, w: i.bounds.w * 1.2, h: i.bounds.h * 1.4 },
            _ => i.bounds,
        };
        let share = both(&b) / (b.w * b.h).max(1e-6);
        v += match i.kind {
            // (a mouth under a letter is a face under letters)
            Kind::Face if share > 0.03 => 1.0 + 3.0 * share,
            Kind::Face => 3.0 * share,
            Kind::Person => 0.35 * share,
            Kind::Object => 0.8 * share,
            Kind::Salient => 0.6 * i.weight * share,
        };
    }
    let (cw, ch) = CELLS;
    let (mut d, mut n) = (0.0f32, 0.0f32);
    for (i, b) in s.busy.iter().enumerate() {
        let (x, y) = (((i % cw) as f32 + 0.5) / cw as f32, ((i / cw) as f32 + 0.5) / ch as f32);
        if x >= o.x && x < o.x + o.w && y >= o.y && y < o.y + o.h {
            (d, n) = (d + b, n + 1.0)
        }
    }
    v + 0.6 * d / n.max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seen(interests: Vec<Interest>) -> Seen {
        Seen { score: 0.5, quality: FrameQuality::default(), faces: 0, face: 0.0, colour: 0.0, utility: false, interests, print: vec![], inner: Box2 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, busy: vec![0.0; CELLS.0 * CELLS.1] }
    }
    fn face(x: f32, y: f32, w: f32, h: f32) -> Interest {
        Interest { kind: Kind::Face, bounds: Box2 { x, y, w, h }, weight: 1.0 }
    }
    /// The part is inside of the picture and its bars, has the shape of the frame, and holds a face that fits into it.
    #[test]
    fn the_part_fills_the_frame() {
        for inner in [Box2 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, Box2 { x: 0.2, y: 0.0, w: 0.6, h: 1.0 }, Box2 { x: 0.0, y: 0.13, w: 1.0, h: 0.74 }] {
            for pic in [0.5625, 0.75, 1.0, 1.778, 2.39] {
                for frame in [0.5625, 0.75, 1.0, 1.333, 1.778] {
                    for at in [[0.5, 0.5], [0.06, 0.1], [0.94, 0.9], [0.3, 0.4]] {
                        let f = face(inner.x + inner.w * at[0] - 0.02, inner.y + inner.h * at[1] - 0.02, 0.04, 0.04);
                        let s = Seen { inner, ..seen(vec![f]) };
                        let b = part(pic, frame, &s);
                        assert!(b.x >= inner.x - 1e-4 && b.y >= inner.y - 1e-4 && b.x + b.w <= inner.x + inner.w + 1e-4 && b.y + b.h <= inner.y + inner.h + 1e-4, "{b:?} in {inner:?}");
                        assert!((b.w as f64 * pic / b.h as f64 - frame).abs() < 1e-3, "{pic} {frame} {b:?}");
                        let f = f.bounds;
                        assert!(f.x >= b.x - 0.01 && f.x + f.w <= b.x + b.w + 0.01 && f.y >= b.y - 0.01 && f.y + f.h <= b.y + b.h + 0.01, "{f:?} {b:?}");
                    }
                }
            }
        }
    }
    /// Two who fit into it are both in it; of two who do not, one whole.
    #[test]
    fn nobody_is_cut_in_half() {
        let s = seen(vec![face(0.2, 0.2, 0.1, 0.2), face(0.65, 0.2, 0.1, 0.2)]);
        let b = part(1.778, 1.333, &s);
        assert!(b.x < 0.2 && b.x + b.w > 0.75, "{b:?}");
        let b = part(1.778, 0.5625, &s);
        let holds = |f: f32| b.x <= f && b.x + b.w >= f + 0.1;
        assert!(holds(0.2) != holds(0.65), "{b:?}");
    }
    #[test]
    fn lines_break_between_words() {
        let at = |t: &str, words: &[&str]| {
            let mut i = 0;
            words.iter().map(|w| { let k = i + t[i..].find(w).unwrap(); i = k + w.len(); k }).collect::<Vec<usize>>()
        };
        let t = "宝宝六个月会做什么";
        let w = at(t, &["宝宝", "六个月", "会", "做", "什么"]);
        assert_eq!(lines(t, &w, 2).unwrap(), "宝宝六个月\n会做什么");
        assert_eq!(lines(t, &w, 3).unwrap(), "宝宝\n六个月会\n做什么");
        assert_eq!(lines(t, &w, 1).unwrap(), t);
        assert!(lines(t, &w, 6).is_none());
        let t = "一个人的旅行";
        assert_eq!(lines(t, &at(t, &["一个", "人", "的", "旅行"]), 2).unwrap(), "一个人的\n旅行");
        let t = "宝宝六个月会做什么";
        assert_eq!(lines(t, &at(t, &["宝宝", "六", "个", "月", "会", "做", "什么"]), 2).unwrap(), "宝宝六个月\n会做什么");
        let t = "The man who sold the bridge";
        assert_eq!(lines(t, &at(t, &["The", "man", "who", "sold", "the", "bridge"]), 2).unwrap(), "The man who\nsold the bridge");
        let t = "真的吗？我不信！";
        assert_eq!(lines(t, &at(t, &["真的", "吗", "我", "不", "信"]), 2).unwrap(), "真的吗？\n我不信！");
        // (a word that begins with such a letter is a word)
        let t = "北京过大年";
        assert_eq!(lines(t, &at(t, &["北京", "过", "大年"]), 2).unwrap(), "北京过\n大年");
        let t = "今年过年回家";
        assert_eq!(lines(t, &at(t, &["今年", "过年", "回家"]), 2).unwrap(), "今年过年\n回家");
    }
    /// Words stay off a face, wherever it is and whatever the frame shows of the picture.
    #[test]
    fn words_stay_off_faces() {
        for frame in [1.778, 1.333, 1.0, 0.75, 0.5625] {
            for f in [face(0.4, 0.1, 0.2, 0.35), face(0.42, 0.55, 0.16, 0.3), face(0.05, 0.35, 0.15, 0.28), face(0.75, 0.35, 0.15, 0.28)] {
                let s = seen(vec![f]);
                let b = part(1.778, frame, &s);
                let on = |x: &Spot| {
                    let less = |k: f32| {
                        let (w, h) = (x.width, x.height * k);
                        cost(&s, &b, &Box2 { x: x.at[0] - w * [0.0, 0.5, 1.0][x.align as usize], y: x.at[1] - h * [0.0, 0.5, 1.0][x.valign as usize], w, h })
                    };
                    [0.8, 0.64, 0.5, 0.4].map(less).into_iter().fold(f32::MAX, f32::min)
                };
                let best = spots(frame, None).into_iter().min_by(|a, b| on(a).total_cmp(&on(b))).unwrap();
                assert!(on(&best) < 0.6, "{frame} {f:?}: {best:?} costs {}", on(&best));
            }
        }
    }
    /// One picture of a shot, and not two that look the same.
    #[test]
    fn what_is_offered_differs() {
        let of = |shot: usize, score: f32, print: [f32; 3]| (shot, Seen { score, print: print.to_vec(), ..seen(vec![]) });
        let v = vec![of(0, 0.9, [1.0, 0.0, 0.0]), of(0, 0.8, [0.0, 1.0, 0.0]), of(1, 0.7, [1.0, 0.01, 0.0]), of(2, 0.6, [0.0, 0.0, 1.0])];
        assert_eq!(choose(&v, 2), [0, 3]);
        assert_eq!(choose(&v, 4), [0, 3, 1, 2]);
        assert_eq!(choose(&v[..1], 4), [0]);
    }
}
