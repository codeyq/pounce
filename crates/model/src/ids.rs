//! Tables and sets of ids and of other short keys. An edit asks thousands of them: one multiplication a key, with a secret of this process, so that no
//! file can aim at it.
use pn_base::hash64;
use std::hash::{BuildHasher, Hasher};
use std::sync::OnceLock;

pub(crate) type HashMap<K, V> = std::collections::HashMap<K, V, Quick>;
pub(crate) type HashSet<K> = std::collections::HashSet<K, Quick>;

#[derive(Copy, Clone)]
pub(crate) struct Quick(u64);
impl Default for Quick {
    fn default() -> Quick {
        static SECRET: OnceLock<u64> = OnceLock::new();
        Quick(*SECRET.get_or_init(|| std::hash::RandomState::new().hash_one(1u64)))
    }
}
impl BuildHasher for Quick {
    type Hasher = QuickHasher;
    fn build_hasher(&self) -> QuickHasher {
        QuickHasher(self.0)
    }
}
pub(crate) struct QuickHasher(u64);
impl Hasher for QuickHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0 = hash64(bytes, self.0);
    }
    fn write_u64(&mut self, x: u64) {
        let m = (x ^ self.0) as u128 * 0x9e37_79b9_7f4a_7c15u128;
        self.0 = (m as u64) ^ (m >> 64) as u64;
    }
    fn write_u8(&mut self, x: u8) {
        self.write_u64(x as u64)
    }
    fn write_u32(&mut self, x: u32) {
        self.write_u64(x as u64)
    }
    fn write_i64(&mut self, x: i64) {
        self.write_u64(x as u64)
    }
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64)
    }
    fn write_isize(&mut self, x: isize) {
        self.write_u64(x as u64)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Ids that follow each other, and pairs of them, lie apart in tables of every size, and one secret differs from another.
    #[test]
    fn neighbours_lie_apart() {
        for n in [100u64, 5_000, 100_000] {
            let spread = |of: &dyn Fn(u64) -> u64| {
                let mask = (n * 2).next_power_of_two() - 1;
                let (mut low, mut top) = (std::collections::HashSet::new(), std::collections::HashSet::new());
                (0..n).for_each(|i| {
                    let h = of(i);
                    low.insert(h & mask);
                    top.insert((h >> 57, h & mask));
                });
                (low.len(), top.len())
            };
            let q = Quick::default();
            for (low, top) in [spread(&|i| q.hash_one(i + 1)), spread(&|i| q.hash_one((i, i + 1))), spread(&|i| q.hash_one(i * 4096))] {
                assert!(low as u64 > n / 2 && top as u64 > n * 9 / 10, "{n}: {low}, {top}");
            }
        }
        let same = (0..1000u64).filter(|i| Quick(1).hash_one(i) == Quick(2).hash_one(i)).count();
        assert!(same < 3, "{same}");
    }
}
