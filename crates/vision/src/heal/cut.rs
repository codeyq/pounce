//! Places of a grid parted in two where that costs least: the smallest cut through a graph, found by two trees that grow towards each other (Boykov and Kolmogorov,
//! "An experimental comparison of min-cut/max-flow algorithms for energy minimization in vision", PAMI 26 (2004)).
use std::collections::VecDeque;

const FREE: u8 = 0;
const NEAR: u8 = 1;
const FAR: u8 = 2;
const ROOT: u8 = 4;
const ORPHAN: u8 = 5;
const NONE: u8 = 6;

/// Places with a neighbour to the right, left, below and above.
pub struct Cut {
    /// Neighbours (right, left, below, above); u32::MAX: none.
    pub near: Vec<[u32; 4]>,
    /// What may still flow to each.
    cap: Vec<[f32; 4]>,
    /// What parting neighbours costs, as it was put before anything flowed (`keep`).
    kept: Vec<[f32; 4]>,
    /// What may still flow in from the one side (above 0) or out to the other.
    end: Vec<f32>,
    tree: Vec<u8>,
    parent: Vec<u8>,
    stamp: Vec<u32>,
    far: Vec<u32>,
}
/// The way back of a way.
fn back(d: usize) -> usize {
    d ^ 1
}
impl Cut {
    pub fn new(near: Vec<[u32; 4]>) -> Cut {
        let n = near.len();
        Cut { near, cap: vec![[0.0; 4]; n], kept: vec![], end: vec![0.0; n], tree: vec![FREE; n], parent: vec![NONE; n], stamp: vec![0; n], far: vec![0; n] }
    }
    pub fn clear(&mut self) {
        self.cap.fill([0.0; 4]);
        self.end.fill(0.0)
    }
    /// Keeps what parting neighbours costs, for the next cut of the same places with other costs of their own.
    pub fn keep(&mut self) {
        self.kept.clone_from(&self.cap)
    }
    /// Begins again with what was kept. False: nothing was.
    pub fn again(&mut self) -> bool {
        if self.kept.len() != self.cap.len() || self.kept.is_empty() {
            return false;
        }
        self.cap.clone_from(&self.kept);
        self.end.fill(0.0);
        true
    }
    /// What it costs when a place is on the far side (below 0: when it is on the near one).
    pub fn cost(&mut self, p: usize, far: f32) {
        self.end[p] += far
    }
    /// What it costs when `p` is on the near side and the place beside it on the far one (`there`), and the other way round.
    pub fn pair(&mut self, p: usize, d: usize, there: f32, here: f32) {
        let q = self.near[p][d] as usize;
        self.cap[p][d] += there;
        self.cap[q][back(d)] += here
    }
    /// Whether every place is on the far side.
    pub fn solve(&mut self) -> Vec<bool> {
        let n = self.near.len();
        self.tree.fill(FREE);
        self.parent.fill(NONE);
        self.stamp.fill(0);
        self.far.fill(0);
        let mut live: VecDeque<u32> = VecDeque::new();
        for p in 0..n {
            if self.end[p] != 0.0 {
                self.tree[p] = if self.end[p] > 0.0 { NEAR } else { FAR };
                self.parent[p] = ROOT;
                self.far[p] = 1;
                live.push_back(p as u32)
            }
        }
        let mut time = 0u32;
        let mut orphans: Vec<u32> = vec![];
        while let Some(&p) = live.front() {
            let p = p as usize;
            if self.tree[p] == FREE {
                live.pop_front();
                continue;
            }
            // grow
            let mut met = None;
            for d in 0..4 {
                let q = self.near[p][d];
                if q == u32::MAX {
                    continue;
                }
                let q = q as usize;
                let flows = if self.tree[p] == NEAR { self.cap[p][d] } else { self.cap[q][back(d)] };
                if flows <= 1e-9 {
                    continue;
                }
                if self.tree[q] == FREE {
                    (self.tree[q], self.parent[q]) = (self.tree[p], back(d) as u8);
                    (self.stamp[q], self.far[q]) = (self.stamp[p], self.far[p] + 1);
                    live.push_back(q as u32)
                } else if self.tree[q] != self.tree[p] {
                    met = Some(if self.tree[p] == NEAR { (p, d, q) } else { (q, back(d), p) });
                    break;
                }
            }
            let Some((a, d, b)) = met else {
                live.pop_front();
                continue;
            };
            // what fits through the whole way
            let mut most = self.cap[a][d];
            let mut x = a;
            while self.parent[x] != ROOT {
                let k = self.parent[x] as usize;
                let q = self.near[x][k] as usize;
                most = most.min(self.cap[q][back(k)]);
                x = q
            }
            most = most.min(self.end[x]);
            let mut x = b;
            while self.parent[x] != ROOT {
                let k = self.parent[x] as usize;
                most = most.min(self.cap[x][k]);
                x = self.near[x][k] as usize
            }
            most = most.min(-self.end[x]);
            self.cap[a][d] -= most;
            self.cap[b][back(d)] += most;
            let mut x = a;
            while self.parent[x] != ROOT {
                let k = self.parent[x] as usize;
                let q = self.near[x][k] as usize;
                self.cap[x][k] += most;
                self.cap[q][back(k)] -= most;
                if self.cap[q][back(k)] <= 1e-9 {
                    self.parent[x] = ORPHAN;
                    orphans.push(x as u32)
                }
                x = q
            }
            self.end[x] -= most;
            if self.end[x] <= 1e-9 {
                self.end[x] = 0.0;
                self.parent[x] = ORPHAN;
                orphans.push(x as u32)
            }
            let mut x = b;
            while self.parent[x] != ROOT {
                let k = self.parent[x] as usize;
                let q = self.near[x][k] as usize;
                self.cap[q][back(k)] += most;
                self.cap[x][k] -= most;
                if self.cap[x][k] <= 1e-9 {
                    self.parent[x] = ORPHAN;
                    orphans.push(x as u32)
                }
                x = q
            }
            self.end[x] += most;
            if self.end[x] >= -1e-9 {
                self.end[x] = 0.0;
                self.parent[x] = ORPHAN;
                orphans.push(x as u32)
            }
            // places whose way to the root is gone
            time += 1;
            while let Some(p) = orphans.pop() {
                let p = p as usize;
                let side = self.tree[p];
                let (mut best, mut least) = (NONE, u32::MAX);
                for d in 0..4 {
                    let q = self.near[p][d];
                    if q == u32::MAX {
                        continue;
                    }
                    let q = q as usize;
                    let flows = if side == NEAR { self.cap[q][back(d)] } else { self.cap[p][d] };
                    if self.tree[q] != side || flows <= 1e-9 {
                        continue;
                    }
                    if let Some(far) = self.rooted(q, time) {
                        if far < least {
                            (best, least) = (d as u8, far)
                        }
                    }
                }
                if best != NONE {
                    self.parent[p] = best;
                    (self.stamp[p], self.far[p]) = (time, least + 1);
                    continue;
                }
                for d in 0..4 {
                    let q = self.near[p][d];
                    if q == u32::MAX {
                        continue;
                    }
                    let q = q as usize;
                    if self.tree[q] != side {
                        continue;
                    }
                    let flows = if side == NEAR { self.cap[q][back(d)] } else { self.cap[p][d] };
                    if flows > 1e-9 {
                        live.push_back(q as u32)
                    }
                    if self.parent[q] < 4 && self.near[q][self.parent[q] as usize] as usize == p {
                        self.parent[q] = ORPHAN;
                        orphans.push(q as u32)
                    }
                }
                (self.tree[p], self.parent[p]) = (FREE, NONE)
            }
        }
        self.tree.iter().map(|t| *t == FAR).collect()
    }
    /// How far a place is from its root, when it still has one.
    fn rooted(&mut self, q: usize, time: u32) -> Option<u32> {
        let (mut x, mut d) = (q, 0);
        let end = loop {
            if self.stamp[x] == time && self.parent[x] < ORPHAN {
                break d + self.far[x];
            }
            match self.parent[x] {
                ROOT => {
                    (self.stamp[x], self.far[x]) = (time, 1);
                    break d + 1;
                }
                ORPHAN | NONE => return None,
                k => x = self.near[x][k as usize] as usize,
            }
            d += 1;
            if d > self.near.len() as u32 {
                return None;
            }
        };
        // (written down on the way, so that it is not walked again)
        let (mut x, mut far) = (q, end);
        while self.stamp[x] != time {
            (self.stamp[x], self.far[x]) = (time, far);
            far -= 1;
            x = self.near[x][self.parent[x] as usize] as usize
        }
        Some(end)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::Rng;
    /// What every way of parting a small grid costs, beside what is found.
    #[test]
    fn the_cut_is_the_smallest_there_is() {
        let (w, h) = (4usize, 4usize);
        let mut rng = Rng::new(7);
        let near: Vec<[u32; 4]> = (0..w * h)
            .map(|i| { let (x, y) = (i % w, i / w); [if x + 1 < w { i as u32 + 1 } else { u32::MAX }, if x > 0 { i as u32 - 1 } else { u32::MAX }, if y + 1 < h { (i + w) as u32 } else { u32::MAX }, if y > 0 { (i - w) as u32 } else { u32::MAX }] })
            .collect();
        for _ in 0..40 {
            let end: Vec<f32> = (0..w * h).map(|_| if rng.unit() < 0.3 { 0.0 } else { rng.unit() as f32 * 8.0 - 4.0 }).collect();
            let pairs: Vec<(usize, usize, f32, f32)> = (0..w * h).flat_map(|p| [0usize, 2].map(|d| (p, d))).filter(|(p, d)| near[*p][*d] != u32::MAX).map(|(p, d)| (p, d, rng.unit() as f32 * 2.0, rng.unit() as f32 * 2.0)).collect();
            let price = |far: &dyn Fn(usize) -> bool| -> f32 {
                let one: f32 = (0..w * h).map(|p| if far(p) { end[p].max(0.0) } else { (-end[p]).max(0.0) }).sum();
                one + pairs.iter().map(|(p, d, a, b)| match (far(*p), far(near[*p][*d] as usize)) { (false, true) => *a, (true, false) => *b, _ => 0.0 }).sum::<f32>()
            };
            let mut c = Cut::new(near.clone());
            (0..w * h).for_each(|p| c.cost(p, end[p]));
            pairs.iter().for_each(|(p, d, a, b)| c.pair(*p, *d, *a, *b));
            let v = c.solve();
            let found = price(&|p| v[p]);
            let best = (0..1u32 << 16).map(|m| price(&|p| m >> p & 1 == 1)).fold(f32::MAX, f32::min);
            assert!(found < best + 1e-3, "{found} where {best} is possible");
        }
    }
}
