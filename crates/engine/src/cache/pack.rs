//! Finished pictures in half floats, packed without loss: every bit of every channel comes back. The GPU packs and unpacks (pack.metal), so that a
//! kept picture is shown in the time of a compositing pass, and a minute of them fits where five seconds would be otherwise.
use pn_base::*;
use pn_gpu::*;
use std::sync::OnceLock;

/// Pixels of a tile's side.
const TILE: u32 = 16;
/// A packed picture in memory the GPU reads; clones share it.
#[derive(Clone)]
pub struct Packed {
    pub w: u32,
    pub h: u32,
    /// Bits of every quadrant of every tile.
    table: Buf,
    /// First pixel of every tile.
    base: Buf,
    words: Buf,
    /// Where each tile begins in `words`.
    offs: Buf,
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct U {
    w: u32,
    h: u32,
    tiles_x: u32,
    pad: u32,
}
struct Code {
    measure: ComputePso,
    pack: ComputePso,
    unpack: ComputePso,
}
fn code() -> Result<&'static Code> {
    static C: OnceLock<Code> = OnceLock::new();
    if let Some(c) = C.get() {
        return Ok(c);
    }
    let g = gpu();
    let lib = g.compile("pack", include_str!("pack.metal"))?;
    let f = |n| g.compute_pipeline(&lib, n, &[]);
    let c = Code { measure: f("measure")?, pack: f("pack")?, unpack: f("unpack")? };
    Ok(C.get_or_init(|| c))
}
/// Compiles the shaders ahead.
pub fn warm() -> Result<()> {
    code().map(drop)
}
fn tiles(w: u32, h: u32) -> (usize, usize) {
    (w.div_ceil(TILE) as usize, h.div_ceil(TILE) as usize)
}
/// Where the tiles begin, and how many words there are.
fn offsets(table: &[[u32; 4]]) -> Result<(Vec<u32>, usize)> {
    let mut at = 0u64;
    let mut v = Vec::with_capacity(table.len());
    for t in table {
        v.push(u32::try_from(at).context("too large")?);
        for q in t {
            let b = [q & 31, q >> 5 & 31, q >> 10 & 31, q >> 15 & 31];
            ensure!(b.iter().all(|b| *b <= 16), "more bits than a half has");
            at += 2 * b.iter().sum::<u32>() as u64;
        }
    }
    Ok((v, usize::try_from(at)?))
}
/// Packs an RGBA16F picture; waits for the GPU. `q`: the queue that may be kept busy.
pub fn pack(q: &Queue, tex: &Tex) -> Result<Packed> {
    let _p = perf::scope("cache.pack");
    ensure!(tex.format() == fmt::RGBA16F, "only half float pictures are kept");
    let (w, h) = (tex.width(), tex.height());
    let (tx, ty) = tiles(w, h);
    let c = code()?;
    let u = U { w, h, tiles_x: tx as u32, pad: 0 };
    let raw = q.buffer(w as usize * h as usize * 8);
    let (table, base) = (q.buffer(tx * ty * 16), q.buffer(tx * ty * 8));
    let mut cmd = q.cmd("pack measure");
    cmd.copy_to_buffer(tex, &raw);
    cmd.compute("measure", |e| {
        e.pipeline(&c.measure);
        e.buf(0, &raw);
        e.data(1, &[u]);
        e.buf(2, &table);
        e.buf(3, &base);
        e.dispatch(tx, ty);
    });
    cmd.commit().wait()?;
    let (offs, words) = offsets(&table.read::<[u32; 4]>(0, tx * ty))?;
    let offs = q.buffer_with(&offs);
    let out = q.buffer((words * 4).max(4));
    if words == 0 {
        // a picture of flat tiles needs no word: the one that is there anyway is part of what is compared and written
        out.write(0, &[0u32]);
    }
    let mut cmd = q.cmd("pack");
    cmd.compute("pack", |e| {
        e.pipeline(&c.pack);
        e.buf(0, &raw);
        e.data(1, &[u]);
        e.buf(2, &table);
        e.buf(3, &offs);
        e.buf(4, &out);
        e.dispatch(tx, ty);
    });
    cmd.commit().wait()?;
    Ok(Packed { w, h, table, base, words: out, offs })
}
impl Packed {
    /// Records unpacking into a new picture.
    pub fn unpack(&self, cmd: &mut Cmd, q: &Queue) -> Result<Tex> {
        let c = code()?;
        let (tx, ty) = tiles(self.w, self.h);
        let out = q.texture(self.w, self.h, fmt::RGBA16F);
        let u = U { w: self.w, h: self.h, tiles_x: tx as u32, pad: 0 };
        cmd.compute("unpack", |e| {
            e.pipeline(&c.unpack);
            e.buf(0, &self.words);
            e.data(1, &[u]);
            e.buf(2, &self.table);
            e.buf(3, &self.base);
            e.buf(4, &self.offs);
            e.tex(0, &out);
            e.dispatch(tx, ty);
        });
        Ok(out)
    }
    pub fn bytes(&self) -> u64 {
        (self.table.len() + self.base.len() + self.words.len() + self.offs.len()) as u64
    }
    /// Everything but the offsets, which follow from the table.
    pub fn parts(&self) -> [Vec<u8>; 3] {
        [&self.table, &self.base, &self.words].map(|b| b.read::<u8>(0, b.len()))
    }
    /// What `parts` gave, from a place nobody trusts: sizes and widths are checked, so that no shader reads beyond its buffers.
    pub fn from_parts(q: &Queue, w: u32, h: u32, table: &[u8], base: &[u8], words: &[u8]) -> Result<Packed> {
        ensure!((1..=16384).contains(&w) && (1..=16384).contains(&h), "no such size");
        let (tx, ty) = tiles(w, h);
        ensure!(table.len() == tx * ty * 16 && base.len() == tx * ty * 8, "tables of another size");
        let t: Vec<[u32; 4]> = table
            .as_chunks::<16>()
            .0
            .iter()
            .map(|b| std::array::from_fn(|i| u32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])))
            .collect();
        let (offs, n) = offsets(&t)?;
        ensure!(words.len() == (n * 4).max(4), "pixels of another size");
        Ok(Packed { w, h, table: q.buffer_with(table), base: q.buffer_with(base), words: q.buffer_with(words), offs: q.buffer_with(&offs) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn round(w: u32, h: u32, px: &[u16]) -> Packed {
        let q = &gpu().background;
        let t = q.texture_from(w, h, fmt::RGBA16F, bytemuck::cast_slice(px));
        // what the GPU reads is what was written: unpacked pictures are compared the same way
        let p = pack(q, &t).unwrap();
        let [a, b, c] = p.parts();
        let p = Packed::from_parts(q, w, h, &a, &b, &c).unwrap();
        let mut cmd = q.cmd("test");
        let out = p.unpack(&mut cmd, q).unwrap();
        let raw = q.buffer(w as usize * h as usize * 8);
        cmd.copy_to_buffer(&out, &raw);
        cmd.commit().wait().unwrap();
        let got = raw.read::<u16>(0, px.len());
        if let Some(i) = (0..px.len()).find(|i| got[*i] != px[*i]) {
            panic!(
                "{w}x{h}: value {i} was {:04x}, is {:04x}; {} differ",
                px[i],
                got[i],
                (0..px.len()).filter(|i| got[*i] != px[*i]).count()
            )
        }
        p
    }
    /// Buffers come from a pool, with what was in them: the same picture has the same bytes all the same.
    #[test]
    fn a_flat_picture_is_the_same_bytes() {
        let q = &gpu().background;
        let t = q.texture_from(64, 32, fmt::RGBA16F, &[0u8; 64 * 32 * 8]);
        for _ in 0..8 {
            let used: Vec<Buf> = (0..4).map(|_| q.buffer(4)).collect();
            used.iter().for_each(|b| b.write(0, &[0xdead_beefu32]));
            drop(used);
            assert_eq!(pack(q, &t).unwrap().parts()[2], [0; 4]);
        }
    }
    fn noise(seed: &mut u64) -> u16 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 33) as u16
    }
    #[test]
    fn every_bit_comes_back() {
        let mut s = 7;
        for (w, h) in [(1, 1), (15, 16), (16, 17), (64, 36), (333, 17), (1920, 1080)] {
            let n = (w * h * 4) as usize;
            // nothing to predict: every half there is, infinities, the smallest and minus zero among them (what is no number may change its bits)
            let any: Vec<u16> = (0..n).map(|_| noise(&mut s)).map(|v| if v & 0x7c00 == 0x7c00 { v & 0xfc00 } else { v }).collect();
            round(w, h, &any);
            // a gradient with a little noise, opaque: what pictures are like
            let soft: Vec<u16> = (0..n)
                .map(|i| match i % 4 {
                    3 => 0x3c00,
                    c => {
                        let (x, y) = ((i / 4) as u32 % w, (i / 4) as u32 / w);
                        half::f16::from_f32(
                            (x + y * 2) as f32 / (w + 2 * h) as f32 * 0.8 + c as f32 * 0.05 + (noise(&mut s) & 3) as f32 / 1023.0,
                        )
                        .to_bits()
                    }
                })
                .collect();
            let p = round(w, h, &soft);
            if w >= 333 {
                assert!(p.bytes() < (n * 2) as u64 / 2, "{w}x{h}: {} of {}", p.bytes(), n * 2);
            }
            // one value everywhere costs next to nothing
            let p = round(w, h, &vec![0x3555; n]);
            assert!(p.words.len() <= 4, "{}", p.words.len());
        }
        let all: Vec<u16> = (0..=u16::MAX).filter(|v| v & 0x7c00 != 0x7c00 || v & 0x3ff == 0).collect();
        let all = [&all[..], &vec![0; 256 * 256 - all.len()]].concat();
        round(128, 128, &all);
    }
    #[test]
    fn nonsense_is_refused() {
        let q = &gpu().background;
        let px = vec![0x3555u16; 64 * 64 * 4];
        let t = q.texture_from(64, 64, fmt::RGBA16F, bytemuck::cast_slice(&px));
        let [a, b, c] = pack(q, &t).unwrap().parts();
        assert!(Packed::from_parts(q, 64, 64, &a, &b, &c).is_ok());
        assert!(Packed::from_parts(q, 80, 64, &a, &b, &c).is_err());
        assert!(Packed::from_parts(q, 0, 64, &a, &b, &c).is_err());
        assert!(Packed::from_parts(q, 64, 64, &a, &b, &[0; 8]).is_err());
        let mut wide = a.clone();
        wide[0] = 0xff;
        assert!(Packed::from_parts(q, 64, 64, &wide, &b, &c).is_err());
    }
}
