//! How good is a cut, by what can be measured. The same rules for plans and for timelines, whoever made them.
use crate::facts::Print;
use crate::plan::Joint;
use pn_base::FrameRate;
use serde::{Deserialize, Serialize};

/// One shot of the film as it is seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Seen {
    /// Frames of the timeline.
    pub start: i64,
    pub end: i64,
    /// What to call it: a clip address, or the number of the cut.
    pub name: String,
    pub media: u64,
    /// Source seconds shown.
    pub from: f64,
    pub to: f64,
    /// A title, a generator: no footage.
    pub drawn: bool,
    pub good: Option<f32>,
    /// Degrees.
    pub tilt: Option<f32>,
    /// Pixels of a 1080-line picture.
    pub shake: Option<f32>,
    /// To the shot before; None where one of them is not known, or lies behind a gap or a transition.
    pub joint: Option<Joint>,
    /// What its middle looks like.
    #[serde(skip)]
    pub print: Option<Print>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// Names of the shots it is about.
    pub shots: Vec<String>,
    pub frame: i64,
    pub value: f64,
    pub text: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Criterion {
    pub id: String,
    pub text: String,
    /// What was measured, and what it should be.
    pub value: f64,
    pub target: String,
    pub pass: bool,
    /// 0..1
    pub score: f32,
    pub weight: f32,
    /// Of how many it was measured.
    pub of: usize,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub findings: Vec<Finding>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// 0..100: the weighted criteria that could be measured.
    pub score: f32,
    pub pass: bool,
    pub shots: usize,
    pub secs: f64,
    pub criteria: Vec<Criterion>,
    /// What could not be measured, and why.
    pub open: Vec<String>,
}
impl Report {
    pub fn get(&self, id: &str) -> Option<&Criterion> {
        self.criteria.iter().find(|c| c.id == id)
    }
    /// One line per criterion.
    pub fn lines(&self) -> Vec<String> {
        self.criteria.iter().map(|c| format!("{} {}: {} (target {})", if c.pass { "ok  " } else { "FAIL" }, c.id, c.text, c.target)).collect()
    }
}
/// Limits; a person may set others.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// Steps at a cut, OKLab.
    pub light: f32,
    pub colour: f32,
    /// Degrees.
    pub tilt: f32,
    /// Pixels of 1080 lines.
    pub shake: f32,
    /// Seconds.
    pub shortest: f64,
    pub longest: f64,
    /// Fraction of the picture.
    pub eye: f32,
    pub alike: f32,
    /// Footage below is not worth keeping, 0..1.
    pub good: f32,
}
impl Default for Limits {
    fn default() -> Self {
        Limits { light: 0.20, colour: 0.10, tilt: 1.5, shake: 5.0, shortest: 0.4, longest: 12.0, eye: 0.35, alike: 0.80, good: 0.35 }
    }
}
fn pct(a: usize, b: usize) -> f64 {
    if b == 0 { 1.0 } else { a as f64 / b as f64 }
}
fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    if v.is_empty() { 0.0 } else { v[v.len() / 2] }
}
/// `beats`: seconds on the timeline, when there is music with a pulse. `gaps`: stretches (frames) in which nothing is seen.
pub fn judge(shots: &[Seen], rate: FrameRate, beats: Option<&[f64]>, gaps: &[(i64, i64)], l: &Limits) -> Report {
    let fps = rate.fps().max(1.0);
    let secs = |f: i64| f as f64 / fps;
    let mut c: Vec<Criterion> = vec![];
    let mut open: Vec<String> = vec![];
    let joints: Vec<(&Seen, &Seen, &Joint)> = shots.windows(2).filter_map(|w| Some((&w[0], &w[1], w[1].joint.as_ref()?))).collect();
    let mut put = |id: &str, text: String, value: f64, target: String, pass: bool, score: f64, weight: f32, of: usize, findings: Vec<Finding>| {
        c.push(Criterion { id: id.into(), text, value: r3(value), target, pass, score: (score.clamp(0.0, 1.0) * 1000.0).round() as f32 / 1000.0, weight, of, findings })
    };
    let at = |s: &Seen, value: f64, text: String| Finding { shots: vec![s.name.clone()], frame: s.start, value: r3(value), text };
    let pair = |a: &Seen, b: &Seen, value: f64, text: String| Finding { shots: vec![a.name.clone(), b.name.clone()], frame: b.start, value: r3(value), text };
    // ---------------------------------------------- rhythm
    let cuts: Vec<&Seen> = shots.iter().skip(1).filter(|s| s.start > 0).collect();
    match beats.filter(|b| b.len() > 3) {
        Some(b) if !cuts.is_empty() => {
            // frames between a cut and the frame nearest to a beat
            let off = |f: i64| -> i64 {
                let k = b.partition_point(|x| *x < secs(f));
                let d = |i: usize| b.get(i).map_or(i64::MAX, |x| ((x * fps).round() as i64 - f).abs());
                k.checked_sub(1).map_or(i64::MAX, d).min(d(k))
            };
            let bad: Vec<Finding> = cuts.iter().filter(|s| off(s.start) > 1).map(|s| at(s, off(s.start) as f64, format!("{} frames from the nearest beat", off(s.start)))).collect();
            let share = pct(cuts.len() - bad.len(), cuts.len());
            put("cuts_on_beat", format!("{:.0} % of {} cuts within one frame of a beat", share * 100.0, cuts.len()), share, ">= 0.98".into(), share >= 0.98, share, 1.5, cuts.len(), bad);
        }
        Some(_) => open.push("cuts_on_beat: there is no cut".into()),
        None => open.push("cuts_on_beat: no music with a pulse under the cut".into()),
    }
    let len: Vec<f64> = shots.iter().filter(|s| !s.drawn).map(|s| secs(s.end - s.start)).collect();
    if !len.is_empty() {
        let (lo, hi) = (len.iter().copied().fold(f64::MAX, f64::min), len.iter().copied().fold(0.0, f64::max));
        let mean = len.iter().sum::<f64>() / len.len() as f64;
        let dev = (len.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / len.len() as f64).sqrt() / mean.max(1e-9);
        let bad: Vec<Finding> = shots
            .iter()
            .filter(|s| !s.drawn)
            .filter_map(|s| {
                let d = secs(s.end - s.start);
                (d < l.shortest || d > l.longest).then(|| at(s, d, format!("{d:.2} s is {} than {} s", if d < l.shortest { "shorter" } else { "longer" }, if d < l.shortest { l.shortest } else { l.longest })))
            })
            .collect();
        let ok = bad.is_empty();
        let score = 1.0 - pct(bad.len(), len.len()).min(1.0) * 2.0;
        let shares = [1.0, 2.0, 4.0, 8.0].iter().map(|t| len.iter().filter(|v| **v <= *t).count()).collect::<Vec<_>>();
        put("shot_length", format!("{lo:.2} to {hi:.2} s, median {:.2}, mean {mean:.2}, spread {dev:.2}; {} of {} up to 1 s, {} up to 2 s, {} up to 4 s, {} up to 8 s", median(&len), shares[0], len.len(), shares[1], shares[2], shares[3]), median(&len), format!("each {} to {} s", l.shortest, l.longest), ok, score, 1.0, len.len(), bad);
        if len.len() >= 6 {
            // equal lengths in a row are a slide show
            let (mut run, mut most, mut from) = (1usize, 1usize, 0usize);
            for i in 1..len.len() {
                run = if (len[i] - len[i - 1]).abs() < 1.5 / fps { run + 1 } else { 1 };
                if run > most {
                    (most, from) = (run, i + 1 - run)
                }
            }
            let first = shots.iter().filter(|s| !s.drawn).nth(from);
            let bad = if most > 8 { first.map(|s| at(s, most as f64, format!("{most} shots of one length from here"))).into_iter().collect() } else { vec![] };
            put("rhythm", format!("longest run of equal lengths: {most} shots; spread of the lengths {dev:.2}"), most as f64, "<= 8 equal in a row".into(), most <= 8, if most <= 8 { 1.0 } else { 8.0 / most as f64 }, 0.5, len.len(), bad);
        }
    }
    // ---------------------------------------------- repetition
    let mut twice = vec![];
    for (i, a) in shots.iter().enumerate().filter(|x| !x.1.drawn) {
        for b in shots[i + 1..].iter().filter(|b| !b.drawn && b.media == a.media) {
            let common = a.to.min(b.to) - a.from.max(b.from);
            if common > 1.5 / fps {
                twice.push(pair(a, b, common, format!("{common:.2} s of the same footage in both")));
            }
        }
    }
    let n = shots.iter().filter(|s| !s.drawn).count();
    put("no_repeats", if twice.is_empty() { format!("no footage is seen twice in {n} shots") } else { format!("{} pairs of shots share footage", twice.len()) }, twice.len() as f64, "0".into(), twice.is_empty(), 1.0 - 2.0 * pct(twice.len(), n.max(1)).min(0.5), 1.5, n, twice);
    let prints: Vec<(usize, &Print)> = shots.iter().enumerate().filter_map(|(i, s)| Some((i, s.print.as_ref()?))).collect();
    if prints.len() > 1 {
        let mut alike = vec![];
        for (n, (i, a)) in prints.iter().enumerate() {
            for (j, b) in &prints[n + 1..] {
                // neighbours are the jump cuts
                let k = if j - i > 1 { a.likeness(b) } else { 0.0 };
                if k >= crate::montage::VIEW {
                    alike.push(pair(&shots[*i], &shots[*j], k as f64, format!("the same picture again after {} shots (likeness {k:.2})", j - i)));
                }
            }
        }
        let views = prints.len() - alike.iter().map(|f| f.shots[1].clone()).collect::<std::collections::HashSet<_>>().len();
        put("look_alike", format!("{} shots show {views} different views", prints.len()), alike.len() as f64, "each view once".into(), alike.is_empty(), views as f64 / prints.len() as f64, 1.0, prints.len(), alike);
    }
    if !joints.is_empty() {
        let k = joints.len();
        let bad: Vec<Finding> = joints.iter().filter(|j| j.2.alike >= l.alike).map(|j| pair(j.0, j.1, j.2.alike as f64, format!("the same scene on both sides of the cut (likeness {:.2})", j.2.alike))).collect();
        put("jump_cuts", format!("{} of {k} cuts join two pictures of the same scene", bad.len()), bad.len() as f64, format!("likeness below {}", l.alike), bad.is_empty(), 1.0 - 3.0 * pct(bad.len(), k), 1.0, k, bad);
        // ------------------------------------------ light and colour
        let worst = joints.iter().map(|j| j.2.light).fold(0.0, f32::max);
        let bad: Vec<Finding> = joints.iter().filter(|j| j.2.light > l.light).map(|j| pair(j.0, j.1, j.2.light as f64, format!("lightness steps by {:.2}", j.2.light))).collect();
        put("exposure_jumps", format!("largest step of lightness {worst:.2}, median {:.2}; {} of {k} cuts above {}", median(&joints.iter().map(|j| j.2.light as f64).collect::<Vec<_>>()), bad.len(), l.light), worst as f64, format!("<= {} (OKLab)", l.light), bad.is_empty(), 1.0 - 1.5 * pct(bad.len(), k), 1.0, k, bad);
        let worst = joints.iter().map(|j| j.2.colour).fold(0.0, f32::max);
        let bad: Vec<Finding> = joints.iter().filter(|j| j.2.colour > l.colour).map(|j| pair(j.0, j.1, j.2.colour as f64, format!("colour steps by {:.3}", j.2.colour))).collect();
        put("colour_jumps", format!("largest step of colour {worst:.3}, median {:.3}; {} of {k} cuts above {}", median(&joints.iter().map(|j| j.2.colour as f64).collect::<Vec<_>>()), bad.len(), l.colour), worst as f64, format!("<= {} (OKLab)", l.colour), bad.is_empty(), 1.0 - 1.5 * pct(bad.len(), k), 1.0, k, bad);
        // ------------------------------------------ movement
        let moving: Vec<_> = joints.iter().filter_map(|j| Some((j.0, j.1, j.2.turn?))).collect();
        if moving.is_empty() {
            open.push("direction: no cut joins two moving pictures".into());
        } else {
            let bad: Vec<Finding> = moving.iter().filter(|j| j.2 < -0.4).map(|j| pair(j.0, j.1, j.2 as f64, "the movement turns round at the cut".into())).collect();
            let share = pct(bad.len(), moving.len());
            put("direction", format!("{} of {} cuts between moving pictures turn the movement round", bad.len(), moving.len()), share, "<= 0.15 of them".into(), share <= 0.15, 1.0 - 1.5 * share, 0.8, moving.len(), bad);
        }
        let eyes: Vec<f64> = joints.iter().map(|j| j.2.eye as f64).collect();
        let mean = eyes.iter().sum::<f64>() / eyes.len() as f64;
        let bad: Vec<Finding> = joints.iter().filter(|j| j.2.eye > 0.55).map(|j| pair(j.0, j.1, j.2.eye as f64, format!("the eye has to go {:.2} of the picture", j.2.eye))).collect();
        put("eye_trace", format!("the eye goes {mean:.2} of the picture at a cut, on average"), mean, format!("<= {}", l.eye), mean <= l.eye as f64, 1.0 - (mean - 0.15).max(0.0) * 1.5, 0.5, k, bad);
    } else if shots.len() > 1 {
        open.push("jump_cuts, exposure_jumps, colour_jumps, direction, eye_trace: the footage was not looked at".into());
    }
    let tilts: Vec<(&Seen, f32)> = shots.iter().filter_map(|s| Some((s, s.tilt?))).collect();
    if tilts.is_empty() {
        open.push("horizon: no shot shows one that can be measured".into());
    } else {
        let worst = tilts.iter().map(|t| t.1.abs()).fold(0.0, f32::max);
        let bad: Vec<Finding> = tilts.iter().filter(|t| t.1.abs() > l.tilt).map(|t| at(t.0, t.1 as f64, format!("off by {:+.1} degrees; param_set rotation {:+.1} levels it", t.1, -t.1))).collect();
        put("horizon", format!("{} shots show a horizon, the worst is off by {worst:.1} degrees", tilts.len()), worst as f64, format!("<= {} degrees", l.tilt), bad.is_empty(), 1.0 - 1.5 * pct(bad.len(), tilts.len()), 0.8, tilts.len(), bad);
    }
    let shaky: Vec<(&Seen, f32)> = shots.iter().filter_map(|s| Some((s, s.shake?))).collect();
    if !shaky.is_empty() {
        let worst = shaky.iter().map(|t| t.1).fold(0.0, f32::max);
        let bad: Vec<Finding> = shaky.iter().filter(|t| t.1 > l.shake).map(|t| at(t.0, t.1 as f64, format!("shakes by {:.1} px of 1080 lines; stabilize(op=analyze) calms it", t.1))).collect();
        put("shake", format!("largest shake {worst:.1} px of 1080 lines"), worst as f64, format!("<= {} px", l.shake), bad.is_empty(), 1.0 - 2.0 * pct(bad.len(), shaky.len()), 0.6, shaky.len(), bad);
    }
    let good: Vec<f64> = shots.iter().filter_map(|s| s.good.map(|g| g as f64)).collect();
    if !good.is_empty() {
        let bad: Vec<Finding> = shots.iter().filter_map(|s| s.good.filter(|g| *g < l.good).map(|g| at(s, g as f64, format!("quality {g:.2}")))).collect();
        put("quality", format!("median quality {:.2}; {} of {} shots below {}", median(&good), bad.len(), good.len(), l.good), median(&good), format!("each >= {}", l.good), bad.is_empty(), median(&good) / 0.6, 1.0, good.len(), bad);
    }
    // ---------------------------------------------- holes
    let flash: Vec<&Seen> = shots.iter().filter(|s| s.end - s.start <= 2).collect();
    let holes: Vec<Finding> = gaps
        .iter()
        .map(|g| Finding { shots: vec![], frame: g.0, value: (g.1 - g.0) as f64, text: format!("nothing is seen for {} frames", g.1 - g.0) })
        .chain(flash.iter().map(|s| at(s, (s.end - s.start) as f64, format!("a flash of {} frames", s.end - s.start))))
        .collect();
    put("no_holes", format!("{} gaps, {} flash frames", gaps.len(), flash.len()), holes.len() as f64, "0".into(), holes.is_empty(), if holes.is_empty() { 1.0 } else { 0.3 }, 1.0, shots.len(), holes);
    let total: f32 = c.iter().map(|x| x.weight).sum();
    let score = c.iter().map(|x| x.weight * x.score).sum::<f32>() / total.max(1e-6) * 100.0;
    let end = shots.iter().map(|s| s.end).max().unwrap_or(0);
    Report { score: (score * 10.0).round() / 10.0, pass: c.iter().all(|x| x.pass), shots: shots.len(), secs: r3(secs(end)), criteria: c, open }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn film(n: usize) -> Vec<Seen> {
        let len = [48i64, 24, 48, 72, 24, 24];
        let mut at = 0;
        (0..n)
            .map(|i| {
                let d = len[i % 6];
                let s = Seen {
                    start: at,
                    end: at + d,
                    name: format!("#{i}"),
                    media: i as u64 + 1,
                    from: 1.0,
                    to: 1.0 + d as f64 / 24.0,
                    print: Some(Print::new(&(0..64).map(|k| ((k * (i * i + 3)) as f32 * 0.37 + i as f32).sin()).collect::<Vec<_>>())),
                    good: Some(0.7),
                    tilt: (i % 2 == 0).then_some(0.4),
                    shake: Some(1.0),
                    joint: (i > 0).then_some(Joint { light: 0.05, colour: 0.02, turn: Some(0.9), eye: 0.1, alike: 0.1 }),
                    ..Default::default()
                };
                at += d;
                s
            })
            .collect()
    }
    fn run(v: &[Seen], gaps: &[(i64, i64)]) -> Report {
        let beats: Vec<f64> = (0..400).map(|i| i as f64).collect();
        judge(v, FrameRate::new(24, 1), Some(&beats), gaps, &Limits::default())
    }
    #[test]
    fn a_clean_film_passes() {
        let r = run(&film(12), &[]);
        assert!(r.pass && r.score > 97.0 && r.open.is_empty(), "{:#?}", r);
        assert_eq!(r.criteria.len(), 14);
    }
    #[test]
    fn every_planted_fault_is_found_at_its_place() {
        let fault: Vec<(&str, &dyn Fn(&mut Vec<Seen>))> = vec![
            ("cuts_on_beat", &|v| v[4].start += 5),
            ("shot_length", &|v| v[4].end = v[4].start + 400),
            ("no_repeats", &|v| v[4].media = v[1].media),
            ("jump_cuts", &|v| v[4].joint.as_mut().unwrap().alike = 0.95),
            ("exposure_jumps", &|v| v[4].joint.as_mut().unwrap().light = 0.4),
            ("colour_jumps", &|v| v[4].joint.as_mut().unwrap().colour = 0.2),
            ("horizon", &|v| v[4].tilt = Some(-3.0)),
            ("shake", &|v| v[4].shake = Some(12.0)),
            ("quality", &|v| v[4].good = Some(0.1)),
            ("look_alike", &|v| v[4].print = v[1].print.clone()),
        ];
        for (id, f) in fault {
            let mut v = film(12);
            f(&mut v);
            let r = run(&v, &[]);
            let c = r.get(id).unwrap();
            assert!(!c.pass && !r.pass && c.findings.len() == 1 && c.findings[0].shots.contains(&"#4".to_string()), "{id}: {c:#?}");
            assert!(r.criteria.iter().filter(|c| !c.pass).count() <= 2, "{id}: {:#?}", r.lines());
        }
        let mut v = film(12);
        (1..5).for_each(|i| v[i].joint.as_mut().unwrap().turn = Some(-0.9));
        assert!(!run(&v, &[]).get("direction").unwrap().pass);
        assert!(!run(&film(4), &[(10, 20)]).get("no_holes").unwrap().pass);
        let mut v = film(24);
        for (i, s) in v.iter_mut().enumerate() {
            (s.start, s.end) = (i as i64 * 24, i as i64 * 24 + 24);
        }
        assert!(!run(&v, &[]).get("rhythm").unwrap().pass);
    }
    #[test]
    fn what_cannot_be_measured_is_said() {
        let v: Vec<Seen> = film(5).into_iter().map(|s| Seen { joint: None, good: None, tilt: None, shake: None, print: None, ..s }).collect();
        let r = judge(&v, FrameRate::new(24, 1), None, &[], &Limits::default());
        assert_eq!(r.open.len(), 3, "{:?}", r.open);
        assert!(r.get("cuts_on_beat").is_none() && r.pass);
    }
}
