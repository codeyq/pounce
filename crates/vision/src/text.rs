//! Text in pictures: searchable spans through a clip, and slates.
use crate::apple::{self, TextLine};
use crate::frames::*;
use crate::geom::Box2;
use pn_base::*;
use pn_media::VideoSource;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The same text over consecutive samples.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextSpan {
    pub first: i64,
    pub last: i64,
    /// The most confident reading.
    pub text: String,
    pub confidence: f32,
    /// Where it was when read best.
    pub bounds: Box2,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Slate {
    pub frame: i64,
    pub production: String,
    pub roll: String,
    pub scene: String,
    pub shot: String,
    pub take: String,
    pub camera: String,
    pub director: String,
    pub date: String,
    pub fps: String,
    /// 0..1
    pub confidence: f32,
}
/// Languages for footage from China: Chinese first, then English.
pub const LANGUAGES: [&str; 3] = ["zh-Hans", "zh-Hant", "en-US"];

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut diag = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let v = (row[j] + 1).min(row[j - 1] + 1).min(diag + (a[i - 1] != b[j - 1]) as usize);
            diag = row[j];
            row[j] = v;
        }
    }
    row[b.len()]
}
/// 0..1, 1 = the same text (case and spaces do not count).
pub fn likeness(a: &str, b: &str) -> f32 {
    let clean = |s: &str| s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect::<String>();
    let (a, b) = (clean(a), clean(b));
    let n = a.chars().count().max(b.chars().count());
    if n == 0 { 1.0 } else { 1.0 - distance(&a, &b) as f32 / n as f32 }
}
/// Joins the lines of sampled frames into spans.
#[derive(Default)]
pub struct SpanBuilder {
    open: Vec<(TextSpan, Box2, u32)>,
    done: Vec<TextSpan>,
}
impl SpanBuilder {
    pub fn add(&mut self, frame: i64, lines: &[TextLine]) {
        let mut used = vec![false; self.open.len()];
        for l in lines.iter().filter(|l| !l.text.trim().is_empty()) {
            let best = (0..self.open.len())
                .filter(|i| !used[*i])
                .map(|i| {
                    let (s, b, _) = &self.open[i];
                    let (p, q) = (b.center(), l.bounds.center());
                    let near =
                        (p[0] - q[0]).abs() < b.w.max(l.bounds.w) * 0.6 + 0.05 && (p[1] - q[1]).abs() < b.h.max(l.bounds.h) * 1.5 + 0.02;
                    (if near { likeness(&s.text, &l.text) } else { 0.0 }, i)
                })
                .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
            match best.filter(|b| b.0 >= 0.7) {
                Some((_, i)) => {
                    used[i] = true;
                    let (s, b, missing) = &mut self.open[i];
                    (s.last, *b, *missing) = (frame, l.bounds, 0);
                    if l.confidence > s.confidence {
                        (s.text, s.confidence, s.bounds) = (l.text.trim().into(), l.confidence, l.bounds);
                    }
                }
                None => {
                    self.open.push((
                        TextSpan { first: frame, last: frame, text: l.text.trim().into(), confidence: l.confidence, bounds: l.bounds },
                        l.bounds,
                        0,
                    ));
                    used.push(true);
                }
            }
        }
        for (i, u) in used.iter().enumerate() {
            if !u {
                self.open[i].2 += 1;
            }
        }
        let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.open).into_iter().partition(|o| o.2 > 1);
        self.open = stay;
        self.done.extend(gone.into_iter().map(|o| o.0));
    }
    pub fn finish(mut self) -> Vec<TextSpan> {
        self.done.extend(self.open.into_iter().map(|o| o.0));
        self.done.sort_by(|a, b| a.first.cmp(&b.first).then(a.bounds.y.total_cmp(&b.bounds.y)).then(a.bounds.x.total_cmp(&b.bounds.x)));
        self.done
    }
}
/// Everything readable in frames `from..=to`, looking at every `step`-th frame. `view` must be a display view.
pub fn read_screen(
    src: &Arc<dyn VideoSource>,
    from: i64,
    to: i64,
    step: u32,
    view: View,
    languages: &[&str],
    ctl: &Ctl,
) -> Result<Vec<TextSpan>> {
    let mut b = SpanBuilder::default();
    read(src, Order::new(from, to).every(step), &Want::picture(1920, view), ctl, |f| {
        let p = f.picture.context("no picture")?;
        b.add(f.index, &apple::text(&p, languages, true, None)?);
        Ok(true)
    })?;
    Ok(b.finish())
}

