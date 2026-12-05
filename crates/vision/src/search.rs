//! Finding pictures: by example, duplicates, and by what they show.
use crate::apple;
use crate::frames::*;
use crate::image::Gray;
use pn_base::*;
use pn_media::VideoSource;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Descriptor of one sampled frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Fingerprint of the media.
    pub media: u64,
    pub frame: i64,
    /// Unit length.
    pub print: Vec<f32>,
    /// Difference hash of the luma: pictures that are the same up to encoding differ in a few bits.
    pub hash: u64,
    /// What Vision thinks it shows, best first.
    pub labels: Vec<(String, f32)>,
}
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    /// Index of the entry.
    pub entry: usize,
    /// 0..1, 1 = the same picture.
    pub similarity: f32,
}
/// 64-bit difference hash: the sign of horizontal brightness steps in a 9 x 8 reduction.
pub fn difference_hash(g: &Gray) -> u64 {
    let cell = |x: usize, y: usize| {
        let (x0, x1) = (x * g.w / 9, ((x + 1) * g.w / 9).max(x * g.w / 9 + 1));
        let (y0, y1) = (y * g.h / 8, ((y + 1) * g.h / 8).max(y * g.h / 8 + 1));
        (y0..y1.min(g.h)).map(|y| g.row(y)[x0..x1.min(g.w)].iter().map(|v| *v as u64).sum::<u64>()).sum::<u64>()
            / ((x1 - x0) * (y1 - y0)) as u64
    };
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            h = h << 1 | (cell(x, y) > cell(x + 1, y)) as u64;
        }
    }
    h
}
/// Describes one picture (a display view).
pub fn describe(media: u64, frame: i64, p: &Picture, labels: bool) -> Result<Entry> {
    let mut print = apple::feature_print(p)?;
    let n = print.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
    print.iter_mut().for_each(|v| *v /= n);
    Ok(Entry { media, frame, print, hash: difference_hash(&p.luma()), labels: if labels { apple::labels(p, 0.25)? } else { vec![] } })
}
/// Describes every `step`-th frame of `from..=to`. `view` must be a display view.
pub fn index(
    src: &Arc<dyn VideoSource>,
    media: u64,
    from: i64,
    to: i64,
    step: u32,
    view: View,
    labels: bool,
    ctl: &Ctl,
) -> Result<Vec<Entry>> {
    let mut out = vec![];
    read(src, Order::new(from, to).every(step), &Want::picture(512, view), ctl, |f| {
        out.push(describe(media, f.index, &f.picture.context("no picture")?, labels)?);
        Ok(true)
    })?;
    Ok(out)
}
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut s = [0f32; 8];
    let (ca, cb) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    for (x, y) in ca.0.iter().zip(cb.0) {
        for k in 0..8 {
            s[k] += x[k] * y[k];
        }
    }
    s.iter().sum::<f32>() + ca.1.iter().zip(cb.1).map(|(x, y)| x * y).sum::<f32>()
}
/// Cosine of unrelated pictures is around this; stretched to 0 so that similarities spread over 0..1.
const UNRELATED: f32 = 0.35;
fn scale(cos: f32) -> f32 {
    ((cos - UNRELATED) / (1.0 - UNRELATED)).clamp(0.0, 1.0)
}
/// 0..1
pub fn similarity(a: &Entry, b: &Entry) -> f32 {
    alike(&a.print, &b.print)
}
/// `similarity` of two prints of unit length.
pub fn alike(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() { 0.0 } else { scale(dot(a, b)) }
}
/// The `n` entries most like `q`, best first; `skip` leaves entries out (e.g. the query's own media).
pub fn find(entries: &[Entry], q: &Entry, n: usize, skip: impl Fn(&Entry) -> bool + Sync) -> Vec<Hit> {
    let mut v: Vec<Hit> =
        entries.par_iter().enumerate().filter(|(_, e)| !skip(e)).map(|(i, e)| Hit { entry: i, similarity: similarity(q, e) }).collect();
    v.sort_by(|a, b| b.similarity.total_cmp(&a.similarity).then(a.entry.cmp(&b.entry)));
    v.truncate(n);
    v
}
/// Entries whose labels contain a word, best first.
pub fn find_label(entries: &[Entry], word: &str) -> Vec<Hit> {
    let w = word.to_lowercase();
    let mut v: Vec<Hit> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            e.labels
                .iter()
                .filter(|l| l.0.to_lowercase().split('_').any(|p| p == w) || l.0.eq_ignore_ascii_case(&w))
                .map(|l| l.1)
                .reduce(f32::max)
                .map(|s| Hit { entry: i, similarity: s })
        })
        .collect();
    v.sort_by(|a, b| b.similarity.total_cmp(&a.similarity).then(a.entry.cmp(&b.entry)));
    v
}
/// The same picture up to encoding, size and small color changes. The hash decides: compression hardly changes it, while it can change the descriptor of
/// a smooth picture a lot; the descriptor only has to agree that it may be the same thing.
pub fn same_picture(a: &Entry, b: &Entry) -> bool {
    let bits = (a.hash ^ b.hash).count_ones();
    let s = similarity(a, b);
    (s > 0.5 && bits <= 3) || (s > 0.93 && bits <= 10)
}
/// Groups of two or more entries that show the same picture, largest first.
pub fn duplicates(entries: &[Entry]) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..entries.len()).collect();
    fn root(p: &mut [usize], i: usize) -> usize {
        let mut i = i;
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    // some rows at a time: a locked-off hour is one long run of equal pictures
    for from in (0..entries.len()).step_by(256) {
        let pairs: Vec<(usize, usize)> = (from..(from + 256).min(entries.len()))
            .into_par_iter()
            .flat_map_iter(|i| (0..i).filter(move |j| same_picture(&entries[i], &entries[*j])).map(move |j| (j, i)))
            .collect();
        for (a, b) in pairs {
            let (a, b) = (root(&mut parent, a), root(&mut parent, b));
            parent[a.max(b)] = a.min(b);
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..entries.len() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    let mut out: Vec<Vec<usize>> = groups.into_values().filter(|g| g.len() > 1).collect();
    out.sort_by_key(|g| (std::cmp::Reverse(g.len()), g[0]));
    out
}
/// Pictures that differ enough from each other, in the order given: for choosing thumbnails.
pub fn diverse(entries: &[Entry], order: &[usize], n: usize, limit: f32) -> Vec<usize> {
    let mut out: Vec<usize> = vec![];
    for i in order {
        if out.len() >= n {
            break;
        }
        if out.iter().all(|j| similarity(&entries[*i], &entries[*j]) < limit) {
            out.push(*i);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::Rng;
    fn entry(media: u64, frame: i64, scene: u64, noise: f32) -> Entry {
        let mut r = Rng::new(scene * 101 + 3);
        let mut q = Rng::new(frame as u64 * 7 + media);
        let mut print: Vec<f32> = (0..768).map(|_| 0.5 + r.normal() as f32 + noise * q.normal() as f32).collect();
        let n = print.iter().map(|v| v * v).sum::<f32>().sqrt();
        print.iter_mut().for_each(|v| *v /= n);
        let mut h = Rng::new(scene + 9);
        let hash = (h.next() as u64) << 32 | h.next() as u64;
        // another moment of a scene has another layout; a copy keeps it
        let hash = if noise > 0.1 { (0..16).fold(hash, |x, _| x ^ 1 << q.below(64)) } else { hash };
        Entry {
            media,
            frame,
            print,
            hash,
            labels: vec![
                ("outdoor".into(), 0.8),
                (if scene == 1 { "blue_sky".into() } else { "people".into() }, 0.5 + 0.01 * scene as f32),
            ],
        }
    }
    #[test]
    fn finds_alike_and_duplicate_pictures() {
        let mut e: Vec<Entry> = (0..60).map(|i| entry(i / 10, i as i64, i % 6, 0.25)).collect();
        let q = e[7].clone();
        let hits = find(&e, &q, 9, |x| x.media == q.media && x.frame == q.frame);
        assert!(hits.iter().all(|h| h.entry as u64 % 6 == 1), "{hits:?}");
        assert!(hits.windows(2).all(|w| w[0].similarity >= w[1].similarity));
        assert!(
            find_label(&e, "sky").iter().all(|h| h.entry % 6 == 1) && find_label(&e, "sky").len() == 10 && find_label(&e, "car").is_empty()
        );
        // copies: the same scene with hardly any difference
        let d = (0..3).map(|i| entry(100 + i, i as i64, 500, 0.02)).collect::<Vec<_>>();
        e.extend(d);
        let g = duplicates(&e);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0], vec![60, 61, 62]);
        let pick = diverse(&e, &(0..60).collect::<Vec<_>>(), 4, 0.6);
        assert_eq!(pick.len(), 4);
        assert!(pick.iter().all(|i| pick.iter().filter(|j| *j % 6 == i % 6).count() == 1));
    }
    #[test]
    fn the_hash_ignores_noise_and_size() {
        let tex = crate::synth::Texture::new(71);
        let pic = |w: usize, h: usize, seed: u64| {
            let mut r = Rng::new(seed);
            let n: Vec<f64> = (0..w * h).map(|_| r.normal() * 0.02).collect();
            Gray::from_fn(w, h, |x, y| {
                tex.at(x * 960.0 / w as f64, y * 540.0 / h as f64) as f64 * 0.9 + 0.05 + n[(y as usize) * w + x as usize]
            })
        };
        let (a, b) = (difference_hash(&pic(960, 540, 1)), difference_hash(&pic(480, 270, 2)));
        assert!((a ^ b).count_ones() <= 4, "{}", (a ^ b).count_ones());
        let other = crate::synth::Texture::new(72);
        let c = difference_hash(&Gray::from_fn(960, 540, |x, y| other.at(x, y) as f64));
        assert!((a ^ c).count_ones() > 14);
    }
}
