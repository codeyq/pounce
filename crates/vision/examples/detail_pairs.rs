//! Pairs of which the network for detail learns (`tools/noise/README.md`): a picture as a lens out of focus or enlarging left it, and as it was. Sharp pictures are those of
//! CC0 panoramas, made smaller, and shapes with edges that are drawn here.
//! cargo run -p pn-vision --example detail_pairs -- OUT COUNT PANORAMA.exr...
use half::f16;
use pn_base::*;
use pn_gpu::*;
use pn_vision::detail::{self, Soft};
use std::io::{Seek, Write};

const W: usize = 512;
const H: usize = 320;
struct Rnd(u64);
impl Rnd {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f32 / (1u64 << 53) as f32
    }
    fn of(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}
/// Light of a picture.
#[derive(Clone)]
struct Pic {
    w: usize,
    h: usize,
    v: Vec<f32>,
}
impl Pic {
    fn of(w: usize, h: usize, f: impl Fn(usize, usize) -> f32) -> Pic {
        Pic { w, h, v: (0..w * h).map(|i| f(i % w, i / w)).collect() }
    }
    fn at(&self, x: i64, y: i64) -> f32 {
        let m = |v: i64, n: usize| { let n = n as i64; let v = if v < 0 { -v - 1 } else { v }; (if v >= n { 2 * n - 1 - v } else { v }).clamp(0, n - 1) as usize };
        self.v[m(y, self.h) * self.w + m(x, self.w)]
    }
    /// Through weights across, then down.
    fn through(&self, k: &[f32]) -> Pic {
        let r = k.len() as i64 / 2;
        let a = Pic::of(self.w, self.h, |x, y| k.iter().enumerate().map(|(i, k)| k * self.at(x as i64 + i as i64 - r, y as i64)).sum());
        Pic::of(self.w, self.h, |x, y| k.iter().enumerate().map(|(i, k)| k * a.at(x as i64, y as i64 + i as i64 - r)).sum())
    }
    fn gaussian(&self, s: f32) -> Pic {
        let r = (3.5 * s).ceil() as i64;
        let k: Vec<f32> = (-r..=r).map(|i| (-((i * i) as f32) / (2.0 * s * s)).exp()).collect();
        let sum: f32 = k.iter().sum();
        self.through(&k.iter().map(|v| v / sum).collect::<Vec<_>>())
    }
    /// A disc whose edge is soft, as wide as a Gaussian of `s`.
    fn disc(&self, s: f32) -> Pic {
        let r = 2.0 * s;
        let n = (r + 1.0).ceil() as i64;
        let list: Vec<(i64, i64, f32)> = (-n..=n).flat_map(|y| (-n..=n).map(move |x| (x, y, (r + 0.5 - ((x * x + y * y) as f32).sqrt()).clamp(0.0, 1.0)))).filter(|p| p.2 > 0.0).collect();
        let sum: f32 = list.iter().map(|p| p.2).sum();
        Pic::of(self.w, self.h, |x, y| list.iter().map(|(dx, dy, k)| k * self.at(x as i64 + dx, y as i64 + dy)).sum::<f32>() / sum)
    }
    /// Made smaller by `k` and as large again (0 straight lines, 1 Catmull-Rom).
    fn enlarged(&self, k: f32, how: usize) -> Pic {
        let (sw, sh) = ((self.w as f32 / k).ceil() as usize + 1, (self.h as f32 / k).ceil() as usize + 1);
        let n = k.ceil() as i64;
        let small = Pic::of(sw, sh, |x, y| {
            let (mut s, mut a) = (0.0, 0.0);
            let (cx, cy) = ((x as f32 + 0.5) * k - 0.5, (y as f32 + 0.5) * k - 0.5);
            for j in -n..=n {
                for i in -n..=n {
                    let (px, py) = (cx.round() + i as f32, cy.round() + j as f32);
                    let w = (1.0 - (px - cx).abs() / k).max(0.0) * (1.0 - (py - cy).abs() / k).max(0.0);
                    s += w * self.at(px as i64, py as i64);
                    a += w
                }
            }
            s / a
        });
        let w = |t: f32| if how == 0 { [0.0, 1.0 - t, t, 0.0] } else { [t * (-0.5 + t * (1.0 - 0.5 * t)), 1.0 + t * t * (-2.5 + 1.5 * t), t * (0.5 + t * (2.0 - 1.5 * t)), t * t * (-0.5 + 0.5 * t)] };
        Pic::of(self.w, self.h, |x, y| {
            let (fx, fy) = ((x as f32 + 0.5) / k - 0.5, (y as f32 + 0.5) / k - 0.5);
            let (ix, iy) = (fx.floor(), fy.floor());
            let (a, b) = (w(fx - ix), w(fy - iy));
            (0..4).map(|j| b[j] * (0..4).map(|i| a[i] * small.at(ix as i64 + i as i64 - 1, iy as i64 + j as i64 - 1)).sum::<f32>()).sum::<f32>().max(0.0)
        })
    }
}
/// Edges, lines, discs and rays, one over the other, as sharp as pixels are.
fn shapes(r: &mut Rnd) -> Pic {
    let list: Vec<[f32; 9]> = (0..60)
        .map(|_| {
            let (k, x, y, a) = (r.next(), r.of(0.0, W as f32), r.of(0.0, H as f32), r.of(0.0, 6.3));
            [k, x, y, a.cos(), r.of(4.0, 90.0), r.of(0.7, 30.0), r.of(0.0, 1.0).powi(2), r.of(3.0, 20.0), a.sin()]
        })
        .collect();
    let ground = r.of(0.02, 0.6);
    Pic::of(W, H, |x, y| {
        let mut sum = 0.0;
        for k in 0..16 {
            let (px, py) = (x as f32 + (k % 4) as f32 / 4.0 + 0.125, y as f32 + (k / 4) as f32 / 4.0 + 0.125);
            let mut v = ground;
            for s in &list {
                let (dx, dy) = (px - s[1], py - s[2]);
                if dx.abs().max(dy.abs()) > 92.0 {
                    continue;
                }
                let (u, w) = (dx * s[3] + dy * s[8], dy * s[3] - dx * s[8]);
                let hit = match (s[0] * 5.0) as u32 {
                    0 => u.abs() < s[4] && w.abs() < s[5],
                    1 => u.hypot(w) < s[5] * 1.5,
                    2 => u.abs() < s[4] && w.abs() < s[5].min(2.5),
                    3 => u.hypot(w) < s[4] * 0.6 && (u.atan2(w) * s[7]).sin() > 0.0,
                    _ => u.abs() < s[4] && w.abs() < 18.0 && (u * 6.3 / s[7]).sin() > 0.0,
                };
                if hit {
                    v = s[6]
                }
            }
            sum += v / 16.0
        }
        sum
    })
}
fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    ensure!(a.len() > 3, "detail_pairs OUT COUNT PANORAMA.exr...");
    let (count, skies) = (a[2].parse::<usize>()?, &a[3..]);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&a[1])?);
    let (hw, hh) = (W / 2, H / 2);
    let head = |n: usize| [n as i32, hw as i32, hh as i32, 8, 4].map(i32::to_le_bytes).concat();
    out.write_all(&head(0))?;
    let (mut r, q, mut made) = (Rnd(5), &gpu().background, 0);
    for path in skies {
        let i = pn_media::load_image(std::path::Path::new(path))?;
        let (iw, ih) = (i.w as usize, i.h as usize);
        let list: Vec<(Pic, u64)> = (0..count.div_ceil(skies.len()))
            .map(|_| {
                let drawn = r.next() < 0.35;
                // (of a panorama two to four pixels are one: what is there is as sharp as pixels are)
                let k = if r.next() < 0.6 { 2 } else { 3 };
                let (x0, y0) = ((r.next() * (iw - W * k) as f32) as usize, ih / 4 + (r.next() * (ih / 2 - H * k).max(1) as f32) as usize);
                let mut p = if drawn { shapes(&mut r) } else {
                    Pic::of(W, H, |x, y| { let mut s = 0.0; for j in 0..k { for i2 in 0..k { let c = i.px[((y0 + y * k + j) % ih) * iw + x0 + x * k + i2]; s += 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] } } s / (k * k) as f32 })
                };
                if !drawn {
                    let mut m = p.v.clone();
                    m.sort_by(f32::total_cmp);
                    let g = 0.18 / m[m.len() / 2].max(1e-5) * r.of(-2.0, 1.0).exp2();
                    p.v.iter_mut().for_each(|v| *v = (*v * g).min(4.0))
                }
                (p, (r.next() * 1e9) as u64)
            })
            .collect();
        let done: Vec<(Pic, Pic, Soft)> = std::thread::scope(|s| {
            let n = 6;
            let hands: Vec<_> = (0..n).map(|k| {
                let list = &list;
                s.spawn(move || {
                    list.iter().skip(k).step_by(n).map(|(p, seed)| {
                        let mut r = Rnd(*seed);
                        let enlarged = r.next() < 0.4;
                        let (soft, sigma) = if enlarged {
                            let k = r.of(1.4, 4.2);
                            (p.enlarged(k, (r.next() * 2.0) as usize), 0.42 * k)
                        } else {
                            let s = r.next().powf(1.4) * 3.6 + 0.4;
                            (if r.next() < 0.5 { p.gaussian(s) } else { p.disc(s) }, s)
                        };
                        // what is told is not quite what it is
                        let told = sigma * r.of(-0.25, 0.25).exp2();
                        let noise = if r.next() < 0.5 { 0.0 } else { r.of(-11.0, -7.0).exp2() };
                        let y = |p: &Pic| Pic { v: p.v.iter().map(|v| v.max(0.0).sqrt()).collect(), ..p.clone() };
                        let (sharp, mut soft) = (y(p), y(&soft));
                        soft.v.iter_mut().for_each(|v| *v = (*v + noise * (-2.0 * (r.next() + 1e-9).ln()).sqrt() * (std::f32::consts::TAU * r.next()).cos()).max(0.0));
                        (soft, sharp, Soft { sigma: told, enlarged })
                    }).collect::<Vec<_>>()
                })
            }).collect();
            hands.into_iter().flat_map(|h| h.join().expect("a thread")).collect()
        });
        for (soft, sharp, how) in done {
            let tex = |p: &Pic| q.texture_from(W as u32, H as u32, fmt::R16F, bytemuck::cast_slice(&p.v.iter().map(|v| f16::from_f32(*v)).collect::<Vec<_>>()));
            let (a, b) = (tex(&soft), tex(&sharp));
            let mut cmd = q.cmd("detail pair");
            let low = detail::slow(&mut cmd, q, &a)?;
            let o = [0; 2].map(|_| q.buffer(hw * hh * 8 * 2));
            detail::seen(&mut cmd, &a, &low, how, [0, 0], (hw, hh), &o[0])?;
            detail::seen(&mut cmd, &b, &low, how, [0, 0], (hw, hh), &o[1])?;
            cmd.commit().wait()?;
            let (x, y): (Vec<f16>, Vec<f16>) = (o[0].read(0, hw * hh * 8), o[1].read(0, hw * hh * 4));
            out.write_all(bytemuck::cast_slice(&x))?;
            out.write_all(bytemuck::cast_slice(&y.iter().zip(&x).map(|(a, b)| f16::from_f32(a.to_f32() - b.to_f32())).collect::<Vec<_>>()))?;
            made += 1
        }
        println!("{made} {path}");
    }
    out.flush()?;
    let mut f = out.into_inner()?;
    f.seek(std::io::SeekFrom::Start(0))?;
    f.write_all(&head(made))?;
    println!("pairs {made}");
    Ok(())
}
