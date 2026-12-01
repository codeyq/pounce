//! Key moments of long footage: where sound, picture and words stand out from the rest, cut out with room around them.
use crate::facts::Facts;
use crate::plan::*;
use crate::rough::Line;
use pn_base::*;


/// Loudness of a recording and where somebody speaks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    /// Seconds between two values.
    pub step: f64,
    /// dB.
    pub level: Vec<f32>,
    /// Seconds.
    pub speech: Vec<(f64, f64)>,
}
#[derive(Clone, Debug, Default)]
pub struct Long {
    pub media: Id,
    pub name: String,
    pub secs: f64,
    pub facts: Facts,
    pub sound: Option<Sound>,
    pub lines: Vec<Line>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub rate: FrameRate,
    pub size: [u32; 2],
    /// Wanted length.
    pub secs: f64,
    pub shortest: f64,
    pub longest: f64,
    /// Words that make a line a highlight.
    pub words: Vec<String>,
    /// Test charts, documents and screens as well.
    pub flawed: bool,
    /// Moments of other recordings that show the same picture as well.
    pub repeat: bool,
}
impl Default for Options {
    fn default() -> Self {
        Options { rate: FrameRate::default(), size: [1920, 1080], secs: 60.0, shortest: 2.5, longest: 12.0, words: vec![], flawed: false, repeat: false }
    }
}
const STEP: f64 = 0.25;

