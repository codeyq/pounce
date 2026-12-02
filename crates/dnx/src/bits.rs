// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
/// Most significant bit first reader with a 64-bit reservoir. Past the end it supplies zeros and goes on counting, so a decoder runs on without checks
/// and asks `overrun` when it is done. Copied into locals by the hot loop; nothing there takes its address, so that it lives in registers.
#[derive(Copy, Clone)]
pub(crate) struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    /// The next bits, left-aligned; below the `n` valid ones lies a copy of what the next refill brings, or zeros.
    buf: u64,
    n: u32,
}
impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Bits { data, pos: 0, buf: 0, n: 0 }
    }
    /// At least 56 valid bits afterwards.
    #[inline(always)]
    pub fn refill(&mut self) {
        if let Some(w) = self.data.get(self.pos..self.pos + 8).and_then(|w| w.first_chunk::<8>()) {
            self.buf |= u64::from_be_bytes(*w) >> self.n;
            self.pos += ((63 - self.n) >> 3) as usize;
            self.n |= 56;
        } else {
            *self = self.refill_tail();
        }
    }
    #[cold]
    #[inline(never)]
    fn refill_tail(mut self) -> Self {
        while self.n < 56 {
            let b = self.data.get(self.pos).copied().unwrap_or(0);
            self.buf |= (b as u64) << (56 - self.n);
            self.pos += 1;
            self.n += 8;
        }
        self
    }
    /// The next `k` bits (1..=32) without consuming them.
    #[inline(always)]
    pub fn peek(&self, k: u32) -> u32 {
        (self.buf >> (64 - k)) as u32
    }
    /// Consumes `k` bits; the caller refilled for them.
    #[inline(always)]
    pub fn skip(&mut self, k: u32) {
        self.buf <<= k & 63;
        self.n = self.n.wrapping_sub(k);
    }
    #[inline(always)]
    pub fn take(&mut self, k: u32) -> u32 {
        let v = self.peek(k);
        self.skip(k);
        v
    }
    pub fn consumed_bits(&self) -> usize {
        self.pos * 8 - self.n as usize
    }
    pub fn overrun(&self) -> bool {
        self.consumed_bits() > self.data.len() * 8
    }
    /// Whole bytes left after the current one, as slices of the data.
    pub fn rest(&self) -> &'a [u8] {
        self.data.get(self.consumed_bits().div_ceil(8)..).unwrap_or(&[])
    }
}
