//! Decisions: trees whose levels ask one question each, all of them the same one on a level; what their leaves say is added up.
use super::look::Looks;
use rayon::prelude::*;

pub const DEEP: usize = 6;
#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    /// Which column, more than what.
    pub asks: [(u16, f32); DEEP],
    pub says: [f32; 1 << DEEP],
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Forest(pub Vec<Tree>);
/// Leaves are kept in parts of this.
const PART: f32 = 1.0 / 2048.0;
impl Forest {
    /// The sum of what all trees say, at every place.
    pub fn sum(&self, l: &Looks) -> Vec<f32> {
        // (in pieces whose columns lie side by side: every question looks at one column of all of them)
        const PIECE: usize = 256;
        let mut out = vec![0f32; l.n];
        out.par_chunks_mut(PIECE).enumerate().for_each(|(c, o)| {
            let (from, n) = (c * PIECE, o.len());
            let mut k = [0u8; PIECE];
            for t in &self.0 {
                k[..n].fill(0);
                for (b, (f, x)) in t.asks.iter().enumerate() {
                    let col = &l.all[*f as usize][from..from + n];
                    for (j, v) in col.iter().enumerate() {
                        k[j] |= ((*v > *x) as u8) << b
                    }
                }
                for j in 0..n {
                    o[j] += t.says[k[j] as usize]
                }
            }
        });
        out
    }
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend((self.0.len() as u16).to_le_bytes());
        for t in &self.0 {
            for (f, x) in &t.asks {
                out.extend(f.to_le_bytes());
                out.extend(x.to_le_bytes())
            }
            t.says.iter().for_each(|v| out.extend(((v / PART).round().clamp(-32767.0, 32767.0) as i16).to_le_bytes()))
        }
    }
    /// What `write` wrote, taken off the front. None: it is not whole.
    pub fn read(b: &mut &[u8]) -> Option<Forest> {
        fn take<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
            let (a, rest) = b.split_at_checked(N)?;
            *b = rest;
            a.try_into().ok()
        }
        let n = u16::from_le_bytes(take(b)?);
        let mut v = vec![];
        for _ in 0..n {
            let mut t = Tree { asks: [(0, 0.0); DEEP], says: [0.0; 1 << DEEP] };
            for a in &mut t.asks {
                *a = (u16::from_le_bytes(take(b)?), f32::from_le_bytes(take(b)?))
            }
            for s in &mut t.says {
                *s = i16::from_le_bytes(take(b)?) as f32 * PART
            }
            v.push(t)
        }
        Some(Forest(v))
    }
}
