//! Places of a picture that are followed from frame to frame, all over it: what a solver of the camera's way is fed with.
use crate::frames::{Ctl, Order, Want, read_all};
use crate::geom::{P2, dist};
use crate::image::*;
use crate::klt::{AffineTemplate, Klt};
use pn_base::*;
use pn_media::VideoSource;
use std::sync::Arc;

#[derive(Copy, Clone, Debug)]
pub struct FeatureOptions {
    /// Longest side of the picture that is looked at.
    pub size: u32,
    /// Places that are followed at once.
    pub many: usize,
    /// No nearer to each other, pixels.
    pub apart: f64,
}
impl Default for FeatureOptions {
    fn default() -> Self {
        FeatureOptions { size: 1280, many: 360, apart: 16.0 }
    }
}
#[derive(Clone, Debug)]
pub struct Feature {
    /// The frame it was found in, and where it is there and in those behind it (0..1 of the picture).
    pub first: i64,
    pub p: Vec<P2>,
}
struct Active {
    at: usize,
    p: P2,
    a: [f64; 4],
    look: AffineTemplate,
}
const R: usize = 8;

/// Follows what can be followed through frames `from..=to`. `keep`: which places of the picture (0..1) may be taken.
pub fn follow(src: &Arc<dyn VideoSource>, from: i64, to: i64, o: &FeatureOptions, keep: &(dyn Fn(i64, P2) -> bool + Sync), ctl: &Ctl) -> Result<Vec<Feature>> {
    ensure!(from <= to, "no frames to follow");
    let mut out: Vec<Feature> = vec![];
    let mut now: Vec<Active> = vec![];
    let mut last: Option<Arc<Pyramid>> = None;
    let klt = Klt { r: 7, top: 4, bottom: 0, interp: Interp::Fine };
    read_all(src, Order::new(from, to), &Want::luma(o.size, 5), ctl, |f| {
        let Some(cur) = f.luma.filter(|_| !f.concealed) else {
            // what is not there breaks what was followed
            now.clear();
            last = None;
            return Ok(true);
        };
        let (w, h) = (cur.w() as f64, cur.h() as f64);
        if let Some(prev) = &last {
            // where things went at the last step: the middle of the ways
            let list = std::mem::take(&mut now);
            let parts = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
            let each = list.len().div_ceil(parts).max(1);
            let mut kept: Vec<Vec<Active>> = vec![];
            let mut rest = list;
            let mut chunks = vec![];
            while !rest.is_empty() {
                let tail = rest.split_off(each.min(rest.len()));
                chunks.push(std::mem::replace(&mut rest, tail))
            }
            std::thread::scope(|s| {
                let hands: Vec<_> = chunks
                    .into_iter()
                    .map(|c| {
                        let (prev, cur) = (prev.clone(), cur.clone());
                        s.spawn(move || {
                            let (mut sc, mut buf) = (Scratch::default(), vec![]);
                            c.into_iter()
                                .filter_map(|mut x| {
                                    let hit = klt.track_checked(&prev, &cur, x.p, x.p, 0.6, &mut sc, &mut buf).filter(|h| h.ncc > 0.8)?;
                                    // by what it looked like at first: no drift
                                    let fine = x.look.align(&cur.levels[0], hit.p, x.a, 12, &mut buf).filter(|f| f.ncc > 0.85 && dist(f.p, hit.p) < 1.2)?;
                                    let inside = fine.p[0] > 6.0 && fine.p[1] > 6.0 && fine.p[0] < w - 6.0 && fine.p[1] < h - 6.0;
                                    (x.p, x.a) = (fine.p, fine.a);
                                    inside.then_some(x)
                                })
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                for h in hands {
                    kept.push(h.join().unwrap_or_default())
                }
            });
            now = kept.into_iter().flatten().collect();
            // two that run together are one
            let mut grid = Grid::new(o.apart * 0.4);
            now.retain(|x| {
                let free = grid.free(x.p);
                grid.add(x.p);
                free
            });
            for x in &now {
                out[x.at].p.push([x.p[0] / w, x.p[1] / h])
            }
        }
        if now.len() * 10 < o.many * 8 {
            let mut grid = Grid::new(o.apart);
            now.iter().for_each(|x| grid.add(x.p));
            let i = f.index;
            let co = CornerOptions { max: o.many - now.len(), spacing: o.apart, cell: 80.0, floor: 4e-6 };
            let found = corners(&cur.levels[0], [8.0, 8.0, w - 8.0, h - 8.0], |p| grid.free(p) && keep(i, [p[0] / w, p[1] / h]), &co);
            let mut sc = Scratch::default();
            for c in found {
                if let Some(look) = AffineTemplate::new(&cur.levels[0], c.p, R, &mut sc) {
                    out.push(Feature { first: i, p: vec![[c.p[0] / w, c.p[1] / h]] });
                    now.push(Active { at: out.len() - 1, p: c.p, a: [1.0, 0.0, 0.0, 1.0], look })
                }
            }
        }
        last = Some(cur);
        Ok(true)
    })?;
    out.retain(|f| f.p.len() > 2);
    Ok(out)
}