// ------------------------------------------------------------------ slates
const LABELS: [(&str, &[&str]); 9] = [
    ("production", &["PRODUCTION", "PROD", "TITLE", "片名", "项目"]),
    ("roll", &["ROLL", "REEL", "卷号", "卷"]),
    ("scene", &["SCENE", "场次", "场景", "场"]),
    ("shot", &["SHOT", "SLATE", "镜号", "镜头", "镜"]),
    ("take", &["TAKE", "次数", "次", "条"]),
    ("camera", &["CAMERA", "CAM", "机位", "机号"]),
    ("director", &["DIRECTOR", "DIR", "导演"]),
    ("date", &["DATE", "日期"]),
    ("fps", &["FPS", "帧率"]),
];
const SEPARATORS: &str = ".:：#№-_|/,，、;；=";
fn gap(c: char) -> bool {
    c.is_whitespace() || SEPARATORS.contains(c)
}
fn cjk(c: char) -> bool {
    ('\u{2e80}'..='\u{9fff}').contains(&c)
}
fn digit(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}
fn numeral(c: char) -> bool {
    digit(c) || "零〇一二三四五六七八九十百".contains(c)
}
/// What may stand behind a label: sentences in which its word happens to be used say something else there.
fn fits(field: &str, value: &str) -> bool {
    let n = value.chars().count();
    let tokens = value.split_whitespace().count();
    let first = value.split_whitespace().next().unwrap_or_default();
    let number = first.chars().count() <= 10 && (first.chars().any(digit) || first.chars().all(numeral));
    let letters = n <= 4 && value.chars().all(|c| c.is_ascii_alphabetic());
    match field {
        "take" => number && tokens <= 2 && n <= 12 && !value.chars().any(|c| cjk(c) && !numeral(c)),
        "scene" | "shot" | "roll" => (number && tokens <= 3 && n <= 20 || letters) && !value.chars().any(|c| cjk(c) && !numeral(c)),
        "camera" => n <= 12,
        "date" | "fps" => value.chars().any(digit) && n <= 24,
        _ => n <= 60,
    }
}
/// A line of counts, as they are written by hand in Chinese: "第12场 3镜 第二次". Nothing else may be in it.
fn counted(c: &[char]) -> Option<Vec<(&'static str, String)>> {
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        if gap(c[i]) {
            i += 1;
            continue;
        }
        i += (c[i] == '第') as usize;
        let from = i;
        while i < c.len() && (numeral(c[i]) || i > from && c[i].is_ascii_alphanumeric()) {
            i += 1
        }
        let field = match c.get(i) {
            Some('场') => "scene",
            Some('镜') => "shot",
            Some('条' | '次') => "take",
            Some('卷') => "roll",
            _ => return None,
        };
        if i == from {
            return None;
        }
        out.push((field, c[from..i].iter().collect()));
        i += 1;
    }
    (!out.is_empty()).then_some(out)
}
/// Splits a line at its labels: "SCENE 24A TAKE 3" -> [("scene", "24A"), ("take", "3")]. The values are as they stand there.
fn labelled(line: &str) -> Vec<(&'static str, String)> {
    let c: Vec<char> = line.chars().collect();
    if let Some(v) = counted(&c) {
        return v;
    }
    // one for one, so that places in it are places in the line
    let up: Vec<char> = c
        .iter()
        .map(|c| {
            let mut u = c.to_uppercase();
            if u.len() == 1 { u.next().unwrap_or(*c) } else { *c }
        })
        .collect();
    let mut hits: Vec<(usize, usize, &'static str)> = vec![];
    for (field, words) in LABELS {
        for w in words {
            let k: Vec<char> = w.chars().collect();
            let ascii = w.is_ascii();
            for i in 0..=up.len().saturating_sub(k.len()) {
                let end = i + k.len();
                if end > up.len() || up[i..end] != k[..] || hits.iter().any(|h| i < h.1 && h.0 < end) {
                    continue;
                }
                // latin labels stand alone or are glued to their number; Chinese ones have no spaces around them, and a single character is a
                // word of every day: it needs its number
                let stands = match ascii {
                    true => (i == 0 || !up[i - 1].is_ascii_alphanumeric()) && up.get(end).is_none_or(|x| !x.is_ascii_alphabetic()),
                    false if k.len() == 1 => {
                        let next = up[end..].iter().find(|c| !gap(**c));
                        next.is_some_and(|c| c.is_ascii_alphanumeric() || digit(*c)) || next.is_none() && c[..i].iter().all(|c| gap(*c))
                    }
                    false => true,
                };
                if stands {
                    hits.push((i, end, field));
                }
            }
        }
    }
    hits.sort_unstable();
    let value = |from: usize, to: usize| -> String {
        let s: String = c[from..to].iter().collect();
        s.trim_matches(gap).to_string()
    };
    // a label opens the line, follows the value of the one before, or is marked as one
    let mut taken: Vec<(usize, usize, &'static str)> = vec![];
    for h in hits {
        let marked = up[h.1..].iter().find(|c| !c.is_whitespace()).is_some_and(|c| ":：#№=".contains(*c)) && (h.0 == 0 || gap(c[h.0 - 1]));
        let opens = match taken.last() {
            None => c[..h.0].iter().all(|c| gap(*c)),
            Some(l) => {
                let v = value(l.1, h.0);
                let apart = c[..h.0].iter().rev().find(|c| !c.is_whitespace()).is_some_and(|c| SEPARATORS.contains(*c));
                let free = matches!(l.2, "production" | "director");
                v.is_empty() || (if free { apart } else { fits(l.2, &v) })
            }
        };
        if opens || marked {
            taken.push(h)
        }
    }
    let mut out = vec![];
    for (n, h) in taken.iter().enumerate() {
        let v = value(h.1, taken.get(n + 1).map_or(c.len(), |x| x.0));
        if v.is_empty() || fits(h.2, &v) {
            out.push((h.2, v))
        }
    }
    out
}
/// What a slate says, when the lines of one picture look like one: at least a scene or a take, and two fields in all. A label and its value may be
/// one line, side by side, or the value below the label.
pub fn slate(frame: i64, lines: &[TextLine]) -> Option<Slate> {
    let mut s = Slate { frame, ..Default::default() };
    let mut found: Vec<(&str, String, f32)> = vec![];
    for l in lines {
        for (field, value) in labelled(&l.text) {
            let value = if value.is_empty() {
                // nearest unlabelled text to the right on the same row, or right below
                let (c, h) = (l.bounds.center(), l.bounds.h);
                lines
                    .iter()
                    .filter(|o| !std::ptr::eq(*o, l) && labelled(&o.text).is_empty())
                    .filter_map(|o| {
                        let q = o.bounds.center();
                        let right = (q[1] - c[1]).abs() < (h + o.bounds.h) * 0.35 && o.bounds.x >= l.bounds.x + l.bounds.w * 0.5;
                        let below = o.bounds.y > c[1]
                            && o.bounds.y - l.bounds.b() < (h + o.bounds.h) * 0.9
                            && (q[0] - c[0]).abs() < (l.bounds.w + o.bounds.w) * 0.6;
                        let d = if right { o.bounds.x - l.bounds.r() } else { (o.bounds.y - l.bounds.b()) + (q[0] - c[0]).abs() * 0.3 };
                        (right || below).then_some((d, o))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|o| o.1.text.trim().to_string())
                    .filter(|v| fits(field, v))
                    .unwrap_or_default()
            } else {
                value
            };
            if !value.is_empty() && !found.iter().any(|f| f.0 == field) {
                found.push((field, value, l.confidence));
            }
        }
    }
    for (field, value, _) in &found {
        let slot = match *field {
            "production" => &mut s.production,
            "roll" => &mut s.roll,
            "scene" => &mut s.scene,
            "shot" => &mut s.shot,
            "take" => &mut s.take,
            "camera" => &mut s.camera,
            "director" => &mut s.director,
            "date" => &mut s.date,
            _ => &mut s.fps,
        };
        *slot = value.clone();
    }
    let number = |v: &str| v.chars().any(numeral);
    if found.len() < 2 || !(number(&s.scene) || number(&s.take)) {
        return None;
    }
    let mean = found.iter().map(|f| f.2).sum::<f32>() / found.len() as f32;
    s.confidence = (mean * (0.4 + 0.15 * found.len() as f32)).min(1.0);
    Some(s)
}
/// The clearest slate in frames `from..=to` (slates are at the head or the tail of a take). `view` must be a display view.
pub fn find_slate(
    src: &Arc<dyn VideoSource>,
    from: i64,
    to: i64,
    step: u32,
    view: View,
    languages: &[&str],
    ctl: &Ctl,
) -> Result<Option<Slate>> {
    let mut best: Option<Slate> = None;
    read(src, Order::new(from, to).every(step), &Want::picture(1920, view), ctl, |f| {
        let p = f.picture.context("no picture")?;
        if let Some(s) = slate(f.index, &apple::text(&p, languages, true, None)?) {
            if best.as_ref().is_none_or(|b| s.confidence > b.confidence) {
                best = Some(s);
            }
        }
        Ok(true)
    })?;
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(t: &str, x: f32, y: f32) -> TextLine {
        TextLine { text: t.into(), confidence: 0.9, bounds: Box2::new(x, y, 0.012 * t.chars().count() as f32, 0.04), quad: [[0.0; 2]; 4] }
    }
    #[test]
    fn slates_in_every_layout() {
        let one = slate(5, &[line("SCENE 24A  TAKE 3", 0.1, 0.1), line("ROLL: A012", 0.1, 0.2)]).unwrap();
        assert_eq!((one.scene.as_str(), one.take.as_str(), one.roll.as_str(), one.frame), ("24A", "3", "A012", 5));
        // label above value, in columns
        let grid = slate(
            0,
            &[
                line("ROLL", 0.10, 0.1),
                line("SCENE", 0.40, 0.1),
                line("TAKE", 0.70, 0.1),
                line("B7", 0.11, 0.16),
                line("102", 0.41, 0.16),
                line("5", 0.71, 0.16),
                line("DIRECTOR", 0.1, 0.4),
                line("Q. Li", 0.30, 0.4),
            ],
        )
        .unwrap();
        assert_eq!((grid.roll.as_str(), grid.scene.as_str(), grid.take.as_str(), grid.director.as_str()), ("B7", "102", "5", "Q. Li"));
        let zh = slate(0, &[line("场 12 镜 3 次 2", 0.1, 0.1), line("导演 李雷", 0.1, 0.3)]).unwrap();
        assert_eq!((zh.scene.as_str(), zh.shot.as_str(), zh.take.as_str(), zh.director.as_str()), ("12", "3", "2", "李雷"));
        let hand = slate(0, &[line("第12场 3镜 第二次", 0.1, 0.1), line("卷号：A007", 0.1, 0.3)]).unwrap();
        assert_eq!((hand.scene.as_str(), hand.shot.as_str(), hand.take.as_str(), hand.roll.as_str()), ("12", "3", "二", "A007"));
        let glued = slate(0, &[line("场12镜3次2", 0.1, 0.1)]).unwrap();
        assert_eq!((glued.scene.as_str(), glued.shot.as_str(), glued.take.as_str()), ("12", "3", "2"));
        // values are what is written, not how the label was found
        let own =
            slate(0, &[line("Production: The Last Light / Director: Li Wei", 0.1, 0.1), line("Scene 4b Take 2 pu", 0.1, 0.2)]).unwrap();
        assert_eq!(
            (own.production.as_str(), own.director.as_str(), own.scene.as_str(), own.take.as_str()),
            ("The Last Light", "Li Wei", "4b", "2 pu")
        );
        let sharp = slate(0, &[line("Straße 5 | Scene: 7 | Take: 1", 0.1, 0.1)]).unwrap();
        assert_eq!((sharp.scene.as_str(), sharp.take.as_str()), ("7", "1"));
        // subtitles and signs use the same words
        for text in [
            "这一场比赛中他3次获得冠军",
            "第3次见面的那条街有12场演出",
            "这个镜头里的场景2很美",
            "他打了3场,赢了2次",
            "条条大路通罗马 3 次",
            "Take this scene 5 times a day",
            "The scene at gate 12, take 3 steps",
            "Roll the dice and take 2",
            "Our date: 5 May, take the camera",
        ] {
            assert!(slate(0, &[line(text, 0.1, 0.8)]).is_none(), "{text}: {:?}", slate(0, &[line(text, 0.1, 0.8)]));
        }
        // ordinary text is no slate
        assert!(slate(0, &[line("WELCOME TO THE SCENE", 0.1, 0.1), line("OBSCENE TAKEAWAY 24", 0.1, 0.3)]).is_none());
        assert!(slate(0, &[line("EXIT", 0.1, 0.1)]).is_none() && slate(0, &[]).is_none());
    }
    #[test]
    fn spans_join_readings_over_time() {
        let mut b = SpanBuilder::default();
        for f in 0..6 {
            let mut v = vec![TextLine {
                confidence: 0.5 + 0.05 * f as f32,
                ..line(if f == 2 { "Saiiimu Lake" } else { "Sailimu Lake" }, 0.2 + 0.01 * f as f32, 0.8)
            }];
            if f >= 3 {
                v.push(line("赛里木湖", 0.2, 0.9));
            }
            b.add(f * 10, &v);
        }
        for f in 6..10 {
            b.add(f * 10, &[line("The End", 0.4, 0.5)]);
        }
        let s = b.finish();
        assert_eq!(
            s.iter().map(|s| (s.text.as_str(), s.first, s.last)).collect::<Vec<_>>(),
            vec![("Sailimu Lake", 0, 50), ("赛里木湖", 30, 50), ("The End", 60, 90)]
        );
        assert!(likeness("Sailimu Lake", "sailimulake") == 1.0 && likeness("abc", "xyz") == 0.0);
    }
}
