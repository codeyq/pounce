//! Shelf-packed texture atlas with least-recently-used shelf eviction. CPU side only: the renderer uploads `take_uploads`.
use crate::text::KeyMap;

/// Frames a shelf must be unused before its pixels may be overwritten (more than the number of frames in flight).
const SAFE_FRAMES: u64 = 4;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Slot {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    /// Offset of the bitmap from the pen position.
    pub left: i16,
    pub top: i16,
    shelf: u16,
}
struct Shelf {
    y: u32,
    h: u32,
    x: u32,
    used: u64,
    keys: Vec<u64>,
}
pub struct Atlas {
    pub w: u32,
    pub h: u32,
    bpp: usize,
    max: u32,
    data: Vec<u8>,
    shelves: Vec<Shelf>,
    map: KeyMap<u64, Option<Slot>>,
    next_y: u32,
    frame: u64,
    dirty: Vec<[u32; 4]>,
    /// Changes whenever the texture has to be recreated.
    pub generation: u32,
}
impl Atlas {
    pub fn new(size: u32, max: u32, bpp: usize) -> Atlas {
        Atlas {
            w: size,
            h: size,
            bpp,
            max,
            data: vec![0; (size * size) as usize * bpp],
            shelves: vec![],
            map: Default::default(),
            next_y: 0,
            frame: 0,
            dirty: vec![],
            generation: 1,
        }
    }
    pub fn begin_frame(&mut self) {
        self.frame += 1
    }
    /// None = never rasterized, Some(None) = known to be empty or impossible.
    #[inline]
    pub fn get(&mut self, key: u64) -> Option<Option<Slot>> {
        let s = *self.map.get(&key)?;
        if let Some(s) = s {
            self.shelves[s.shelf as usize].used = self.frame;
        }
        Some(s)
    }
    pub fn insert_empty(&mut self, key: u64) {
        self.map.insert(key, None);
    }
    /// Copy a bitmap in. Returns None when it cannot fit.
    pub fn insert(&mut self, key: u64, w: u32, h: u32, left: i32, top: i32, px: &[u8]) -> Option<Slot> {
        let Some((x, y, shelf)) = self.alloc(w + 1, h + 1) else {
            self.map.insert(key, None);
            return None;
        };
        let row = w as usize * self.bpp;
        for r in 0..h as usize {
            let o = ((y as usize + r) * self.w as usize + x as usize) * self.bpp;
            self.data[o..o + row].copy_from_slice(&px[r * row..(r + 1) * row]);
        }
        self.dirty.push([x, y, w, h]);
        let s = Slot { x: x as u16, y: y as u16, w: w as u16, h: h as u16, left: left as i16, top: top as i16, shelf: shelf as u16 };
        self.shelves[shelf].keys.push(key);
        self.shelves[shelf].used = self.frame;
        self.map.insert(key, Some(s));
        Some(s)
    }
    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32, usize)> {
        if w > self.max || h > self.max {
            return None;
        }
        let bh = if h <= 64 { h.next_multiple_of(4) } else { h.next_multiple_of(16) };
        loop {
            if let Some(i) = self.shelves.iter().position(|s| s.h == bh && s.x + w <= self.w) {
                let s = &mut self.shelves[i];
                let x = s.x;
                s.x += w;
                return Some((x, s.y, i));
            }
            if self.next_y + bh <= self.h && w <= self.w {
                self.shelves.push(Shelf { y: self.next_y, h: bh, x: 0, used: self.frame, keys: vec![] });
                self.next_y += bh;
                continue;
            }
            if self.w < self.max {
                self.grow();
                continue;
            }
            // Full: recycle the least recently used shelf that is tall enough (prefer the exact height).
            let lru = |exact: bool, sh: &[Shelf], f: u64| {
                sh.iter()
                    .enumerate()
                    .filter(|(_, s)| s.used + SAFE_FRAMES <= f && if exact { s.h == bh } else { s.h >= bh })
                    .min_by_key(|(_, s)| (s.used, s.h))
                    .map(|(i, _)| i)
            };
            let i = lru(true, &self.shelves, self.frame).or_else(|| lru(false, &self.shelves, self.frame))?;
            for k in std::mem::take(&mut self.shelves[i].keys) {
                self.map.remove(&k);
            }
            let s = &mut self.shelves[i];
            s.x = w;
            s.used = self.frame;
            return Some((0, s.y, i));
        }
    }
    fn grow(&mut self) {
        let n = self.w * 2;
        let mut d = vec![0u8; (n * n) as usize * self.bpp];
        let row = self.w as usize * self.bpp;
        for y in 0..self.h as usize {
            let o = y * n as usize * self.bpp;
            d[o..o + row].copy_from_slice(&self.data[y * row..(y + 1) * row]);
        }
        self.data = d;
        self.w = n;
        self.h = n;
        self.generation += 1;
        self.dirty.clear();
        self.dirty.push([0, 0, n, n]);
    }
    /// Forget everything (scale or color space change).
    pub fn clear(&mut self) {
        self.map.clear();
        self.shelves.clear();
        self.next_y = 0;
        self.dirty.clear();
        self.generation += 1;
    }
    /// Regions to upload since the last call: (x, y, w, h, tightly packed pixels).
    pub fn take_uploads(&mut self) -> Vec<([u32; 4], Vec<u8>)> {
        let d = std::mem::take(&mut self.dirty);
        d.into_iter()
            .filter(|r| r[2] > 0 && r[3] > 0)
            .map(|r| {
                let row = r[2] as usize * self.bpp;
                let mut v = Vec::with_capacity(row * r[3] as usize);
                for y in 0..r[3] as usize {
                    let o = ((r[1] as usize + y) * self.w as usize + r[0] as usize) * self.bpp;
                    v.extend_from_slice(&self.data[o..o + row]);
                }
                (r, v)
            })
            .collect()
    }
    pub fn all_dirty(&mut self) {
        self.dirty.clear();
        self.dirty.push([0, 0, self.w, self.h]);
    }
    pub fn entries(&self) -> usize {
        self.map.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packs_grows_and_evicts() {
        let mut a = Atlas::new(64, 128, 1);
        a.begin_frame();
        let px = vec![7u8; 30 * 30];
        let mut slots = vec![];
        for k in 0..16 {
            slots.push(a.insert(k, 30, 30, 0, 0, &px).expect("fits after growing"));
        }
        assert_eq!((a.w, a.generation), (128, 2));
        for (i, s) in slots.iter().enumerate() {
            for t in &slots[..i] {
                assert!(s.x >= t.x + t.w || t.x >= s.x + s.w || s.y >= t.y + t.h || t.y >= s.y + s.h);
            }
        }
        // Full and everything is in use: no eviction.
        assert!(a.insert(99, 30, 30, 0, 0, &px).is_none());
        for _ in 0..6 {
            a.begin_frame();
            for k in 0..4 {
                a.get(k);
            }
        }
        assert!(a.insert(100, 30, 30, 0, 0, &px).is_some());
        // The shelf holding keys 0..4 survived, some other shelf was recycled.
        assert!(a.get(0).flatten().is_some());
        assert!((4..16).any(|k| a.get(k).is_none()));
        assert!(!a.take_uploads().is_empty());
        assert!(a.take_uploads().is_empty());
    }
}
