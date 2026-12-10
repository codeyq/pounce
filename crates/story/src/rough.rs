//! A first cut from what is said: the good takes in order, pictures over the joints, names, and a marker that says why.
use crate::find::{self, Query};
use crate::lexicon;
use crate::montage::{Source, VIEW, unfit};
use crate::plan::*;
use pn_base::*;

use serde::{Deserialize, Serialize};

/// A sentence somebody says, with its time in the recording. From a transcript, or given by hand; without text a stretch of speech.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub media: Id,
    /// Source seconds.
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub speaker: String,
    pub confidence: f32,
}
impl Line {
    fn secs(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub seed: u64,
    pub rate: FrameRate,
    pub size: [u32; 2],
    /// Wanted length; 0 = everything that is worth it.
    pub secs: f64,
    /// What the film is about: lines with its words come first. Text in quotes has to be in it.
    pub brief: String,
    /// Media that has a picture of who speaks.
    pub faces: Vec<Id>,
    pub titles: bool,
    pub cover: bool,
}
/// Pause between two lines.
const PAUSE: [f64; 2] = [0.12, 0.9];
/// Kept around a line.
const PAD: f64 = 0.08;
/// Lines more alike than this are takes of one.
const TAKE: f32 = 0.72;

/// 0..1, by the letters that have to change.
pub fn likeness(a: &str, b: &str) -> f32 {
    let n = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<Vec<_>>();
    let (a, b) = (n(a), n(b));
    if a.is_empty() || b.is_empty() {
        return (a.len() == b.len()) as u8 as f32;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let t = row[j + 1];
            row[j + 1] = (row[j + 1] + 1).min(row[j] + 1).min(prev + (x != &b[j]) as usize);
            prev = t;
        }
    }
    1.0 - row[b.len()] as f32 / a.len().max(b.len()) as f32
}
fn filler(t: &str) -> bool {
    const F: &[&str] = &["um", "uh", "uhm", "er", "erm", "hmm", "mm", "like", "you know", "okay", "ok", "so", "well", "嗯", "呃", "啊", "那个", "这个", "就是", "然后", "对", "好"];
    let s: String = t.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    let s = s.trim();
    !s.is_empty() && (F.contains(&s) || s.split_whitespace().all(|w| F.contains(&w)))
}
/// Parts of a brief in quotes.
fn quoted(brief: &str) -> Vec<String> {
    let mut out = vec![];
    for (a, b) in [('"', '"'), ('“', '”'), ('「', '」')] {
        let mut rest = brief;
        while let Some(i) = rest.find(a) {
            rest = &rest[i + a.len_utf8()..];
            let Some(j) = rest.find(b) else { break };
            out.push(rest[..j].to_string());
            rest = &rest[j + b.len_utf8()..];
        }
    }
    out.retain(|s| !s.trim().is_empty());
    out
}
struct Pick {
    line: usize,
    worth: f32,
    must: bool,
    why: Vec<Reason>,
    others: Vec<usize>,
}
/// Cut list of the lines, in the order they were said.
pub fn plan(lines: &[Line], sources: &[Source], o: &Options) -> Result<Plan> {
    ensure!(o.rate.num > 0, "the rate of the timeline is missing");
    ensure!(!lines.is_empty(), "there is nothing said to cut from: no transcript and no speech was found");
    let mut notes = vec![];
    let mut left: Vec<Left> = vec![];
    let name_of = |id: Id| sources.iter().find(|s| s.media == id).map_or_else(|| format!("media:{id}"), |s| s.name.clone());
    let wishes = quoted(&o.brief);
    let terms = lexicon::words(&o.brief);
    // ------------------------------------------------ takes
    let mut order: Vec<usize> = (0..lines.len()).filter(|i| lines[*i].secs() > 0.25).collect();
    order.sort_by(|a, b| {
        let w = |i: usize| (sources.iter().position(|s| s.media == lines[i].media).unwrap_or(usize::MAX), lines[i].media, lines[i].start);
        let (x, y) = (w(*a), w(*b));
        x.0.cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.total_cmp(&y.2))
    });
    let mut picks: Vec<Pick> = vec![];
    let mut done = vec![false; lines.len()];
    for (k, i) in order.iter().copied().enumerate() {
        if done[i] {
            continue;
        }
        let l = &lines[i];
        if filler(&l.text) {
            left.push(Left { media: l.media, name: name_of(l.media), shot: 0, why: format!("{:.2} s: \"{}\" says nothing", l.start, l.text) });
            continue;
        }
        // takes follow each other, not a minute later in another thought
        let mut takes = vec![i];
        if !l.text.trim().is_empty() {
            for j in order[k + 1..].iter().copied().take(12) {
                if !done[j] && lines[j].speaker == l.speaker && likeness(&l.text, &lines[j].text) >= TAKE {
                    takes.push(j);
                }
            }
        }
        takes.iter().for_each(|t| done[*t] = true);
        let longest = takes.iter().map(|t| lines[*t].text.chars().count()).max().unwrap_or(0);
        // the last complete take, unless another is heard better
        let value = |n: usize, t: usize| lines[t].confidence + 0.15 * n as f32 / takes.len() as f32 + 0.6 * (lines[t].text.chars().count() as f32 / longest.max(1) as f32);
        let best = takes.iter().copied().enumerate().max_by(|a, b| value(a.0, a.1).total_cmp(&value(b.0, b.1))).map_or(i, |x| x.1);
        let b = &lines[best];
        let mut why = vec![];
        if takes.len() > 1 {
            why.push(Reason::new("take", takes.len() as f64, 0.0, format!("take {} of {}: {}heard with {:.2}, the most complete", takes.iter().position(|t| *t == best).unwrap_or(0) + 1, takes.len(), if b.confidence > 0.0 { "" } else { "not " }, b.confidence)));
        }
        let hits: Vec<&String> = terms.iter().filter(|t| b.text.to_lowercase().contains(t.as_str())).collect();
        let must = wishes.iter().any(|w| b.text.to_lowercase().contains(&w.to_lowercase()) || likeness(&b.text, w) > 0.8);
        let mut worth = 0.5 + 0.35 * hits.len() as f32 + 0.1 * b.confidence;
        if !hits.is_empty() {
            why.push(Reason::new("brief", hits.len() as f64, 0.35 * hits.len() as f32, format!("says {}", hits.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))));
        }
        if must {
            worth += 5.0;
            why.push(Reason::new("wish", 1.0, 5.0, "asked for in the brief".into()));
        }
        // a thought of one or two seconds is a remark
        let d = b.secs();
        if d < 1.2 {
            worth -= 0.15;
        }
        if terms.is_empty() && !must {
            why.push(Reason::new("order", b.start, 0.0, "in the order it was said".into()));
        }
        // every choice has a reason
        if hits.is_empty() && !must && !terms.is_empty() {
            let t = if o.secs > 0.0 { "none of what the brief names, and there is room for it" } else { "none of what the brief names, and nothing was to be left out" };
            why.push(Reason::new("room", d, 0.0, t.into()));
        }
        picks.push(Pick { line: best, worth, must, why, others: takes.into_iter().filter(|t| *t != best).collect() });
    }
    ensure!(!picks.is_empty(), "nothing that is said is worth keeping");
    // ------------------------------------------------ length
    let len = |p: &Pick| lines[p.line].secs() + 2.0 * PAD;
    let all: f64 = picks.iter().map(|p| len(p)).sum::<f64>();
    let mut pause = 0.35;
    if o.secs > 0.0 {
        // the least worth goes first, until the rest fits with short pauses
        let mut worth: Vec<(usize, f32)> = picks.iter().enumerate().map(|(i, p)| (i, p.worth / (len(p) as f32).sqrt())).collect();
        worth.sort_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        let mut out = vec![false; picks.len()];
        let (mut sum, mut n) = (all, picks.len());
        for (i, _) in worth {
            if n <= 1 || sum + PAUSE[0] * (n - 1) as f64 <= o.secs * 1.02 {
                break;
            }
            if picks[i].must {
                continue;
            }
            out[i] = true;
            sum -= len(&picks[i]);
            n -= 1;
        }
        // what was dropped last may fit after all in a smaller hole
        let mut order: Vec<usize> = (0..picks.len()).filter(|i| out[*i]).collect();
        order.sort_by(|a, b| picks[*b].worth.total_cmp(&picks[*a].worth).then(a.cmp(b)));
        for i in order {
            let d = len(&picks[i]);
            if sum + d + PAUSE[0] * n as f64 <= o.secs * 1.01 {
                out[i] = false;
                sum += d;
                n += 1;
            }
        }
        for (i, p) in picks.iter().enumerate().filter(|x| out[x.0]) {
            let l = &lines[p.line];
            left.push(Left { media: l.media, name: name_of(l.media), shot: 0, why: format!("{:.2} s: \"{}\" ({:.1} s) is worth less than the rest (worth {:.2}); {:.0} s were asked for, entry {i}", l.start, l.text, len(p), p.worth, o.secs) });
        }
        let mut k = 0;
        picks.retain(|_| {
            k += 1;
            !out[k - 1]
        });
        if n > 1 {
            pause = ((o.secs - sum) / (n - 1) as f64).clamp(PAUSE[0], PAUSE[1]);
        }
        let got = sum + pause * n.saturating_sub(1) as f64;
        if (got - o.secs).abs() > 0.03 * o.secs {
            notes.push(format!("{got:.1} s: {:.1} s were asked for; {}", o.secs, if got < o.secs { "everything that is said and worth keeping is in it" } else { "what has to be in it is longer" }));
        }
    }
    // ------------------------------------------------ laying out
    let f = |t: f64| (t * o.rate.fps()).round() as i64;
    let (mut cuts, mut markers, mut titles): (Vec<Cut>, Vec<Note>, Vec<Words>) = (vec![], vec![], vec![]);
    let mut beds = vec![];
    let mut met: Vec<String> = vec![];
    let mut t = 0.0f64;
    let (mut joints, mut bare): (Vec<(i64, usize)>, Vec<(i64, i64, usize)>) = (vec![], vec![]);
    let n = picks.len();
    for (k, p) in picks.iter().enumerate() {
        let l = &lines[p.line];
        let seen = o.faces.contains(&l.media);
        let at = (l.start - PAD).max(0.0);
        // a recording ends, and whoever speaks in it is seen no longer than that
        let long = sources.iter().find(|s| seen && s.media == l.media).map_or(f64::MAX, |s| s.facts.frames as f64 / s.facts.fps.max(1.0) - 1.0 / o.rate.fps()).max(l.end);
        let d = (l.end + PAD).min(long) - at;
        let pause = pause.min(long - at - d);
        let start = f(t);
        let end = f(t + d);
        // the pause after it shows the same picture: nobody is cut off (up to where the next one begins, to the bit: half a frame is rounded once)
        let next = t + d + pause;
        let hold = if k + 1 < n { f(next) } else { end };
        let others = p.others.iter().map(|i| Other { media: lines[*i].media, name: name_of(lines[*i].media), shot: 0, at: (lines[*i].start - PAD).max(0.0), behind: 0.0, text: format!("another take: \"{}\"", lines[*i].text), secs: lines[*i].end + PAD - (lines[*i].start - PAD).max(0.0) }).collect();
        let text = p.why.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("; ");
        if seen {
            cuts.push(Cut { start, frames: hold - start, track: 1, media: l.media, name: name_of(l.media), at, sound: true, text: l.text.clone(), score: p.worth, why: p.why.clone(), others, ..Default::default() });
            if k > 0 && lines[picks[k - 1].line].media == l.media {
                joints.push((start, p.line));
            }
        } else {
            beds.push(Bed { media: l.media, role: "voice".into(), start, frames: end - start, at, fade_out: 0, others });
            bare.push((start, hold, p.line));
        }
        markers.push(Note { start, name: if l.text.is_empty() { format!("line {}", k + 1) } else { short(&l.text) }, text: if text.is_empty() { "kept".into() } else { text } });
        if o.titles && !l.speaker.is_empty() && !met.contains(&l.speaker) {
            met.push(l.speaker.clone());
            let from = start + f(0.4);
            titles.push(Words { start: from, frames: (hold - from).clamp(f(1.0), f(3.5)), preset: "lower_third".into(), text: l.speaker.clone() });
        }
        t = next;
    }
    let frames = cuts.iter().map(Cut::end).chain(beds.iter().map(|b| b.start + b.frames)).chain(bare.iter().map(|b| b.1)).max().unwrap_or(0);
    // ------------------------------------------------ pictures
    let mut roll = Roll { sources: sources.iter().filter(|s| !o.faces.contains(&s.media)).cloned().collect(), used: vec![], rate: o.rate };
    if !bare.is_empty() && roll.sources.is_empty() {
        notes.push("who speaks is not seen and there is no other footage: those stretches stay black".into());
    }
    // voices without a picture are covered from end to end, with a cut at every line and within long ones
    let mut wants: Vec<(usize, i64, i64, u32, Option<i64>)> = vec![];
    for (a, b, i) in &bare {
        let parts = (((b - a) as f64 / o.rate.fps()) / 3.6).round().max(1.0) as i64;
        wants.extend((0..parts).map(|q| (*i, a + (b - a) * q / parts, a + (b - a) * (q + 1) / parts, 1, None)));
    }
    if o.cover && !roll.sources.is_empty() {
        // from a second before the joint to a second and a half after it; the next one is covered by that as well, or begins there rather than show who speaks for a blink
        let mut till = 0;
        for (at, i) in joints.iter().filter(|j| j.0 > 0) {
            if *at >= till {
                let from = (at - f(1.0)).max(till);
                let from = if from - till < f(0.7) { till } else { from };
                till = (at + f(1.5)).min(frames);
                wants.push((*i, from, till, 2, Some(*at)))
            }
        }
    }
    // a line that something shows chooses before one that nothing shows
    let mut order: Vec<(f32, usize)> = wants.iter().enumerate().map(|(k, w)| (roll.relevance(&lines[w.0]), k)).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut found: Vec<(usize, Cut)> = vec![];
    for (_, k) in order {
        let (i, x, y, track, joint) = wants[k];
        match (roll.cover(&lines[i], x, y, track, o.seed), joint) {
            (Some(mut c), j) => {
                if let Some(at) = j {
                    c.why.insert(0, Reason::new("joint", at as f64, 0.0, "covers the jump between two lines of one recording".into()));
                }
                found.push((k, c))
            }
            (None, Some(at)) => notes.push(format!("no footage is left to cover the jump at frame {at}")),
            (None, None) => notes.push(format!("no footage is left for frames {x} to {y}: they stay black")),
        }
    }
    found.sort_by_key(|f| f.0);
    cuts.extend(found.into_iter().map(|f| f.1));
    if o.cover && !roll.sources.is_empty() {
    } else if !joints.is_empty() {
        notes.push(format!("{} jumps within one recording are not covered: there is no other footage, or it was not asked for", joints.len()));
    }
    for s in &roll.sources {
        for (k, x) in s.facts.shots.iter().enumerate() {
            if let Some(why) = unfit(x, 1.0, false) {
                left.push(Left { media: s.media, name: s.name.clone(), shot: k, why });
            }
        }
    }
    cuts.sort_by_key(|c| (c.track, c.start));
    Ok(Plan { kind: "rough_cut".into(), seed: o.seed, rate: o.rate, size: o.size, frames, cuts, beds, titles, markers, notes, left })
}
fn short(s: &str) -> String {
    let mut t: String = s.chars().take(40).collect();
    if s.chars().count() > 40 {
        t.push('…');
    }
    t
}
/// Other shots that stand beside one, at most.
const ALTERNATES: usize = 2;
/// Footage that shows what is spoken of.
struct Roll {
    sources: Vec<Source>,
    /// (media, shot, from, to)
    used: Vec<(Id, usize, f64, f64)>,
    rate: FrameRate,
}
impl Roll {
    fn hits(&self, l: &Line) -> Vec<find::Hit> {
        let mut q = Query { words: lexicon::words(&l.text), any: true, ..Default::default() };
        // words that nothing shows say nothing about which picture fits
        let unknown = q.unknown(&self.sources);
        q.words.retain(|w| !unknown.contains(w));
        if q.words.is_empty() { vec![] } else { find::search(&self.sources, &q, 60, 0.0) }
    }
    fn relevance(&self, l: &Line) -> f32 {
        self.hits(l).first().map_or(0.0, |h| h.score)
    }
    fn cover(&mut self, l: &Line, from: i64, to: i64, track: u32, seed: u64) -> Option<Cut> {
        let secs = (to - from) as f64 / self.rate.fps();
        if to <= from {
            return None;
        }
        let hits = self.hits(l);
        let mut fit: Vec<(f32, Cut)> = vec![];
        for s in &self.sources {
            for (k, x) in s.facts.shots.iter().enumerate() {
                if x.secs() < secs || unfit(x, secs.min(x.secs()), false).is_some() {
                    continue;
                }
                let hit = hits.iter().find(|h| h.media == s.media && h.shot == k);
                let relevance = hit.map_or(0.0, |h| h.score);
                // around the best moment, inside of the shot
                let mid = hit.map_or((x.start + x.end) / 2.0, |h| h.best);
                let at = if s.facts.still { 0.0 } else { (mid - secs / 2.0).clamp(x.start, x.end - secs) };
                let clash = self.used.iter().filter(|u| u.0 == s.media && u.1 == k && (s.facts.still || u.2 < at + secs && at < u.3)).count();
                if clash > 0 {
                    continue;
                }
                let seen = self.used.iter().filter(|u| u.0 == s.media && u.1 == k).count() as f32;
                // the same view by another camera, and worse: next to it
                let alike = |u: &(Id, usize, f64, f64)| {
                    let other = self.sources.iter().find(|o| o.media == u.0).and_then(|o| o.facts.shots.get(u.1));
                    u.0 != s.media && other.is_some_and(|o| o.likeness(x) >= VIEW)
                };
                let twin = self.used.iter().any(alike);
                let score = relevance * 1.2 + 0.5 * x.keeper - 0.6 * seen - if twin { 0.5 } else { 0.0 } + 0.01 * crate::seed::noise(seed, s.media, k as u64 + from as u64);
                let why = vec![
                    Reason::new("words", relevance as f64, relevance * 1.2, if relevance > 0.2 { format!("shows what is said: {}", hit.map_or("", |h| h.why.as_str())) } else { "nothing shows what is said; a good shot".into() }),
                    Reason::new("quality", x.keeper as f64, 0.5 * x.keeper, format!("keeper {:.2}, {}", x.keeper, x.movement().replace('_', " "))),
                ];
                fit.push((score, Cut { start: from, frames: to - from, track, media: s.media, name: s.name.clone(), shot: k, at, text: l.text.clone(), score, why, ..Default::default() }));
            }
        }
        // (of equals the first)
        fit.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut fit = fit.into_iter();
        let (score, mut c) = fit.next()?;
        // the next best stand beside it, as takes of the same place
        c.others = fit
            .take(ALTERNATES)
            .map(|(s, x)| Other {
                media: x.media,
                name: x.name,
                shot: x.shot,
                at: x.at,
                behind: ((score - s) * 1000.0).round() / 1000.0,
                text: format!("another shot: {}", x.why.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join("; ")),
                secs,
            })
            .collect();
        self.used.push((c.media, c.shot, c.at, c.at + secs));
        Some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::montage::tests::footage;
    fn line(start: f64, secs: f64, text: &str) -> Line {
        Line { media: 1, start, end: start + secs, text: text.into(), speaker: "Anna".into(), confidence: 0.9 }
    }
    fn interview() -> Vec<Line> {
        vec![
            line(1.0, 3.0, "We left before the sun came up that day."),
            line(6.0, 0.6, "Um, so"),
            line(8.0, 4.0, "The mountain was covered with sno"),
            line(14.0, 4.2, "The mountain was covered with snow and ice."),
            line(20.0, 3.0, "I had not eaten anything, which was a mistake."),
            line(25.0, 5.0, "Then the ocean opened in front of us, and nobody spoke."),
            line(32.0, 4.0, "My bag is blue, by the way."),
            line(40.0, 3.5, "That is why I go back every single year."),
        ]
    }
    fn rolls() -> Vec<Source> {
        let mut v = vec![footage(1, 1, 60.0, 0.5, [0.0, 0.0], 0.8)];
        for (i, l) in ["mountain", "ocean", "road", "flower"].iter().enumerate() {
            let mut s = footage(i as u64 + 2, i as u64 + 10, 6.0, 0.5, [0.0, 0.0], 0.7);
            s.facts.shots[0].samples.iter_mut().for_each(|x| x.labels = vec![(l.to_string(), 0.8)]);
            v.push(s);
        }
        v
    }
    fn o(secs: f64) -> Options {
        Options { rate: FrameRate::new(25, 1), secs, brief: "the mountain and the ocean; \"why I go back\"".into(), faces: vec![1], titles: true, cover: true, ..Default::default() }
    }
    #[test]
    fn takes_fillers_wishes_and_length() {
        let p = plan(&interview(), &rolls(), &o(18.0)).unwrap();
        assert!(p.problems().is_empty(), "{:?}", p.problems());
        assert!((p.secs() - 18.0).abs() <= 0.03 * 18.0, "{} {:?}", p.secs(), p.notes);
        let said: Vec<&str> = p.cuts.iter().filter(|c| c.track == 1).map(|c| c.text.as_str()).collect();
        assert!(said.iter().any(|s| s.contains("snow and ice")) && said.iter().any(|s| s.contains("every single year")) && said.iter().any(|s| s.contains("ocean")), "{said:?}");
        assert!(!said.iter().any(|s| s.contains("with sno") && !s.contains("snow")) && !said.iter().any(|s| s.starts_with("Um")), "{said:?}");
        let mountain = p.cuts.iter().find(|c| c.text.contains("snow and")).unwrap();
        assert!(mountain.others.len() == 1 && mountain.others[0].text.contains("another take"));
        // what covers a joint has the next best shots beside it, as long as itself, never itself
        let over: Vec<&Cut> = p.cuts.iter().filter(|c| c.track == 2).collect();
        assert!(over.iter().any(|c| c.others.len() == ALTERNATES), "{over:?}");
        for c in over {
            // (what has been used is none: the last one to choose has what is left)
            assert!((1..=ALTERNATES).contains(&c.others.len()), "{c:?}");
            for x in &c.others {
                assert!((x.secs - c.secs(p.rate)).abs() < 1e-9 && (x.media, x.shot) != (c.media, c.shot) && x.behind >= 0.0 && x.text.starts_with("another shot"), "{x:?}");
            }
            assert!(c.others.windows(2).all(|w| w[0].behind <= w[1].behind && w[0].media != w[1].media), "{c:?}");
        }
        assert!(p.titles.len() == 1 && p.titles[0].text == "Anna" && p.markers.len() == said.len());
        assert!(p.left.iter().any(|l| l.why.contains("says nothing")));
        // the joints are covered with what is spoken of
        let over: Vec<&Cut> = p.cuts.iter().filter(|c| c.track == 2).collect();
        assert_eq!(over.len(), said.len() - 1, "{:?}", p.notes);
        assert!(over.iter().any(|c| c.text.contains("ocean") && c.media == 3), "{over:#?}");
        assert!(over.iter().all(|c| c.why[0].text.contains("jump")));
    }
    #[test]
    fn a_voice_without_a_picture_is_covered() {
        let p = plan(&interview(), &rolls()[1..], &Options { faces: vec![], secs: 0.0, ..o(0.0) }).unwrap();
        assert!(p.beds.len() == 6 && p.beds.iter().all(|b| b.role == "voice"));
        let seen = p.visible();
        assert_eq!(seen.first().unwrap().0, 0);
        let ocean = p.beds.iter().position(|b| (b.at - 24.92).abs() < 0.01).unwrap();
        let b = &p.beds[ocean];
        assert!(p.cuts.iter().any(|c| c.start >= b.start && c.start < b.start + b.frames && c.media == 3), "{:#?}", p.cuts);
    }
    /// However long what is said is, pictures follow each other: none lies over another on its track, and where somebody is heard something is seen.
    #[test]
    fn nothing_lies_over_anything() {
        let mut x = 7u64;
        let mut some = |n: u64| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 33) % n };
        let said = |v: &[(f64, f64)]| v.iter().enumerate().map(|(i, (a, b))| Line { text: format!("{} line {i}", ["mountain", "ocean", "road"][i % 3].repeat(i % 5 + 1)), ..line(*a, b - a, "") }).collect::<Vec<_>>();
        // (the fifth of these begins at half a frame)
        let mut all = vec![said(&[(0.5, 3.46), (4.86, 10.21), (11.61, 14.62), (16.02, 20.36), (21.76, 25.84)])];
        for _ in 0..200 {
            let mut t = 0.0;
            all.push(said(&(0..2 + some(12)).map(|_| { let a = t + some(150) as f64 / 100.0; t = a + 0.3 + some(400) as f64 / 100.0; (a, t) }).collect::<Vec<_>>()))
        }
        // (everybody in a recording of their own, which is at its end when they are)
        let alone = said(&[(0.05, 1.95), (2.0, 2.0), (0.0, 1.5)]).into_iter().enumerate().map(|(i, l)| Line { media: 2 + i as u64, start: 0.4, end: 5.95, ..l }).collect::<Vec<_>>();
        let p = plan(&alone, &rolls(), &Options { faces: vec![2, 3, 4], cover: false, ..o(0.0) }).unwrap();
        assert!(p.cuts.len() == 3 && p.cuts.iter().all(|c| c.at + c.secs(p.rate) <= 6.0 && c.at + c.secs(p.rate) >= 5.95), "{:?}", p.cuts);
        for (i, l) in all.iter().enumerate() {
            for rate in [FrameRate::new(25, 1), FrameRate::new(24000, 1001), FrameRate::new(60, 1)] {
                for faces in [vec![], vec![1]] {
                    let p = plan(l, &rolls(), &Options { rate, faces, ..o(0.0) }).unwrap();
                    assert!(p.problems().is_empty(), "{i} at {rate:?}: {:?}\n{l:?}", p.problems());
                    assert!(p.cuts.iter().filter(|c| c.track == 2).collect::<Vec<_>>().windows(2).all(|w| w[0].end() <= w[1].start))
                }
            }
        }
    }
    #[test]
    fn alike_is_by_letters() {
        assert!(likeness("The mountain was covered", "the Mountain, was covered.") > 0.99);
        assert!(likeness("日出之前，山谷里一片寂静。", "日出之前山谷里一片安静") > 0.7);
        assert!(likeness("one thing", "something else entirely") < 0.5);
    }
}
