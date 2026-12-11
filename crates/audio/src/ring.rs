//! Lock-free plumbing between the mix thread and the realtime callback, in safe Rust: stereo frames travel as single 64-bit atomics.
use std::sync::atomic::{AtomicU64, Ordering::*, fence};

/// Single-producer single-consumer ring of stereo frames with absolute frame indices.
pub(crate) struct Ring {
    buf: Box<[AtomicU64]>,
    write: AtomicU64,
    read: AtomicU64,
}
impl Ring {
    pub fn new(frames: usize) -> Ring {
        Ring {
            buf: (0..frames.next_power_of_two()).map(|_| AtomicU64::new(0)).collect(),
            write: AtomicU64::new(0),
            read: AtomicU64::new(0),
        }
    }
    pub fn capacity(&self) -> u64 {
        self.buf.len() as u64
    }
    pub fn written(&self) -> u64 {
        self.write.load(Acquire)
    }
    pub fn consumed(&self) -> u64 {
        self.read.load(Acquire)
    }
    /// Producer: appends frames; the caller checks the space.
    pub fn push(&self, l: &[f32], r: &[f32]) {
        let w = self.write.load(Relaxed);
        let m = self.buf.len() as u64 - 1;
        for (i, (l, r)) in l.iter().zip(r).enumerate() {
            self.buf[((w + i as u64) & m) as usize].store((l.to_bits() as u64) << 32 | r.to_bits() as u64, Relaxed);
        }
        self.write.store(w + l.len() as u64, Release);
    }
    /// Consumer: frame at an absolute index known to be written.
    #[inline]
    pub fn get(&self, i: u64) -> [f32; 2] {
        let v = self.buf[(i & (self.buf.len() as u64 - 1)) as usize].load(Relaxed);
        [f32::from_bits((v >> 32) as u32), f32::from_bits(v as u32)]
    }
    pub fn set_consumed(&self, i: u64) {
        self.read.store(i, Release)
    }
}

/// A small value that is read without locks. Whoever writes it waits for another one who does.
pub(crate) struct Cell3 {
    ver: AtomicU64,
    v: [AtomicU64; 3],
}
impl Cell3 {
    pub fn new(v: [u64; 3]) -> Cell3 {
        Cell3 { ver: AtomicU64::new(0), v: v.map(AtomicU64::new) }
    }
    pub fn set(&self, v: [u64; 3]) {
        // (two who write at once would leave it odd, and whoever reads it would wait for ever)
        let mut k = self.ver.load(Relaxed);
        loop {
            match k & 1 == 0 {
                true => match self.ver.compare_exchange_weak(k, k + 1, Acquire, Relaxed) {
                    Ok(_) => break,
                    Err(now) => k = now,
                },
                false => {
                    std::hint::spin_loop();
                    k = self.ver.load(Relaxed)
                }
            }
        }
        fence(Release);
        for (a, b) in self.v.iter().zip(v) {
            a.store(b, Relaxed);
        }
        self.ver.store(k + 2, Release);
    }
    pub fn get(&self) -> [u64; 3] {
        loop {
            let k = self.ver.load(Acquire);
            if k & 1 == 0 {
                let v = std::array::from_fn(|i| self.v[i].load(Relaxed));
                fence(Acquire);
                if self.ver.load(Relaxed) == k {
                    return v;
                }
            }
            std::hint::spin_loop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    /// Many write and many read: nobody waits for ever, and nothing is half of one value and half of another.
    #[test]
    fn a_cell_that_many_write() {
        let c = Arc::new(Cell3::new([0; 3]));
        let all: Vec<_> = (0..8u64).map(|k| {
            let c = c.clone();
            std::thread::spawn(move || for i in 0..40_000u64 {
                if k < 5 {
                    let v = k << 32 | i;
                    c.set([v; 3])
                } else {
                    let v = c.get();
                    assert!(v[0] == v[1] && v[1] == v[2], "{v:?}")
                }
            })
        }).collect();
        all.into_iter().for_each(|t| t.join().unwrap());
        assert_eq!(c.ver.load(Relaxed), 5 * 40_000 * 2);
    }
    #[test]
    fn ring_keeps_order_across_threads() {
        let r = Arc::new(Ring::new(1000));
        let w = r.clone();
        let t = std::thread::spawn(move || {
            let mut n = 0u64;
            while n < 200_000 {
                if w.written() - w.consumed() + 64 <= w.capacity() {
                    let l: Vec<f32> = (0..64).map(|i| (n + i) as f32).collect();
                    let x: Vec<f32> = l.iter().map(|v| -v).collect();
                    w.push(&l, &x);
                    n += 64;
                } else {
                    std::thread::yield_now();
                }
            }
        });
        let mut i = 0u64;
        while i < 200_000 {
            while i < r.written() {
                assert_eq!(r.get(i), [i as f32, -(i as f32)]);
                i += 1;
            }
            r.set_consumed(i);
            std::thread::yield_now();
        }
        t.join().unwrap();
    }
    #[test]
    fn cell_is_never_torn() {
        let c = Arc::new(Cell3::new([0; 3]));
        let w = c.clone();
        let t = std::thread::spawn(move || (1..100_000u64).for_each(|i| w.set([i, i * 2, i * 3])));
        for _ in 0..100_000 {
            let [a, b, d] = c.get();
            assert!(b == a * 2 && d == a * 3);
        }
        t.join().unwrap();
    }
}
