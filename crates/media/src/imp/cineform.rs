//! CineForm pictures (`pn_cineform`) in buffers that the renderer takes: Y'CbCr 4:2:2 of 10 bits as `x422`, RGB of 12 bits as `l64r` (full range) or
//! as half floats `RGhA` where the file has video levels, its alpha with it, straight.
use crate::*;

/// The buffer of a decoded picture. `threads` share its rows.
pub fn buffer(p: &pn_cineform::Picture, threads: usize) -> Result<NewPixelBuffer> {
    let (w, h) = (p.width as usize, p.height as usize);
    let per = h.div_ceil(threads.max(1)).max(16);
    match p.kind {
        pn_cineform::Kind::Yuv422 => {
            let [y, u, v] = &p.planes[..] else { bail!("a picture of 4:2:2 without three planes") };
            let mut pb = PixelBuffer::new(p.width, p.height, pn_gpu::fourcc(b"x422"))?;
            pb.map_write_all(|planes| -> Result<()> {
                let [luma, chroma] = planes else { bail!("the buffer has other planes") };
                let (ls, cs) = (luma.1, chroma.1);
                std::thread::scope(|s| {
                    for (k, (l, c)) in luma.0.chunks_mut(per * ls).zip(chroma.0.chunks_mut(per * cs)).enumerate() {
                        s.spawn(move || {
                            for (r, (lr, cr)) in l.chunks_mut(ls).zip(c.chunks_mut(cs)).enumerate() {
                                let row = k * per + r;
                                if row >= h {
                                    break;
                                }
                                // (10 bits in the high ones of 16)
                                for (o, &s) in lr[..w * 2].as_chunks_mut::<2>().0.iter_mut().zip(&y.data[row * y.width..][..w]) {
                                    *o = (s << 6).to_le_bytes();
                                }
                                let (cu, cv) = (&u.data[row * u.width..][..u.width], &v.data[row * v.width..][..v.width]);
                                for (k, o) in cr[..w.div_ceil(2) * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
                                    let (b, r) = (cu[k.min(u.width - 1)] << 6, cv[k.min(v.width - 1)] << 6);
                                    *o = [b.to_le_bytes()[0], b.to_le_bytes()[1], r.to_le_bytes()[0], r.to_le_bytes()[1]];
                                }
                            }
                        });
                    }
                });
                Ok(())
            })??;
            Ok(pb)
        }
        _ => {
            let full = !p.studio;
            let max = (1u32 << p.bits) - 1;
            let step = (1u32 << (p.bits - 8)) as f32;
            // a table of every code, as the DNx path does
            let table: Vec<u16> = (0..=max)
                .map(|c| {
                    if full {
                        ((c * 65535 + max / 2) / max) as u16
                    } else {
                        half::f16::from_f32((c as f32 - 16.0 * step) / (219.0 * step)).to_bits()
                    }
                })
                .collect();
            let alpha: Vec<u16> = (0..=max)
                .map(|c| if full { ((c * 65535 + max / 2) / max) as u16 } else { half::f16::from_f32(c as f32 / max as f32).to_bits() })
                .collect();
            let one = if full { u16::MAX } else { half::f16::ONE.to_bits() };
            let mut pb = PixelBuffer::new(p.width, p.height, pn_gpu::fourcc(if full { b"l64r" } else { b"RGhA" }))?;
            let planes = &p.planes;
            let (table, alpha) = (&table, &alpha);
            pb.map_write(0, |o, row| {
                std::thread::scope(|s| {
                    for (k, part) in o.chunks_mut(per * row).enumerate() {
                        s.spawn(move || {
                            for (r, line) in part.chunks_mut(row).enumerate() {
                                let y = k * per + r;
                                if y >= h {
                                    break;
                                }
                                let at = y * w;
                                for (x, px) in line[..w * 8].as_chunks_mut::<8>().0.iter_mut().enumerate() {
                                    for c in 0..3 {
                                        px[c * 2..c * 2 + 2].copy_from_slice(&table[planes[c].data[at + x] as usize].to_le_bytes());
                                    }
                                    let a = planes.get(3).map_or(one, |a| alpha[a.data[at + x] as usize]);
                                    px[6..].copy_from_slice(&a.to_le_bytes());
                                }
                            }
                        });
                    }
                })
            })?;
            Ok(pb)
        }
    }
}
