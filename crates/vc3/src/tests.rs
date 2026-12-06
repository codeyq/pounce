//! What the encoder makes is read by the decoder of `pn_dnx` (written after other sources; nothing of it is in the encoder), and compared with
//! what the decoding clauses of the standard make of the same quantized values (8.2.7 equation 8.1, 8.2.8 equation 8.3), sample by sample.
use super::*;

/// A picture with edges, a ramp and fine detail in every plane: (luma, Cb Cr pairs), samples at `bits`.
fn chart(w: usize, h: usize, c444: bool, bits: u32, seed: u32) -> (Vec<u16>, Vec<u16>) {
    let max = (1u32 << bits) - 1;
    let lo = 16 << (bits - 8);
    let hi = 235 << (bits - 8);
    let mut s = seed.wrapping_mul(2_654_435_761) | 1;
    let mut noise = move || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        s
    };
    let mut y = vec![0u16; w * h];
    for j in 0..h {
        for i in 0..w {
            let ramp = lo + (hi - lo) * i as u32 / w.max(2) as u32;
            let v = if (i / 7 + j / 5) % 3 == 0 {
                ramp
            } else if j > h / 2 {
                (ramp + (noise() % 64)).min(max)
            } else {
                (lo + hi) / 2 + ((i * 37 + j * 11) % 23) as u32
            };
            y[j * w + i] = v as u16;
        }
    }
    let cw = if c444 { w } else { w.div_ceil(2) };
    let mut c = vec![0u16; cw * 2 * h];
    for j in 0..h {
        for i in 0..cw {
            let mid = 128 << (bits - 8);
            c[j * cw * 2 + i * 2] = (mid + ((i * 3) % 90) as u32 - 45 + (noise() % 9)).min(max) as u16;
            c[j * cw * 2 + i * 2 + 1] = (mid - ((j * 5) % 70) as u32 + 35) as u16;
        }
    }
    (y, c)
}
fn bytes(v: &[u16], bits: u32) -> Vec<u8> {
    if bits == 8 { v.iter().map(|x| *x as u8).collect() } else { v.iter().flat_map(|x| (x << (16 - bits)).to_le_bytes()).collect() }
}
fn picture<'a>(y: &'a [u8], c: &'a [u8], w: usize, c444: bool, words: bool) -> Picture<'a> {
    let n = if words { 2 } else { 1 };
    let cw = if c444 { w } else { w.div_ceil(2) };
    Picture { luma: y, luma_stride: w * n, chroma: c, chroma_stride: cw * 2 * n, words }
}
/// Planes as `pn_dnx` writes them, in samples.
fn decode(frame: &[u8], w: usize, h: usize, c444: bool, words: bool) -> (pn_dnx::Info, Vec<u16>, Vec<u16>) {
    let info = pn_dnx::info(frame).expect("a frame that the decoder knows");
    let n = if words { 2 } else { 1 };
    let cw = if c444 { w } else { w.div_ceil(2) };
    let (mut y, mut c) = (vec![0u8; w * h * n], vec![0u8; cw * 2 * h * n]);
    let r = pn_dnx::decode(frame, &mut pn_dnx::Planes { luma: &mut y, luma_stride: w * n, chroma: &mut c, chroma_stride: cw * 2 * n }, 1)
        .expect("decoded");
    assert!(r.rows.is_empty(), "rows that the decoder found damaged: {:?}", r.rows);
    let bits = info.bits as u32;
    let back = |b: &[u8]| -> Vec<u16> {
        if words {
            b.as_chunks::<2>().0.iter().map(|x| u16::from_le_bytes(*x) >> (16 - bits)).collect()
        } else {
            b.iter().map(|x| *x as u16).collect()
        }
    };
    (info, back(&y), back(&c))
}
/// What the clauses of decoding make of the frame: the scale factor of every scan line from its first macroblock (7.2.11, Figure 30), the
/// quantized values from the encoder, equation 8.1, the inverse DCT 8.3 in floating point, the level of 8.2.8.3.
fn model(e: &Encoder, frame: &[u8], p: &Picture<'_>) -> (Vec<u16>, Vec<u16>) {
    let (w, h) = (e.w, e.h);
    let c444 = e.cid.c444;
    let cw = if c444 { w } else { w.div_ceil(2) };
    let bits = e.cid.bits as u32;
    let (mut y, mut c) = (vec![0u16; w * h], vec![0u16; cw * 2 * h]);
    let nb = e.blocks();
    for s in 0..e.ns {
        let at = e.header + u32::from_be_bytes(frame[0x170 + 4 * s..][..4].try_into().unwrap()) as usize;
        let q = (u16::from_be_bytes([frame[at], frame[at + 1]]) >> 5) as u32;
        let line = e.transform(p, s);
        for m in 0..e.nw {
            for k in 0..nb {
                let b = &line.coef[(m * nb + k) * 64..][..64];
                let div = e.divisors(q, k);
                let chroma = !c444 && !matches!(k, 0 | 1 | 4 | 5);
                let wt = if chroma { &e.cid.weights.chroma } else { &e.cid.weights.luma };
                let mut x = [0f64; 64];
                x[0] = b[0] as f64;
                for r in 1..64 {
                    let a = e.amp(b[r], &div, r) as i64;
                    if a == 0 {
                        continue;
                    }
                    let (wq, pp) = (wt[ZIGZAG[r] as usize] as i64 * q as i64, e.cid.p as i64);
                    let half = if wt[ZIGZAG[r] as usize] as i64 != pp { pp / 2 } else { 0 };
                    let v = (a * wq + wq / 2 + half) / pp;
                    x[ZIGZAG[r] as usize] = if b[r] < 0 { -v } else { v } as f64;
                }
                let (comp, bx, by) = if c444 {
                    ((k % 6) / 2, m * 16 + (k % 2) * 8, s * 16 + (k / 6) * 8)
                } else {
                    match k {
                        0 | 1 | 4 | 5 => (0, m * 16 + (k % 2) * 8, s * 16 + (k / 4) * 8),
                        2 | 6 => (1, m * 8, s * 16 + (k / 4) * 8),
                        _ => (2, m * 8, s * 16 + (k / 4) * 8),
                    }
                };
                for j in 0..8 {
                    for i in 0..8 {
                        let mut sum = 0f64;
                        for v in 0..8 {
                            for u in 0..8 {
                                let cu = if u == 0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
                                let cv = if v == 0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
                                let pi = std::f64::consts::PI;
                                sum += cu
                                    * cv
                                    * x[v * 8 + u]
                                    * (((2 * i + 1) * u) as f64 * pi / 16.0).cos()
                                    * (((2 * j + 1) * v) as f64 * pi / 16.0).cos();
                            }
                        }
                        let val = (sum / 4.0 + (1 << (bits - 1)) as f64).round().clamp(0.0, ((1 << bits) - 1) as f64) as u16;
                        let (xx, yy) = (bx + i, by + j);
                        match comp {
                            0 if xx < w && yy < h => y[yy * w + xx] = val,
                            1 | 2 if xx < cw && yy < h => c[yy * cw * 2 + xx * 2 + comp - 1] = val,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    (y, c)
}
fn psnr(a: &[u16], b: &[u16], bits: u32) -> f64 {
    let mse: f64 = a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>() / a.len() as f64;
    let peak = ((1 << bits) - 1) as f64;
    10.0 * (peak * peak / mse.max(1e-9)).log10()
}

/// A picture of soft ramps and a few edges: every scan line fits at the finest scale factor.
fn soft(w: usize, h: usize, c444: bool, bits: u32) -> (Vec<u16>, Vec<u16>) {
    let s = 1u32 << (bits - 8);
    let y: Vec<u16> = (0..w * h)
        .map(|k| ((40 + (k % w) * 150 / w + (k / w) * 30 / h) as u32 * s + if ((k % w) / 16).is_multiple_of(2) { 0 } else { 9 * s }) as u16)
        .collect();
    let cw = if c444 { w } else { w.div_ceil(2) };
    let c: Vec<u16> = (0..cw * 2 * h).map(|k| ((100 + (k % (cw * 2)) * 50 / (cw * 2) + (k % 2) * 20) as u32 * s) as u16).collect();
    (y, c)
}
fn scale_factors(e: &Encoder, f: &[u8]) -> Vec<u32> {
    (0..e.ns)
        .map(|s| {
            let at = e.header + u32::from_be_bytes(f[0x170 + 4 * s..][..4].try_into().unwrap()) as usize;
            (u16::from_be_bytes([f[at], f[at + 1]]) >> 5) as u32
        })
        .collect()
}
fn off(a: &[u16], b: &[u16]) -> i32 {
    a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap_or(0)
}
const CASES: [(Class, usize, usize, u32); 11] = [
    (Class::Lb, 200, 120, 1274),
    (Class::Sq, 200, 120, 1273),
    (Class::Hq, 200, 120, 1272),
    (Class::Hqx, 200, 120, 1271),
    (Class::Ycc444, 200, 120, 1270),
    (Class::Hq, 1920, 1080, 1238),
    (Class::Sq, 1920, 1080, 1237),
    (Class::Hqx, 1920, 1080, 1235),
    (Class::Lb, 1920, 1080, 1253),
    (Class::Ycc444, 136, 100, 1270),
    (Class::Sq, 30, 18, 1273),
];

/// Where nothing is lost to the scale factor, the decoder of `pn_dnx` makes of every frame what the clauses make of it, within one code (its
/// inverse DCT is another one): the order of the coefficients (Figure 48), the weights (Annex D, and D.4 for 1271 as the decoders in use read
/// it), the blocks of a macroblock (Tables 5 and 6), the DC prediction and every code of Annex E; 1270 is read as Y'CbCr (CLF 1, ACF 1).
#[test]
fn the_decoder_reads_what_the_clauses_say() {
    for (class, w, h, cid) in CASES {
        let e = Encoder::new(class, w as u32, h as u32, Volume::Bt709).unwrap();
        let (bits, c444, words) = (e.bits() as u32, e.is_444(), e.bits() > 8);
        let (y, c) = soft(w, h, c444, bits);
        let (yb, cb) = (bytes(&y, bits), bytes(&c, bits));
        let p = picture(&yb, &cb, w, c444, words);
        let f = e.encode(&p, 4).unwrap();
        assert!(scale_factors(&e, &f).iter().all(|q| *q == 1), "{cid}: the picture does not fit at the finest scale factor");
        let (info, dy, dc) = decode(&f, w, h, c444, words);
        assert_eq!(info.chroma, if c444 { pn_dnx::Chroma::C444 } else { pn_dnx::Chroma::C422 }, "{cid}");
        let (my, mc) = model(&e, &f, &p);
        assert!(
            off(&dy, &my) <= 1 && off(&dc, &mc) <= 1,
            "{cid}: the decoder and the clauses differ by {} and {}",
            off(&dy, &my),
            off(&dc, &mc)
        );
    }
}
/// Every class at sizes of both profiles, with detail that needs coarse scale factors: the decoder reads every row, the header says what
/// was asked for, and both the decoder and the clauses give the picture back.
#[test]
fn every_class_comes_back() {
    for (class, w, h, cid) in CASES {
        let e = Encoder::new(class, w as u32, h as u32, Volume::Bt709).unwrap();
        assert_eq!(e.cid(), cid);
        let (bits, c444, words) = (e.bits() as u32, e.is_444(), e.bits() > 8);
        let (y, c) = chart(w, h, c444, bits, cid);
        let (yb, cb) = (bytes(&y, bits), bytes(&c, bits));
        let p = picture(&yb, &cb, w, c444, words);
        let f = e.encode(&p, 4).unwrap();
        assert_eq!(f.len(), e.frame_bytes(), "{cid}");
        assert_eq!(&f[f.len() - 4..], &[0x60, 0x0d, 0xc0, 0xde]);
        let (info, dy, dc) = decode(&f, w, h, c444, words);
        assert_eq!(
            (info.cid, info.width, info.height, info.bits as u32, info.interlaced, info.alpha),
            (cid, w as u32, h as u32, bits, false, false)
        );
        let (my, mc) = model(&e, &f, &p);
        // small frames (8 and 12 kB) for a picture full of noise
        let least = if e.frame_bytes() < 20_000 || class == Class::Sq {
            28.0
        } else if class == Class::Lb {
            22.0
        } else if bits == 8 {
            33.0
        } else {
            36.0
        };
        for (what, a, b) in [("the clauses", &my, &mc), ("the decoder", &dy, &dc)] {
            let (py, pc) = (psnr(&y, a, bits), psnr(&c, b, bits));
            eprintln!("{cid} {w}x{h}, {what}: {py:.1} and {pc:.1} dB");
            assert!(py > least && pc > least, "{cid} {w}x{h}, {what}: {py:.1} and {pc:.1} dB");
        }
    }
}
/// 4:2:0 of DNxHR (7.2.5: SSC 01b; table 4): every code of luma and of the colours is the one that was coded or the next one.
#[test]
fn colours_of_half_the_lines() {
    for (class, w, h) in [(Class::Hqx, 336usize, 176usize), (Class::Hq, 256, 250), (Class::Lb, 1280, 720)] {
        let e = Encoder::new(class, w as u32, h as u32, Volume::Bt709).unwrap().quarter();
        let (bits, words) = (e.bits() as u32, e.bits() > 8);
        let (y, _) = soft(w, h, false, bits);
        let (cw, ch) = (w / 2, h / 2);
        let c: Vec<u16> = (0..cw * 2 * ch).map(|k| ((90 + k % 2 * 30 + (k / 2 % cw) * 40 / cw + (k / 2 / cw) * 60 / ch) << (bits - 8)) as u16).collect();
        let (yb, cb) = (bytes(&y, bits), bytes(&c, bits));
        let f = e.encode(&picture(&yb, &cb, w, false, words), 4).unwrap();
        let (info, dy, dc) = decode(&f, w, h, false, words);
        assert_eq!((info.chroma, info.width, info.height, info.bits as u32), (pn_dnx::Chroma::C420, w as u32, h as u32, bits));
        assert!(off(&y, &dy) <= 1 << (bits - 8) && off(&c, &dc[..c.len()]) <= 1 << (bits - 8), "{w}x{h}: {} {}", off(&y, &dy), off(&c, &dc[..c.len()]));
        // and nothing is written below the colours
        assert!(dc[c.len()..].iter().all(|v| *v == 0));
    }
}
/// The size of a frame is that of Table C.1, or of equation 7.1.
#[test]
fn frames_have_their_size() {
    let size = |c, w, h| Encoder::new(c, w, h, Volume::Bt709).unwrap().frame_bytes();
    assert_eq!(size(Class::Hq, 1920, 1080), 917_504);
    assert_eq!(size(Class::Sq, 1920, 1080), 606_208);
    assert_eq!(size(Class::Lb, 1920, 1080), 188_416);
    // 3840 x 2160: 240 x 135 macroblocks, 917504 · 32400 / 8160 = 3643000, to 4096: 3641344
    assert_eq!(size(Class::Hqx, 3840, 2160), 3_641_344);
    assert_eq!(size(Class::Ycc444, 1920, 1080), 1_835_008);
    assert_eq!(size(Class::Lb, 64, 64), 8192);
    // 13 x 8 macroblocks: 917504 · 104 / 8160 = 11693, up to 12288
    assert_eq!(size(Class::Hq, 200, 120), 12_288);
    assert!(Encoder::new(Class::Hq, 1921, 1080, Volume::Bt709).is_err());
    assert!(Encoder::new(Class::Hq, 0, 1080, Volume::Bt709).is_err());
    assert_eq!(Encoder::new(Class::Hq, 1920, 1080, Volume::Bt2020).err(), Some(Error::Volume));
    // the header of 2160 lines: 640 bytes and 4 for each of the 67 scan lines beyond 68
    let e = Encoder::new(Class::Hqx, 3840, 2160, Volume::Bt2020).unwrap();
    assert_eq!((e.header, e.ns), (908, 135));
}
/// The coarsest scale factor of a frame is the finest with which it fits, and no line that has it could have the next finer one.
#[test]
fn the_frame_is_filled() {
    let (w, h) = (320, 192);
    let e = Encoder::new(Class::Sq, w as u32, h as u32, Volume::Bt709).unwrap();
    let (y, c) = chart(w, h, false, 8, 7);
    let (yb, cb) = (bytes(&y, 8), bytes(&c, 8));
    let p = picture(&yb, &cb, w, false, false);
    let f = e.encode(&p, 2).unwrap();
    let rows: Vec<Line> = (0..e.ns).map(|s| e.transform(&p, s)).collect();
    let q = scale_factors(&e, &f);
    let used: u64 = (0..e.ns).map(|s| e.line_bits(&rows[s], q[s])).sum();
    let budget = (e.frame - e.header - 4) as u64 * 8;
    assert!(used <= budget);
    let coarse = *q.iter().max().unwrap();
    assert!(coarse > 2, "the chart is too easy for the test");
    assert!(q.iter().all(|x| *x == coarse || *x == coarse - 1));
    let finer: u64 = (0..e.ns).map(|s| e.line_bits(&rows[s], coarse - 1)).sum();
    assert!(finer > budget, "every line one step finer would have fitted");
    for s in (0..e.ns).filter(|s| q[*s] == coarse) {
        assert!(e.line_bits(&rows[s], coarse - 1) - e.line_bits(&rows[s], coarse) > budget - used, "line {s} could have been finer");
    }
    // what was counted is what was written
    let written: u64 = (0..e.ns)
        .map(|s| {
            let at = |s: usize| u32::from_be_bytes(f[0x170 + 4 * s..][..4].try_into().unwrap()) as u64;
            if s + 1 < e.ns { at(s + 1) - at(s) } else { 0 }
        })
        .sum::<u64>()
        * 8;
    let counted: u64 = (0..e.ns - 1).map(|s| e.line_bits(&rows[s], q[s])).sum();
    assert_eq!(written, counted);
}
/// The scale factor is guessed from every fourth scan line; where those are unlike the others (flat where the rest is noise, or the other way
/// round), the frame still has the finest one with which it fits, and the next finer one would not fit.
#[test]
fn the_guess_does_not_decide() {
    let (w, h) = (320usize, 512usize);
    let e = Encoder::new(Class::Hq, w as u32, h as u32, Volume::Bt709).unwrap();
    assert!(e.ns >= 16, "every line would be read for the guess");
    for noisy_seen in [false, true] {
        let (noise, _) = chart(w, h, false, 8, 11);
        // scan lines 0, 4, 8 … are those of the guess
        let y: Vec<u16> = (0..w * h).map(|k| if (k / w / 16 % 4 == 0) == noisy_seen { noise[k] } else { 120 }).collect();
        let c = vec![128u16; w * h];
        let (yb, cb) = (bytes(&y, 8), bytes(&c, 8));
        let p = picture(&yb, &cb, w, false, false);
        let f = e.encode(&p, 3).unwrap();
        let rows: Vec<Line> = (0..e.ns).map(|s| e.transform(&p, s)).collect();
        let budget = (e.frame - e.header - 4) as u64 * 8;
        let all = |q: u32| (0..e.ns).map(|s| e.line_bits(&rows[s], q)).sum::<u64>();
        let q = *scale_factors(&e, &f).iter().max().unwrap();
        assert!(all(q) <= budget, "{noisy_seen}: scale factor {q} does not fit");
        assert!(q == 1 || all(q - 1) > budget, "{noisy_seen}: scale factor {} would have fitted", q - 1);
    }
}
/// No coefficient becomes more after equation 8.1 than the inverse DCT takes (Table 14), however coarse the scale factor.
#[test]
fn what_is_written_stays_in_range() {
    let e = Encoder::new(Class::Lb, 64, 32, Volume::Bt709).unwrap();
    for q in [1, 7, 100, 700, 2047] {
        for k in 0..8 {
            let d = e.divisors(q, k);
            let w = if matches!(k, 0 | 1 | 4 | 5) { &e.cid.weights.luma } else { &e.cid.weights.chroma };
            for r in 1..64 {
                let (a, wq) = (d.most[r] as i64, w[ZIGZAG[r] as usize] as i64 * q as i64);
                let half = if wq / q as i64 != 32 { 16 } else { 0 };
                assert!(a == 0 || (a * wq + wq / 2 + half) / 32 <= 1023, "q {q} r {r}");
                assert!(((a + 1) * wq + wq / 2 + half) / 32 > 1023 || a == 1024);
            }
        }
    }
}
/// A picture of one basis function in every block (each block another one of the 63, in luma, Cb and Cr), of 10 bits.
fn bases(w: usize, h: usize, c444: bool) -> (Vec<u16>, Vec<u16>) {
    let b = basis();
    let at = |k: usize, i: usize, j: usize| 512 + (180.0 * b[k % 8][i] * b[k / 8][j] * 4.0).round() as i32;
    let y: Vec<u16> = (0..w * h).map(|n| at(1 + (n % w / 8 + n / w / 8 * w / 8) % 63, n % w % 8, n / w % 8) as u16).collect();
    let cw = if c444 { w } else { w / 2 };
    let c: Vec<u16> = (0..cw * 2 * h)
        .map(|n| {
            let (x, yy, comp) = (n % (cw * 2) / 2, n / (cw * 2), n % 2);
            at(1 + (x / 8 + yy / 8 * cw / 8 + 17 * comp + 5) % 63, x % 8, yy % 8) as u16
        })
        .collect();
    (y, c)
}
/// ffmpeg, from outside, with a limit: what it wrote, or None without it.
fn ffmpeg_out(args: &[&str]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut child = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-threads", "4"])
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut v = vec![];
        let _ = out.read_to_end(&mut v);
        v
    });
    let t = std::time::Instant::now();
    loop {
        if let Ok(Some(s)) = child.try_wait() {
            assert!(s.success(), "ffmpeg {args:?}");
            return reader.join().ok();
        }
        if t.elapsed().as_secs() > 60 {
            let _ = std::process::Command::new("kill").args(["-TERM", &child.id().to_string()]).status();
            let _ = child.wait();
            panic!("ffmpeg {args:?} did not end within a minute");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
/// What the decoders in use make of 1271 and 1270 (ffmpeg's, from outside; `pn_dnx` reads as it does): every block of one basis function at the
/// finest scale factor comes back within 3 codes of 1023, so every weight is the one they read; 1270 is Y'CbCr to them. The header and the
/// first macroblock carry the bits that Avid's codec and ffmpeg's encoder write (measured: a DNxHR 444 file of Avid's codec, 0x2C = 0xC1 and ACF 1;
/// a DNxHR HQX file of Avid's codec and ffmpeg's encoder, 0x2C = 0x80 and 0 after the scale factor).
#[test]
fn decoders_in_use_read_it() {
    if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
        return pn_base::skips::missing("ffmpeg");
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vc3-tests");
    std::fs::create_dir_all(&dir).unwrap();
    for (class, cid, fmt, c444, head) in [(Class::Hqx, 1271, "yuv422p10le", false, 0x80), (Class::Ycc444, 1270, "yuv444p10le", true, 0xc1)]
    {
        let (w, h) = (256usize, 128usize);
        let e = Encoder::new(class, w as u32, h as u32, Volume::Bt709).unwrap();
        let (y, c) = bases(w, h, c444);
        let (yb, cb) = (bytes(&y, 10), bytes(&c, 10));
        let f = e.encode(&picture(&yb, &cb, w, c444, true), 4).unwrap();
        assert_eq!(e.cid(), cid);
        assert!(scale_factors(&e, &f).iter().all(|q| *q == 1), "{cid}: the picture does not fit at the finest scale factor");
        let first = u16::from_be_bytes([f[e.header], f[e.header + 1]]) >> 4;
        assert_eq!((f[0x2c], first & 1), (head, c444 as u16), "{cid}: the bits of coding control B and ACF");
        let path = dir.join(format!("{cid}-{}.dnxhd", std::process::id()));
        std::fs::write(&path, &f).unwrap();
        let p = path.to_str().unwrap();
        let probe = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "stream=pix_fmt", "-of", "csv=p=0", "-f", "dnxhd", p])
            .output();
        let said = probe.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let raw = ffmpeg_out(&["-f", "dnxhd", "-i", p, "-f", "rawvideo", "-pix_fmt", fmt, "-"]);
        let _ = std::fs::remove_file(&path);
        assert_eq!(said, fmt, "{cid}: what ffmpeg takes the picture for");
        let s: Vec<u16> = raw.unwrap().as_chunks::<2>().0.iter().map(|x| u16::from_le_bytes(*x)).collect();
        let cw = if c444 { w } else { w / 2 };
        assert_eq!(s.len(), w * h + 2 * cw * h, "{cid}");
        let (sy, rest) = s.split_at(w * h);
        let sc: Vec<u16> = (0..cw * h).flat_map(|i| [rest[i], rest[cw * h + i]]).collect();
        let (oy, oc) = (off(sy, &y), off(&sc, &c));
        eprintln!(
            "{cid}: ffmpeg's decoding is {:.1} and {:.1} dB from the source, {oy} and {oc} codes at most",
            psnr(sy, &y, 10),
            psnr(&sc, &c, 10)
        );
        assert!(oy <= 3 && oc <= 3, "{cid}: a basis function comes back off by {oy} (luma) or {oc} (colours) codes");
        let (_, dy, dc) = decode(&f, w, h, c444, true);
        assert!(off(&dy, &y) <= 3 && off(&dc, &c) <= 3, "{cid}: pn_dnx reads it otherwise");
    }
}
/// Frames a second at 3840 x 2160 (HQ of 8 bits, HQX of 10, 444 of 10), with the threads that a render gives it (as many as the processor has, 8 at
/// most), of a picture of noise and edges. Run by hand: `cargo test --release -p pn-vc3 -- --ignored --nocapture how_long`; `VC3_CLASS=hq|hqx|444`
/// measures one alone (as the processor time of the process, which a busy machine does not change, is counted from outside).
#[test]
#[ignore]
fn how_long_a_frame_takes() {
    let (w, h) = (3840usize, 2160usize);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let only = std::env::var("VC3_CLASS").unwrap_or_default();
    for (class, name) in [(Class::Hq, "hq"), (Class::Hqx, "hqx"), (Class::Ycc444, "444")] {
        if !only.is_empty() && only != name {
            continue;
        }
        let e = Encoder::new(class, w as u32, h as u32, Volume::Bt709).unwrap();
        let (bits, c444) = (e.bits() as u32, e.is_444());
        let (y, c) = chart(w, h, c444, bits, 3);
        let (yb, cb) = (bytes(&y, bits), bytes(&c, bits));
        let p = picture(&yb, &cb, w, c444, bits > 8);
        let _ = e.encode(&p, threads).unwrap();
        let t = std::time::Instant::now();
        for _ in 0..8 {
            let _ = e.encode(&p, threads).unwrap();
        }
        let s = t.elapsed().as_secs_f64() / 8.0;
        eprintln!(
            "3840 x 2160 {} ({}): {:.1} ms a frame, {:.1} frames a second, {threads} threads",
            e.cid(),
            ["HQ", "HQX", "444"][class as usize - 2],
            s * 1000.0,
            1.0 / s
        );
    }
}
