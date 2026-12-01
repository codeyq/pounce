//! Rich text: characters of a title that look different from the rest (`Clip::runs`). A run goes from a character to a later one (Unicode scalar
//! values, counted from 0) and holds only what it changes. Where runs overlap the later one wins, field by field. Runs that reach beyond the text
//! are kept as they are and have no effect there.
use serde::{Deserialize, Serialize};

fn dflt<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}
/// Characters `from..to` and what is different about them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextRun {
    pub from: u32,
    pub to: u32,
    #[serde(skip_serializing_if = "dflt")]
    pub font: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Factor on the size of the title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 4]>,
    /// Colour of the first stroke.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_color: Option<[f32; 4]>,
    /// Field behind the characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<[f32; 4]>,
    /// 1/1000 em, instead of that of the title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracking: Option<f32>,
    /// Up (positive) or down, in ems of the title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<f32>,
    /// OpenType features: `smcp, tnum, ss01=1`.
    #[serde(skip_serializing_if = "dflt")]
    pub features: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    /// Dots of emphasis (着重号).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emphasis: Option<bool>,
    /// Vertical text: the characters stand side by side in the place of one (直排内横排).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combine: Option<bool>,
    /// Reading above the characters (拼音, ふりがな); at the right of vertical text.
    #[serde(skip_serializing_if = "dflt")]
    pub ruby: String,
    /// The picture of a file stands for the characters (full path): as high as they are, as wide as it is then.
    #[serde(skip_serializing_if = "dflt")]
    pub image: String,
}
/// Most runs of a text.
pub const MOST_RUNS: usize = 1000;
/// Longest path of a picture, in characters.
pub const LONGEST_IMAGE: usize = 1024;
/// Longest reading of a run, in characters.
pub const LONGEST_RUBY: usize = 200;

