//! What the frame processors of the system make of pictures whose truth is known, and what is told where they are not there.
use pn_gpu::{PixelBuffer, fourcc};
use pn_vision::apple::processor::{self, Processor};

const W: u32 = 640;
const H: u32 = 360;

fn hash(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E3779B1) ^ (y as u32).wrapping_mul(0x85EBCA77) ^ s.wrapping_mul(0xC2B2AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16777216.0
}
fn noise(x: f32, y: f32, s: u32) -> f32 {
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let m = |a: f32, b: f32, t: f32| a + (b - a) * t;
    m(m(hash(i, j, s), hash(i + 1, j, s), fx), m(hash(i, j + 1, s), hash(i + 1, j + 1, s), fx), fy)
}
fn fbm(mut x: f32, mut y: f32, s: u32) -> f32 {
    let (mut a, mut r) = (0.5, 0.0);
    for i in 0..5 {
        r += a * noise(x, y, s + i * 17);
        (x, y) = (x * 1.6 - y * 1.2 + 11.3, x * 1.2 + y * 1.6 + 5.7);
        a *= 0.5
    }
    r
}
type Px = Vec<[f32; 3]>;
/// A textured ground that moves slowly and a disc with a texture of its own that crosses it.
fn scene(t: f32) -> Px {
    (0..W * H)
        .map(|i| {
            let (x, y) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5);
            let (u, v) = (x - 9.0 * t, y - 3.0 * t);
            let g = 0.2 + 0.5 * fbm(u * 0.02, v * 0.02, 3);
            let mut c = [g, g * 0.92, g * 0.8];
            let (cx, cy) = (250.0 + 17.0 * t, 180.0 - 6.0 * t);
            let d = (x - cx).hypot(y - cy);
            let k = (65.5 - d).clamp(0.0, 1.0);
            let m = 0.3 + 0.6 * fbm((x - cx) * 0.03 + 50.0, (y - cy) * 0.03, 8);
            let o = [m, 0.3 * m, 0.15 + 0.2 * m];
            (0..3).for_each(|i| c[i] += (o[i] - c[i]) * k);
            c
        })
        .collect()
}
fn half_buffer(p: &Px, w: u32, h: u32) -> PixelBuffer {
    let mut b = PixelBuffer::new(w, h, fourcc(b"RGhA")).unwrap();
    b.map_write(0, |d, row| {
        for y in 0..h as usize {
            for x in 0..w as usize {
                let c = p[y * w as usize + x];
                for k in 0..4 {
                    let v = if k < 3 { c[k] } else { 1.0 };
                    d[y * row + x * 8 + k * 2..][..2].copy_from_slice(&half::f16::from_f32(v).to_le_bytes())
                }
            }
        }
    })
    .unwrap();
    b.freeze()
}
fn read(b: &PixelBuffer) -> Px {
    let (w, h) = (b.width() as usize, b.height() as usize);
    b.map_read(0, |d, row| {
        (0..w * h)
            .map(|i| {
                let at = (i / w) * row + (i % w) * 8;
                [0, 1, 2].map(|k| half::f16::from_le_bytes([d[at + k * 2], d[at + k * 2 + 1]]).to_f32())
            })
            .collect()
    })
    .unwrap()
}
fn psnr(a: &Px, b: &Px) -> f32 {
    let e: f64 = a.iter().zip(b).flat_map(|(x, y)| (0..3).map(move |k| ((x[k] - y[k]) as f64).powi(2))).sum::<f64>() / (a.len() * 3) as f64;
    (-10.0 * e.max(1e-12).log10()) as f32
}
/// The tests take turns: one of them makes the processors go away.
static TURN: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
/// Whether it is on this Mac (what is asked here is then said, and nothing is measured).
fn here(p: Processor, w: u32, h: u32) -> bool {
    let why = processor::why_not(p, w, h);
    println!("{p:?} {}: {}", processor::version(p), why.as_deref().unwrap_or("there"));
    why.is_none()
}
#[test]
fn what_is_not_there_is_told() {
    let _g = TURN.lock();
    for p in [Processor::Between, Processor::Enlarge] {
        let there = here(p, W, H);
        assert!(processor::why_not(p, 20_000, 20_000).is_some(), "{p:?}");
        processor::refuse(true);
        let why = processor::why_not(p, W, H);
        processor::refuse(false);
        assert!(why.is_some_and(|w| w.contains("no such frame processor")), "{p:?}");
        assert_eq!(processor::why_not(p, W, H).is_none(), there, "{p:?}: {:?}", processor::why_not(p, W, H));
    }
    // (of a size of its own: a session that is open is not asked again)
    processor::refuse(true);
    let e = processor::enlarge(&half_buffer(&vec![[0.5; 3]; 128 * 72], 128, 72));
    processor::refuse(false);
    assert!(e.is_err());
}
/// What opens a client of the hardware encoder by itself is in no source of the product (docs/WORKING.md, rule 1; measured: .
#[test]
fn nothing_here_reaches_the_hardware_encoder() {
    fn each(d: &std::path::Path, f: &mut dyn FnMut(&std::path::Path, &str)) {
        let Ok(list) = std::fs::read_dir(d) else { return };
        for p in list.flatten().map(|e| e.path()) {
            match p.extension().and_then(|e| e.to_str()) {
                _ if p.is_dir() => each(&p, f),
                Some("rs" | "m" | "mm" | "h" | "c" | "swift") => f(&p, &std::fs::read_to_string(&p).unwrap_or_default()),
                _ => {}
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (mut seen, mut bad, mut made) = (0, vec![], 0);
    for c in std::fs::read_dir(&crates).unwrap().flatten() {
        each(&c.path().join("src"), &mut |p, text| {
            seen += 1;
            for (i, line) in text.lines().enumerate() {
                let code = line.trim_start();
                if code.contains("VTTemporalNoiseFilter") && !code.starts_with("//") {
                    bad.push(format!("{}:{}: {code}", p.display(), i + 1))
                }
            }
            // both processors are made with the motion that is given, so that they look for none themselves
            if p.ends_with("apple/processor.rs") {
                for (what, at) in [("usePrecomputedFlow_qualityPrioritization_revision(", 3), ("inputType_usePrecomputedFlow_qualityPrioritization_revision(", 5)] {
                    for (k, _) in text.match_indices(what).filter(|(k, _)| text[..*k].ends_with("frameHeight_") || text[..*k].ends_with("scaleFactor_")) {
                        let list: Vec<&str> = text[k + what.len()..].lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("//")).take(8).collect();
                        assert_eq!(list.get(at), Some(&"true,"), "{list:?}");
                        made += 1
                    }
                }
            }
        })
    }
    assert!(seen > 300 && made == 2, "{seen} files, {made} processors");
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn a_picture_is_enlarged() {
    let _g = TURN.lock();
    let (w, h) = (W / 4, H / 4);
    if !here(Processor::Enlarge, w, h) {
        return;
    }
    let full = scene(0.0);
    let mean = |x: u32, y: u32| -> [f32; 3] { std::array::from_fn(|k| (0..16).map(|i| full[((y * 4 + i / 4) * W + x * 4 + i % 4) as usize][k]).sum::<f32>() / 16.0) };
    let small: Px = (0..w * h).map(|i| mean(i % w, i / w)).collect();
    let b = half_buffer(&small, w, h);
    let out = processor::enlarge(&b).unwrap();
    assert_eq!((out.width(), out.height()), (W, H));
    let a = read(&out);
    let near: Px = (0..W * H).map(|i| small[((i / W / 4) * w + i % W / 4) as usize]).collect();
    println!("{:.2} dB, as squares {:.2}", psnr(&a, &full), psnr(&near, &full));
    // (what it makes up of noise is not the noise: along edges alone it is used, `b_ml`)
    assert!(psnr(&a, &full) > 36.0);
    assert!(a == read(&processor::enlarge(&b).unwrap()));
}
/// A picture that is not whole is asked for once more, and is an error when it is not whole again; so is a command that the GPU did not do.
#[test]
fn a_broken_picture_is_not_given_away() {
    use pn_base::fault;
    let _g = TURN.lock();
    let (w, h) = (W / 4, H / 4);
    if !here(Processor::Enlarge, w, h) {
        return;
    }
    let b = half_buffer(&vec![[0.4, 0.5, 0.6]; (w * h) as usize], w, h);
    let good = read(&processor::enlarge(&b).unwrap());
    assert!(good.iter().flatten().all(|v| v.is_finite()));
    // (the processor writes 65535 for what is opaque, which is no number in halves)
    let opaque = |b: &PixelBuffer| b.map_read(0, |d, row| (0..b.height() as usize).all(|y| d[y * row..][..b.width() as usize * 8].chunks_exact(8).all(|p| p[6..8] == [0x00, 0x3c]))).unwrap();
    assert!(opaque(&processor::enlarge(&b).unwrap()));
    for place in ["processor.broken", "gpu.frame processor"] {
        fault::arm(place, 1);
        assert!(read(&processor::enlarge(&b).unwrap()) == good, "{place}: the second one is another picture");
        assert_eq!(fault::left(place), 0, "{place} was not met");
        fault::arm(place, 2);
        let e = processor::enlarge(&b).map(|_| ()).expect_err(place);
        assert_eq!(fault::left(place), 0, "{place}");
        println!("{place}: {e:#}");
    }
    assert!(read(&processor::enlarge(&b).unwrap()) == good);
}
#[test]
fn what_stands_still_is_between_itself() {
    let _g = TURN.lock();
    if !here(Processor::Between, W, H) {
        return;
    }
    let p = scene(0.0);
    let (fw, fh) = processor::flow_size(W, H).unwrap();
    let still = || PixelBuffer::new(fw, fh, fourcc(b"2C0h")).map(|mut b| { b.map_write(0, |d, _| d.fill(0)).unwrap(); b.freeze() }).unwrap();
    let pair = processor::Pair { a: half_buffer(&p, W, H), b: half_buffer(&p, W, H), there: still(), back: still() };
    for out in processor::between(&pair, &[0.25, 0.5]).unwrap() {
        println!("{:.2} dB", psnr(&read(&out), &p));
        assert!(psnr(&read(&out), &p) > 45.0)
    }
    assert!(processor::between(&pair, &[]).is_err());
}
