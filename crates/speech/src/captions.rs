//! Words as captions: what belongs together, how long it stays, how it is broken into lines. The rules are those of broadcast and streaming
//! (Netflix timed text style guides): a number of characters per line, a reading speed, a shortest and a longest time, frames between two
//! captions, and shot changes that captions do not run over.
use crate::breaks::{self, units};
use crate::language;
use crate::text::solid;
use crate::timeline::{Said, ends_clause, ends_sentence};
use pn_base::*;
use pn_model::CaptionWord;
use pn_model::transcript::join;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Punctuation {
    #[default]
    Keep,
    /// As Chinese captions are written: no commas and full stops, a space where one stood inside a line.
    Caption,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Characters per line; `wide`: full-width characters, half-width ones count a half.
    pub max_chars: f32,
    pub max_lines: u32,
    /// Characters per second, counted the same way.
    pub max_cps: f32,
    pub wide: bool,
    /// Seconds.
    pub min_dur: f64,
    pub max_dur: f64,
    /// Frames between two captions.
    pub min_gap: u32,
    /// Gaps shorter than this (seconds) are closed to `min_gap`, so that captions do not flicker.
    pub close_gap: f64,
    /// A pause (seconds) that ends a caption.
    pub pause: f64,
    /// How long a caption stays after its last word (seconds), where there is room.
    pub linger: f64,
    /// Frames around a shot change in which a caption begins or ends exactly there.
    pub snap: u32,
    pub punctuation: Punctuation,
}
impl Default for Rules {
    fn default() -> Self {
        Rules {
            max_chars: 42.0,
            max_lines: 2,
            max_cps: 20.0,
            wide: false,
            min_dur: 5.0 / 6.0,
            max_dur: 7.0,
            min_gap: 2,
            close_gap: 0.5,
            pause: 1.2,
            linger: 0.5,
            snap: 7,
            punctuation: Punctuation::Keep,
        }
    }
}
impl Rules {
    /// What is usual for a language.
    pub fn of(id: &str) -> Rules {
        let d = Rules::default();
        match id.split('-').next().unwrap_or("") {
            "zh" | "yue" => Rules { max_chars: 16.0, max_cps: 9.0, wide: true, punctuation: Punctuation::Caption, ..d },
            "ja" => Rules { max_chars: 13.0, max_cps: 4.0 * 2.0, wide: true, ..d },
            "ko" => Rules { max_chars: 16.0, max_cps: 12.0, wide: true, ..d },
            "fr" | "de" | "es" | "it" | "pt" | "ru" => Rules { max_cps: 17.0, ..d },
            _ => d,
        }
    }
    pub fn check(&self) -> Result<()> {
        let r = |what: &str, v: f64, lo: f64, hi: f64| {
            ensure!((lo..=hi).contains(&v), "{what}: {v} is not between {lo} and {hi}");
            Ok(())
        };
        r("max_chars", self.max_chars as f64, 4.0, 200.0)?;
        r("max_lines", self.max_lines as f64, 1.0, 6.0)?;
        r("max_cps", self.max_cps as f64, 1.0, 100.0)?;
        r("min_dur", self.min_dur, 0.05, 10.0)?;
        r("max_dur", self.max_dur, 0.2, 60.0)?;
        r("min_gap", self.min_gap as f64, 0.0, 50.0)?;
        r("close_gap", self.close_gap, 0.0, 10.0)?;
        r("pause", self.pause, 0.1, 30.0)?;
        r("linger", self.linger, 0.0, 10.0)?;
        r("snap", self.snap as f64, 0.0, 50.0)?;
        ensure!(self.min_dur <= self.max_dur, "min_dur {} is longer than max_dur {}", self.min_dur, self.max_dur);
        Ok(())
    }
    /// Characters that somebody has to read.
    pub fn reading(&self, text: &str) -> f32 {
        text.split('\n').map(|l| units(l, self.wide)).sum()
    }
    /// Characters per second of a caption.
    pub fn cps(&self, text: &str, dur: Time) -> f32 {
        self.reading(text) / dur.secs().max(1e-3) as f32
    }
    /// Text of a caption in lines, None when it does not fit.
    pub fn fit(&self, text: &str, bounds: Option<&[usize]>) -> Option<String> {
        breaks::lines(text, bounds, self.max_chars, self.max_lines as usize, self.wide).map(|v| v.join("\n"))
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caption {
    pub start: Time,
    pub end: Time,
    /// Lines separated by '\n'.
    pub text: String,
    pub speaker: u32,
    /// With timeline times.
    pub words: Vec<CaptionWord>,
}

// ------------------------------------------------------------------ writing
/// A word as captions write it; "" when nothing of it is left.
fn written(text: &str, p: Punctuation) -> String {
    match p {
        Punctuation::Keep => text.to_string(),
        Punctuation::Caption => {
            // closing punctuation of a wide word becomes a space
            let wide = text.chars().any(solid);
            let drop = |c: char| matches!(c, '，' | '。' | '；' | '：' | '．') || wide && matches!(c, ',' | '.' | ';' | ':');
            let t = text.trim_end_matches(drop);
            let mut s = t.to_string();
            if t.len() < text.len() {
                s.push(' ')
            }
            if t.is_empty() { String::new() } else { s }
        }
    }
}
/// Text of words, and where each begins in it.
fn compose(w: &[Said], p: Punctuation) -> (String, Vec<usize>) {
    let parts: Vec<String> = w.iter().map(|w| written(&w.text, p)).collect();
    let mut out = String::new();
    let mut at = vec![];
    for t in parts.iter().filter(|t| !t.is_empty()) {
        let space = !out.ends_with(' ') && pn_model::transcript::spaced(&out, t);
        if space {
            out.push(' ')
        }
        at.push(out.len());
        out.push_str(t)
    }
    let n = out.trim_end().len();
    out.truncate(n);
    (out, at)
}

// ------------------------------------------------------------------ making
/// Captions of words that a timeline says. `cuts`: shot changes in order.
pub fn make(words: &[Said], cuts: &[Time], rate: FrameRate, r: &Rules) -> Vec<Caption> {
    let mut out: Vec<Caption> = vec![];
    let pause = Time::from_secs(r.pause);
    let mut from = 0;
    for i in 0..words.len() {
        let ends = words.get(i + 1).is_none_or(|n| n.start - words[i].end >= pause || n.speaker != words[i].speaker);
        if ends {
            blocks(&words[from..i + 1], r, &mut out);
            from = i + 1
        }
    }
    settle(&mut out, cuts, rate, r);
    out
}
/// Divides a run of words without a long pause: the cheapest division by dynamic programming.
fn blocks(w: &[Said], r: &Rules, out: &mut Vec<Caption>) {
    let n = w.len();
    let room = r.max_chars * r.max_lines as f32;
    let max = Time::from_secs(r.max_dur);
    let mut best: Vec<(f32, usize)> = vec![(f32::INFINITY, 0); n + 1];
    best[0].0 = 0.0;
    let len: Vec<f32> = w.iter().map(|w| units(&w.text, r.wide) + 1.0).collect();
    // longest word of the last 1, 2, … words before j
    let mut longest: Vec<Vec<f32>> = vec![vec![]; n + 1];
    for j in 1..=n {
        longest[j] = len[..j]
            .iter()
            .rev()
            .take(80)
            .scan(0.0f32, |m, l| {
                *m = m.max(*l);
                Some(*m)
            })
            .collect();
        for i in (0..j).rev() {
            let (text, at) = compose(&w[i..j], r.punctuation);
            let u = units(&text, r.wide);
            let dur = w[j - 1].end - w[i].start;
            let one = j - i == 1;
            if !one && (u > room || dur > max || j - i > 80) {
                break;
            }
            if best[i].0.is_infinite() {
                continue;
            }
            // whatever is at most this long can be broken somewhere; only what is longer has to be tried
            let rows = r.max_lines as f32;
            let sure = u <= rows * (r.max_chars - longest[j][j - i - 1]) + longest[j][j - i - 1];
            let breaks = if u <= r.max_chars {
                0
            } else if sure {
                (u / r.max_chars) as usize
            } else {
                match r.fit(&text, Some(&at)) {
                    Some(l) => l.matches('\n').count(),
                    None if one => 0,
                    None => continue,
                }
            };
            // every caption costs something; one that is hardly anything, or gone before it is read, costs more
            let mut c = best[i].0 + 4.0;
            if u < room * 0.15 && n > 1 {
                c += 4.0 * (1.0 - u / (room * 0.15))
            }
            let shown = w.get(j).map_or(w[j - 1].end + Time::from_secs(r.linger), |x| x.start) - w[i].start;
            let cps = u / shown.secs().max(1e-3) as f32;
            c += 6.0 * (cps / r.max_cps - 1.0).max(0.0);
            c += 10.0 * (1.0 - shown.secs() / r.min_dur).max(0.0) as f32;
            c += breaks as f32;
            // sentences that end inside of it
            c += 5.0 * w[i..j - 1].iter().filter(|x| ends_sentence(&x.text)).count() as f32;
            if j < n {
                let gap = (w[j].start - w[j - 1].end).secs().min(1.0) as f32;
                c += (if ends_sentence(&w[j - 1].text) {
                    0.0
                } else if ends_clause(&w[j - 1].text) {
                    2.0
                } else {
                    4.0 + breaks::break_cost(&w[j - 1].text, &w[j].text)
                } - 6.0 * gap)
                    .max(0.0)
            }
            if c < best[j].0 {
                best[j] = (c, i)
            }
        }
    }
    let mut ends = vec![];
    let mut j = n;
    while j > 0 {
        ends.push((best[j].1, j));
        j = best[j].1
    }
    for (i, j) in ends.into_iter().rev() {
        let (text, at) = compose(&w[i..j], r.punctuation);
        if text.is_empty() {
            continue;
        }
        let text = r.fit(&text, Some(&at)).unwrap_or(text);
        let words = w[i..j].iter().map(|x| CaptionWord { t: x.start, dur: x.end - x.start, text: x.text.clone() }).collect();
        out.push(Caption { start: w[i].start, end: w[j - 1].end, text, speaker: w[i].speaker, words })
    }
}
/// Seconds between what is said and what is shown, at most.
const HEARD: f64 = 0.12;
/// Times on frames, long enough to be read, apart from each other, at home with the shots.
pub fn settle(v: &mut [Caption], cuts: &[Time], rate: FrameRate, r: &Rules) {
    let gap = rate.from_frame(r.min_gap as i64);
    let one = rate.frame_dur();
    let floor = |t: Time| rate.from_frame(rate.to_frame(t));
    let ceil = |t: Time| rate.from_frame(rate.to_frame(t - Time(1)) + 1);
    let snap = rate.from_frame(r.snap as i64);
    let near = |t: Time| -> Option<Time> {
        let i = cuts.partition_point(|c| *c < t);
        [i.checked_sub(1).map(|i| cuts[i]), cuts.get(i).copied()]
            .into_iter()
            .flatten()
            .filter(|c| (*c - t).abs() <= snap)
            .min_by_key(|c| (*c - t).abs())
    };
    let n = v.len();
    let spoken: Vec<(Time, Time)> = v.iter().map(|c| (c.start, c.end)).collect();
    for i in 0..n {
        let s = floor(spoken[i].0);
        let s = near(s).unwrap_or_else(|| {
            // (where the next one follows at once, the gap is taken from the end of this: a frame of it from the beginning of that where it is too much)
            let cut = i > 0 && spoken[i - 1].1 - (s - gap) > Time::from_secs(HEARD - 0.02);
            if cut && s < spoken[i].0 { s + one } else { s }
        });
        // never before the end of what was said before, never behind the beginning of its own words by more than the snap
        let before = if i > 0 { v[i - 1].start + one } else { Time::ZERO };
        v[i].start = s.max(before).max(Time::ZERO)
    }
    for i in 0..n {
        let next = v.get(i + 1).map_or(Time(i64::MAX / 4), |c| c.start);
        let c = &v[i];
        let need = Time::from_secs((r.reading(&c.text) / r.max_cps) as f64).max(Time::from_secs(r.min_dur));
        let mut end = ceil(spoken[i].1 + Time::from_secs(r.linger)).min(ceil(spoken[i].1.max(c.start + need) + Time::from_secs(r.linger)));
        end = end.max(ceil(c.start + need));
        end = end.min(ceil(c.start + Time::from_secs(r.max_dur)).max(ceil(spoken[i].1)));
        // a shot change: it ends there, or before it when it would only just run over it
        let said = ceil(spoken[i].1);
        if let Some(cut) = near(end).filter(|cut| *cut > c.start + one && *cut >= said - snap) {
            end = cut - if cuts.binary_search(&cut).is_ok() { gap.min(cut - c.start - one) } else { Time::ZERO };
        } else if let Some(cut) = cuts.iter().find(|x| **x >= said && **x < end && **x - c.start >= Time::from_secs(r.min_dur)) {
            // lingering does not run into the next shot
            end = *cut - gap.min(*cut - c.start - one)
        }
        // room: not into the next caption, and a short gap is closed
        let limit = next - gap;
        if end > limit
            || next < Time(i64::MAX / 8)
                && limit - end < Time::from_secs(r.close_gap)
                && limit > end
                && !cuts.iter().any(|x| *x > end && *x < limit)
        {
            end = limit
        }
        v[i].end = end.max(c.start + one).min(next.max(c.start + one))
    }
}
/// Reading time that is missing is taken from the pause before a caption: for text that follows directly on other text.
pub fn lead_in(v: &mut [Caption], rate: FrameRate, r: &Rules) {
    let gap = rate.from_frame(r.min_gap as i64);
    for i in 0..v.len() {
        let need = Time::from_secs((r.reading(&v[i].text) / r.max_cps) as f64);
        let have = v[i].end - v[i].start;
        if have >= need {
            continue;
        }
        let from = i.checked_sub(1).map_or(Time::ZERO, |p| v[p].end + gap);
        // not so early that it is seen before it is heard
        let most = v[i].start - Time::from_secs(HEARD);
        let limit = from.max(most);
        let s = rate.from_frame(rate.to_frame(v[i].end - need)).max(rate.from_frame(rate.to_frame(limit - Time(1)) + 1));
        if s < v[i].start {
            v[i].start = s
        }
    }
}
/// The rules for a text whose language nobody stated.
pub fn rules_for(language: &str, text: &str) -> Rules {
    if language.is_empty() && language::looks_wide(text) { Rules::of("zh") } else { Rules::of(language) }
}
/// Text of words without line breaks.
pub fn plain(w: &[Said]) -> String {
    join(w.iter().map(|w| w.text.as_str()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::timeline::of_transcript;
    use pn_model::{Transcript, Word};
    use proptest::prelude::*;
    fn ms(v: i64) -> Time {
        Time::from_scale(v, 1000)
    }
    /// The narration of the kit: lines with their times, words by their length.
    pub fn narration(lines: &[(f64, f64, &str)], split: impl Fn(&str) -> Vec<String>) -> Vec<Said> {
        let mut words = vec![];
        for (a, b, t) in lines {
            let v = split(t);
            let total: usize = v.iter().map(|t| t.chars().count()).sum();
            let mut at = 0;
            for t in v {
                let x = a + (b - a) * at as f64 / total as f64;
                at += t.chars().count();
                let y = a + (b - a) * at as f64 / total as f64;
                words.push(Word::new(Time::from_secs(x), Time::from_secs(y), &t))
            }
        }
        of_transcript(1, &Transcript { words, ..Default::default() })
    }
    pub const EN: [(f64, f64, &str); 5] = [
        (0.5, 3.51, "Before sunrise, the valley is completely silent."),
        (4.91, 9.07, "The first light touches the summit, and for a few minutes everything turns to gold."),
        (10.47, 12.28, "We had driven all night to see this."),
        (13.68, 16.64, "Out on the open sea, the wind never really stops."),
        (18.04, 21.82, "And somewhere between the desert and the city, we forgot what day it was."),
    ];
    pub const ZH: [(f64, f64, &str); 5] = [
        (0.5, 3.45, "日出 之前， 山谷 里 一片 寂静。"),
        (4.85, 10.21, "第一缕 光 落在 山顶， 短短 几分钟， 一切 都 变成 了 金色。"),
        (11.61, 14.62, "为了 这一刻， 我们 开了 一整夜 的 车。"),
        (16.02, 20.36, "在 开阔 的 海面 上， 风 从来 不会 真正 停下来。"),
        (21.76, 25.84, "在 沙漠 与 城市 之间， 我们 渐渐 忘记 了 日期。"),
    ];
    pub fn spaces(t: &str) -> Vec<String> {
        t.split(' ').map(String::from).collect()
    }
    fn texts(v: &[Caption]) -> Vec<&str> {
        v.iter().map(|c| c.text.as_str()).collect()
    }
    #[test]
    fn english_narration() {
        let w = narration(&EN, spaces);
        let r = FrameRate::new(25, 1);
        let rules = Rules::of("en");
        let mut v = make(&w, &[], r, &rules);
        lead_in(&mut v, r, &rules);
        assert_eq!(
            [texts(&v)[0], texts(&v)[v.len() - 1]],
            [
                "Before sunrise,\nthe valley is completely silent.",
                "And somewhere between the desert\nand the city, we forgot what day it was."
            ]
        );
        for c in &v {
            assert!(c.text.lines().all(|l| l.chars().count() <= 42), "{:?}", c.text);
            assert!(c.end - c.start >= ms(833) && rules.cps(&c.text, c.end - c.start) <= 20.0, "{c:?}");
            // within 120 ms of the words (it begins on the frame in which the first one begins)
            assert!((c.start - c.words[0].t).abs() <= ms(120), "{c:?}");
        }
        // nothing is lost
        let all: String = v.iter().map(|c| breaks::unbroken(&c.text)).collect::<Vec<_>>().join(" ");
        assert_eq!(all, EN.map(|l| l.2).join(" "));
    }
    #[test]
    fn chinese_narration() {
        let w = narration(&ZH, spaces);
        let v = make(&w, &[], FrameRate::new(24, 1), &Rules::of("zh-Hans"));
        assert_eq!(v[0].text, "日出之前 山谷里一片寂静");
        assert!(texts(&v).iter().all(|t| t.lines().all(|l| units(l, true) <= 16.0) && !t.contains(['，', '。'])), "{:?}", texts(&v));
        let all: String = v.iter().map(|c| c.text.replace(['\n', ' '], "")).collect();
        assert_eq!(all, ZH.map(|l| l.2).concat().replace([' ', '，', '。'], ""));
        // words that were heard are not broken over lines
        for c in &v {
            for w in &c.words {
                let t = w.text.trim_end_matches(['，', '。']);
                assert!(c.text.lines().any(|l| l.contains(t)), "{t} in {:?}", c.text)
            }
        }
        // with punctuation
        let keep = Rules { punctuation: Punctuation::Keep, ..Rules::of("zh") };
        assert_eq!(make(&w, &[], FrameRate::new(24, 1), &keep)[0].text, "日出之前，山谷里一片寂静。");
    }
    #[test]
    fn shots_and_gaps() {
        let r = FrameRate::new(25, 1);
        let f = |n: i64| r.from_frame(n);
        let w = narration(&[(1.0, 2.5, "One two three."), (2.7, 4.5, "Four five six."), (4.6, 6.0, "Seven eight nine.")], spaces);
        let rules = Rules::of("en");
        // a cut 4 frames before the second sentence, one 5 frames behind the third
        let v = make(&w, &[f(63), f(160)], r, &rules);
        assert_eq!(v.len(), 3, "{v:?}");
        assert_eq!(v[1].start, f(63));
        assert_eq!(v[0].end, f(61), "ends two frames before the shot change");
        assert_eq!(v[2].end, f(158));
        assert!(v.windows(2).all(|p| p[1].start - p[0].end >= f(2)), "{v:?}");
        // without cuts short gaps are closed to two frames
        let v = make(&w, &[], r, &rules);
        assert!(v.windows(2).all(|p| p[1].start - p[0].end == f(2)), "{v:?}");
        // a caption does not linger into the next shot
        let v = make(&w[..3], &[f(70)], r, &rules);
        assert_eq!(v[0].end, f(68));
    }
    #[test]
    fn speakers_and_pauses_part_captions() {
        let mut w = narration(&[(0.0, 1.0, "yes no"), (1.0, 2.0, "maybe so")], spaces);
        w[2].speaker = 2;
        w[3].speaker = 2;
        let v = make(&w, &[], FrameRate::new(25, 1), &Rules::of("en"));
        assert_eq!((texts(&v), v[1].speaker), (vec!["yes no", "maybe so"], 2));
        let w = narration(&[(0.0, 1.0, "yes no"), (3.0, 4.0, "maybe so")], spaces);
        assert_eq!(make(&w, &[], FrameRate::new(25, 1), &Rules::of("en")).len(), 2);
        assert!(make(&[], &[], FrameRate::new(25, 1), &Rules::of("en")).is_empty());
    }
    #[test]
    fn rules_have_ranges() {
        for l in ["en", "zh-Hans", "ja", "ko", "fr", "", "xx"] {
            Rules::of(l).check().unwrap()
        }
        assert!(Rules { max_chars: 1.0, ..Default::default() }.check().unwrap_err().to_string().contains("max_chars"));
        assert!(Rules { min_dur: 8.0, ..Default::default() }.check().is_err());
        assert!(Rules { max_cps: f32::NAN, ..Default::default() }.check().is_err());
    }
    proptest! {
        /// Whatever is said: no overlap, no negative time, every word once, lines within the limit, frames.
        #[test]
        fn captions_are_sound(
            len in prop::collection::vec((60i64..700, prop::sample::select(vec![0i64, 10, 40, 200, 900, 2500]), "[a-z]{1,12}[,.]?|[一-十]{1,3}[，。]?", 0u32..2), 1..60),
            cuts in prop::collection::btree_set(0i64..60_000, 0..20),
            lang in prop::sample::select(vec!["en", "zh", "ja"]),
        ) {
            let mut at = 0;
            let words: Vec<Word> = len.iter().map(|(d, g, t, s)| { at += g; let w = Word { speaker: *s, ..Word::new(ms(at), ms(at + d), t) }; at += d; w }).collect();
            let w = of_transcript(1, &Transcript { words, ..Default::default() });
            let r = FrameRate::new(30000, 1001);
            let cuts: Vec<Time> = cuts.iter().map(|c| r.from_frame(r.to_frame(ms(*c)))).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            let rules = Rules::of(lang);
            let mut v = make(&w, &cuts, r, &rules);
            lead_in(&mut v, r, &rules);
            let grid = r.frame_dur().0;
            for c in &v {
                prop_assert!(c.end > c.start && c.start.0 >= 0, "{:?}", c);
                prop_assert!(c.start.0 % grid == 0 && c.end.0 % grid == 0);
                prop_assert!(c.text.lines().count() <= rules.max_lines as usize || c.words.len() == 1);
            }
            for p in v.windows(2) {
                prop_assert!(p[0].end <= p[1].start, "{:?}", p);
            }
            let n: usize = v.iter().map(|c| c.words.len()).sum();
            prop_assert_eq!(n, w.len());
        }
    }
}
