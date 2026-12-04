//! Bits as they lie in a packet: from the lowest of a byte on (2.1.4).

#[derive(Clone)]
pub struct Bits<'a> {
    d: &'a [u8],
    at: usize,
}
/// The packet is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End;

impl<'a> Bits<'a> {
    pub fn new(d: &'a [u8]) -> Bits<'a> {
        Bits { d, at: 0 }
    }
    pub fn left(&self) -> usize {
        self.d.len() * 8 - self.at
    }
    /// Up to 32 bits that come next, filled up with zeros behind the end.
    pub fn peek(&self, n: u32) -> u32 {
        let at = self.at / 8;
        let mut b = [0u8; 8];
        let have = &self.d[at.min(self.d.len())..(at + 8).min(self.d.len())];
        b[..have.len()].copy_from_slice(have);
        ((u64::from_le_bytes(b) >> (self.at % 8)) & ((1u64 << n) - 1)) as u32
    }
    pub fn skip(&mut self, n: u32) -> Result<(), End> {
        if self.left() < n as usize {
            self.at = self.d.len() * 8;
            return Err(End);
        }
        self.at += n as usize;
        Ok(())
    }
    pub fn u(&mut self, n: u32) -> Result<u32, End> {
        let v = self.peek(n);
        self.skip(n)?;
        Ok(v)
    }
    pub fn flag(&mut self) -> Result<bool, End> {
        Ok(self.u(1)? == 1)
    }
}
/// Bits that a number takes (9.2.1).
pub fn ilog(v: u32) -> u32 {
    32 - v.leading_zeros()
}
