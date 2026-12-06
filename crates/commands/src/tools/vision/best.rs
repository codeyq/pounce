//! Which take of a line to use (ai-best-take): how it is said, whether it is sharp, where they look, how it sounds, each with what was found. A place in the list has its
//! reasons in words, and what could not be judged is said; nothing is chosen for anybody.
use super::*;
use pn_audio::Assets;
use pn_model::{Transcript, Word};
use pn_speech::{filler, takes, text};
use pn_vision::frames::{Order, Want, read};
use pn_vision::{apple, faces, quality};
use std::ops::Range;

/// How much each counts, as a power: what is bad is not made good by the others. A line that was flubbed comes behind one that was not, also where that is seen or heard
/// less well (which can be mended).
const PARTS: [(&str, f64); 4] = [("delivery", 1.0), ("focus", 0.14), ("eye_line", 0.1), ("sound", 0.14)];
/// Takes that are looked at, of all lines.
const MOST: usize = 400;
/// Radians that eyes may go from where they look most of the time.
const AWAY: f32 = 0.22;

/// Something that counts for a take, or against it: a word for programs, a sentence for people, and what is told in it (a number, what was said).
struct Why {
    what: &'static str,
    text: String,
    of: String,
}
impl Why {
    fn new(what: &'static str, text: impl Into<String>) -> Why {
        Why { what, text: text.into(), of: String::new() }
    }
}
#[derive(Default)]
struct Take {
    media: Id,
    from: Time,
    to: Time,
    said: String,
    /// 0 to 1, in the order of `PARTS`; None: not judged.
    parts: [Option<f64>; 4],
    why: Vec<Why>,
    blind: Vec<Why>,
    gaze: Vec<[f32; 2]>,
    sharp: Vec<f32>,
    noise: Option<f64>,
}
impl Take {
    /// What could not be judged is neither good nor bad.
    fn score(&self) -> f64 {
        PARTS.iter().zip(&self.parts).map(|(p, v)| p.1 * v.unwrap_or(0.8).max(0.02).ln()).sum::<f64>().exp()
    }
    fn say(&mut self, what: &'static str, of: impl ToString, text: impl Into<String>) {
        self.why.push(Why { of: of.to_string(), ..Why::new(what, text) })
    }
}
fn ramp(x: f64, a: f64, b: f64) -> f64 {
    ((x - a) / (b - a)).clamp(0.0, 1.0)
}
fn percent(x: f64) -> i64 {
    (x * 100.0).round() as i64
}
/// What of a reading is not the line: what was begun again, fillers, words that differ, a stop in the middle, an end that is missing.
fn delivery(k: &mut Take, line: &str, (m, t): (&MediaItem, &Transcript), words: Range<usize>, free: usize, tongues: &filler::Tongues) {
    // what is said in the same breath before it belongs to it: a beginning that was given up, "um"
    let mut from = words.start;
    while from > free && words.start - from < 12 && t.words[from].start - t.words[from - 1].end < takes::BREATH && !t.words[from - 1].text.ends_with(['.', '?', '!', '。', '？', '！']) {
        from -= 1
    }
    let said = takes::said(m, t, from..words.end);
    let found = filler::find(&said, tongues, false, true, &[]);
    let out = |i: usize| found.iter().any(|f| f.from <= i && i < f.to);
    let of = |r: Range<usize>| pn_model::transcript::join(t.words[r].iter().map(|w| w.text.as_str()));
    let fillers: Vec<String> = found.iter().filter(|f| f.why == filler::Why::Filler).map(|f| of(from + f.from..from + f.to)).collect();
    let mut again: Vec<String> = found.iter().filter(|f| f.why == filler::Why::Repeat).map(|f| of(from + f.from..from + f.to)).collect();
    // a beginning that was given up: words before the line that are words of it
    let want = text::units(line);
    let before: Vec<&Word> = (from..words.start).filter(|i| !out(i - from)).map(|i| &t.words[i]).collect();
    let mine = before.iter().filter(|w| text::units(&w.text).iter().all(|u| want.contains(u))).count();
    if mine > 0 && mine * 2 >= before.len() {
        again.push(pn_model::transcript::join(before.iter().map(|w| w.text.as_str())))
    }
    let clean: Vec<String> = words.clone().filter(|i| !out(i - from)).flat_map(|i| text::units(&t.words[i].text)).collect();
    let differ = text::distance(&want, &clean);
    let cut = want.len() >= 3 && !clean.iter().rev().take(3).any(|u| Some(u) == want.last()) && clean.len() < want.len();
    let pause = t.words[words.clone()].windows(2).map(|w| w[1].start - w[0].end).max().unwrap_or_default();
    let mut s = if differ > 0 { 0.82 - 0.8 * (differ as f64 / want.len().max(1) as f64).min(0.8) } else { 1.0 };
    if differ > 0 && !cut {
        k.say("words", differ, format!("{differ} of {} words differ: '{}'", want.len(), of(words.clone())))
    }
    if cut {
        s *= 0.6;
        k.say("unfinished", "", format!("stops before the end: '{}'", of(words.clone())))
    }
    if !again.is_empty() {
        s *= 0.7 * 0.85f64.powi(again.len() as i32 - 1);
        k.say("again", again.join(", "), format!("begins again: '{}'", again.join("', '")))
    }
    if !fillers.is_empty() {
        s *= 0.78 * 0.92f64.powi(fillers.len() as i32 - 1);
        k.say("filler", fillers.join(", "), format!("says '{}'", fillers.join("', '")))
    }
    if pause >= Time::SECOND * 6 / 10 {
        s *= 1.0 - 0.3 * ramp(pause.secs(), 0.5, 2.5);
        k.say("pause", format!("{:.1}", pause.secs()), format!("stops for {:.1} s in the middle", pause.secs()))
    }
    if k.why.is_empty() {
        k.say("as_written", "", "says it as the line is")
    }
    k.parts[0] = Some(s.clamp(0.02, 1.0));
    (k.from, k.to) = (t.words[from].start, t.words[words.end - 1].end);
    k.said = of(from..words.end);
}
/// Sharpness of the one who speaks, and where they look, in some pictures of it.
fn look(k: &mut Take, f: &Footage, ctl: &Ctl) -> Result<()> {
    let (a, b) = f.frames(k.from, k.to);
    let step = ((b - a + 1) as f64 / 24.0).max(f.fps() / 4.0).round().max(1.0) as u32;
    let want = Want { luma: Some((1280, 1)), ..Want::picture(1280, f.view()) };
    let mut eyes = vec![];
    read(&f.src, Order::new(a, b).every(step), &want, ctl, |v| {
        let (p, g) = (v.picture.context("no picture")?, v.luma.context("no luma picture")?);
        let found = apple::faces(&p, true, false)?;
        let main = found.iter().filter(|f| f.bounds.h > 0.04).max_by(|a, b| a.bounds.h.total_cmp(&b.bounds.h));
        let s = quality::sharpness(&g.levels[0], main.map(|f| f.bounds.scaled(1.1)).as_ref());
        if s.evidence > 0.0 {
            k.sharp.push(s.score)
        }
        if let Some(x) = main {
            k.gaze.extend(faces::gaze(&p, x));
            eyes.extend(faces::eye_openness(&p, x));
        }
        Ok(true)
    })?;
    let shut = eyes.iter().filter(|e| **e < 0.3).count() as f64 / eyes.len().max(1) as f64;
    if eyes.len() >= 3 && shut > 0.4 {
        k.say("eyes", percent(shut), format!("eyes closed for {} % of it", percent(shut)))
    }
    Ok(())
}
/// The level of what is said against that of what lies between the words, and whether it was recorded too loud.
fn listen(k: &mut Take, app: &App, m: &MediaItem, stream: u32, t: &Transcript) -> Result<()> {
    const HZ: i64 = 48_000;
    let Some(x) = app.engine.sound.assets.get(m, stream, HZ as u32).filter(|_| !m.offline) else {
        k.blind.push(Why::new("sound", "its sound cannot be read"));
        return Ok(());
    };
    let (a, b) = ((k.from - Time::SECOND / 2).max(Time::ZERO).to_scale(HZ), (k.to + Time::SECOND / 2).to_scale(HZ).min(x.frames()));
    let v = pn_audio::analysis::read_mono(&*x, a, (b - a).max(0) as usize)?;
    let hop = HZ as usize / 50;
    let (mut loud, mut quiet) = (vec![], vec![]);
    for (i, h) in v.chunks_exact(hop).enumerate() {
        let at = Time::from_scale(a + (i * hop + hop / 2) as i64, HZ);
        let e = h.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / hop as f64;
        let w = t.words.partition_point(|w| w.end <= at);
        let near = t.words.get(w).is_some_and(|w| w.start <= at);
        let apart = t.words.get(w).is_none_or(|w| w.start - at > Time::SECOND / 25) && (w == 0 || at - t.words[w - 1].end > Time::SECOND / 25);
        if near {
            loud.push(e)
        } else if apart {
            quiet.push(e)
        }
    }
    if loud.is_empty() || quiet.len() < 5 {
        k.blind.push(Why::new("sound", "no pause beside it to hear the room in"));
        return Ok(());
    }
    quiet.sort_by(f64::total_cmp);
    loud.sort_by(f64::total_cmp);
    let db = |e: f64| 10.0 * (e + 1e-12).log10();
    let over = db(loud[loud.len() * 3 / 4]) - db(quiet[quiet.len() / 2]);
    // (three samples in a row at the end of the scale)
    let clipped = v.windows(3).filter(|w| w.iter().all(|x| x.abs() >= 0.995)).count() as f64 / v.len().max(1) as f64;
    k.noise = Some(over);
    k.parts[3] = Some((0.15 + 0.85 * ramp(over, 6.0, 30.0)) * (1.0 - 0.7 * ramp(clipped, 0.0, 0.002)));
    if clipped > 1e-5 {
        k.say("clipped", "", "recorded too loud: it is cut off")
    }
    if over < 18.0 {
        k.say("noise", format!("{over:.0}"), format!("the room is only {over:.0} dB below the voice"))
    }
    Ok(())
}
fn median(v: &mut [f32]) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}
/// What is seen is judged against the other takes of the line: a wide shot is less sharp than a close one and no worse, and who they talk to stands where most of them look.
fn compare(v: &mut [Take]) {
    let best = v.iter_mut().filter(|k| !k.sharp.is_empty()).map(|k| median(&mut k.sharp)).fold(0.0, f32::max);
    let all: Vec<[f32; 2]> = v.iter().flat_map(|k| k.gaze.iter().copied()).collect();
    let to = [0, 1].map(|i| median(&mut all.iter().map(|g| g[i]).collect::<Vec<_>>()));
    for k in v {
        if k.sharp.is_empty() {
            if !k.blind.iter().any(|b| b.what == "picture") {
                k.blind.push(Why::new("focus", "nothing in its picture says how sharp it is"))
            }
        } else {
            let s = median(&mut k.sharp);
            let of = (s / best.max(0.05)) as f64;
            k.parts[1] = Some((0.5 * ramp(s as f64, 0.1, 0.5) + 0.5 * of).clamp(0.02, 1.0) * of.clamp(0.05, 1.0).sqrt());
            if of < 0.7 {
                k.say("soft", percent(of), format!("less sharp than the sharpest take: {} % of it", percent(of)))
            }
        }
        if k.gaze.len() < 3 {
            if !k.blind.iter().any(|b| b.what == "picture") {
                k.blind.push(Why::new("eye_line", "no eyes are seen well enough"))
            }
        } else {
            let away = k.gaze.iter().filter(|g| (g[0] - to[0]).hypot(g[1] - to[1]) > AWAY).count() as f64 / k.gaze.len() as f64;
            k.parts[2] = Some(1.0 - 0.9 * ramp(away, 0.1, 0.8));
            if away > 0.2 {
                k.say("away", percent(away), format!("looks elsewhere for {} % of it", percent(away)))
            }
        }
    }
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let chosen: Vec<Id> = a.ids("ids", "media")?;
    crate::there::media(&p, &chosen)?;
    let all: Vec<(Arc<MediaItem>, Arc<Transcript>)> = pn_speech::timeline::transcripts(&p)
        .filter(|(m, _)| chosen.is_empty() || chosen.contains(&m.id))
        .map(|(m, t)| {
            let own = match m.limit {
                Some([x, y]) => Arc::new(Transcript { words: t.words.iter().filter(|w| w.start >= x && w.end <= y).cloned().collect(), ..Transcript::clone(t) }),
                None => t.clone(),
            };
            (m.clone(), own)
        })
        .collect();
    let deaf: Vec<String> = chosen.iter().filter(|i| !all.iter().any(|x| x.0.id == **i)).map(|i| format!("{} {}", mid(*i), p.media.get(i).map_or("", |m| m.name.as_str()))).collect();
    ensure!(!all.is_empty(), "takes are compared by what is said in them, and there are no transcripts; make them with transcribe(op=create)");
    (c.progress)(0.02, "what is said again");
    let stop = || (c.cancelled)();
    let mut lines = a.strings("lines");
    lines.retain(|l| !l.trim().is_empty());
    let given = !lines.is_empty();
    let mut own = vec![];
    if !given {
        own = takes::repeated(&all, &stop)?;
        lines = own.iter().map(|l| l.text.clone()).collect()
    }
    ensure!(!lines.is_empty(), "nothing is said twice in {} recordings: lines names what to look for", all.len());
    let mut found = takes::reads(&lines, &all, &stop)?;
    // (so little of it may have been said that it is not found by its letters)
    for (i, l) in own.into_iter().enumerate() {
        for (take, words) in l.said {
            if !found.iter().flatten().any(|r| r.take == take && r.words.start < words.end && words.start < r.words.end) {
                found[i].push(takes::Read { take, words, score: 0.0 })
            }
        }
    }
    let n: usize = found.iter().map(Vec::len).sum();
    ensure!(n <= MOST, "{n} readings are more than are compared at once ({MOST}): ids or lines say which");
    let tongues = filler::tongues(&p);
    let mut done = 0;
    let mut opened: std::collections::HashMap<Id, Option<Footage>> = Default::default();
    let mut out = vec![];
    for (i, (line, reads)) in lines.iter().zip(&found).enumerate() {
        let mut v = vec![];
        for r in reads {
            let (m, t) = &all[r.take];
            let mut k = Take { media: m.id, ..Default::default() };
            // (what another line has said is not its beginning)
            let free = found.iter().flatten().filter(|o| o.take == r.take && o.words.end <= r.words.start).map(|o| o.words.end).max().unwrap_or(0);
            delivery(&mut k, line, (m, t), r.words.clone(), free, &tongues);
            let part = Part { c, what: format!("take {} of {n}", done + 1), from: 0.05 + 0.95 * done as f64 / n as f64, to: 0.05 + 0.95 * (done + 1) as f64 / n as f64 };
            let f = opened.entry(m.id).or_insert_with(|| Footage::open(m, 0).ok());
            match f {
                Some(f) => part.run(|ctl| look(&mut k, f, ctl))?,
                None => k.blind.push(Why::new("picture", if m.info.has_video() { "its picture cannot be read: focus and eye line are not judged" } else { "it has no picture: focus and eye line are not judged" })),
            }
            listen(&mut k, app, m, t.stream, t)?;
            done += 1;
            v.push(k);
        }
        compare(&mut v);
        v.sort_by(|a, b| b.score().total_cmp(&a.score()).then((a.media, a.from).cmp(&(b.media, b.from))));
        let told = |(n, k): (usize, &Take)| {
            let list = |w: &[Why]| w.iter().map(|w| if w.of.is_empty() { json!({"what": w.what, "text": w.text}) } else { json!({"what": w.what, "text": w.text, "of": w.of}) }).collect::<Vec<_>>();
            let parts: serde_json::Map<String, Value> = PARTS.iter().zip(&k.parts).filter_map(|(p, v)| Some((p.0.to_string(), json!(round((*v)?, 2))))).collect();
            let mut o = json!({"place": n + 1, "media": mid(k.media), "name": p.media.get(&k.media).map_or("", |m| m.name.as_str()), "from": round(k.from.secs(), 3), "to": round(k.to.secs(), 3), "score": round(k.score(), 3), "said": k.said, "why": list(&k.why), "parts": parts});
            if !k.blind.is_empty() {
                o["not_judged"] = json!(list(&k.blind))
            }
            o
        };
        if given || v.len() > 1 {
            out.push(json!({"line": line, "n": i + 1, "takes": v.iter().enumerate().map(told).collect::<Vec<_>>()}))
        }
    }
    let mut o = json!({"lines": out, "note": "a suggestion: look and listen before relying on it; place: source {media, in: from, out: to} lays one"});
    if !deaf.is_empty() {
        o["without_transcript"] = json!(deaf)
    }
    Ok(o.into())
}
