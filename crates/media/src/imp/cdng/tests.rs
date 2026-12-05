use super::*;
#[path = "../../../tests/common/cdng.rs"]
pub(super) mod made;
use made::{Form, PLAIN};

const W: u32 = 112;
const H: u32 = 72;
fn light(x: u32, y: u32) -> [f64; 3] {
    let n = (x * 7919 + y * 104729) % 997;
    [(x as f64 / W as f64).powi(2), (y as f64 / H as f64).powi(2), n as f64 / 997.0]
}
fn forms() -> Vec<(String, Form)> {
    let mut v: Vec<(String, Form)> = vec![];
    for bits in [8, 10, 12, 14, 16] {
        let black = [if bits < 12 { 12 } else { 200 }; 4];
        v.push((format!("{bits} bits"), Form { bits, black, ..PLAIN }));
        v.push((format!("{bits} bits, big"), Form { bits, black, big: true, strip: 10, ..PLAIN }));
        v.push((format!("{bits} bits, tiles"), Form { bits, black, tile: Some((32, 16)), ..PLAIN }));
        for predictor in 1..=7 {
            v.push((format!("{bits} bits, jpeg {predictor}"), Form { bits, black, jpeg: predictor, ..PLAIN }));
        }
        for shape in 1..=2 {
            v.push((format!("{bits} bits, jpeg as {shape}"), Form { bits, black, jpeg: 1, shape, tile: Some((64, 32)), ..PLAIN }));
        }
        v.push((format!("{bits} bits, jpeg that begins anew"), Form { bits, black, jpeg: 4, restart: 8, strip: 24, ..PLAIN }));
        v.push((format!("{bits} bits, curve"), Form { bits, black: [300; 4], curve: true, jpeg: 1, ..PLAIN }));
    }
    v.push(("blacks of their own".into(), Form { bits: 12, black: [100, 200, 300, 400], ..PLAIN }));
    v.push(("a mask".into(), Form { bits: 12, black: [100, 200, 300, 400], mask: [6, 4, 2, 8], tile: Some((32, 32)), jpeg: 1, shape: 1, ..PLAIN }));
    v.push(("an odd mask".into(), Form { bits: 14, black: [100, 200, 300, 400], mask: [5, 3, 0, 0], ..PLAIN }));
    for (i, p) in [[0, 1, 1, 2], [1, 0, 2, 1], [1, 2, 0, 1], [2, 1, 1, 0]].into_iter().enumerate() {
        v.push((format!("pattern {i}"), Form { pattern: p, ..PLAIN }));
    }
    v
}
fn mosaic(d: &[u8]) -> Result<(Frame, Vec<u16>)> {
    let f = frame(d)?.context("foreign")?;
    let (w, h) = f.size();
    let row = w as usize * 2 + 14;
    let mut to = vec![0u8; row * h as usize];
    f.mosaic(d, &mut to, row)?;
    let v = (0..h as usize).flat_map(|y| to[y * row..][..w as usize * 2].as_chunks::<2>().0.iter().map(|b| u16::from_ne_bytes(*b)).collect::<Vec<_>>()).collect();
    Ok((f, v))
}
/// Every packing, every predictor, strips and tiles: each sensel is what was written, to the code.
#[test]
fn every_sensel() {
    for (name, f) in forms() {
        let d = made::file(&f, W, H, 0, &light);
        let (fr, got) = mosaic(&d).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((fr.size(), fr.bits as u32, fr.lossless), ((W, H), f.bits, f.jpeg > 0), "{name}");
        assert_eq!([[0, 1, 1, 2], [1, 0, 2, 1], [1, 2, 0, 1], [2, 1, 1, 0]][fr.pattern as usize], f.pattern, "{name}");
        // the exposed ones of what was packed
        let all = made::codes(&f, W, H, &light);
        let [l, t, r, _] = f.mask;
        let sw = W + l + r;
        let full = ((1u32 << f.bits) - 1) as f64;
        let white = if f.curve { 65535.0 } else { full };
        let most = *f.black.iter().max().unwrap() as f64;
        let foot = fr.levels()[0] as f64 * 65535.0;
        assert_eq!(foot.round(), 4096.0);
        for y in 0..H {
            for x in 0..W {
                let c = all[((y + t) * sw + x + l) as usize] as f64;
                let linear = if f.curve { (65535.0 * (c / full).powi(2)).round() } else { c };
                let black = f.black[((y & 1) * 2 + (x & 1)) as usize] as f64;
                let want = ((linear - black) / (white - most) * (65535.0 - foot) + foot).round().clamp(0.0, 65535.0);
                let is = got[(y * W + x) as usize] as f64;
                assert!((is - want).abs() <= 1.0, "{name}: {x},{y}: {is} instead of {want}");
            }
        }
    }
}
/// The neutral, the matrices and the light are read as the specification says: one calibration, two, with forward matrices and without, all say the same of the
/// same sensor.
#[test]
fn colours() {
    let want = pn_color::Gamut::Rec709.to(pn_color::Gamut::Rec2020);
    for (name, f) in [
        ("one", PLAIN),
        ("forward", Form { forward: true, ..PLAIN }),
        ("two", Form { two: true, ..PLAIN }),
        ("two, forward", Form { two: true, forward: true, ..PLAIN }),
    ] {
        let fr = frame(&made::file(&f, W, H, 0, &light)).unwrap().unwrap();
        assert!((fr.gain[0] - 2.0).abs() < 1e-4 && (fr.gain[2] - 1.0 / 0.7).abs() < 1e-4 && fr.gain[1] == 1.0 && (fr.gain[3] - 1.0).abs() < 1e-4, "{name}: {:?}", fr.gain);
        assert!((6400.0..6600.0).contains(&fr.kelvin), "{name}: {}", fr.kelvin);
        for i in 0..9 {
            assert!((fr.matrix[i] as f64 - want.0[i]).abs() < 0.004, "{name}: {:?} instead of {:?}", fr.matrix, want.0);
        }
    }
}
/// Rate, timecode, reel and how it was shot.
#[test]
fn what_a_frame_says() {
    let fr = frame(&made::file(&Form { rate: (24000, 1001), ..PLAIN }, W, H, 50, &light)).unwrap().unwrap();
    assert_eq!((fr.rate, fr.timecode), (Some(FrameRate::new(24000, 1001)), Some([0x02, 0x02, 0, 0x10])));
    for (k, v) in [("reel", "A001"), ("iso", "800"), ("camera.model", "Synthetic film")] {
        assert!(fr.meta.iter().any(|m| m.0 == k && m.1 == v), "{k}: {:?}", fr.meta);
    }
}
/// What is not read here is the system's, and nothing that is hurt is taken for whole.
#[test]
fn hurt_and_foreign() {
    let d = made::file(&Form { bits: 12, jpeg: 1, shape: 1, tile: Some((32, 32)), ..PLAIN }, W, H, 0, &light);
    for n in 0..60 {
        let cut = &d[..d.len() - 1 - n * d.len() / 80];
        assert!(mosaic(cut).is_err(), "{n}");
    }
    // a piece that ends before its samples do, also where its marker of the end says that it is whole
    let v: Vec<u16> = (0..64 * 32).map(|i| (i * 37 % 4096) as u16).collect();
    let j = made::jpeg(&v, (64, 32, 1), 12, 1, 0);
    assert_eq!(lossless(&j, v.len()).unwrap(), v);
    for n in [1usize, 20, 200, 1000] {
        let mut cut = j[..j.len() - 2 - n].to_vec();
        assert!(lossless(&cut, v.len()).is_err(), "{n}");
        cut.extend([0xff, 0xd9]);
        assert!(lossless(&cut, v.len()).is_err(), "{n}");
    }
    assert!(frame(b"II\x2a\0\x08\0\0\0").is_err() && frame(b"").is_err());
}
/// Bits changed, bytes cut, doubled and exchanged: no panic, no standing still, and no more memory than its picture takes.
#[test]
fn mutations() {
    let files: Vec<Vec<u8>> = forms().iter().step_by(3).map(|(_, f)| made::file(f, W, H, 0, &light)).collect();
    let rounds: u64 = std::env::var("ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(6000);
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut r = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let (mut came, mut not) = (0, 0);
    for k in 0..rounds {
        let mut d = files[(r() % files.len() as u64) as usize].clone();
        // the directory is what matters most
        let span = if r() % 3 == 0 { d.len() as u64 } else { 1200 };
        for _ in 0..1 + r() % 6 {
            let i = (r() % span.min(d.len() as u64)) as usize;
            match r() % 5 {
                0 => d[i] ^= 1 << (r() % 8),
                1 => d[i] = r() as u8,
                2 => d[i] = 255,
                3 => d[i] = 0,
                _ => {
                    if d.len() > 2000 && r() % 8 == 0 {
                        d.truncate(d.len() - (r() % 1000) as usize)
                    }
                }
            }
        }
        let t = std::time::Instant::now();
        match std::panic::catch_unwind(|| mosaic_small(&d)).unwrap_or_else(|_| panic!("round {k} panicked")) {
            true => came += 1,
            false => not += 1,
        }
        assert!(t.elapsed().as_secs() < 20, "round {k}");
    }
    println!("{came} came, {not} did not");
    assert!(came > rounds / 20 && not > rounds / 20);
}
/// (a picture that claims to be huge is none that a test has to make room for)
fn mosaic_small(d: &[u8]) -> bool {
    match frame(d) {
        Ok(Some(f)) if f.size().0 as u64 * f.size().1 as u64 <= 1 << 22 => mosaic(d).is_ok(),
        _ => false,
    }
}
/// How long a frame takes, by hand (`SIZE` 4096x2160).
#[test]
#[ignore = "a measurement"]
fn speed() {
    let (w, h) = (4096, 2160);
    for (name, f) in [
        ("12 bits", Form { bits: 12, ..PLAIN }),
        ("12 bits, lossless, tiles", Form { bits: 12, jpeg: 1, shape: 1, tile: Some((512, 540)), ..PLAIN }),
        ("12 bits, lossless, one strip", Form { bits: 12, jpeg: 1, shape: 1, ..PLAIN }),
    ] {
        let d = made::file(&f, w, h, 0, &|x, y| light(x % W, y % H));
        let fr = frame(&d).unwrap().unwrap();
        let mut to = vec![0u8; (w * h * 2) as usize];
        let mut best = f64::MAX;
        for _ in 0..12 {
            let t = std::time::Instant::now();
            fr.mosaic(&d, &mut to, w as usize * 2).unwrap();
            best = best.min(t.elapsed().as_secs_f64());
        }
        println!("{name}: {:.1} MB, {:.1} ms", d.len() as f64 / 1e6, best * 1e3);
    }
}