/// How far every value is from what is usual, in units of how much values differ anyway.
fn stands_out(v: &[f32]) -> Vec<f32> {
    if v.is_empty() {
        return vec![];
    }
    let med = |mut x: Vec<f32>| {
        let k = x.len() / 2;
        *x.select_nth_unstable_by(k, f32::total_cmp).1
    };
    let m = med(v.to_vec());
    let d = med(v.iter().map(|x| (x - m).abs()).collect()) * 1.4826;
    let spread = {
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
    };
    let d = d.max(0.25 * spread).max(1e-4);
    v.iter().map(|x| ((x - m) / d).clamp(-2.0, 5.0)).collect()
}
struct Curve {
    what: &'static str,
    weight: f32,
    v: Vec<f32>,
}
fn curves(l: &Long, o: &Options) -> Vec<Curve> {
    let n = (l.secs / STEP).ceil().max(1.0) as usize;
    let at = |i: usize| (i as f64 + 0.5) * STEP;
    let mut out = vec![];
    if let Some(s) = &l.sound {
        let level: Vec<f32> = (0..n)
            .map(|i| {
                let (a, b) = ((i as f64 * STEP / s.step) as usize, (((i + 1) as f64 * STEP / s.step) as usize).max((i as f64 * STEP / s.step) as usize + 1));
                let part = s.level.get(a..b.min(s.level.len())).unwrap_or(&[]);
                if part.is_empty() { -80.0 } else { part.iter().copied().fold(-80.0, f32::max).max(-80.0) }
            })
            .collect();
        out.push(Curve { what: "loud", weight: 0.40, v: stands_out(&level) });
    }
    let samples: Vec<&crate::facts::Sample> = l.facts.shots.iter().flat_map(|s| &s.samples).collect();
    if samples.len() > 3 {
        let mut k = 0;
        let mut pick = |f: &dyn Fn(&crate::facts::Sample) -> f32| -> Vec<f32> {
            k = 0;
            (0..n)
                .map(|i| {
                    while k + 1 < samples.len() && (samples[k + 1].t - at(i)).abs() <= (samples[k].t - at(i)).abs() {
                        k += 1
                    }
                    f(samples[k])
                })
                .collect()
        };
        out.push(Curve { what: "motion", weight: 0.30, v: stands_out(&pick(&|s| s.change)) });
        let faces = pick(&|s| (s.faces as f32).min(4.0) * 0.5 + s.face * 2.0);
        if faces.iter().any(|f| *f > 0.0) {
            out.push(Curve { what: "faces", weight: 0.12, v: stands_out(&faces) });
        }
        out.push(Curve { what: "taste", weight: 0.12, v: stands_out(&pick(&|s| s.taste.unwrap_or(0.0) + s.good)) });
        // a picture that has not been seen before
        let news: Vec<f32> = samples.iter().enumerate().map(|(i, s)| if i == 0 { 0.0 } else { 1.0 - samples[i.saturating_sub(6)..i].iter().map(|p| p.print.likeness(&s.print)).fold(0.0, f32::max) }).collect();
        let mut k = 0;
        let v: Vec<f32> = (0..n)
            .map(|i| {
                while k + 1 < samples.len() && (samples[k + 1].t - at(i)).abs() <= (samples[k].t - at(i)).abs() {
                    k += 1
                }
                news[k]
            })
            .collect();
        out.push(Curve { what: "new", weight: 0.18, v: stands_out(&v) });
    }
    if !l.lines.is_empty() && !o.words.is_empty() {
        let v = (0..n)
            .map(|i| {
                let t = at(i);
                let hit = l.lines.iter().filter(|x| t >= x.start && t <= x.end).any(|x| o.words.iter().any(|w| x.text.to_lowercase().contains(&w.to_lowercase())));
                if hit { 5.0 } else { 0.0 }
            })
            .collect();
        out.push(Curve { what: "words", weight: 0.45, v });
    }
    out
}
/// The sum of all curves, calmed over a second.
fn interest(c: &[Curve]) -> Vec<f32> {
    let n = c.first().map_or(0, |c| c.v.len());
    let raw: Vec<f32> = (0..n).map(|i| c.iter().map(|x| x.weight * x.v[i].max(-0.5)).sum()).collect();
    (0..n)
        .map(|i| {
            let (mut s, mut w) = (0.0, 0.0);
            for d in -4i64..=4 {
                if let Some(x) = usize::try_from(i as i64 + d).ok().and_then(|j| raw.get(j)) {
                    let g = (-(d as f32 / 2.2).powi(2)).exp();
                    s += g * x;
                    w += g;
                }
            }
            s / w
        })
        .collect()
}
#[derive(Clone, Debug)]
struct Moment {
    long: usize,
    from: f64,
    to: f64,
    peak: f64,
    score: f32,
}
pub fn plan(longs: &[Long], o: &Options) -> Result<Plan> {
    ensure!(o.rate.num > 0, "the rate of the timeline is missing");
    ensure!(o.secs >= 1.0, "a film needs a length");
    ensure!(o.shortest > 0.0 && o.longest >= o.shortest, "the longest moment is shorter than the shortest");
    let curves: Vec<Vec<Curve>> = longs.iter().map(|l| curves(l, o)).collect();
    let inter: Vec<Vec<f32>> = curves.iter().map(|c| interest(c)).collect();
    ensure!(inter.iter().any(|v| !v.is_empty()), "neither sound nor picture could be measured");
    let mut notes = vec![];
    let mut free: Vec<Vec<bool>> = inter.iter().map(|v| vec![true; v.len()]).collect();
    if !o.flawed {
        for (l, f) in longs.iter().zip(&mut free) {
            let out: Vec<_> = l.facts.shots.iter().filter(|s| s.utility).collect();
            for s in &out {
                let (a, b) = ((s.start / STEP) as usize, ((s.end / STEP).ceil() as usize).min(f.len()));
                f[a.min(b)..b].fill(false);
            }
            if !out.is_empty() {
                notes.push(format!("media:{} {}: {:.1} s left out, a picture of something useful (test chart, document, screen), not of a place or a person (flawed=true uses it)", l.media, l.name, out.iter().map(|s| s.end - s.start).sum::<f64>()));
            }
        }
    }
    let seen_at = |k: usize, t: f64| longs[k].facts.shots.iter().flat_map(|s| &s.samples).min_by(|x, y| (x.t - t).abs().total_cmp(&(y.t - t).abs()));
    let mut found: Vec<Moment> = vec![];
    let mut total = 0.0;
    while total < o.secs {
        let best = (0..longs.len()).flat_map(|k| (0..inter[k].len()).map(move |i| (k, i))).filter(|(k, i)| free[*k][*i]).max_by(|a, b| inter[a.0][a.1].total_cmp(&inter[b.0][b.1]).then(b.cmp(a)));
        let Some((k, i)) = best else { break };
        let peak = inter[k][i];
        if peak < 0.35 && !found.is_empty() {
            notes.push(format!("{total:.1} s: nothing else stands out; {:.1} s were asked for", o.secs));
            break;
        }
        let m = cut_out(&longs[k], &inter[k], k, i, o);
        // a moment is spent with what surrounds it
        let (a, b) = (((m.from - 1.0) / STEP).max(0.0) as usize, (((m.to + 1.0) / STEP).ceil() as usize).min(free[k].len()));
        free[k][a..b].fill(false);
        free[k][i] = false;
        if found.iter().any(|x| x.long == k && x.from < m.to + 0.5 && m.from < x.to + 0.5) || m.to - m.from < o.shortest * 0.5 {
            continue;
        }
        // a match is one view all along; what another recording already showed is not shown again
        if !o.repeat {
            let twin = found.iter().find(|x| x.long != k && seen_at(k, m.peak).zip(seen_at(x.long, x.peak)).is_some_and(|(p, q)| p.print.likeness(&q.print) >= crate::montage::VIEW));
            if let Some(x) = twin {
                let n = format!("media:{} {} shows what media:{} shows; left out (repeat=true uses it)", longs[k].media, longs[k].name, longs[x.long].media);
                if !notes.contains(&n) {
                    notes.push(n);
                }
                continue;
            }
        }
        total += m.to - m.from;
        found.push(m);
    }
    ensure!(!found.is_empty(), "nothing stands out, or all of it is charts, documents and screens (flawed=true uses them)");
    found.sort_by(|a, b| a.long.cmp(&b.long).then(a.from.total_cmp(&b.from)));
    fit(&mut found, longs, o);
    // ------------------------------------------------ laying out
    let fps = o.rate.fps();
    let (mut cuts, mut markers, mut at) = (vec![], vec![], 0i64);
    let want = (o.secs * fps).round() as i64;
    let sum: f64 = found.iter().map(|m| m.to - m.from).sum();
    for (n, m) in found.iter().enumerate() {
        let l = &longs[m.long];
        let mut frames = ((m.to - m.from) * fps).round().max(1.0) as i64;
        // rounding is made up for in the last one
        if n + 1 == found.len() && (sum - o.secs).abs() < 0.02 * o.secs {
            frames = (want - at).clamp(1, frames + 3)
        }
        let i = ((m.peak / STEP) as usize).min(inter[m.long].len() - 1);
        let mut why: Vec<Reason> = curves[m.long]
            .iter()
            .filter(|c| c.v[i.saturating_sub(2)..(i + 3).min(c.v.len())].iter().copied().fold(f32::MIN, f32::max) > 1.0)
            .map(|c| {
                let v = c.v[i.saturating_sub(2)..(i + 3).min(c.v.len())].iter().copied().fold(f32::MIN, f32::max);
                let t = match c.what {
                    "loud" => format!("louder than usual by {v:.1} times the usual spread"),
                    "motion" => format!("more movement than usual ({v:.1})"),
                    "faces" => format!("faces ({v:.1})"),
                    "taste" => format!("a better picture than usual ({v:.1})"),
                    "new" => format!("something new is seen ({v:.1})"),
                    _ => {
                        // the sentence that is said there
                        let has = |x: &&Line| o.words.iter().any(|w| x.text.to_lowercase().contains(&w.to_lowercase())) && x.start - 1.0 <= m.peak && m.peak <= x.end + 1.0;
                        match longs[m.long].lines.iter().find(has) {
                            Some(l) => format!("says one of the words: \u{201c}{}\u{201d}", l.text),
                            None => "says one of the words".to_string(),
                        }
                    }
                };
                Reason::new(c.what, v as f64, c.weight * v, t)
            })
            .collect();
        why.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        why.push(Reason::new("peak", m.peak, m.score, format!("peaks at {:.2} s of the source with {:.2}", m.peak, m.score)));
        markers.push(Note { start: at, name: format!("{} {}", l.name, clock(m.peak)), text: why.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("; ") });
        cuts.push(Cut { start: at, frames, track: 1, media: l.media, name: l.name.clone(), shot: l.facts.shots.iter().position(|s| m.peak < s.end).unwrap_or(0), at: (m.from * 1000.0).round() / 1000.0, sound: l.sound.is_some(), score: m.score, why, ..Default::default() });
        at += frames;
    }
    Ok(Plan { kind: "highlights".into(), rate: o.rate, size: o.size, frames: at, cuts, markers, notes, ..Default::default() })
}
fn clock(s: f64) -> String {
    format!("{}:{:04.1}", (s / 60.0) as i64, s % 60.0)
}
/// The stretch around a peak: as long as it stays interesting, begun and ended where nobody speaks and nothing is cut.
fn cut_out(l: &Long, v: &[f32], long: usize, i: usize, o: &Options) -> Moment {
    let peak = v[i];
    let floor = (0.35 * peak).max(0.1);
    let (mut a, mut b) = (i, i);
    while a > 0 && v[a - 1] > floor && (i - a) as f64 * STEP < o.longest * 0.6 {
        a -= 1
    }
    while b + 1 < v.len() && v[b + 1] > floor && (b - i) as f64 * STEP < o.longest * 0.5 {
        b += 1
    }
    let (mut from, mut to) = (a as f64 * STEP - 0.75, (b + 1) as f64 * STEP + 0.5);
    let short = o.shortest - (to - from);
    if short > 0.0 {
        // more of what led to it than of what followed
        from -= short * 0.6;
        to += short * 0.4;
    }
    if let Some(s) = &l.sound {
        // whole sentences
        if let Some(x) = s.speech.iter().find(|x| x.0 < from && x.1 > from && from - x.0 < 2.5) {
            from = x.0 - 0.15
        }
        if let Some(x) = s.speech.iter().find(|x| x.0 < to && x.1 > to && x.1 - to < 2.5) {
            to = x.1 + 0.2
        }
    }
    // no flash of the shot before or after
    for s in &l.facts.shots {
        if s.start > from && s.start < from + 0.6 {
            from = s.start
        }
        if s.end < to && s.end > to - 0.6 {
            to = s.end
        }
    }
    let (from, to) = (from.max(0.0), to.min(l.secs));
    let at = (i as f64 + 0.5) * STEP;
    let (from, to) = if to - from > o.longest {
        let f = (at - 0.6 * o.longest).max(from);
        (f, (f + o.longest).min(to))
    } else {
        (from, to)
    };
    Moment { long, from, to, peak: at.clamp(from, to), score: peak }
}
/// Brings the sum to the wanted length by moving the ends, the least important moments first.
fn fit(v: &mut Vec<Moment>, longs: &[Long], o: &Options) {
    let sum = |v: &[Moment]| v.iter().map(|m| m.to - m.from).sum::<f64>();
    let mut order: Vec<usize> = (0..v.len()).collect();
    order.sort_by(|a, b| v[*a].score.total_cmp(&v[*b].score).then(a.cmp(b)));
    let mut over = sum(v) - o.secs;
    if over > 0.0 {
        for i in &order {
            let cut = over.min((v[*i].to - v[*i].from - o.shortest).max(0.0));
            // the tail first, the peak stays inside
            let tail = cut.min((v[*i].to - v[*i].peak - 0.8).max(0.0));
            v[*i].to -= tail;
            let head = (cut - tail).min((v[*i].peak - v[*i].from - 0.8).max(0.0));
            v[*i].from += head;
            over -= tail + head;
            if over <= 1e-6 {
                break;
            }
        }
        if over > 0.02 * o.secs {
            // still too long: the least important goes, the rest is extended again
            if let Some(i) = order.first().filter(|_| v.len() > 1 && over > 0.5 * o.shortest) {
                v.remove(*i);
                return fit(v, longs, o);
            }
        }
    } else {
        let mut need = -over;
        for i in order.iter().rev().chain(order.iter().rev()) {
            let l = &longs[v[*i].long];
            let next = v.iter().filter(|m| m.long == v[*i].long && m.from > v[*i].from).map(|m| m.from).fold(l.secs, f64::min);
            let prev = v.iter().filter(|m| m.long == v[*i].long && m.to <= v[*i].from + 1e-9).map(|m| m.to).fold(0.0, f64::max);
            let room = (o.longest - (v[*i].to - v[*i].from)).max(0.0).min(need);
            let tail = room.min((next - 0.2 - v[*i].to).max(0.0)).min(2.5);
            v[*i].to += tail;
            let head = (room - tail).min((v[*i].from - prev - 0.2).max(0.0)).min(2.5);
            v[*i].from -= head;
            need -= tail + head;
            if need <= 1e-6 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::{Print, Sample, Shot};
    use crate::seed::Seed;
    /// Ten minutes of a match: crowd noise, the same picture, and planted moments of loud cheering with fast movement.
    fn game(seed: u64, planted: &[f64]) -> Long {
        let secs = 600.0;
        let mut r = Seed::new(seed);
        let mut u = move || (r.next() >> 40) as f32 / (1u64 << 24) as f32;
        let near = |t: f64| planted.iter().any(|p| t > p - 0.5 && t < p + 2.5);
        let level = (0..(secs * 10.0) as usize).map(|i| -32.0 + 3.0 * u() + if near(i as f64 / 10.0) { 13.0 } else { 0.0 }).collect();
        let print: Vec<f32> = (0..64).map(|i| (i as f32 * 0.7).sin()).collect();
        let samples = (0..1200)
            .map(|i| {
                let t = i as f64 * 0.5 + 0.25;
                Sample { t, frame: (t * 25.0) as i64, good: 0.6 + 0.05 * u(), taste: Some(0.1 * u()), change: 0.05 + 0.02 * u() + if near(t) { 0.15 } else { 0.0 }, print: Print::new(&print), ..Default::default() }
            })
            .collect();
        let shot = Shot { last: 14_999, end: secs, samples, ..Default::default() };
        // somebody comments nearly all the time
        let speech = (0..100).map(|i| (i as f64 * 6.0 + 0.5, i as f64 * 6.0 + 4.6)).collect();
        Long { media: 9, name: "match".into(), secs, facts: Facts { fps: 25.0, shots: vec![shot], ..Default::default() }, sound: Some(Sound { step: 0.1, level, speech }), lines: vec![] }
    }
    #[test]
    fn planted_moments_are_found_and_the_length_is_met() {
        let (mut hit, mut all) = (0, 0);
        for seed in 0..5 {
            let planted: Vec<f64> = (0..8).map(|i| 37.0 + 70.0 * i as f64 + 5.0 * (seed as f64)).collect();
            let g = game(seed, &planted);
            let o = Options { rate: FrameRate::new(25, 1), secs: 60.0, ..Default::default() };
            let p = plan(&[g], &o).unwrap();
            assert!((p.secs() - 60.0).abs() <= 1.2, "{}", p.secs());
            assert!(p.problems().is_empty(), "{:?}", p.problems());
            for t in &planted {
                all += 1;
                hit += p.cuts.iter().any(|c| c.at <= t + 1.0 && c.at + c.secs(p.rate) >= t + 1.0) as usize;
            }
            assert!(p.cuts.iter().all(|c| c.why.iter().any(|r| r.what == "peak") && c.secs(p.rate) >= 1.9));
            assert!(p.cuts.windows(2).all(|w| w[1].at >= w[0].at + w[0].secs(p.rate) - 0.05), "in time order, nothing twice");
        }
        assert!(hit as f64 / all as f64 >= 0.9, "{hit} of {all}");
    }
    #[test]
    fn charts_are_left_out_and_no_other_recording_shows_the_same_picture() {
        let o = Options { rate: FrameRate::new(25, 1), secs: 30.0, ..Default::default() };
        let (mut a, mut b, mut c) = (game(1, &[100.0, 300.0]), game(2, &[200.0, 400.0]), game(3, &[150.0, 500.0]));
        (b.media, c.media) = (10, 11);
        // c is a chart, b shows what a shows
        c.facts.shots[0].utility = true;
        for s in &mut c.facts.shots[0].samples {
            s.print = Print::new(&(0..64).map(|i| (i as f32 * 1.9).cos()).collect::<Vec<_>>());
        }
        let used = |p: &Plan| p.cuts.iter().map(|c| c.media).collect::<std::collections::BTreeSet<_>>();
        let all = [a.clone(), b.clone(), c.clone()];
        let p = plan(&all, &o).unwrap();
        let u = used(&p);
        assert!(!u.contains(&11) && u.len() == 1, "{u:?} {:?}", p.notes);
        assert!(p.notes.iter().any(|n| n.contains("test chart")) && p.notes.iter().filter(|n| n.contains("shows what")).count() == 1, "{:?}", p.notes);
        assert!(used(&plan(&all, &Options { repeat: true, ..o.clone() }).unwrap()).contains(&10));
        assert!(used(&plan(&all, &Options { flawed: true, ..o.clone() }).unwrap()).contains(&11));
        a.facts.shots[0].utility = true;
        assert!(plan(&[a], &o).unwrap_err().to_string().contains("flawed=true"));
    }
    #[test]
    fn words_count_and_little_is_said_when_little_happens() {
        let mut g = game(3, &[]);
        g.lines = vec![Line { media: 9, start: 300.0, end: 303.0, text: "And that is the goal!".into(), ..Default::default() }];
        let o = Options { rate: FrameRate::new(25, 1), secs: 5.0, words: vec!["goal".into()], ..Default::default() };
        let p = plan(&[g], &o).unwrap();
        assert!(p.cuts.iter().any(|c| c.at <= 301.0 && c.at + c.secs(p.rate) >= 302.0 && c.why.iter().any(|r| r.what == "words")), "{:#?}", p.cuts);
    }
}
