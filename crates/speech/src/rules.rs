//! Whether captions keep to the rules, and what can be put right without anybody.
use crate::breaks;
use crate::captions::Rules;
use pn_base::*;
use serde::Serialize;

/// A caption as it is on a track.
#[derive(Clone, Debug, PartialEq)]
pub struct Cap {
    pub id: u64,
    pub start: Time,
    pub end: Time,
    pub text: String,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Empty,
    /// Too fast to read.
    Cps,
    LineLength,
    Lines,
    Short,
    Long,
    Gap,
    /// Runs over a shot change that is close to its beginning or end.
    Shot,
    /// Spaces at the edges of lines, several in a row, empty lines.
    Spacing,
    Profanity,
    /// Outside of the title safe area (found by whoever can lay text out).
    Safe,
}
impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Empty,
        Kind::Cps,
        Kind::LineLength,
        Kind::Lines,
        Kind::Short,
        Kind::Long,
        Kind::Gap,
        Kind::Shot,
        Kind::Spacing,
        Kind::Profanity,
        Kind::Safe,
    ];
    pub fn id(self) -> &'static str {
        ["empty", "cps", "line_length", "lines", "short", "long", "gap", "shot", "spacing", "profanity", "safe"][self as usize]
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    pub kind: Kind,
    /// Index of the caption.
    pub at: usize,
    pub value: f64,
    pub limit: f64,
    /// The word, for profanity.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub word: String,
}
/// What is right in the eyes of nobody who sells captions. People add their own.
pub const PROFANITY: &[&str] = &[
    "fuck",
    "fucking",
    "fucked",
    "shit",
    "bullshit",
    "asshole",
    "bitch",
    "cunt",
    "motherfucker",
    "他妈的",
    "妈的",
    "操你",
    "傻逼",
    "狗屎",
];

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
/// `rules`: those for a text; a track may hold two languages.
pub fn check(v: &[Cap], cuts: &[Time], rate: FrameRate, rules: &dyn Fn(&str) -> Rules, profanity: &[String]) -> Vec<Finding> {
    let mut out = vec![];
    for (i, c) in v.iter().enumerate() {
        let r = &rules(&c.text);
        let mut say =
            |kind, value: f64, limit: f64| out.push(Finding { kind, at: i, value: round(value), limit: round(limit), word: String::new() });
        let dur = c.end - c.start;
        if c.text.trim().is_empty() {
            say(Kind::Empty, 0.0, 1.0);
            continue;
        }
        let cps = r.cps(&c.text, dur) as f64;
        if cps > r.max_cps as f64 + 0.005 {
            say(Kind::Cps, cps, r.max_cps as f64)
        }
        let longest = c.text.lines().map(|l| breaks::units(l.trim(), r.wide)).fold(0.0, f32::max);
        if longest > r.max_chars {
            say(Kind::LineLength, longest as f64, r.max_chars as f64)
        }
        let n = c.text.lines().count();
        if n > r.max_lines as usize {
            say(Kind::Lines, n as f64, r.max_lines as f64)
        }
        let half = rate.frame_dur().secs() / 2.0;
        if dur.secs() < r.min_dur - half {
            say(Kind::Short, dur.secs(), r.min_dur)
        }
        if dur.secs() > r.max_dur + half {
            say(Kind::Long, dur.secs(), r.max_dur)
        }
        if let Some(n) = v.get(i + 1) {
            let gap = rate.to_frame_round(n.start) - rate.to_frame_round(c.end);
            if gap < r.min_gap as i64 {
                say(Kind::Gap, gap as f64, r.min_gap as f64)
            }
        }
        if let Some((_, d)) = over_shot(c, cuts, rate, r) {
            say(Kind::Shot, rate.to_frame_round(d) as f64, r.snap as f64)
        }
        if c.text.lines().any(|l| l.trim() != l || l.trim().is_empty() || l.contains("  ")) {
            say(Kind::Spacing, 0.0, 0.0)
        }
        for w in profane(&c.text, profanity) {
            out.push(Finding { kind: Kind::Profanity, at: i, value: 1.0, limit: 0.0, word: w })
        }
    }
    out
}
/// The shot change that a caption runs over near its beginning (its start is off) or its end, and by how much.
fn over_shot(c: &Cap, cuts: &[Time], rate: FrameRate, r: &Rules) -> Option<(Time, Time)> {
    let snap = rate.from_frame(r.snap as i64);
    cuts.iter().filter(|x| **x > c.start && **x < c.end).find_map(|x| {
        if *x - c.start <= snap {
            Some((*x, *x - c.start))
        } else if c.end - *x <= snap {
            Some((*x, *x - c.end))
        } else {
            None
        }
    })
}
fn profane(text: &str, more: &[String]) -> Vec<String> {
    let low = text.to_lowercase();
    let words: Vec<String> = low.split(|c: char| !c.is_alphanumeric()).map(String::from).collect();
    let hit = |w: &str| if w.is_ascii() { words.iter().any(|x| x == w) } else { low.contains(w) };
    PROFANITY.iter().map(|w| w.to_string()).chain(more.iter().map(|w| w.to_lowercase())).filter(|w| !w.is_empty() && hit(w)).collect()
}
/// A text whose unwanted words have * in place of every letter but the first.
pub fn masked(text: &str, more: &[String]) -> String {
    let mut out: Vec<char> = text.chars().collect();
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let mut words = profane(text, more);
    // (the longest first: one may be a part of another)
    words.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
    for w in words {
        let w: Vec<char> = w.chars().collect();
        let ascii = w.iter().all(char::is_ascii);
        let mut i = 0;
        while i + w.len() <= out.len() {
            let here = out[i..i + w.len()].iter().zip(&w).all(|(a, b)| low(*a) == *b);
            let alone = |j: Option<usize>| j.and_then(|j| out.get(j)).is_none_or(|c| !c.is_alphanumeric());
            if here && (!ascii || alone(i.checked_sub(1)) && alone(Some(i + w.len()))) {
                out[i + 1..i + w.len()].fill('*');
                i += w.len()
            } else {
                i += 1
            }
        }
    }
    out.into_iter().collect()
}
/// Puts right what can be: lines, spaces, times. Captions that are empty go. Returns how many were changed; what is found afterwards needs a
/// person (too much said in too little time).
pub fn fix(v: &mut Vec<Cap>, cuts: &[Time], rate: FrameRate, rules: &dyn Fn(&str) -> Rules) -> usize {
    let before = v.clone();
    v.retain(|c| !c.text.trim().is_empty());
    let one = rate.frame_dur();
    let all: Vec<Rules> = v.iter().map(|c| rules(&c.text)).collect();
    let near = |t: f64| rate.from_frame(rate.to_frame(Time::from_secs(t) - Time(1)) + 1);
    for (c, r) in v.iter_mut().zip(&all) {
        let tidy: Vec<String> =
            c.text.lines().map(|l| l.split(pn_model::transcript::blank).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect();
        c.text = tidy.join("\n");
        let fits = tidy.len() <= r.max_lines as usize && tidy.iter().all(|l| breaks::units(l, r.wide) <= r.max_chars);
        if !fits && let Some(t) = r.fit(&breaks::unbroken(&c.text), None) {
            c.text = t
        }
    }
    // shots first: they fix where a caption may be
    for i in 0..v.len() {
        let gap = rate.from_frame(all[i].min_gap as i64);
        let Some((cut, d)) = over_shot(&v[i], cuts, rate, &all[i]) else { continue };
        if d.0 > 0 {
            v[i].start = cut
        } else if cut - gap > v[i].start + one {
            v[i].end = cut - gap
        }
    }
    for i in 0..v.len() {
        let r = &all[i];
        let gap = rate.from_frame(r.min_gap as i64);
        let next = v.get(i + 1).map_or(Time(i64::MAX / 4), |c| c.start);
        let c = &v[i];
        let need = r.min_dur.max((r.reading(&c.text) / r.max_cps) as f64);
        let mut end = c.end;
        if (end - c.start).secs() > r.max_dur {
            end = c.start + rate.from_frame(rate.to_frame(Time::from_secs(r.max_dur)))
        }
        if (end - c.start).secs() < need {
            // not over the next shot change
            let wall = cuts.iter().find(|x| **x >= end).map_or(Time(i64::MAX / 4), |x| *x - gap).max(end);
            end = (c.start + near(need)).min(wall)
        }
        end = end.min(next - gap).max(c.start + one);
        v[i].end = end.min(next.max(v[i].start + one));
        // still too short: begin earlier, where nothing is in the way
        let c = &v[i];
        let missing = need - (c.end - c.start).secs();
        if missing > one.secs() / 2.0 {
            let from = i.checked_sub(1).map_or(Time::ZERO, |p| v[p].end + gap).max(c.start - Time::from_secs(0.4));
            let wall = cuts.iter().rev().find(|x| **x <= c.start).copied().unwrap_or(Time::ZERO);
            let limit = from.max(wall);
            let s = (c.end - near(need)).max(rate.from_frame(rate.to_frame(limit - Time(1)) + 1));
            if s < v[i].start {
                v[i].start = s
            }
        }
    }
    let changed = v.iter().filter(|c| !before.contains(c)).count();
    changed + (before.len() - v.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    const R: FrameRate = FrameRate { num: 25, den: 1 };
    fn cap(id: u64, a: i64, b: i64, t: &str) -> Cap {
        Cap { id, start: R.from_frame(a), end: R.from_frame(b), text: t.into() }
    }
    /// One caption of every kind of mistake, between sound ones.
    fn seeded() -> (Vec<Cap>, Vec<Time>) {
        let v = vec![
            cap(1, 0, 50, "This one is fine."),
            cap(2, 60, 70, "This says far too much for so short a time."),
            cap(3, 80, 200, "a line that is much longer than the forty-two characters that are allowed"),
            cap(4, 210, 270, "one\ntwo\nthree"),
            cap(5, 280, 290, "Hi."),
            cap(6, 300, 600, "This stays and stays."),
            cap(7, 601, 650, "Right behind it."),
            cap(8, 697, 760, "Over a shot change."),
            cap(9, 770, 820, " Too  many spaces "),
            cap(10, 830, 880, "Oh shit."),
            cap(11, 890, 940, "  "),
            cap(12, 950, 1003, "Ends just over a cut."),
        ];
        (v, vec![R.from_frame(700), R.from_frame(1000)])
    }
    #[test]
    fn everything_is_found() {
        let (v, cuts) = seeded();
        let f = check(&v, &cuts, R, &|_: &str| Rules::of("en"), &["fine".into()]);
        let of = |at: usize| f.iter().filter(|x| x.at == at).map(|x| x.kind).collect::<Vec<_>>();
        assert_eq!(of(0), [Kind::Profanity], "a word of one's own");
        assert!(of(1).contains(&Kind::Cps) && of(1).contains(&Kind::Short) && of(1).contains(&Kind::LineLength));
        assert_eq!((of(2), of(3), of(4)), (vec![Kind::LineLength], vec![Kind::Lines], vec![Kind::Short]));
        assert_eq!((of(5), of(6), of(7)), (vec![Kind::Long, Kind::Gap], vec![], vec![Kind::Shot]));
        assert_eq!((of(8), of(9), of(10), of(11)), (vec![Kind::Spacing], vec![Kind::Profanity], vec![Kind::Empty], vec![Kind::Shot]));
        let cps = f.iter().find(|x| x.kind == Kind::Cps).unwrap();
        assert!(cps.value > 100.0 && cps.limit == 20.0);
        assert!(check(&v[..1], &cuts, R, &|_: &str| Rules::of("en"), &[]).is_empty());
    }
    #[test]
    fn what_can_be_put_right_is() {
        let (mut v, cuts) = seeded();
        let n = fix(&mut v, &cuts, R, &|_: &str| Rules::of("en"));
        let f = check(&v, &cuts, R, &|_: &str| Rules::of("en"), &[]);
        // the word stays, somebody has to decide; and so does what is said too fast
        assert!(f.iter().all(|x| x.kind == Kind::Profanity || x.kind == Kind::Cps && v[x.at].id == 2), "{f:?}");
        assert!(n >= 8 && v.iter().all(|c| c.id != 11));
        assert_eq!(v[2].text.lines().count(), 2);
        let at = |id| v.iter().find(|c| c.id == id).unwrap();
        assert_eq!((at(8).start, at(12).end, at(9).text.as_str()), (R.from_frame(700), R.from_frame(998), "Too many spaces"));
        assert_eq!(at(6).end - at(6).start, R.from_frame(175));
    }
    #[test]
    fn chinese() {
        let v = vec![cap(1, 0, 50, "第一缕光落在山顶短短几分钟一切都变成了金色"), cap(2, 60, 75, "为了这一刻我们开了一整夜的车")];
        let f = check(&v, &[], R, &|_: &str| Rules::of("zh"), &[]);
        assert!(f.iter().any(|x| x.kind == Kind::LineLength && x.value == 21.0 && x.limit == 16.0), "{f:?}");
        assert!(f.iter().any(|x| x.at == 1 && x.kind == Kind::Cps), "{f:?}");
    }
    #[test]
    fn unwanted_words_are_masked() {
        let own = ["Quark".to_string(), "胡说".to_string()];
        for (t, want) in [
            ("Oh SHIT, that's it", "Oh S***, that's it"),
            ("Shitake, shit. shit?", "Shitake, s***. s***?"),
            ("What the\nfucking hell", "What the\nf****** hell"),
            ("quark and Quarks: Quark!", "q**** and Quarks: Q****!"),
            ("这他妈的是胡说八道", "这他**是胡*八道"),
            ("妈的！", "妈*！"),
            ("Nothing here", "Nothing here"),
        ] {
            let m = masked(t, &own);
            assert_eq!(m, want);
            assert!(m.chars().count() == t.chars().count() && profane(&m, &own).is_empty() && masked(&m, &own) == m, "{m}");
        }
    }
    proptest! {
        #[test]
        fn fixing_never_breaks_a_track(v in prop::collection::vec((1i64..200, 1i64..120, "[a-z ]{0,90}"), 1..20), cuts in prop::collection::btree_set(0i64..3000, 0..9)) {
            let mut at = 0;
            let mut caps: Vec<Cap> = v.iter().enumerate().map(|(i, (g, d, t))| { at += g - 1; let c = cap(i as u64 + 1, at, at + d, t); at += d; c }).collect();
            let cuts: Vec<Time> = cuts.iter().map(|c| R.from_frame(*c)).collect();
            let rules = |_: &str| Rules::of("en");
            let old = caps.clone();
            fix(&mut caps, &cuts, R, &rules);
            prop_assert!(caps.iter().all(|c| c.end > c.start && c.start.0 >= 0 && c.start.0 % R.frame_dur().0 == 0 && c.end.0 % R.frame_dur().0 == 0));
            prop_assert!(caps.windows(2).all(|p| p[0].end <= p[1].start), "{:?}", caps);
            let letters = |v: &[Cap]| v.iter().flat_map(|c| c.text.chars()).filter(|c| !c.is_whitespace()).collect::<String>();
            prop_assert_eq!(letters(&old), letters(&caps));
        }
    }
}