impl TextRun {
    pub fn over(from: u32, to: u32) -> TextRun {
        TextRun { from, to, ..Default::default() }
    }
    /// Changes nothing.
    pub fn is_plain(&self) -> bool {
        TextRun { from: 0, to: 0, ..self.clone() } == TextRun::default()
    }
    fn same_look(&self, o: &TextRun) -> bool {
        TextRun { from: 0, to: 0, ..self.clone() } == TextRun { from: 0, to: 0, ..o.clone() }
    }
    /// This look with another on top of it.
    pub fn under(&self, top: &TextRun) -> TextRun {
        let pick = |a: &String, b: &String| if b.is_empty() { a.clone() } else { b.clone() };
        TextRun {
            from: self.from,
            to: self.to,
            font: pick(&self.font, &top.font),
            weight: top.weight.or(self.weight),
            italic: top.italic.or(self.italic),
            size: top.size.or(self.size),
            color: top.color.or(self.color),
            stroke_color: top.stroke_color.or(self.stroke_color),
            highlight: top.highlight.or(self.highlight),
            tracking: top.tracking.or(self.tracking),
            baseline: top.baseline.or(self.baseline),
            features: pick(&self.features, &top.features),
            underline: top.underline.or(self.underline),
            strike: top.strike.or(self.strike),
            emphasis: top.emphasis.or(self.emphasis),
            combine: top.combine.or(self.combine),
            ruby: pick(&self.ruby, &top.ruby),
            image: pick(&self.image, &top.image),
        }
    }
    fn without_ruby(&self) -> TextRun {
        TextRun { ruby: String::new(), ..self.clone() }
    }
    /// What is wrong with it, in words.
    pub fn problem(&self) -> Option<String> {
        let within = |v: Option<f32>, a: f32, b: f32| v.is_none_or(|v| v.is_finite() && (a..=b).contains(&v));
        let colour = |c: Option<[f32; 4]>| c.is_none_or(|c| c.iter().all(|x| (0.0..=1.0).contains(x)));
        if self.from >= self.to {
            return Some(format!("a run goes from a character to a later one, not {} to {}", self.from, self.to));
        }
        if !within(self.size, 0.05, 20.0) {
            return Some("the size of a run is a factor of 0.05 to 20".into());
        }
        if !within(self.weight, 100.0, 900.0) {
            return Some("a weight is 100 to 900".into());
        }
        if !within(self.tracking, -500.0, 5000.0) {
            return Some("the tracking of a run is -500 to 5000 thousandths of an em".into());
        }
        if !within(self.baseline, -5.0, 5.0) {
            return Some("the baseline shift of a run is -5 to 5 em".into());
        }
        if ![self.color, self.stroke_color, self.highlight].into_iter().all(colour) {
            return Some("a colour has four numbers of 0 to 1".into());
        }
        if self.ruby.chars().count() > LONGEST_RUBY {
            return Some(format!("a reading has at most {LONGEST_RUBY} characters"));
        }
        if self.image.chars().count() > LONGEST_IMAGE {
            return Some(format!("the path of a picture has at most {LONGEST_IMAGE} characters"));
        }
        feature_problem(&self.features)
    }
}
/// OpenType features as (tag, value): `smcp, tnum, ss01=1, -liga`.
pub fn features(s: &str) -> Vec<(String, i32)> {
    s.split([',', ' ', ';', '、', '，'])
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .filter_map(|x| {
            let (off, x) = x.strip_prefix('-').map_or((false, x), |x| (true, x));
            let (tag, v) = x.split_once('=').unwrap_or((x, if off { "0" } else { "1" }));
            let v = match v.trim() {
                "on" => 1,
                "off" => 0,
                n => n.parse().ok()?,
            };
            let tag = tag.trim().trim_matches('"');
            (tag.len() == 4 && tag.bytes().all(|b| b.is_ascii_graphic())).then(|| (tag.to_string(), v))
        })
        .collect()
}
/// Design axes as (tag, value): `wght=350, wdth=85`.
pub fn axes(s: &str) -> Vec<(String, f32)> {
    s.split([',', ' ', ';', '、', '，'])
        .filter_map(|x| {
            let (tag, v) = x.trim().split_once('=')?;
            let (tag, v) = (tag.trim(), v.trim().parse::<f32>().ok()?);
            (tag.len() == 4 && tag.bytes().all(|b| b.is_ascii_graphic()) && v.is_finite()).then(|| (tag.to_string(), v))
        })
        .collect()
}
/// Stops of a gradient as (place 0..1, colour): `#ffe9a8 0, #c8912e 45%, #8a5a12`. Stops without a place are spread evenly between their
/// neighbours. Err says what is not understood.
pub fn stops(s: &str) -> Result<Vec<(f32, [f32; 4])>, String> {
    let bad = |x: &str| format!("'{x}': gradient stops are colours with an optional place, e.g. #ffe9a8 0, #c8912e 45%, #8a5a12 1");
    let mut out: Vec<(Option<f32>, [f32; 4])> = vec![];
    for x in s.split([',', ';', '，', '；']).map(str::trim).filter(|x| !x.is_empty()) {
        let mut w = x.split_whitespace();
        let hex = w.next().and_then(|h| h.strip_prefix('#')).ok_or_else(|| bad(x))?;
        if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad(x));
        }
        let n = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_or(0.0, |v| v as f32 / 255.0);
        let c = [n(0), n(2), n(4), if hex.len() == 8 { n(6) } else { 1.0 }];
        let at = match w.next() {
            None => None,
            Some(p) => {
                let (p, k) = p.strip_suffix('%').map_or((p, 1.0), |p| (p, 0.01));
                let v: f32 = p.parse().map_err(|_| bad(x))?;
                if !v.is_finite() || !(0.0..=1.0).contains(&(v * k)) || w.next().is_some() {
                    return Err(bad(x));
                }
                Some(v * k)
            }
        };
        out.push((at, c));
    }
    if out.len() == 1 || out.len() > 32 {
        return Err("a gradient has 2 to 32 stops".into());
    }
    let n = out.len();
    if n == 0 {
        return Ok(vec![]);
    }
    out[0].0.get_or_insert(0.0);
    out[n - 1].0.get_or_insert(1.0);
    let mut last = 0.0f32;
    for i in 0..n {
        let v = match out[i].0 {
            Some(v) => v,
            None => {
                let j = (i..n).find(|j| out[*j].0.is_some()).unwrap_or(n - 1);
                last + (out[j].0.unwrap_or(1.0) - last) / (j - i + 1) as f32
            }
        };
        // places never go back
        last = v.max(last);
        out[i].0 = Some(last)
    }
    Ok(out.into_iter().map(|(p, c)| (p.unwrap_or(0.0), c)).collect())
}
fn listed(s: &str) -> usize {
    s.split([',', ' ', ';', '、', '，']).filter(|x| !x.trim().is_empty()).count()
}
pub fn feature_problem(s: &str) -> Option<String> {
    (features(s).len() != listed(s))
        .then(|| format!("'{s}': OpenType features are four-letter tags with an optional number, e.g. smcp, tnum, ss01=1, -liga"))
}
pub fn axes_problem(s: &str) -> Option<String> {
    (axes(s).len() != listed(s)).then(|| format!("'{s}': font axes are four-letter tags with a number, e.g. wght=350, wdth=85"))
}
/// What is wrong with the runs of a text, in words.
pub fn problem(runs: &[TextRun]) -> Option<String> {
    if runs.len() > MOST_RUNS {
        return Some(format!("a text has at most {MOST_RUNS} runs"));
    }
    runs.iter().find_map(TextRun::problem)
}

