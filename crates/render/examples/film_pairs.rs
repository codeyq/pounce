//! Pairs of which the network for noise of film learns (`tools/noise/README.md`): what it sees, as the renderer shows it, and what is there without noise.
//! Light is that of CC0 panoramas; it moves before a camera whose sensor has noise, is written in a log curve or that of a display, and goes through H.264 and H.265 of
//! software encoders at the rates of cameras.
//! cargo run --release -p pn-render --example film_pairs -- OUT COUNT PANORAMA.exr...
use half::f16;
use pn_base::*;
use pn_color::Transfer;
use pn_gpu::*;
use std::io::{Read, Seek, Write};
use std::process::{Command, Stdio};

const W: usize = 512;
const H: usize = 320;
/// Frames of a take, and those of it that are learned from.
const FRAMES: usize = 12;
const MIDS: [usize; 2] = [4, 9];

struct Rnd(u64);
impl Rnd {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn of(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
}
type Rgb = Vec<[f32; 3]>;
/// Rows of a picture, by as many threads as there are.
fn rows(f: impl Fn(usize, usize) -> [f32; 3] + Sync) -> Rgb {
    let mut o = vec![[0f32; 3]; W * H];
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(6);
    let tall = H.div_ceil(n);
    std::thread::scope(|s| {
        for (k, part) in o.chunks_mut(W * tall).enumerate() {
            let f = &f;
            s.spawn(move || part.iter_mut().enumerate().for_each(|(i, p)| *p = f(i % W, k * tall + i / W)));
        }
    });
    o
}
/// How a part of the panorama moves: where its middle is, pixels of it for one of the frame, turn, and what changes in a frame.
#[derive(Clone, Copy)]
struct Way {
    at: [f64; 2],
    scale: f64,
    turn: f64,
    go: [f64; 2],
    grow: f64,
    spin: f64,
    shake: f64,
    phase: f64,
}
impl Way {
    fn new(r: &mut Rnd, w: f64, h: f64, scale: f64) -> Way {
        // half of all takes stand or are held by hand
        let fast = if r.next() < 0.5 { r.of(0.0, 0.8) } else { r.of(0.8, 12.0) };
        let a = r.of(0.0, std::f64::consts::TAU);
        let m = [0.5 * W as f64 * scale + 160.0 * scale, 0.5 * H as f64 * scale + 160.0 * scale];
        Way { at: [r.of(m[0], w - m[0]), r.of(0.27 * h + m[1].min(0.2 * h), 0.73 * h - m[1].min(0.2 * h))], scale, turn: r.of(-0.1, 0.1), go: [fast * a.cos(), 0.6 * fast * a.sin()], grow: r.of(-0.004, 0.004), spin: r.of(-0.003, 0.003), shake: r.of(0.0, 0.6), phase: r.of(0.0, 6.0) }
    }
    fn place(&self, x: f64, y: f64, t: f64) -> [f64; 2] {
        let (a, k) = (self.turn + self.spin * t, self.scale * (1.0 + self.grow * t));
        let (x, y) = (x - 0.5 * W as f64 + self.go[0] * t + self.shake * (t * 1.3 + self.phase).sin(), y - 0.5 * H as f64 + self.go[1] * t + self.shake * (t * 1.9 + self.phase * 2.0).cos());
        [self.at[0] + k * (x * a.cos() - y * a.sin()), self.at[1] + k * (x * a.sin() + y * a.cos())]
    }
}
struct Sky {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}
impl Sky {
    fn at(&self, p: [f64; 2]) -> [f32; 3] {
        let (x, y) = (p[0] - 0.5, p[1] - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let (u, v) = ((x - i) as f32, (y - j) as f32);
        let g = |di: i64, dj: i64| self.px[(j as i64 + dj).clamp(0, self.h as i64 - 1) as usize * self.w + (i as i64 + di).rem_euclid(self.w as i64) as usize];
        let (a, b, c, d) = (g(0, 0), g(1, 0), g(0, 1), g(1, 1));
        std::array::from_fn(|k| ((a[k] * (1.0 - u) + b[k] * u) * (1.0 - v) + (c[k] * (1.0 - u) + d[k] * u) * v).max(0.0))
    }
    /// Four places of a pixel.
    fn pixel(&self, w: &Way, x: usize, y: usize, t: f64) -> [f32; 3] {
        let mut s = [0f32; 3];
        for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            let c = self.at(w.place(x as f64 + dx, y as f64 + dy, t));
            (0..3).for_each(|k| s[k] += 0.25 * c[k])
        }
        s
    }
}
/// What a camera writes: codes of light.
#[derive(Clone, Copy)]
struct Curve(Option<Transfer>, f32);
impl Curve {
    fn code(&self, v: f32) -> f32 {
        match self.0 {
            Some(t) => t.encode(v.max(-0.01) as f64) as f32,
            // as a camera shows a picture: the curve of Rec.709 with a shoulder
            None => {
                let v = v.max(0.0) * self.1;
                let v = if v > 0.6 { 0.6 + 0.4 * (1.0 - (-(v - 0.6) / 0.4).exp()) } else { v };
                if v < 0.018 { 4.5 * v } else { 1.099 * v.powf(0.45) - 0.099 }
            }
        }
    }
}
/// Y'CbCr of Rec.709, colour in every second column (and row): as it is stored, 0..1 and -0.5..0.5.
struct Stored {
    y: Vec<f32>,
    c: Vec<[f32; 2]>,
    /// Rows of a colour.
    tall: usize,
}
fn stored(p: &[[f32; 3]], tall: usize) -> Stored {
    let yuv = |c: &[f32; 3]| { let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; [y, (c[2] - y) / 1.8556, (c[0] - y) / 1.5748] };
    let all: Vec<[f32; 3]> = p.iter().map(yuv).collect();
    let mut c = vec![[0f32; 2]; W / 2 * (H / tall)];
    for (i, o) in c.iter_mut().enumerate() {
        let (x, y) = (i % (W / 2) * 2, i / (W / 2) * tall);
        // (colour lies on the left one of two)
        for (dx, k) in [(x.saturating_sub(1), 0.25f32), (x, 0.5), ((x + 1).min(W - 1), 0.25)] {
            for d in 0..tall {
                (0..2).for_each(|n| o[n] += all[(y + d) * W + dx][1 + n] * k / tall as f32)
            }
        }
    }
    Stored { y: all.iter().map(|v| v[0]).collect(), c, tall }
}
impl Stored {
    fn bytes(&self, bits: u32) -> Vec<u8> {
        let k = (1 << (bits - 8)) as f32;
        let mut o: Vec<u16> = self.y.iter().map(|v| ((v * 219.0 + 16.0) * k).round().clamp(0.0, 256.0 * k - 1.0) as u16).collect();
        for n in 0..2 {
            o.extend(self.c.iter().map(|v| ((v[n] * 224.0 + 128.0) * k).round().clamp(0.0, 256.0 * k - 1.0) as u16))
        }
        if bits == 8 { o.iter().map(|v| *v as u8).collect() } else { o.iter().flat_map(|v| v.to_le_bytes()).collect() }
    }
    fn read(b: &[u8], bits: u32, tall: usize) -> Stored {
        let k = (1 << (bits - 8)) as f32;
        let v: Vec<f32> = if bits == 8 { b.iter().map(|v| *v as f32).collect() } else { b.as_chunks::<2>().0.iter().map(|v| u16::from_le_bytes(*v) as f32 / k).collect() };
        let n = W / 2 * (H / tall);
        let c = (0..n).map(|i| [0, 1].map(|p| (v[W * H + p * n + i] - 128.0) / 224.0)).collect();
        Stored { y: v[..W * H].iter().map(|v| (v - 16.0) / 219.0).collect(), c, tall }
    }
    fn rgb(&self) -> Rgb {
        let (cw, ch) = (W / 2, H / self.tall);
        let at = |x: i64, y: i64| self.c[y.clamp(0, ch as i64 - 1) as usize * cw + x.clamp(0, cw as i64 - 1) as usize];
        rows(|x, y| {
            let (fx, fy) = (x as f32 / 2.0, (y as f32 + 0.5) / self.tall as f32 - 0.5);
            let (i, j) = (fx.floor(), fy.floor());
            let (u, v) = (fx - i, fy - j);
            let (a, b, c, d) = (at(i as i64, j as i64), at(i as i64 + 1, j as i64), at(i as i64, j as i64 + 1), at(i as i64 + 1, j as i64 + 1));
            let uv: [f32; 2] = std::array::from_fn(|k| (a[k] * (1.0 - u) + b[k] * u) * (1.0 - v) + (c[k] * (1.0 - u) + d[k] * u) * v);
            let l = self.y[y * W + x];
            let (r, b) = (l + 1.5748 * uv[1], l + 1.8556 * uv[0]);
            [r, (l - 0.2126 * r - 0.0722 * b) / 0.7152, b]
        })
    }
}
/// Through a software encoder and back.
fn coded(frames: &[Vec<u8>], bits: u32, tall: usize, hevc: bool, kbit: u32, gop: usize, between: usize) -> Result<Vec<u8>> {
    let fmt = format!("yuv42{}p{}", if tall == 2 { 0 } else { 2 }, if bits == 8 { "" } else { "10le" });
    let size = format!("{W}x{H}");
    let run = |args: &[&str], input: Vec<u8>| -> Result<Vec<u8>> {
        let mut c = Command::new("ffmpeg").args(["-v", "error", "-timelimit", "120"]).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let mut i = c.stdin.take().context("stdin")?;
        let t = std::thread::spawn(move || i.write_all(&input));
        let mut o = vec![];
        c.stdout.take().context("stdout")?.read_to_end(&mut o)?;
        let _ = t.join();
        ensure!(c.wait()?.success(), "ffmpeg {args:?}");
        Ok(o)
    };
    let (rate, g, b) = (format!("{kbit}k"), gop.to_string(), between.to_string());
    let lib = if hevc { "libx265" } else { "libx264" };
    let own = format!("log-level=error:pools=2:keyint={gop}:bframes={between}");
    let mut a = vec!["-f", "rawvideo", "-pix_fmt", &fmt, "-s", &size, "-r", "25", "-i", "-", "-c:v", lib, "-preset", "fast", "-threads", "2", "-b:v", &rate, "-maxrate", &rate, "-bufsize", &rate];
    a.extend(if hevc { ["-x265-params", &own, "-tag:v", "hvc1"] } else { ["-g", &g, "-bf", &b] });
    a.extend(["-f", if hevc { "hevc" } else { "h264" }, "-"]);
    let file = run(&a, frames.concat())?;
    run(&["-f", if hevc { "hevc" } else { "h264" }, "-i", "-", "-f", "rawvideo", "-pix_fmt", &fmt, "-"], file)
}
fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    ensure!(a.len() > 3, "film_pairs OUT COUNT PANORAMA.exr...");
    let (count, skies) = (a[2].parse::<usize>()?, &a[3..]);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&a[1])?);
    let (hw, hh) = (W / 2, H / 2);
    let head = |n: usize| [n as i32, hw as i32, hh as i32, 44, 12].map(i32::to_le_bytes).concat();
    out.write_all(&head(0))?;
    let mut r = Rnd(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(11));
    let q = &gpu().background;
    let (mut made, each) = (0, count.div_ceil(skies.len() * MIDS.len()).max(1));
    for path in skies {
        let i = pn_media::load_image(std::path::Path::new(path))?;
        let sky = Sky { w: i.w as usize, h: i.h as usize, px: i.px };
        for _ in 0..each {
            let scale = r.of(0.55, 1.6);
            let (w, h) = (sky.w as f64, sky.h as f64);
            let (back, front) = (Way::new(&mut r, w, h, scale), Way::new(&mut r, w, h, scale));
            let (is_front, fx, fy, fr) = (r.next() < 0.6, r.of(0.2, 0.8) * W as f64, r.of(0.2, 0.8) * H as f64, r.of(30.0, 110.0));
            let light = |x: usize, y: usize, t: f64| -> [f32; 3] {
                let b = sky.pixel(&back, x, y, t);
                if !is_front {
                    return b;
                }
                let (u, v) = (x as f64 + 0.5 - fx + front.go[0] * t, y as f64 + 0.5 - fy + front.go[1] * t);
                let a = v.atan2(u);
                let k = ((fr * (1.0 + 0.2 * (3.0 * a).sin()) - u.hypot(v)) / 1.4 + 0.5).clamp(0.0, 1.0) as f32;
                if k <= 0.0 {
                    return b;
                }
                let f = sky.pixel(&front, x, y, t);
                std::array::from_fn(|c| b[c] * (1.0 - k) + f[c] * k)
            };
            // as bright as a photograph is
            let first = rows(|x, y| light(x, y, MIDS[0] as f64));
            let mut g: Vec<f32> = first.iter().map(|p| p[1]).collect();
            g.sort_by(f32::total_cmp);
            let mid = g[g.len() / 2] as f64;
            if mid < 1e-6 {
                continue;
            }
            let gain = (0.16 / mid * r.of(-3.0, 1.2).exp2()) as f32;
            let logs = [Transfer::SLog3, Transfer::SLog3, Transfer::NLog, Transfer::DLog, Transfer::DLogM, Transfer::AppleLog, Transfer::Hlg];
            let curve = if r.next() < 0.6 { Curve(Some(logs[(r.next() * logs.len() as f64) as usize]), 1.0) } else { Curve(None, r.of(2.0, 4.0) as f32) };
            // a sensor: noise of light and of reading, more of either in red and blue (they are amplified), smooth from pixel to pixel by how colour was made of it
            let iso = r.of(0.0, 1.0).powf(0.8);
            let shot = (4e-6 * (9.0 * iso).exp2()) as f32;
            let read = (2e-6 * (12.0 * iso).exp2()).sqrt() as f32 * 0.35;
            let (amp, soft, blotch) = ([r.of(1.2, 2.0) as f32, 1.0, r.of(1.2, 2.4) as f32], r.of(0.0, 1.0) as f32, r.of(0.0, 0.5) as f32);
            let seed = (r.next() * 1e9) as u64;
            let noisy = |t: usize| -> Rgb {
                let clean = rows(|x, y| light(x, y, t as f64).map(|v| v * gain));
                // (rows have their own chance: it does not matter how they are shared out)
                let white = rows(|x, y| {
                    let mut s = Rnd(seed ^ ((t * H + y) * W + x) as u64 * 0x632B_E59B);
                    std::array::from_fn(|_| ((-2.0 * (s.next() + 1e-12).ln()).sqrt() * (std::f64::consts::TAU * s.next()).cos()) as f32)
                });
                let at = |x: i64, y: i64| white[y.clamp(0, H as i64 - 1) as usize * W + x.clamp(0, W as i64 - 1) as usize];
                rows(|x, y| {
                    let (i, j) = (x as i64, y as i64);
                    let c = clean[y * W + x];
                    let (mut near, mut wide) = ([0f32; 3], [0f32; 3]);
                    for dy in -2..=2i64 {
                        for dx in -2..=2i64 {
                            let v = at(i + dx, j + dy);
                            let k = [1.0f32, 0.5, 0.0][dx.unsigned_abs() as usize] * [1.0f32, 0.5, 0.0][dy.unsigned_abs() as usize] / 4.0;
                            (0..3).for_each(|n| { near[n] += v[n] * k; wide[n] += v[n] / 25.0 })
                        }
                    }
                    let one = white[y * W + x];
                    std::array::from_fn(|n| {
                        let s = (shot * amp[n] * c[n].max(0.0) + read * read * amp[n] * amp[n]).sqrt();
                        curve.code(c[n] + s * (one[n] * (1.0 - soft) + near[n] * 1.6 * soft + wide[n] * 3.0 * blotch))
                    })
                })
            };
            let (bits, tall) = if curve.0.is_some() { (10, if r.next() < 0.3 { 1 } else { 2 }) } else { (if r.next() < 0.6 { 8 } else { 10 }, 2) };
            // one in five has the noise of a picture that was never stored: white, as strong everywhere, in every channel by itself
            let white = (r.next() < 0.2).then(|| r.of(-7.6, -4.0).exp2() as f32);
            let plain = |t: usize, s: f32| {
                rows(|x, y| {
                    let mut g = Rnd(seed ^ ((t * H + y) * W + x) as u64 * 0x632B_E59B);
                    light(x, y, t as f64).map(|v| curve.code(v * gain) + s * ((-2.0 * (g.next() + 1e-12).ln()).sqrt() * (std::f64::consts::TAU * g.next()).cos()) as f32)
                })
            };
            let all: Vec<Vec<u8>> = if white.is_some() { vec![vec![]; FRAMES] } else { (0..FRAMES).map(|t| stored(&noisy(t), tall).bytes(bits)).collect() };
            let size = all[0].len();
            // one in six is as it was recorded (ProRes is nearly that); bits for a pixel as cameras have them: 50 to 600 Mbit/s of UHD
            let mut how = 0.0;
            let bytes = if white.is_some() || r.next() < 0.16 { all.concat() } else {
                let bpp = (r.of(-2.5, 0.7)).exp2();
                how = bpp;
                let hevc = r.next() < 0.6;
                // (H.264 of cameras has 8 bits; with 4:2:2 or 10 it is H.265 or High 10)
                coded(&all, bits, tall, hevc, (bpp * (W * H * 25) as f64 / 1000.0).max(60.0) as u32, [12, 25, 50][(r.next() * 3.0) as usize], if r.next() < 0.5 { 2 } else { 0 })?
            };
            if bytes.len() != size * FRAMES {
                println!("  {} frames came back", bytes.len() as f64 / size as f64);
                continue;
            }
            let tex = |p: &Rgb| q.texture_from(W as u32, H as u32, fmt::RGBA16F, bytemuck::cast_slice(&p.iter().map(|c| [c[0], c[1], c[2], 1.0].map(f16::from_f32)).collect::<Vec<_>>()));
            for m in MIDS {
                // at the ends of a recording there are fewer around it, of a still none
                let k = r.next();
                let around = if k < 0.12 { 0..=0 } else if k < 0.2 { 0..=2 } else if k < 0.28 { -2..=0 } else { -2..=2 };
                let five: Vec<(i32, Tex)> = around.map(|d: i32| { let t = (m as i32 + d) as usize; (d, tex(&match white { Some(s) => plain(t, s), None => Stored::read(&bytes[t * size..(t + 1) * size], bits, tall).rgb() })) }).collect();
                let clean = if white.is_some() { plain(m, 0.0) } else { stored(&rows(|x, y| light(x, y, m as f64).map(|v| curve.code(v * gain))), tall).rgb() };
                let [see, want, level] = pn_render::fx::film_pair(q, &five, &tex(&clean), hw, hh)?;
                let s: [f32; 2] = std::array::from_fn(|k| level.read::<f16>(0, 2)[k].to_f32());
                let see: Vec<f16> = see.read(0, hw * hh * 44);
                let want: Vec<f16> = want.read(0, hw * hh * 44);
                // what shall be found: what is still wrong with what Pounce's own makes of it
                let n = hw * hh * 12;
                let d: Vec<f16> = (0..n).map(|i| f16::from_f32(see[2 * n + i].to_f32() - want[i].to_f32())).collect();
                let of = |v: &[f16]| (v.iter().map(|v| v.to_f64().powi(2)).sum::<f64>() / v.len() as f64).sqrt();
                let (rms, luma, colour) = (of(&d), of(&d[..n / 3]), of(&d[n / 3..]));
                if !rms.is_finite() || rms > 4.0 {
                    println!("  left out: {luma:.2} {colour:.2} of noise {s:.4?}, {:?}", curve.0);
                    continue;
                }
                out.write_all(bytemuck::cast_slice(&see))?;
                out.write_all(bytemuck::cast_slice(&d))?;
                made += 1;
                if made % 20 == 1 || std::env::var_os("ALL").is_some() {
                    println!("{made}: noise {:.4} {:.4} of {:?}, {bits} bit, {how:.3} bits a pixel: {luma:.2} {colour:.2} left (iso {iso:.2}, {:.1} px a frame)", s[0], s[1], curve.0, back.go[0].hypot(back.go[1]))
                }
            }
        }
    }
    out.flush()?;
    let mut f = out.into_inner()?;
    f.seek(std::io::SeekFrom::Start(0))?;
    f.write_all(&head(made))?;
    println!("pairs {made}");
    Ok(())
}
