//! Short films out of a long one: passages of what is said that stand by themselves, from where a thought begins to where it ends.
use std::collections::{HashMap, HashSet};

/// A sentence, with its seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sentence {
    pub start: f64,
    pub end: f64,
    pub text: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub count: usize,
    /// Seconds.
    pub shortest: f64,
    pub longest: f64,
    /// Words that it should be about.
    pub words: Vec<String>,
}
impl Default for Options {
    fn default() -> Self {
        Options { count: 5, shortest: 15.0, longest: 60.0, words: vec![] }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Passage {
    pub from: f64,
    pub to: f64,
    /// The sentences of it, first and last.
    pub first: usize,
    pub last: usize,
    pub title: String,
    pub score: f32,
    pub why: Vec<&'static str>,
}
/// Silence that nothing goes on over.
const APART: f64 = 3.0;

fn wide(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}')
}
/// What a sentence is about: its words; of Chinese, Japanese and Korean every two letters that stand together.
fn about(text: &str) -> Vec<String> {
    const SMALL: &str = "的了是我你他她它们这那就都也在有和不吗呢吧啊一个很会要说到去上下里着过得地与及或么没把被让给对从还但而以为所因";
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "this", "that", "was", "were", "had", "has", "have", "are", "from", "our", "you", "your", "they", "them", "their", "what", "where", "when", "which", "who", "how", "why", "there", "here", "just", "very", "more", "most",
        "some", "any", "but", "not", "its", "can", "will", "would", "could", "should", "about", "into", "out", "than", "then", "because", "been", "being", "does", "did", "don", "really", "like", "know", "think", "going", "get", "got", "all", "one", "also",
        "actually", "kind", "thing", "things", "people", "want", "make", "lot", "yeah", "okay", "right", "well", "now", "she", "him", "her", "his", "see", "say", "said", "way",
    ];
    let mut out: Vec<String> = text.to_lowercase().split(|c: char| !c.is_alphanumeric() || wide(c)).filter(|w| w.chars().count() > 2 && !STOP.contains(w)).map(String::from).collect();
    let c: Vec<char> = text.chars().collect();
    out.extend(c.windows(2).filter(|w| w.iter().all(|c| wide(*c) && !SMALL.contains(*c))).map(|w| w.iter().collect::<String>()));
    out
}
fn begins(text: &str, with: &[&str]) -> bool {
    let t = text.trim_start().to_lowercase();
    with.iter().any(|w| t.strip_prefix(w).is_some_and(|r| !w.is_ascii() || !r.starts_with(char::is_alphanumeric)))
}
fn says(text: &str, words: &[&str]) -> bool {
    let t = text.to_lowercase();
    let whole = |w: &str| t.match_indices(w).any(|(i, _)| !t[..i].ends_with(char::is_alphanumeric) && !t[i + w.len()..].starts_with(char::is_alphanumeric));
    words.iter().any(|w| if w.is_ascii() { whole(w) } else { t.contains(w) })
}
fn asks(text: &str) -> bool {
    text.trim_end().ends_with(['?', '？'])
        || begins(text, &["why", "how", "what if", "did you know", "have you ever", "为什么", "怎么", "如何", "你知道", "有没有", "什么是", "到底"])
        || says(text, &["为什么", "怎么办", "是不是", "有没有想过", "なぜ", "왜"])
}
fn counts(text: &str) -> bool {
    let c: Vec<char> = text.chars().collect();
    c.iter().any(char::is_ascii_digit)
        || c.windows(2).any(|w| "两二三四五六七八九十百千万几".contains(w[0]) && "个种点步件条次年天块倍招类样大".contains(w[1]))
        || says(text, &["two", "three", "four", "five", "six", "seven", "ten", "hundred", "thousand", "million", "percent"])
}
fn strong(text: &str) -> bool {
    says(
        text,
        &[
            "never", "always", "secret", "mistake", "mistakes", "best", "worst", "biggest", "most important", "nobody", "everyone", "the truth", "problem", "wrong", "surprising", "crazy", "incredible", "unbelievable", "stop", "trick", "最", "千万", "一定", "秘密", "错误", "误区", "真相", "绝对", "从来", "所有人", "没有人", "没想到", "居然", "竟然", "关键", "重点", "其实", "震惊", "必须", "不要", "问题是",
        ],
    )
}
/// How much a sentence makes one want to hear the next, 0 to 1.
fn hook(text: &str) -> f32 {
    (0.5 * asks(text) as u8 as f32 + 0.3 * counts(text) as u8 as f32 + 0.35 * strong(text) as u8 as f32).min(1.0)
}
/// It goes on from what was said before.
fn goes_on(text: &str) -> bool {
    begins(
        text,
        &["and", "but", "so", "or", "because", "then", "also", "it", "its", "it's", "that", "that's", "this", "those", "these", "they", "he", "she", "which", "anyway", "yeah", "yes", "no", "right", "okay", "well", "for example", "然后", "但是", "但", "可是", "不过", "所以", "因为", "而且", "并且", "或者", "还有", "那么", "那", "这", "它", "他", "她", "就是", "对", "嗯", "是的", "好的", "比如", "例如", "同时", "另外", "而"],
    )
}
fn ends(text: &str) -> bool {
    text.trim_end().ends_with(['.', '!', '?', '。', '！', '？', '…'])
}
/// What a passage is called: a sentence of it, no longer than a name.
fn named(text: &str) -> String {
    let t = text.trim().trim_end_matches(['.', '。', ',', '，', '!', '！', '…', ';', '；', '、']).trim();
    let most = if t.chars().filter(|c| wide(*c)).count() * 2 > t.chars().count() { 20 } else { 44 };
    if t.chars().count() <= most {
        return t.to_string();
    }
    let cut: String = t.chars().take(most - 1).collect();
    // (words are not cut through)
    let cut = if cut.is_ascii() { cut.rsplit_once(' ').map_or(cut.as_str(), |x| x.0) } else { &cut };
    format!("{}…", cut.trim_end_matches([' ', ',', '，', '、']))
}
/// The best first; none lies over another.
pub fn find(s: &[Sentence], o: &Options) -> Vec<Passage> {
    let words: Vec<Vec<String>> = s.iter().map(|x| about(&x.text)).collect();
    let mut all: HashMap<&str, f32> = HashMap::new();
    words.iter().flatten().for_each(|w| *all.entry(w).or_default() += 1.0);
    let asked: Vec<String> = o.words.iter().map(|w| w.to_lowercase()).filter(|w| !w.trim().is_empty()).collect();
    let before = |i: usize| if i == 0 { APART } else { s[i].start - s[i - 1].end };
    let after = |j: usize| if j + 1 == s.len() { APART } else { s[j + 1].start - s[j].end };
    let middle = (o.shortest * o.longest).sqrt();
    let mut found: Vec<Passage> = vec![];
    for i in 0..s.len() {
        let mut here: HashMap<&str, f32> = HashMap::new();
        let (mut spoken, mut held): (f64, f64) = (0.0, 0.0);
        for j in i..s.len() {
            if j > i && before(j) > APART {
                break;
            }
            words[j].iter().for_each(|w| *here.entry(w).or_default() += 1.0);
            spoken += (s[j].end - s[j].start).max(0.0);
            if j > i {
                held = held.max(before(j))
            }
            let (from, to) = (s[i].start - (before(i) * 0.5).clamp(0.0, 0.15), s[j].end + (after(j) * 0.5).clamp(0.0, 0.35));
            let long = to - from;
            if long > o.longest {
                break;
            }
            if long < o.shortest {
                continue;
            }
            // how much of what it speaks of is spoken of here alone
            let told = here.iter().filter(|w| all[*w.0] > 1.0).fold((0.0, 0.0, 0.0), |a, w| (a.0 + w.1, a.1 + all[w.0], a.2 + 1.0));
            let own = if told.1 > 0.0 { told.0 / told.1 * (told.2 / 6.0f32).min(1.0) } else { 0.0 };
            let best = (i..=j).max_by(|a, b| hook(&s[*a].text).total_cmp(&hook(&s[*b].text)).then(b.cmp(a))).unwrap_or(i);
            let text: String = s[i..=j].iter().map(|x| x.text.to_lowercase() + " ").collect();
            let meant = !asked.is_empty() && asked.iter().any(|w| text.contains(w.as_str()));
            let pause = |x: f64| (x / 0.8).clamp(0.0, 1.0) as f32;
            let parts = [
                (own, "speaks of one thing"),
                (0.9 * hook(&s[i].text), if asks(&s[i].text) { "begins with a question" } else { "begins with something that catches" }),
                (0.35 * hook(&s[best].text), ""),
                (0.4 * pause(before(i)) + 0.4 * pause(after(j)), "has pauses around it"),
                (0.3 * ends(&s[j].text) as u8 as f32, ""),
                (0.6 * (spoken / long) as f32, ""),
                (0.25 * (1.0 - ((long / middle).ln() / (o.longest / middle).max(1.01).ln()).abs() as f32), ""),
                (-0.7 * goes_on(&s[i].text) as u8 as f32, ""),
                // (where somebody stops for long, another thought begins)
                (-0.7 * ((held - 0.4) / 0.6).clamp(0.0, 1.0) as f32, ""),
                (1.5 * meant as u8 as f32, "says what was asked for"),
            ];
            let score = parts.iter().map(|x| x.0).sum();
            let why = parts.iter().filter(|x| x.0 >= 0.3 && !x.1.is_empty()).map(|x| x.1).collect();
            found.push(Passage { from: from.max(0.0), to, first: i, last: j, title: named(&s[if hook(&s[best].text) > 0.0 { best } else { i }].text), score, why })
        }
    }
    found.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.first.cmp(&b.first)).then(a.last.cmp(&b.last)));
    let (mut out, mut taken): (Vec<Passage>, HashSet<usize>) = (vec![], HashSet::new());
    for x in found {
        if out.len() >= o.count {
            break;
        }
        if (x.first..=x.last).all(|k| !taken.contains(&k)) {
            taken.extend(x.first..=x.last);
            out.push(x)
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Sentences one behind the other, as long as they are read; "" is a pause.
    fn spoken(t: &[&str]) -> Vec<Sentence> {
        let (mut at, mut out) = (0.5, vec![]);
        for x in t {
            if x.is_empty() {
                at += 1.2;
                continue;
            }
            let secs = x.chars().map(|c| if wide(c) { 0.22 } else { 0.065 }).sum::<f64>();
            out.push(Sentence { start: at, end: at + secs, text: x.to_string() });
            at += secs + 0.15
        }
        out
    }
    const TALK: &[&str] = &[
        "Welcome back everybody, it is good to have you here again.",
        "And today we will just talk a little about this and that.",
        "",
        "Why does bread taste better on the second day?",
        "When bread cools, the starch in the bread goes firm and holds on to the aroma.",
        "A baker waits for a night before the bread is cut, and the aroma has time to spread.",
        "So if you bake bread at home, let the bread rest until the next morning.",
        "",
        "Okay, yeah, that was that.",
        "It was raining on the way to the studio and the bus was late.",
        "But it does not matter now.",
        "",
        "The biggest mistake with a camera is to buy three lenses at once.",
        "One lens teaches you where to stand, and a second lens only teaches you to change the lens.",
        "Take the camera and a single lens for a whole month, and look at the pictures afterwards.",
        "You will know which lens the camera really needs.",
        "",
        "And then we are done for today.",
        "Thank you for listening.",
    ];
    #[test]
    fn what_stands_by_itself_is_found() {
        let s = spoken(TALK);
        let v = find(&s, &Options { count: 2, shortest: 12.0, longest: 40.0, words: vec![] });
        let text = |p: &Passage| (s[p.first].text.as_str(), s[p.last].text.as_str());
        println!("{v:#?}");
        let mut of: Vec<_> = v.iter().map(text).collect();
        of.sort();
        assert!(of[0].0.starts_with("The biggest mistake") && of[0].1.starts_with("You will know"), "{of:?}");
        assert!(of[1].0.starts_with("Why does bread") && of[1].1.starts_with("So if you bake"), "{of:?}");
        assert!(v.iter().any(|p| p.title == "Why does bread taste better on the second…" || p.title == "Why does bread taste better on the second day?"), "{v:?}");
        // what was asked for comes first
        let v = find(&s, &Options { count: 1, shortest: 5.0, longest: 30.0, words: vec!["Studio".into()] });
        assert!((v[0].first..=v[0].last).any(|i| s[i].text.contains("studio")) && v[0].why.contains(&"says what was asked for"), "{v:?}");
    }
    #[test]
    fn chinese_is_understood_too() {
        let s = spoken(&[
            "大家好，欢迎回来。",
            "然后今天我们随便聊聊。",
            "",
            "为什么隔夜的面包反而更好吃？",
            "面包放凉以后，淀粉会变硬，把香气锁在面包里面。",
            "面包师都会等一个晚上再切面包，让香气慢慢散开。",
            "所以在家烤面包，记得放到第二天早上再吃。",
            "",
            "嗯，对，就是这样。",
            "今天路上下雨，公交车也晚点了。",
            "",
            "新手买相机最大的误区，就是一次买三个镜头。",
            "一支镜头会教你站在哪里，第二支镜头只会教你换镜头。",
            "带着相机和一支镜头拍一个月，再回头看照片。",
            "你就知道相机到底缺哪支镜头。",
            "",
            "那今天就到这里，再见。",
        ]);
        let v = find(&s, &Options { count: 2, shortest: 10.0, longest: 30.0, words: vec![] });
        println!("{v:#?}");
        let mut of: Vec<(&str, &str)> = v.iter().map(|p| (s[p.first].text.as_str(), s[p.last].text.as_str())).collect();
        of.sort();
        assert!(of[0].0.starts_with("为什么隔夜") && of[1].0.starts_with("新手买相机"), "{of:?}");
        assert!(of[0].1.starts_with("所以在家") && of[1].1.starts_with("你就知道"), "{of:?}");
        assert!(v.iter().any(|p| p.title == "为什么隔夜的面包反而更好吃？"), "{v:?}");
    }
    #[test]
    fn it_is_as_long_as_wanted_and_nothing_twice() {
        let long: Vec<&str> = TALK.iter().cycle().take(TALK.len() * 12).copied().collect();
        let s = spoken(&long);
        for (a, b) in [(8.0, 15.0), (15.0, 60.0), (30.0, 90.0)] {
            let v = find(&s, &Options { count: 9, shortest: a, longest: b, words: vec![] });
            assert!(!v.is_empty() && v.iter().all(|p| p.to - p.from >= a && p.to - p.from <= b && p.from >= 0.0), "{a} {b}");
            let mut r: Vec<(usize, usize)> = v.iter().map(|p| (p.first, p.last)).collect();
            r.sort();
            assert!(r.windows(2).all(|w| w[0].1 < w[1].0), "{r:?}");
            assert!(v.windows(2).all(|w| w[0].score >= w[1].score));
        }
        // nothing is said, or nothing is long enough
        assert!(find(&[], &Options::default()).is_empty() && find(&s[..2], &Options { shortest: 100.0, longest: 200.0, ..Default::default() }).is_empty());
        // over a long silence nothing goes on
        let mut s = spoken(&["One sentence about boats and the sea.", "Another one about boats and the sea."]);
        s[1].start += 20.0;
        s[1].end += 20.0;
        assert!(find(&s, &Options { shortest: 4.0, longest: 60.0, ..Default::default() }).is_empty());
    }
}
