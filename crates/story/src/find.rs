//! Footage by words or by example, from the facts that were measured: no model, no service.
use crate::facts::{Print, Sample, Shot};
use crate::lexicon::{self, Meaning};
use crate::montage::Source;
use pn_base::Id;

use rayon::prelude::*;
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Hit {
    pub media: Id,
    pub name: String,
    pub shot: usize,
    /// Source seconds: the stretch, and the moment that fits best.
    pub from: f64,
    pub to: f64,
    pub best: f64,
    /// 0..1
    pub score: f32,
    pub why: String,
}
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub words: Vec<String>,
    pub like: Option<Print>,
    /// One fitting word is enough (what is said), instead of all of them (what is searched for).
    pub any: bool,
}
impl Query {
    /// What cannot be searched for, with what it was taken for: told, not guessed.
    pub fn unknown(&self, sources: &[Source]) -> Vec<String> {
        self.words
            .iter()
            .filter(|w| matches!(lexicon::meaning(w).as_slice(), [Meaning::Word(x)] if !sources.iter().any(|s| s.facts.shots.iter().any(|k| k.samples.iter().any(|y| y.labels.iter().any(|l| l.0 == *x || l.0.split('_').any(|p| p == x)))))))
            .cloned()
            .collect()
    }
}
/// How well a frame answers a query, and by what.
fn answers(q: &Query, m: &[(String, Vec<Meaning>)], shot: &Shot, s: &Sample) -> (f32, Vec<String>) {
    let mut why = vec![];
    let (mut total, mut most, mut sum) = (1.0f32, 0.0f32, 0.0f32);
    for (w, l) in m {
        let best = l.iter().map(|x| lexicon::agrees(x, shot, s) * if q.any { lexicon::tells(x) } else { 1.0 }).fold(0.0, f32::max);
        if best > 0.05 {
            why.push(format!("{w} {best:.2}"));
        }
        // every word counts; one that does not fit does not rule a frame out
        total *= 0.12 + 0.88 * best;
        most = most.max(best);
        sum += best;
    }
    if q.any && !m.is_empty() {
        total = (0.8 * most + 0.2 * sum / m.len() as f32).min(1.0);
    } else if !m.is_empty() {
        total = total.powf(1.0 / m.len() as f32);
    }
    if let Some(p) = &q.like {
        let k = p.likeness(&s.print);
        why.push(format!("likeness {k:.2}"));
        total *= k;
    }
    (total, why)
}
/// The best stretches, best first: neighbouring looked-at frames that fit nearly as well are one stretch.
pub fn search(sources: &[Source], q: &Query, count: usize, least: f32) -> Vec<Hit> {
    let m: Vec<(String, Vec<Meaning>)> = q.words.iter().map(|w| (w.clone(), lexicon::meaning(w))).collect();
    let mut out: Vec<Hit> = sources
        .par_iter()
        .flat_map_iter(|src| {
            let m = &m;
            src.facts.shots.iter().enumerate().flat_map(move |(k, shot)| {
                let v: Vec<(f32, Vec<String>)> = shot.samples.iter().map(|s| answers(q, m, shot, s)).collect();
                let Some(top) = v.iter().map(|x| x.0).max_by(f32::total_cmp) else { return vec![] };
                // several stretches of a long shot
                let mut hits: Vec<Hit> = vec![];
                let mut i = 0;
                while i < v.len() {
                    if v[i].0 < least || v[i].0 < 0.75 * top {
                        i += 1;
                        continue;
                    }
                    let a = i;
                    while i + 1 < v.len() && v[i + 1].0 >= least && v[i + 1].0 >= 0.75 * top {
                        i += 1;
                    }
                    let best = (a..=i).max_by(|x, y| v[*x].0.total_cmp(&v[*y].0).then(y.cmp(x))).unwrap_or(a);
                    let step = if shot.samples.len() > 1 { (shot.samples[1].t - shot.samples[0].t) / 2.0 } else { shot.secs() / 2.0 };
                    hits.push(Hit {
                        media: src.media,
                        name: src.name.clone(),
                        shot: k,
                        from: (shot.samples[a].t - step).max(shot.start),
                        to: (shot.samples[i].t + step).min(shot.end),
                        best: shot.samples[best].t,
                        score: (v[best].0 * 1000.0).round() / 1000.0,
                        why: v[best].1.join(", "),
                    });
                    i += 1;
                }
                hits
            })
        })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.media.cmp(&b.media)).then(a.from.total_cmp(&b.from)));
    out.truncate(count);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::montage::tests::footage;
    #[test]
    fn words_and_examples_find_their_scene() {
        let mut v: Vec<Source> = (0..20).map(|i| footage(i + 1, i % 5, 4.0, if i % 5 == 2 { 0.15 } else { 0.6 }, [0.0, 0.0], 0.7)).collect();
        for s in &mut v {
            let label = ["mountain", "ocean", "night_sky", "road", "cityscape"][(s.media - 1) as usize % 5];
            s.facts.shots[0].samples.iter_mut().for_each(|x| x.labels = vec![(label.into(), 0.8), ("outdoor".into(), 0.9)]);
        }
        let q = |w: &str| Query { words: lexicon::words(w), like: None, any: false };
        let scene = |h: &[Hit]| h.iter().map(|x| (x.media - 1) % 5).collect::<Vec<_>>();
        assert_eq!(scene(&search(&v, &q("the sea"), 4, 0.3)), [1, 1, 1, 1]);
        assert_eq!(scene(&search(&v, &q("星空"), 4, 0.3)), [2, 2, 2, 2]);
        assert_eq!(scene(&search(&v, &q("a road by day"), 4, 0.3))[..4], [3, 3, 3, 3]);
        assert!(search(&v, &q("zebra"), 4, 0.3).is_empty());
        assert_eq!(q("zebra").unknown(&v), ["zebra"]);
        assert!(q("ocean road").unknown(&v).is_empty());
        let like = Query { like: Some(v[7].facts.shots[0].samples[3].print.clone()), ..Default::default() };
        assert_eq!(scene(&search(&v, &like, 4, 0.3)), [2, 2, 2, 2]);
        let h = search(&v, &q("ocean"), 1, 0.3).remove(0);
        assert!(h.from == 0.0 && (h.to - 4.0).abs() < 0.01 && h.why.contains("ocean 0.80"), "{h:?}");
    }
}
