//! Pictures kept in memory, packed: what was played a moment ago plays again without being made again, and what will be shown next is there before
//! it is due. Bounded by bytes; what was used longest ago goes.
use super::pack::Packed;
use parking_lot::Mutex;
use pn_base::sys;
use pn_render::identity::Key;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::*};

#[derive(Default)]
struct Map {
    map: HashMap<Key, (Packed, u64)>,
    bytes: u64,
    tick: u64,
}
pub struct Ram {
    m: Mutex<Map>,
    budget: AtomicU64,
    pub hits: AtomicU64,
    pub misses: AtomicU64,
    /// Counts changes of what is there.
    pub rev: AtomicU64,
}
/// A sixteenth of the memory of the machine, between half a gigabyte and four.
pub fn automatic() -> u64 {
    (sys::physical_memory() / 16).clamp(512 << 20, 4 << 30)
}
impl Default for Ram {
    fn default() -> Ram {
        Ram { m: Mutex::default(), budget: automatic().into(), hits: 0.into(), misses: 0.into(), rev: 0.into() }
    }
}
impl Ram {
    pub fn set_budget(&self, bytes: u64) {
        self.budget.store(bytes, Relaxed);
        self.shrink(&mut self.m.lock())
    }
    pub fn budget(&self) -> u64 {
        self.budget.load(Relaxed)
    }
    pub fn bytes(&self) -> u64 {
        self.m.lock().bytes
    }
    pub fn len(&self) -> usize {
        self.m.lock().map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn has(&self, k: Key) -> bool {
        self.m.lock().map.contains_key(&k)
    }
    pub fn get(&self, k: Key) -> Option<Packed> {
        let mut g = self.m.lock();
        g.tick += 1;
        let now = g.tick;
        let hit = g.map.get_mut(&k).map(|e| {
            e.1 = now;
            e.0.clone()
        });
        match hit {
            Some(_) => self.hits.fetch_add(1, Relaxed),
            None => self.misses.fetch_add(1, Relaxed),
        };
        hit
    }
    pub fn put(&self, k: Key, p: Packed) {
        let mut g = self.m.lock();
        g.tick += 1;
        let (now, b) = (g.tick, p.bytes());
        if b > self.budget() {
            return;
        }
        g.bytes += b;
        if let Some((o, _)) = g.map.insert(k, (p, now)) {
            g.bytes -= o.bytes()
        }
        self.shrink(&mut g);
        drop(g);
        self.rev.fetch_add(1, Relaxed);
    }
    fn shrink(&self, g: &mut Map) {
        let budget = self.budget();
        if g.bytes <= budget {
            return;
        }
        // an eighth at once, so that not every picture looks for victims
        let to = budget - budget / 8;
        let mut v: Vec<(u64, Key)> = g.map.iter().map(|(k, e)| (e.1, *k)).collect();
        v.sort_unstable();
        for (_, k) in v {
            if g.bytes <= to {
                break;
            }
            if let Some((p, _)) = g.map.remove(&k) {
                g.bytes -= p.bytes()
            }
        }
        self.rev.fetch_add(1, Relaxed);
    }
    pub fn clear(&self) {
        let mut g = self.m.lock();
        g.map.clear();
        g.bytes = 0;
        drop(g);
        self.rev.fetch_add(1, Relaxed);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_gpu::{fmt, gpu};
    #[test]
    fn it_stays_within_its_budget() {
        let q = &gpu().background;
        let mut s = 1u64;
        let px: Vec<u16> = (0..64 * 64 * 4)
            .map(|_| {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
                (s >> 50) as u16
            })
            .collect();
        let p = super::super::pack::pack(q, &q.texture_from(64, 64, fmt::RGBA16F, bytemuck::cast_slice(&px))).unwrap();
        let r = Ram::default();
        r.set_budget(p.bytes() * 16);
        for i in 0..16 {
            r.put(Key([i, 0]), p.clone())
        }
        assert!(r.get(Key([0, 0])).is_some());
        r.put(Key([16, 0]), p.clone());
        // the one that was used stays, the next oldest went
        assert!(r.has(Key([0, 0])) && !r.has(Key([1, 0])) && r.bytes() <= r.budget());
        assert_eq!((r.hits.load(Relaxed), r.get(Key([1, 0])).is_none(), r.misses.load(Relaxed)), (1, true, 1));
        r.set_budget(p.bytes() - 1);
        assert!(r.is_empty());
        r.put(Key([1, 0]), p.clone());
        assert!(r.is_empty(), "larger than all of it");
    }
}
