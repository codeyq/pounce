//! The block coder of High-Throughput JPEG 2000 (ITU-T T.814 | ISO/IEC 15444-15): one code-block, decoded and encoded.
//! Tier 2 (packets, segment lengths) is `pn-j2k`'s; this crate sees one code-block at a time.
//!
//! CONTRACT: the signatures below are what `pn-j2k` calls; bodies may change, the meaning of the fields may not.
//!
//! BIT-PLANES (T.814 Annex B.1–B.3 and clause 7.6). An HT code-block is 3·P0 placeholder passes (no bytes) followed by HT sets of
//! three passes each (cleanup, SigProp, MagRef; the last set may have 1 or 2). T.814 decodes one HT set: the one whose segments
//! are in `Coded::data`. With `passes` counted from the first pass of the code-block (placeholders included) to the last pass of
//! that set, every three passes before the set (placeholder triplets P0 and earlier HT sets S_skip alike) push its cleanup pass down
//! one bit-plane, so
//!
//!   S_blk = zero + (passes − 1) / 3        (B.3: S_blk = P + P0 + S_skip; P = `zero`, the missing MSBs of the packet header)
//!   Z     = (passes − 1) % 3 + 1           (passes of the set: 1 cleanup, 2 + SigProp, 3 + MagRef)
//!   p     = mb − 1 − S_blk                 (7.6: N_b = S_blk + 1, so the cleanup pass carries bit-planes mb−1 … p)
//!
//! Z_blk (B.3) is 0 when the cleanup segment is empty (every value 0), 1 when the refinement segment is empty, else Z. The SigProp
//! and MagRef passes add bit-plane p − 1. `decode` returns p when Z_blk = 1 and p − 1 when Z_blk ≥ 2; S_blk ≥ mb is damage. Unlike
//! T.800, `zero` is not "bits known to be 0": an HT encoder signals zero = mb − 1 − p for a cleanup pass at bit-plane p (OpenJPH
//! signals mb − 1 for every block it codes losslessly).
//!
//! Several HT sets (B.1, B.2: a segment ends at pass 3·P0 + ⌈3k/2⌉, counted from 0): tier 2 gives the segments of the last set
//! whose cleanup segment is not empty, `passes` counted to that set's last pass; later sets of empty segments only skip bit-planes
//! (B.3 NOTE 2). The packet with the first cleanup pass holds only that one: 3·P0 placeholder passes, the cleanup pass, at most a
//! SigProp and a MagRef pass (B.3), its lengths in Lblock + ⌊log2(3·P0 + 1)⌋ and Lblock + ⌊log2(Z − 1)⌋ bits (as OpenJPH reads them).
#![forbid(unsafe_code)]

mod bits;
mod dec;
mod enc;
mod refine;
mod tables;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The data of the code-block cannot be what an encoder made.
    Damaged(&'static str),
    /// Something T.814 allows that is not decoded here (said in words).
    Unsupported(&'static str),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Damaged(w) => write!(f, "damaged HT code-block: {w}"),
            Error::Unsupported(w) => write!(f, "HT code-block not supported: {w}"),
        }
    }
}
impl std::error::Error for Error {}

/// A code-block as tier 2 found it.
pub struct Coded<'a> {
    /// The bytes of its HT segments in the order of the codestream: the cleanup segment (`cleanup` bytes), then the refinement segment (the rest), if any.
    pub data: &'a [u8],
    pub cleanup: usize,
    /// Coding passes included, counted as T.800 Annex B.10.6 counts them from the first (placeholder passes included).
    pub passes: u8,
    /// Magnitude bit-planes of the sub-band, Mb (T.800 E.1.1: guard bits + exponent − 1).
    pub mb: u8,
    /// Missing most significant bit-planes, as the packet header says (T.800 B.10.5).
    pub zero: u8,
    pub width: usize,
    pub height: usize,
    /// Vertically causal context formation (code-block style, bit 3 of SPcod).
    pub causal: bool,
}

/// Decodes into `out` (rows `stride` apart, `width` × `height` written): each value is the quantization index with its sign (two's complement),
/// bit k of the magnitude being bit-plane k. Returns the lowest bit-plane that was decoded: those below it are 0 and unknown (the dequantizer
/// puts the value in the middle of what it can be).
///
/// With a SigProp pass but no MagRef pass (Z_blk = 2) the samples significant in the cleanup pass do not know bit-plane p − 1 (T.814
/// 7.6 gives them one bit-plane fewer); they hold 0 there, and p − 1 is returned for the block. Data that T.800 cannot have
/// (refinement below bit-plane 0) is ignored. On an error `out` is all 0.
pub fn decode(b: &Coded, out: &mut [i32], stride: usize) -> Result<u8, Error> {
    dec::decode(b, out, stride)
}

/// What `encode` made: the segments, and what the packet header says of them.
pub struct Encoded {
    pub data: Vec<u8>,
    /// Bytes of the cleanup segment (the rest is the refinement segment).
    pub cleanup: usize,
    /// Coding passes to signal, placeholders included (0: nothing is significant, the code-block is not included).
    pub passes: u8,
    /// Missing most significant bit-planes to signal.
    pub zero: u8,
}

/// Encodes quantization indices (with their sign, magnitudes below 2^`mb`), `width` × `height`, rows `stride` apart, whose bit-planes below `p`
/// are dropped (`p` = 0: every bit). `decode` of the result gives back the values with those bit-planes 0.
pub fn encode(values: &[i32], stride: usize, width: usize, height: usize, mb: u8, p: u8) -> Encoded {
    enc::encode(values, stride, width, height, mb, p, Options::default())
}

/// What `encode_with` does beyond `encode`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Bit-plane `p` goes to an HT SigProp and an HT MagRef pass after a cleanup pass of the bit-planes above it (3 passes). The
    /// SigProp pass carries only samples next to significant ones, so others whose highest bit is bit-plane `p` are lost: the
    /// result is not `values` with the bit-planes below `p` dropped, as T.800 truncation is not. Without anything significant
    /// above `p`, or with p + 1 = mb, a cleanup pass alone is coded.
    pub refine: bool,
    /// Vertically causal context formation in the SigProp pass; the code-block style must say the same.
    pub causal: bool,
    /// Placeholder pass triplets to signal before the HT set (T.814 B.1), as many as the missing MSBs allow.
    pub placeholders: u8,
}

/// `encode`, with the passes of `Options`.
pub fn encode_with(values: &[i32], stride: usize, width: usize, height: usize, mb: u8, p: u8, o: Options) -> Encoded {
    enc::encode(values, stride, width, height, mb, p, o)
}
