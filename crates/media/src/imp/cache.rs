//! Global decoded-frame cache: one LRU over all sources with a byte budget. Frames inside a registered playback window are never evicted.
//! The lock is held for hash lookups and list splicing only; evicted frames are released after it is dropped.
use crate::{FrameRef, cache::Stats};
use parking_lot::Mutex;
use pn_base::sys;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;

#[derive(Default)]
struct Mix(u64);
impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        for c in b {
            self.write_u64(*c as u64)
        }
    }
    fn write_u32(&mut self, v: u32) {
        self.write_u64(v as u64)
    }
    fn write_i64(&mut self, v: i64) {
        self.write_u64(v as u64)
    }
    fn write_u64(&mut self, v: u64) {
        let x = (self.0.rotate_left(23) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = x ^ x >> 32
    }
}
type Key = (u32, i64);
const NIL: u32 = u32::MAX;
struct Node {
    key: Key,
    frame: FrameRef,
    bytes: u64,
    /// Of camera RAW.
    photo: Option<Photo>,
    prev: u32,
    next: u32,
}
/// Developed photos have this part of the budget (about seventeen of 60 megapixels at the size of a viewer, where there are 48 GB: 0.86 GB of 12; with 16 GB
/// 0.29 GB): going back to those that were looked at a moment ago costs nothing, and some hundreds that were looked at are no reason to hold them all.
const PHOTOS: u64 = 14;
/// One developed larger than a viewer ever shows a photo whole (a 5K display at twice its points is 118 MB), or than a third of that part, is one of these many
/// that are kept beside it: those seen at 100 % would push out all of those at the size of a viewer.
const WHOLE: usize = 2;
const LARGER: u64 = 128 << 20;
/// So many of those that stand in for one are kept: nobody needs them when it is developed, and they are there again in no time.
const STAND_INS: usize = 6;
/// So many are kept, however large they are: the one that is looked at, and those beside it.
const FEW: usize = 4;
/// A picture of camera RAW.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Photo {
    Developed,
    /// What its camera made of it, until it is developed.
    StandsIn,
}
struct Window {
    src: u32,
    stream: u64,
    lo: i64,
    hi: i64,
}
struct Inner {
    map: HashMap<Key, u32, BuildHasherDefault<Mix>>,
    nodes: Vec<Option<Node>>,
    free: Vec<u32>,
    /// Most / least recently used.
    head: u32,
    tail: u32,
    bytes: u64,
    budget: u64,
    /// What decoders keep for themselves (`lines`): it is of the same budget.
    beside: u64,
    /// `pressure::level`: the budget is halved so often.
    pressure: u8,
    windows: Vec<Window>,
    stats: Stats,
}
pub struct Cache(Mutex<Inner>);
pub fn cache() -> &'static Cache {
    static C: OnceLock<Cache> = OnceLock::new();
    C.get_or_init(Cache::new)
}
pub fn default_budget() -> u64 {
    (sys::physical_memory() / 4).min(12 << 30)
}
impl Inner {
    fn unlink(&mut self, i: u32) {
        let (p, n) = {
            let x = self.nodes[i as usize].as_ref().unwrap();
            (x.prev, x.next)
        };
        if p == NIL {
            self.head = n
        } else {
            self.nodes[p as usize].as_mut().unwrap().next = n
        }
        if n == NIL { self.tail = p } else { self.nodes[n as usize].as_mut().unwrap().prev = p }
    }
    fn push_front(&mut self, i: u32) {
        let h = self.head;
        {
            let x = self.nodes[i as usize].as_mut().unwrap();
            x.prev = NIL;
            x.next = h
        }
        if h == NIL {
            self.tail = i
        } else {
            self.nodes[h as usize].as_mut().unwrap().prev = i
        }
        self.head = i;
    }
    fn touch(&mut self, i: u32) {
        if self.head != i {
            self.unlink(i);
            self.push_front(i)
        }
    }
    fn remove(&mut self, i: u32) -> FrameRef {
        self.unlink(i);
        let n = self.nodes[i as usize].take().unwrap();
        self.map.remove(&n.key);
        self.free.push(i);
        self.bytes -= n.bytes;
        n.frame
    }
    fn protected(&self, k: Key) -> bool {
        self.windows.iter().any(|w| w.src == k.0 && (w.lo..=w.hi).contains(&k.1))
    }
    fn limit(&self) -> u64 {
        (self.budget >> self.pressure).saturating_sub(self.beside)
    }
    /// Evict from the cold end until within budget; protected frames are moved to the warm end instead.
    fn shrink(&mut self, out: &mut Vec<FrameRef>) {
        let mut spared = 0;
        while self.bytes > self.limit() && self.tail != NIL && spared <= self.map.len() {
            let t = self.tail;
            let k = self.nodes[t as usize].as_ref().unwrap().key;
            if self.protected(k) {
                self.touch(t);
                spared += 1;
                continue;
            }
            out.push(self.remove(t));
            self.stats.evicted += 1;
        }
    }
}
impl Cache {
    fn new() -> Cache {
        Cache(Mutex::new(Inner {
            map: HashMap::default(),
            nodes: vec![],
            free: vec![],
            head: NIL,
            tail: NIL,
            bytes: 0,
            budget: default_budget(),
            beside: 0,
            pressure: crate::pressure::level(),
            windows: vec![],
            stats: Stats::default(),
        }))
    }
    /// Lookup that counts as a use.
    pub fn get(&self, src: u32, idx: i64) -> Option<FrameRef> {
        let mut g = self.0.lock();
        match g.map.get(&(src, idx)).copied() {
            Some(i) => {
                g.touch(i);
                g.stats.hits += 1;
                g.nodes[i as usize].as_ref().map(|n| n.frame.clone())
            }
            None => {
                g.stats.misses += 1;
                None
            }
        }
    }
    /// Lookup without statistics or promotion.
    pub fn peek(&self, src: u32, idx: i64) -> Option<FrameRef> {
        let g = self.0.lock();
        g.map.get(&(src, idx)).and_then(|i| g.nodes[*i as usize].as_ref().map(|n| n.frame.clone()))
    }
    /// Nearest cached frame within `max` of idx, exact first.
    pub fn near(&self, src: u32, idx: i64, max: i64) -> Option<FrameRef> {
        let mut g = self.0.lock();
        for d in 0..=max {
            for i in [idx - d, idx + d] {
                if let Some(n) = g.map.get(&(src, i)).copied() {
                    g.touch(n);
                    g.stats.hits += 1;
                    return g.nodes[n as usize].as_ref().map(|n| n.frame.clone());
                }
                if d == 0 {
                    break;
                }
            }
        }
        g.stats.misses += 1;
        None
    }
    /// First index of the sequence for which no frame is cached and `skip` is false.
    pub fn first_missing(&self, src: u32, seq: impl Iterator<Item = i64>, mut skip: impl FnMut(i64) -> bool) -> Option<i64> {
        let g = self.0.lock();
        let mut seq = seq;
        seq.find(|i| !g.map.contains_key(&(src, *i)) && !skip(*i))
    }
    pub fn contains(&self, src: u32, idx: i64) -> bool {
        self.0.lock().map.contains_key(&(src, idx))
    }
    pub fn insert(&self, src: u32, idx: i64, frame: FrameRef) {
        let bytes = frame.bytes().max(1);
        let mut out = vec![];
        {
            let mut g = self.0.lock();
            g.stats.decoded += 1;
            if let Some(i) = g.map.get(&(src, idx)).copied() {
                out.push(g.remove(i))
            }
            let i = g.free.pop().unwrap_or_else(|| {
                g.nodes.push(None);
                g.nodes.len() as u32 - 1
            });
            g.nodes[i as usize] = Some(Node { key: (src, idx), frame, bytes, photo: None, prev: NIL, next: NIL });
            g.map.insert((src, idx), i);
            g.bytes += bytes;
            g.push_front(i);
            g.shrink(&mut out);
        }
        drop(out);
    }
    /// A picture of camera RAW; those that nobody looked at for longest go.
    pub fn insert_photo(&self, src: u32, idx: i64, frame: FrameRef, kind: Photo) {
        self.insert(src, idx, frame);
        let mut out = vec![];
        {
            let mut g = self.0.lock();
            if let Some(i) = g.map.get(&(src, idx)).copied() {
                g.nodes[i as usize].as_mut().unwrap().photo = Some(kind)
            }
            let most = g.limit() / PHOTOS;
            let (mut at, mut bytes, mut n, mut whole) = (g.head, 0, 0, 0);
            while at != NIL {
                let x = g.nodes[at as usize].as_ref().unwrap();
                let (i, next) = (at, x.next);
                if x.photo == Some(kind) {
                    let gone = if kind == Photo::Developed && x.bytes > (most / 3).min(LARGER) {
                        whole += 1;
                        whole > WHOLE
                    } else {
                        bytes += x.bytes;
                        n += 1;
                        if kind == Photo::StandsIn { n > STAND_INS } else { bytes > most && n > FEW }
                    };
                    if gone {
                        out.push(g.remove(i))
                    }
                }
                at = next
            }
        }
        drop(out)
    }
    /// Register (or clear) the window of frames a playback stream needs.
    pub fn set_window(&self, src: u32, stream: u64, w: Option<(i64, i64)>) {
        let mut g = self.0.lock();
        match (g.windows.iter().position(|x| x.src == src && x.stream == stream), w) {
            (Some(i), Some((lo, hi))) => {
                g.windows[i].lo = lo;
                g.windows[i].hi = hi
            }
            (Some(i), None) => {
                g.windows.swap_remove(i);
            }
            (None, Some((lo, hi))) => g.windows.push(Window { src, stream, lo, hi }),
            (None, None) => {}
        }
    }
    pub fn clear_windows(&self, src: u32) {
        self.0.lock().windows.retain(|w| w.src != src)
    }
    pub fn window_count(&self) -> usize {
        self.0.lock().windows.len()
    }
    /// How many frames of this size one window may hold: all windows together never claim more than 3/4 of the budget.
    pub fn allowance(&self, frame_bytes: u64, windows: usize) -> i64 {
        let g = self.0.lock();
        ((g.limit() / 4 * 3) / windows.max(1) as u64 / frame_bytes.max(1)).max(4) as i64
    }
    pub fn clear(&self) {
        let mut out = vec![];
        {
            let mut g = self.0.lock();
            while g.tail != NIL {
                let t = g.tail;
                out.push(g.remove(t))
            }
            g.nodes.clear();
            g.free.clear();
        }
        drop(out);
    }
    pub fn remove(&self, src: u32, idx: i64) {
        let mut g = self.0.lock();
        let out = g.map.get(&(src, idx)).copied().map(|i| g.remove(i));
        drop(g);
        drop(out);
    }
    /// Frames of a source that are not what its file holds.
    pub fn remove_concealed(&self, src: u32) {
        let mut g = self.0.lock();
        let v: Vec<u32> = g
            .map
            .iter()
            .filter(|(k, i)| k.0 == src && g.nodes[**i as usize].as_ref().is_some_and(|n| n.frame.concealed))
            .map(|x| *x.1)
            .collect();
        let out: Vec<_> = v.into_iter().map(|i| g.remove(i)).collect();
        drop(g);
        drop(out);
    }
    /// How much decoders may keep for themselves, all together: a quarter of the budget.
    pub fn room_beside(&self) -> u64 {
        let mut g = self.0.lock();
        (g.budget >> g.pressure) / 4
    }
    /// What decoders keep for themselves now.
    pub fn set_beside(&self, bytes: u64) {
        let mut out = vec![];
        {
            let mut g = self.0.lock();
            g.beside = bytes;
            g.shrink(&mut out)
        }
        drop(out);
    }
    /// 0 restores the default.
    pub fn set_budget(&self, bytes: u64) {
        let mut out = vec![];
        {
            let mut g = self.0.lock();
            g.budget = if bytes == 0 { default_budget() } else { bytes.max(32 << 20) };
            g.shrink(&mut out)
        }
        drop(out);
    }
    pub fn set_pressure(&self, level: u8) {
        let mut out = vec![];
        {
            let mut g = self.0.lock();
            g.pressure = level;
            g.shrink(&mut out)
        }
        drop(out);
    }
    pub fn stats(&self) -> Stats {
        let g = self.0.lock();
        Stats { bytes: g.bytes + g.beside, budget: g.budget, frames: g.map.len() as u64, ..g.stats }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;
    /// Photos that were looked at have a fourteenth of the budget, those used last; what else is there stays, and so do the four last ones. Of those that are each more than a
    /// third of it (seen at 100 %) the last two are kept beside them, and push none of them out. What stood in for photos goes by itself, and takes none of them away.
    #[test]
    fn photos_have_a_part_of_it() {
        let frame = |side: u32| {
            let planes = vec![pn_gpu::gpu().background.texture(side, side, pn_gpu::fmt::RGBA16F)];
            Arc::new(VideoFrame { pb: PixelBuffer::new(16, 16, pn_gpu::fourcc(b"l64r")).unwrap().freeze(), index: 0, pts: Time::ZERO, dur: Time(1), crop: [0.0; 4], layout: Layout::Rgba, color: Default::default(), planes, concealed: false })
        };
        let c = Cache::new();
        // (how much memory others on this Mac leave is none of it)
        c.set_pressure(0);
        c.set_budget(32 << 20);
        // half a megabyte each
        (0..20).for_each(|i| c.insert(1, i, frame(256)));
        for i in 0..40 {
            c.insert_photo(2, i, frame(256), Photo::Developed);
            // (one that is looked at again and again)
            assert!(c.get(2, 0).is_some())
        }
        let there = |src: u32, n: i64| (0..n).filter(|i| c.contains(src, *i)).collect::<Vec<_>>();
        // (32 MB: a fourteenth is 2.3 MB, four of half a megabyte)
        assert_eq!(there(2, 40), std::iter::once(0).chain(37..40).collect::<Vec<_>>());
        assert_eq!(there(1, 20).len(), 20);
        (0..9).for_each(|i| c.insert_photo(4, i, frame(256), Photo::StandsIn));
        assert_eq!((there(4, 9), there(2, 40).len(), there(1, 20).len()), ((3..9).collect(), 4, 20));
        // seen at 100 % in between (5.8 MB each): the last two of those, and all of the others still
        for i in 0..6 {
            c.insert_photo(5, i, frame(850), Photo::Developed);
        }
        assert_eq!((there(5, 6), there(2, 40).len()), (vec![4, 5], 4));
        c.clear();
        (0..6).for_each(|i| c.insert_photo(3, i, frame(850), Photo::Developed));
        assert_eq!(there(3, 6), [4, 5]);
    }
}
