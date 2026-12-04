//! Numbers of files, each looked at before it is read.
use pn_base::*;

#[derive(Copy, Clone)]
pub struct Bytes<'a> {
    pub b: &'a [u8],
    pub at: usize,
}
impl<'a> Bytes<'a> {
    pub fn new(b: &'a [u8]) -> Bytes<'a> {
        Bytes { b, at: 0 }
    }
    pub fn left(&self) -> usize {
        self.b.len().saturating_sub(self.at)
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.b.len()).context("it ends too early")?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into()?)
    }
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    pub fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.array()?))
    }
    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    pub fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.array()?))
    }
    pub fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.array()?))
    }
    /// A part of the file by numbers in it.
    pub fn part(b: &'a [u8], at: u64, n: u64) -> Result<&'a [u8]> {
        let at = usize::try_from(at)?;
        let n = usize::try_from(n)?;
        let end = at.checked_add(n).filter(|e| *e <= b.len()).context("a part lies outside of the file")?;
        Ok(&b[at..end])
    }
}
/// Little-endian numbers of a whole block.
pub fn f32s(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap_or_default())).collect()
}
pub fn f64s(b: &[u8]) -> Vec<f64> {
    b.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap_or_default())).collect()
}
pub fn i32s(b: &[u8]) -> Vec<i32> {
    b.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap_or_default())).collect()
}
/// A block of LZ4 (the block format: lz4_Block_format.md, BSD), at most `most` bytes of it.
pub fn lz4(b: &[u8], most: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(most.min(b.len().saturating_mul(8)));
    let mut r = Bytes::new(b);
    while r.left() > 0 {
        let token = r.u8()?;
        let long = |r: &mut Bytes, n: usize| -> Result<usize> {
            let mut n = n;
            if n == 15 {
                loop {
                    let x = r.u8()?;
                    n = n.checked_add(x as usize).context("a length")?;
                    if x != 255 {
                        break;
                    }
                }
            }
            Ok(n)
        };
        let lit = long(&mut r, (token >> 4) as usize)?;
        ensure!(out.len().checked_add(lit).is_some_and(|n| n <= most), "more than there should be");
        out.extend_from_slice(r.take(lit)?);
        if r.left() == 0 {
            break;
        }
        let back = r.u16()? as usize;
        ensure!(back > 0 && back <= out.len(), "a repetition of what is not there");
        let n = long(&mut r, (token & 15) as usize)?.checked_add(4).context("a length")?;
        ensure!(out.len().checked_add(n).is_some_and(|n| n <= most), "more than there should be");
        let from = out.len() - back;
        for i in 0..n {
            out.push(out[from + i])
        }
    }
    Ok(out)
}
pub fn base64(s: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => bail!("not base64"),
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8)
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_are_unpacked() {
        // "abcabcabcabcabc" : three literals, a repetition of twelve
        let b = [0x38, b'a', b'b', b'c', 3, 0];
        assert_eq!(lz4(&b, 100).unwrap(), b"abcabcabcabcabc");
        assert!(lz4(&b, 10).is_err());
        assert!(lz4(&[0x38, b'a', b'b', b'c', 9, 0], 100).is_err());
        assert!(lz4(&[0xf0, 255, 255], 1 << 20).is_err());
        assert_eq!(base64("aGVsbG8=").unwrap(), b"hello")
    }
}