// ------------------------------------------------------------------ the layers of a text
/// Looks as one layer of segments that do not overlap, and readings as another: a reading belongs to its characters together.
fn layers(runs: &[TextRun], len: u32) -> (Vec<TextRun>, Vec<TextRun>) {
    let inside = |r: &TextRun| r.from < r.to.min(len);
    let mut cuts: Vec<u32> = runs.iter().filter(|r| inside(r)).flat_map(|r| [r.from, r.to.min(len)]).chain([0, len]).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut looks: Vec<TextRun> = vec![];
    for w in cuts.windows(2) {
        let look = runs
            .iter()
            .filter(|r| r.from <= w[0] && w[1] <= r.to.min(len))
            .fold(TextRun::over(w[0], w[1]), |a, r| a.under(&r.without_ruby()));
        if look.is_plain() {
            continue;
        }
        match looks.last_mut() {
            Some(l) if l.to == w[0] && l.same_look(&look) => l.to = w[1],
            _ => looks.push(look),
        }
    }
    let mut rubies: Vec<TextRun> = vec![];
    for r in runs.iter().filter(|r| !r.ruby.is_empty() && inside(r)) {
        let r = TextRun { ruby: r.ruby.clone(), ..TextRun::over(r.from, r.to.min(len)) };
        // a later reading takes the place of those it touches
        rubies.retain(|x| x.to <= r.from || r.to <= x.from);
        rubies.push(r)
    }
    rubies.sort_by_key(|r| r.from);
    (looks, rubies)
}
/// The same looks in the shortest form: in order, without overlaps, readings after looks. `len`: characters of the text.
pub fn normal(runs: &[TextRun], len: u32) -> Vec<TextRun> {
    let (mut a, b) = layers(runs, len);
    a.extend(b);
    a
}
/// The look of one character.
pub fn look_at(runs: &[TextRun], at: u32) -> TextRun {
    runs.iter().filter(|r| r.from <= at && at < r.to).fold(TextRun::over(at, at + 1), |a, r| a.under(r))
}
/// Changes the look of characters `from..to`. Readings are given to the whole range (`ruby`), looks to every part of it.
pub fn edit(runs: &[TextRun], len: u32, from: u32, to: u32, f: impl Fn(&mut TextRun)) -> Vec<TextRun> {
    let to = to.min(len);
    if from >= to {
        return normal(runs, len);
    }
    let (looks, rubies) = layers(runs, len);
    let mut out: Vec<TextRun> = vec![];
    let mut at = from;
    for l in &looks {
        if l.to <= from || l.from >= to {
            out.push(l.clone());
            continue;
        }
        if l.from < from {
            out.push(TextRun { to: from, ..l.clone() })
        }
        let (a, b) = (l.from.max(from), l.to.min(to));
        if at < a {
            out.push(TextRun::over(at, a))
        }
        out.push(TextRun { from: a, to: b, ..l.clone() });
        at = b;
        if l.to > to {
            out.push(TextRun { from: to, ..l.clone() })
        }
    }
    if at < to {
        out.push(TextRun::over(at, to))
    }
    let mut ruby = TextRun {
        ruby: rubies.iter().find(|r| (r.from, r.to) == (from, to)).map_or(String::new(), |r| r.ruby.clone()),
        ..TextRun::over(from, to)
    };
    let had = ruby.ruby.clone();
    for r in out.iter_mut().filter(|r| r.from >= from && r.to <= to) {
        f(r);
        r.ruby.clear()
    }
    f(&mut ruby);
    let mut rubies = rubies;
    if ruby.ruby != had {
        rubies.retain(|r| r.to <= from || to <= r.from);
        if !ruby.ruby.is_empty() {
            rubies.push(TextRun { ruby: ruby.ruby, ..TextRun::over(from, to) })
        }
    }
    out.extend(rubies);
    normal(&out, len)
}
/// Looks of characters `from..to`, counted from `from` (copying).
pub fn cut_out(runs: &[TextRun], from: u32, to: u32) -> Vec<TextRun> {
    runs.iter()
        .filter(|r| r.from < to && from < r.to)
        .filter(|r| r.ruby.is_empty() || (from <= r.from && r.to <= to) || !r.without_ruby().is_plain())
        .map(|r| {
            let whole = from <= r.from && r.to <= to;
            let x = if whole { r.clone() } else { r.without_ruby() };
            TextRun { from: r.from.max(from) - from, to: r.to.min(to) - from, ..x }
        })
        .collect()
}
/// `n` characters with looks of their own were put in at `at` (pasting); `len`: characters of the text with them.
pub fn put_in(runs: &[TextRun], at: u32, n: u32, with: &[TextRun], len: u32) -> Vec<TextRun> {
    let mut out: Vec<TextRun> = vec![];
    for r in runs {
        if r.to <= at {
            out.push(r.clone())
        } else if r.from >= at {
            out.push(TextRun { from: r.from + n, to: r.to + n, ..r.clone() })
        } else {
            // what is put in does not take the look around it
            let x = r.without_ruby();
            out.push(TextRun { to: at, ..x.clone() });
            out.push(TextRun { from: at + n, to: r.to + n, ..x });
        }
    }
    out.retain(|r| !r.is_plain());
    out.extend(with.iter().map(|r| TextRun { from: r.from + at, to: r.to + at, ..r.clone() }));
    normal(&out, len)
}
/// Parts that two texts have in common, in order: (place in the old one, place in the new one, length). The beginning and the end first, then the
/// longest that is left between two of them, as long as it is a word and not a letter that happens to be in both.
fn common(a: &[char], b: &[char]) -> Vec<(usize, usize, usize)> {
    let p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let s = a[p..].iter().rev().zip(b[p..].iter().rev()).take_while(|(x, y)| x == y).count();
    let mut out = vec![];
    fn between(a: &[char], b: &[char], oa: usize, ob: usize, out: &mut Vec<(usize, usize, usize)>) {
        if a.is_empty() || b.is_empty() || a.len() * b.len() > 1 << 22 {
            return;
        }
        // the longest common part: one row of the table at a time
        let (mut best, mut row) = ((0usize, 0usize, 0usize), vec![0usize; b.len() + 1]);
        for (i, x) in a.iter().enumerate() {
            let mut diagonal = 0;
            for (j, y) in b.iter().enumerate() {
                let up = row[j + 1];
                row[j + 1] = if x == y { diagonal + 1 } else { 0 };
                if row[j + 1] > best.2 {
                    best = (i + 1 - row[j + 1], j + 1 - row[j + 1], row[j + 1])
                }
                diagonal = up
            }
        }
        let (i, j, n) = best;
        let word = a[i..i + n].iter().any(|c| *c as u32 >= 0x2E80);
        if n < if word { 2 } else { 4 } {
            return;
        }
        between(&a[..i], &b[..j], oa, ob, out);
        out.push((oa + i, ob + j, n));
        between(&a[i + n..], &b[j + n..], oa + i + n, ob + j + n, out)
    }
    if p > 0 {
        out.push((0, 0, p))
    }
    between(&a[p..a.len() - s], &b[p..b.len() - s], p, p, &mut out);
    if s > 0 {
        out.push((a.len() - s, b.len() - s, s))
    }
    out
}
/// Runs after the text has become another one. Characters that stay keep their looks; typed characters look like the one before them, characters
/// typed over others like the first of those; a reading goes when its characters change.
pub fn follow(runs: &[TextRun], old: &str, new: &str) -> Vec<TextRun> {
    if runs.is_empty() || old == new {
        return runs.to_vec();
    }
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let same = common(&a, &b);
    // what is new between them: old place and length, new place and length
    let mut fresh: Vec<(u32, u32, u32, u32)> = vec![];
    let (mut x, mut y) = (0usize, 0usize);
    for (i, j, n) in same.iter().copied().chain([(a.len(), b.len(), 0)]) {
        fresh.push((x as u32, (i - x) as u32, y as u32, (j - y) as u32));
        (x, y) = (i + n, j + n)
    }
    let mut out = vec![];
    for r in runs {
        // beyond the text it was made for
        let (from, to) = (r.from, r.to.min(a.len() as u32));
        if from >= to {
            continue;
        }
        let whole = same.iter().any(|(i, _, n)| *i as u32 <= from && to <= (i + n) as u32);
        let own = if whole { r.clone() } else { r.without_ruby() };
        let mut part = |lo: u32, hi: u32, look: &TextRun| {
            if lo < hi && !look.is_plain() {
                out.push(TextRun { from: lo, to: hi, ..look.clone() })
            }
        };
        for (i, j, n) in same.iter().map(|s| (s.0 as u32, s.1 as u32, s.2 as u32)) {
            let (lo, hi) = (from.max(i), to.min(i + n));
            if lo < hi {
                part(lo - i + j, hi - i + j, &own)
            }
        }
        for (p, gone, at, ins) in &fresh {
            let styled = if *gone > 0 { from <= *p && *p < to } else { from < *p && *p <= to || *p == 0 && from == 0 };
            if styled {
                part(*at, at + ins, &r.without_ruby())
            }
        }
    }
    normal(&out, b.len() as u32)
}
/// Gives a title another text; its runs follow.
pub fn set_text(c: &mut crate::Clip, text: &str) {
    if !c.runs.is_empty() {
        c.runs = follow(&c.runs, c.gen_params.text("text"), text);
    }
    c.gen_params.set_text("text", text);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn red(from: u32, to: u32) -> TextRun {
        TextRun { color: Some([1.0, 0.0, 0.0, 1.0]), ..TextRun::over(from, to) }
    }
    fn bold(from: u32, to: u32) -> TextRun {
        TextRun { weight: Some(900.0), ..TextRun::over(from, to) }
    }
    fn ruby(from: u32, to: u32, t: &str) -> TextRun {
        TextRun { ruby: t.into(), ..TextRun::over(from, to) }
    }
    #[test]
    fn overlaps_cascade_field_by_field() {
        let n = normal(&[red(0, 4), bold(2, 6)], 10);
        assert_eq!(n.len(), 3);
        assert_eq!((n[1].from, n[1].to, n[1].weight, n[1].color), (2, 4, Some(900.0), Some([1.0, 0.0, 0.0, 1.0])));
        assert_eq!(look_at(&n, 3), TextRun { from: 3, to: 4, ..n[1].clone() });
        // neighbours that look the same are one run; what is outside of the text goes
        assert_eq!(normal(&[red(0, 2), red(2, 4), red(8, 12)], 5), vec![red(0, 4)]);
        assert_eq!(normal(&n, 10), n, "normal is stable");
    }
    #[test]
    fn a_part_is_changed_alone() {
        let n = edit(&[red(0, 6)], 8, 2, 4, |r| r.weight = Some(900.0));
        assert_eq!(n.len(), 3);
        assert_eq!((n[0].weight, n[1].weight, n[2].weight), (None, Some(900.0), None));
        assert!(n.iter().all(|r| r.color.is_some()));
        // taking it away again leaves one run
        assert_eq!(edit(&n, 8, 0, 8, |r| r.weight = None), vec![red(0, 6)]);
        assert_eq!(edit(&[], 8, 3, 5, |r| r.underline = Some(true)).len(), 1);
        assert_eq!(edit(&[], 2, 3, 5, |r| r.underline = Some(true)), vec![]);
    }
    #[test]
    fn readings_stay_whole() {
        let n = edit(&[ruby(1, 4, "かんじ")], 6, 2, 3, |r| r.color = Some([1.0; 4]));
        assert!(n.iter().any(|r| (r.from, r.to, r.ruby.as_str()) == (1, 4, "かんじ")), "{n:?}");
        let n = edit(&n, 6, 1, 4, |r| r.ruby = "kanji".into());
        assert_eq!(n.iter().filter(|r| !r.ruby.is_empty()).count(), 1);
        assert!(edit(&n, 6, 1, 4, |r| r.ruby.clear()).iter().all(|r| r.ruby.is_empty()));
        // a reading over part of another takes its place
        let n = edit(&[ruby(0, 3, "a")], 6, 2, 5, |r| r.ruby = "b".into());
        assert_eq!(n, vec![ruby(2, 5, "b")]);
    }
    #[test]
    fn runs_follow_typing() {
        // typed inside, behind, in front
        assert_eq!(follow(&[red(1, 3)], "abcd", "abXcd"), vec![red(1, 4)]);
        assert_eq!(follow(&[red(1, 3)], "abcd", "abcXd"), vec![red(1, 4)]);
        assert_eq!(follow(&[red(1, 3)], "abcd", "aXbcd"), vec![red(2, 4)]);
        assert_eq!(follow(&[red(0, 2)], "abcd", "Xabcd"), vec![red(0, 3)]);
        // deleted: before, inside, across
        assert_eq!(follow(&[red(2, 4)], "abcd", "acd"), vec![red(1, 3)]);
        assert_eq!(follow(&[red(1, 3)], "abcd", "acd"), vec![red(1, 2)]);
        assert_eq!(follow(&[red(1, 3)], "abcd", "ad"), vec![]);
        assert_eq!(follow(&[red(0, 2)], "abcd", "ad"), vec![red(0, 1)]);
        assert_eq!(follow(&[red(2, 4)], "abcd", "ad"), vec![red(1, 2)]);
        // typed over a selection: like its first character
        assert_eq!(follow(&[red(1, 3)], "abcd", "aXYZd"), vec![red(1, 4)]);
        assert_eq!(follow(&[red(2, 4)], "abcd", "aXd"), vec![red(2, 3)]);
        assert_eq!(follow(&[red(0, 2)], "abcd", "aXd"), vec![red(0, 2)]);
        assert_eq!(follow(&[red(0, 4)], "abcd", ""), vec![]);
        // typing after a reading does not take it along, typing into it ends it
        assert_eq!(follow(&[ruby(0, 2, "x")], "漢字", "漢字の"), vec![ruby(0, 2, "x")]);
        assert_eq!(follow(&[ruby(0, 2, "x")], "漢字", "漢の字"), vec![]);
        assert_eq!(follow(&[ruby(1, 3, "x")], "の漢字", "の。漢字"), vec![ruby(2, 4, "x")]);
    }
    /// A text that is changed at both ends at once, as a command changes it.
    #[test]
    fn runs_find_their_words_again() {
        assert_eq!(follow(&[red(3, 5)], "我说光是时间", "光是时间的笔触"), vec![red(1, 3)]);
        assert_eq!(follow(&[red(2, 4)], "光是时间的笔触\nLight writes", "我说：光是时间的笔触"), vec![red(5, 7)]);
        assert_eq!(follow(&[bold(0, 5)], "Light writes", "A Light that writes"), vec![bold(0, 12)]);
        assert_eq!(follow(&[ruby(1, 3, "x")], "の漢字だ", "あの漢字です"), vec![ruby(2, 4, "x")]);
        // a letter that happens to be in both is not the same letter
        assert_eq!(follow(&[red(0, 1)], "cat", "dog a"), vec![red(0, 5)]);
    }
    /// Characters that stay keep their looks, whatever is done to the text.
    #[test]
    fn what_stays_keeps_its_look() {
        let mut seed = 7u64;
        let mut rnd = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n.max(1)
        };
        for _ in 0..20000 {
            // unlike characters, so that the change is found exactly
            let n = 1 + rnd(12) as usize;
            let old: String = (0..n).map(|i| char::from_u32(0x4E00 + i as u32).unwrap()).collect();
            let runs: Vec<TextRun> = (0..rnd(4))
                .map(|_| {
                    let a = rnd(n as u64) as u32;
                    let b = a + 1 + rnd(5) as u32;
                    if rnd(2) == 0 { red(a, b) } else { bold(a, b) }
                })
                .collect();
            let (p, e) = {
                let (x, y) = (rnd(n as u64 + 1) as usize, rnd(n as u64 + 1) as usize);
                (x.min(y), x.max(y))
            };
            let ins: String = (0..rnd(4)).map(|i| char::from_u32(0x3041 + i as u32).unwrap()).collect();
            let chars: Vec<char> = old.chars().collect();
            let new: String = chars[..p].iter().copied().chain(ins.chars()).chain(chars[e..].iter().copied()).collect();
            if old == new {
                continue;
            }
            let got = follow(&runs, &old, &new);
            let len = new.chars().count() as u32;
            assert!(got.iter().all(|r| r.from < r.to && r.to <= len), "{got:?}");
            let plain = |r: TextRun| TextRun { from: 0, to: 0, ..r };
            for i in 0..p {
                assert_eq!(
                    plain(look_at(&got, i as u32)),
                    plain(look_at(&runs, i as u32)),
                    "{old} → {new}, character {i}: {runs:?} {got:?}"
                );
            }
            for i in e..n {
                let j = i - e + p + ins.chars().count();
                assert_eq!(
                    plain(look_at(&got, j as u32)),
                    plain(look_at(&runs, i as u32)),
                    "{old} → {new}, character {i}: {runs:?} {got:?}"
                );
            }
            // what was typed over something looks like its first character, what was typed in between like the one before
            if !ins.is_empty() {
                let like = if e > p { p as i64 } else { p as i64 - 1 }.max(0) as u32;
                let want = plain(look_at(&runs, like));
                for j in 0..ins.chars().count() {
                    assert_eq!(plain(look_at(&got, (p + j) as u32)), want, "{old} → {new}, typed {j}: {runs:?} {got:?}");
                }
            }
        }
    }
    #[test]
    fn copying_and_pasting() {
        let n = cut_out(&[red(1, 5), ruby(2, 4, "x")], 2, 4);
        assert_eq!(normal(&n, 2), vec![red(0, 2), ruby(0, 2, "x")]);
        assert!(cut_out(&[ruby(2, 4, "x")], 3, 4).is_empty(), "half a reading is none");
        let n = put_in(&[red(0, 4)], 2, 2, &[bold(0, 2)], 6);
        assert_eq!(n, vec![red(0, 2), bold(2, 4), red(4, 6)]);
    }
    #[test]
    fn gradients() {
        let v = stops("#000000, #808080, #ffffff").unwrap();
        assert_eq!(v.iter().map(|s| s.0).collect::<Vec<_>>(), [0.0, 0.5, 1.0]);
        let v = stops("#ff000080 10%, #00ff00, #0000ff 0.9").unwrap();
        assert!(
            (v[0].0 - 0.1).abs() < 1e-6
                && (v[1].0 - 0.5).abs() < 1e-6
                && (v[2].0 - 0.9).abs() < 1e-6
                && (v[0].1[3] - 128.0 / 255.0).abs() < 1e-6
        );
        assert!(stops("").unwrap().is_empty());
        for bad in ["red, blue", "#fff 0, #000 1", "#ffffff", "#ffffff 2, #000000", "#ffffff x, #000000"] {
            assert!(stops(bad).is_err(), "{bad}");
        }
        // a place that goes back stays where the one before it is
        assert_eq!(stops("#000000 0.8, #ffffff 0.2").unwrap()[1].0, 0.8);
    }
    #[test]
    fn features_and_axes() {
        assert_eq!(features("smcp, tnum ss01=2,-liga"), [("smcp".into(), 1), ("tnum".into(), 1), ("ss01".into(), 2), ("liga".into(), 0)]);
        assert_eq!(axes("wght=350, wdth=85.5"), [("wght".into(), 350.0), ("wdth".into(), 85.5)]);
        assert!(feature_problem("smcp").is_none() && feature_problem("small caps").is_some() && feature_problem("").is_none());
        assert!(axes_problem("wght=350").is_none() && axes_problem("wght").is_some() && axes_problem("wght=nan").is_some());
        assert!(TextRun { size: Some(f32::NAN), ..TextRun::over(0, 1) }.problem().is_some());
        assert!(red(0, 1).problem().is_none() && red(1, 1).problem().is_some());
    }
}
