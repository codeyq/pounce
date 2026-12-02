//! What another decoder (ffmpeg) makes of the files: their length to the sample, their place, their level, and how far they are from what was encoded;
//! what their frames say. Without ffmpeg the frames alone are looked at.
use std::path::{Path, PathBuf};
use std::process::Command;

const TAU: f64 = std::f64::consts::TAU;
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-mp3-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn rnd(s: &mut u32) -> f64 {
    *s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*s >> 8) as f64 / (1u32 << 23) as f64 - 1.0
}
fn signal(kind: &str, rate: u32, ch: usize, n: usize) -> Vec<f32> {
    let mut s = 7;
    let mut past = [[0f64; 16]; 2];
    let mut o = Vec::with_capacity(n * ch);
    for i in 0..n {
        let t = i as f64 / rate as f64;
        let on = if t < 0.25 { 0.0 } else { 1.0 };
        let (l, r) = match kind {
            "tones" => ((t * 440.0 * TAU).sin() * 0.5 * on, (t * 1000.0 * TAU).sin() * 0.1 * on),
            "sweep" => {
                let x = ((100.0 * t + 1000.0 * t * t) * TAU).sin() * 0.4;
                (x, x * 0.7)
            }
            "silence" => (0.0, 0.0),
            // (below 5 kHz: the mean of neighbours, twice)
            "hiss" => {
                for k in 0..2 {
                    let v = rnd(&mut s) * 0.02;
                    past[k].rotate_left(1);
                    past[k][15] = v;
                }
                (past[0].iter().sum::<f64>() / 16.0, past[1].iter().sum::<f64>() / 16.0)
            }
            "square" => {
                let x = if (t * 100.0) as i64 % 2 == 0 { 0.999 } else { -0.999 };
                (x, -x)
            }
            "drums" => {
                let u = t % 0.5;
                let e = if u < 0.2 { 0.0 } else { (-(u - 0.2) * 40.0).exp() * 0.6 };
                (rnd(&mut s) * e, rnd(&mut s) * e * 0.5)
            }
            _ => {
                let x: f64 = (1..12).map(|k| (t * 220.0 * k as f64 * TAU + k as f64).sin() / k as f64 * 0.15).sum();
                let g = 0.5 + 0.5 * (t * 2.0 * TAU).sin();
                (x * g + rnd(&mut s) * 0.003, x * (1.0 - g) + rnd(&mut s) * 0.003)
            }
        };
        o.push(l as f32);
        if ch == 2 {
            o.push(r as f32)
        }
    }
    o
}
fn encode(x: &[f32], rate: u32, ch: usize, kbps: u32, piece: usize) -> Vec<u8> {
    let mut e = pn_mp3::Encoder::new(rate, ch as u32, kbps).unwrap();
    let (mut out, n) = (vec![], e.head_len());
    for p in x.chunks(piece * ch) {
        e.push(p, &mut out)
    }
    let mut head = e.finish(&mut out);
    assert_eq!(head.len(), n);
    head.extend(out);
    head
}
fn decode(f: &Path, ch: usize) -> Option<Vec<Vec<f64>>> {
    let o = Command::new("ffmpeg").args(["-v", "warning", "-i"]).arg(f).args(["-f", "f32le", "-"]).output().ok()?;
    // (it would rather have four frames before it takes something for MP3)
    let said: Vec<String> = String::from_utf8_lossy(&o.stderr).lines().filter(|l| !l.contains("with low score")).map(str::to_string).collect();
    assert!(o.status.success() && said.is_empty(), "{}: {said:?}", f.display());
    let x: Vec<f64> = o.stdout.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64).collect();
    Some((0..ch).map(|c| x.iter().skip(c).step_by(ch).copied().collect()).collect())
}
fn power(x: &[f64]) -> f64 {
    x.iter().map(|v| v * v).sum::<f64>()
}
fn db(x: f64) -> f64 {
    10.0 * x.max(1e-30).log10()
}
/// Every rate, with one and two channels, and every bit rate that it has.
#[test]
fn length_place_and_level() {
    let d = dir("all");
    for (k, rate) in pn_mp3::RATES.into_iter().enumerate() {
        for ch in [1usize, 2] {
            for (j, kbps) in pn_mp3::bitrates(rate).unwrap().iter().copied().enumerate() {
                // (what a bit rate is made for: a quarter of it is tried with two channels, all with one)
                if ch == 2 && j % 3 != k % 3 {
                    continue;
                }
                let n = rate as usize * 2 + 517 + j * 111;
                let x = signal("tones", rate, ch, n);
                let f = d.join("a.mp3");
                std::fs::write(&f, encode(&x, rate, ch, kbps, 7777)).unwrap();
                let Some(y) = decode(&f, ch) else { return };
                let name = format!("{rate} Hz, {ch} channels, {kbps} kb/s");
                for (c, y) in y.iter().enumerate() {
                    assert_eq!(y.len(), n, "{name}: length");
                    let a: Vec<f64> = x.iter().skip(c).step_by(ch).map(|v| *v as f64).collect();
                    // (8 kb/s is no sound that anybody means: it is in its place and no louder)
                    if kbps as usize >= 24 * ch {
                        let d: Vec<f64> = a.iter().zip(y).map(|(a, b)| a - b).collect();
                        assert!(db(power(&a) / power(&d)) > 35.0, "{name}: {:.1} dB", db(power(&a) / power(&d)));
                        assert!(db(power(y) / power(&a)).abs() < 0.05, "{name}: level {:.3}", db(power(y) / power(&a)));
                    }
                }
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// Sounds that are hard in different ways: how far what is decoded is from them, dB. (The least of it is what it was, less a little.)
#[test]
fn how_near_it_is() {
    let d = dir("near");
    for (kind, at) in [
        ("sweep", [(48000, 320, 67.0), (44100, 128, 50.0), (24000, 64, 48.0)]),
        ("square", [(48000, 320, 45.0), (44100, 128, 28.0), (24000, 64, 27.0)]),
        ("music", [(48000, 320, 42.0), (44100, 128, 19.0), (24000, 64, 26.0)]),
        ("hiss", [(48000, 320, 22.0), (44100, 128, 13.08), (24000, 64, 9.6)]),
        ("silence", [(48000, 320, 0.0), (44100, 128, 0.0), (24000, 64, 0.0)]),
    ] {
        for (rate, kbps, least) in at {
            let n = rate as usize * 3 + 99;
            let x = signal(kind, rate, 2, n);
            let f = d.join(format!("{kind}.mp3"));
            std::fs::write(&f, encode(&x, rate, 2, kbps, 480)).unwrap();
            let Some(y) = decode(&f, 2) else { return };
            for (c, y) in y.iter().enumerate() {
                assert_eq!(y.len(), n);
                let a: Vec<f64> = x.iter().skip(c).step_by(2).map(|v| *v as f64).collect();
                let e: Vec<f64> = a.iter().zip(y).map(|(a, b)| a - b).collect();
                if kind == "silence" {
                    assert!(power(y) < 1e-12);
                    continue;
                }
                let s = db(power(&a) / power(&e));
                println!("{kind} {rate} {kbps} {c}: {s:.2}");
                assert!(s > least, "{kind} {rate} {kbps}: {s:.1} dB");
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// What begins at once is not heard before it begins: 10 ms before a stroke there is next to nothing (a long block would spread it over 26 ms).
#[test]
fn a_stroke_is_not_heard_before_it() {
    let d = dir("stroke");
    let (rate, ch) = (44100u32, 2usize);
    let x = signal("drums", rate, ch, rate as usize * 4);
    let f = d.join("a.mp3");
    std::fs::write(&f, encode(&x, rate, ch, 128, 1024)).unwrap();
    let Some(y) = decode(&f, ch) else { return };
    for k in 0..8 {
        let at = ((k as f64 * 0.5 + 0.2) * rate as f64) as usize;
        let ms = |a: f64| (a * 0.001 * rate as f64) as usize;
        let before = power(&y[0][at - ms(26.0)..at - ms(10.0)]) / ms(16.0) as f64;
        let after = power(&y[0][at..at + ms(6.0)]) / ms(6.0) as f64;
        assert!(db(before / after) < -70.0, "stroke {k}: {:.1} dB before it", db(before / after));
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// Noise goes where it is not heard: beside loud low tones a quiet high one stays as clean as they are (white noise of the same bits would lie above it).
#[test]
fn noise_is_where_it_is_not_heard() {
    let d = dir("shape");
    let rate = 44100u32;
    let mut s = 5;
    let x: Vec<f32> = (0..rate as usize * 2)
        .map(|i| {
            let t = i as f64 / rate as f64;
            let low: f64 = (1..40).map(|k| (t * 55.0 * k as f64 * TAU + (k * k) as f64).sin() * 0.03).sum();
            (low + rnd(&mut s) * 0.01 * (t * 900.0 * TAU).sin() + (t * 7000.0 * TAU).sin() * 0.002) as f32
        })
        .collect();
    let f = d.join("a.mp3");
    std::fs::write(&f, encode(&x, rate, 1, 64, 1024)).unwrap();
    let Some(y) = decode(&f, 1) else { return };
    // what is left at 6 to 8 kHz: the mean of both sides of the tone
    let at = |x: &[f64], hz: f64| {
        let (a, b) = x.iter().enumerate().fold((0f64, 0f64), |(a, b), (i, v)| {
            let w = hz * TAU * i as f64 / rate as f64;
            (a + v * w.cos(), b + v * w.sin())
        });
        (a * a + b * b).sqrt() * 2.0 / x.len() as f64
    };
    let y = &y[0][5000..y[0].len() - 5000];
    let (tone, e) = (at(y, 7000.0), x[5000..].iter().zip(y).map(|(a, b)| *a as f64 - b).collect::<Vec<_>>());
    let noise: f64 = (0..40).map(|k| at(&e, 6000.0 + 50.0 * k as f64)).fold(0.0, f64::max);
    let heard: f64 = (0..40).map(|k| at(&e, 200.0 + 50.0 * k as f64)).fold(0.0, f64::max);
    println!("tone {:.1}, noise beside it {:.1}, noise under what is loud {:.1}", 2.0 * db(tone), 2.0 * db(noise), 2.0 * db(heard));
    assert!((tone / 0.002 - 1.0).abs() < 0.1 && noise < heard * 0.25, "{tone} {noise} {heard}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Frames follow one another without a gap, each with the rates that were asked for; the first one says how many there are and what is left out.
#[test]
fn what_the_frames_say() {
    for (rate, ch, kbps) in [(44100u32, 2usize, 128u32), (48000, 2, 320), (32000, 1, 32), (22050, 2, 64), (16000, 1, 8)] {
        let x = signal("music", rate, ch, rate as usize * 3 + 1);
        let b = encode(&x, rate, ch, kbps, 5000);
        let first = rate >= 32000;
        let list = pn_mp3::bitrates(rate).unwrap();
        let (mut i, mut frames, mut sound) = (0, 0, 0);
        while i < b.len() {
            assert_eq!((b[i], b[i + 1]), (0xff, if first { 0xfb } else { 0xf3 }), "{rate} {kbps}: frame {frames} at {i}");
            let k = list[(b[i + 2] >> 4) as usize - 1];
            assert_eq!(b[i + 3] >> 6, if ch == 1 { 3 } else { 1 });
            let n = (if first { 144_000 } else { 72_000 } * k / rate) as usize + (b[i + 2] >> 1 & 1) as usize;
            if frames > 0 {
                assert_eq!(k, kbps);
                sound += n;
            }
            (i, frames) = (i + n, frames + 1);
        }
        assert_eq!(i, b.len());
        // a constant rate is one: as many bytes as it says
        let secs = (frames - 1) as f64 * if first { 1152.0 } else { 576.0 } / rate as f64;
        assert!((sound as f64 - secs * kbps as f64 * 125.0).abs() < 2.0);
        let at = 4 + match (first, ch) {
            (true, 2) => 32,
            (true, _) | (false, 2) => 17,
            _ => 9,
        };
        assert_eq!(&b[at..at + 4], b"Info");
        assert_eq!(u32::from_be_bytes(b[at + 8..at + 12].try_into().unwrap()), frames - 1);
        assert_eq!(u32::from_be_bytes(b[at + 12..at + 16].try_into().unwrap()) as usize, b.len());
        let d = u32::from_be_bytes([0, b[at + 141], b[at + 142], b[at + 143]]);
        assert_eq!((d >> 12) as u64 + (d & 4095) as u64 + (x.len() / ch) as u64, (frames as u64 - 1) * if first { 1152 } else { 576 });
        // the same sound in other pieces is the same file
        for piece in [1, 575, 100_000] {
            assert!(encode(&x, rate, ch, kbps, piece) == b, "pieces of {piece}");
        }
    }
}
#[test]
fn every_length_comes_back() {
    let d = dir("short");
    for (rate, ch) in [(48000u32, 2usize), (22050, 1)] {
        for n in [1usize, 2, 575, 576, 577, 1151, 1152, 1153, 2000, 4607, 4608] {
            // (of frames of 576 samples ffmpeg leaves out a whole number at the end of so short a sound)
            if n < 500 && rate < 32000 {
                continue;
            }
            let x = signal("sweep", rate, ch, n);
            let f = d.join("a.mp3");
            std::fs::write(&f, encode(&x, rate, ch, 64, 333)).unwrap();
            if let Some(y) = decode(&f, ch) {
                assert!(y.iter().all(|y| y.len() == n), "{rate} Hz, {n} samples: {}", y[0].len());
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// One sample that is no number is silence, and what comes behind it is heard.
#[test]
fn what_is_no_number_is_silence() {
    let d = dir("nan");
    let mut x = signal("tones", 48000, 1, 48000);
    // (where the tone goes through zero)
    (x[24000], x[24109], x[24218]) = (f32::NAN, f32::INFINITY, f32::NEG_INFINITY);
    let f = d.join("a.mp3");
    std::fs::write(&f, encode(&x, 48000, 1, 128, 1024)).unwrap();
    let Some(y) = decode(&f, 1) else { return };
    for at in (22000..26000).step_by(200) {
        let top = y[0][at..at + 200].iter().fold(0f64, |m, v| m.max(v.abs()));
        assert!((0.45..0.56).contains(&top), "{at}: {top}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// No sound makes it stop: what is no number, what is far too loud, what changes with every sample.
#[test]
fn any_sound_is_taken() {
    let mut s = 3;
    for kind in 0..5 {
        let x: Vec<f32> = (0..48000usize)
            .map(|i| match kind {
                0 => [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e30, 0.0][i % 6],
                1 => (rnd(&mut s) * 4.0) as f32,
                2 => if i % 2 == 0 { 1.0 } else { -1.0 },
                3 => if i % 977 == 0 { 8.0 } else { 0.0 },
                _ => f32::MIN_POSITIVE * (i % 7) as f32,
            })
            .collect();
        for (rate, ch, kbps) in [(48000, 2, 320), (44100, 1, 32), (32000, 2, 32), (24000, 2, 160), (16000, 1, 8)] {
            let b = encode(&x, rate, ch, kbps, 911);
            assert!(b.len() > 100);
        }
    }
}
#[test]
fn what_there_is_not() {
    for (rate, ch, kbps, why) in [(96000, 2, 320, "44100, 48000, 32000"), (48000, 6, 320, "1 or 2 channels"), (48000, 2, 200, "192, 224"), (24000, 2, 320, "144, 160")] {
        let e = pn_mp3::Encoder::new(rate, ch, kbps).err().unwrap();
        assert!(e.contains(why), "{e}");
    }
    assert!(pn_mp3::bitrates(96000).is_none());
}
/// How fast it is (the machine decides: a number, no bound). `cargo test --release -p pn-mp3 -- --ignored --nocapture speed`
#[test]
#[ignore = "a measurement"]
fn speed() {
    for kbps in [128, 320] {
        let x = signal("music", 48000, 2, 48000 * 60);
        let t = std::time::Instant::now();
        let n = encode(&x, 48000, 2, kbps, 48000).len();
        println!("{kbps} kb/s: {:.0} times real time, {n} bytes", 60.0 / t.elapsed().as_secs_f64());
    }
}
