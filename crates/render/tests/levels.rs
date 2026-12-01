//! The codes of an exported picture: 64 to 940 and 0 to 1023, with and without what lies beyond, in every buffer that encoders take, for BT.709 and
//! BT.2020 (ITU-R BT.709-6 and BT.2100-3: Y' = Kr R' + Kg G' + Kb B', offsets and spans in integers, written here from the standards).
use pn_gpu::*;
use pn_media::*;
use pn_render::*;

/// Kr, Kb.
const MATRICES: [(u16, f64, f64); 2] = [(1, 0.2126, 0.0722), (9, 0.2627, 0.0593)];
const COLOURS: [[f64; 3]; 16] = [
    [0.0, 0.0, 0.0],
    [1.0, 1.0, 1.0],
    [0.5, 0.5, 0.5],
    [0.25, 0.25, 0.25],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 1.0, 1.0],
    [1.0, 0.0, 1.0],
    [1.0, 1.0, 0.0],
    [0.75, 0.5, 0.25],
    [0.125, 0.375, 0.625],
    // beyond black and white
    [-0.05, -0.05, -0.05],
    [1.05, 1.05, 1.05],
    [-0.1, -0.1, -0.1],
    [1.125, 1.125, 1.125],
];
/// What the standard says: Y', Cb, Cr as codes with a fraction, held in what the levels allow.
fn want(c: [f64; 3], (kr, kb): (f64, f64), levels: Levels, bits: u32) -> [f64; 3] {
    let y = kr * c[0] + (1.0 - kr - kb) * c[1] + kb * c[2];
    let (cb, cr) = ((c[2] - y) / (2.0 * (1.0 - kb)), (c[0] - y) / (2.0 * (1.0 - kr)));
    let (s, top) = ((1u32 << (bits - 8)) as f64, ((1u32 << bits) - 1) as f64);
    let mid = 128.0 * s;
    match levels {
        Levels::Full => [y * top, mid + cb * top, mid + cr * top].map(|v| v.clamp(0.0, top)),
        Levels::Video => [(16.0 + 219.0 * y.clamp(0.0, 1.0)) * s, mid + 224.0 * s * cb, mid + 224.0 * s * cr],
        // the codes 0 to 3 and 1020 to 1023 (0 and 255) are for synchronisation
        Levels::VideoExtended => [(16.0 + 219.0 * y) * s, mid + 224.0 * s * cb, mid + 224.0 * s * cr].map(|v| v.clamp(s, top - s)),
    }
}
#[test]
fn codes_are_those_of_the_standard() {
    let q = &gpu().main;
    // patches of 32×32
    let (w, h) = (COLOURS.len() * 32, 32usize);
    let half = |v: f64| half::f16::from_f64(v).to_le_bytes();
    let px = |i: usize| {
        let c = COLOURS[i % w / 32];
        [half(c[0]), half(c[1]), half(c[2]), half(1.0)].concat()
    };
    let t = q.texture_from(w as u32, h as u32, fmt::RGBA16F, &(0..w * h).flat_map(px).collect::<Vec<u8>>());
    for (four, bits, cw, ch) in [
        (b"x444", 10u32, 1usize, 1usize),
        (b"xf44", 10, 1, 1),
        (b"x422", 10, 2, 1),
        (b"xf22", 10, 2, 1),
        (b"x420", 10, 2, 2),
        (b"xf20", 10, 2, 2),
        (b"420v", 8, 2, 2),
        (b"420f", 8, 2, 2),
        (b"422v", 8, 2, 1),
    ] {
        let name = String::from_utf8_lossy(four).into_owned();
        let full = matches!(four, b"xf44" | b"xf22" | b"xf20" | b"420f");
        for levels in if full { vec![Levels::Full] } else { vec![Levels::Video, Levels::VideoExtended] } {
            for (matrix, kr, kb) in MATRICES {
                let pb: NewPixelBuffer = PixelBuffer::new(w as u32, h as u32, fourcc(four)).unwrap();
                let mut cmd = q.cmd("levels");
                to_pixel_buffer(&mut cmd, &t, &pb, matrix, levels, 77).unwrap();
                cmd.commit().wait().unwrap();
                let pb = pb.freeze();
                let bytes = if bits == 8 { 1 } else { 2 };
                let code = |plane: usize, x: usize, y: usize, c: usize| -> f64 {
                    let mut v = 0.0;
                    pb.map_read(plane, |d, bpr| {
                        let o = y * bpr + (x * if plane == 0 { 1 } else { 2 } + c) * bytes;
                        v = if bits == 8 { d[o] as f64 } else { (u16::from_le_bytes([d[o], d[o + 1]]) >> 6) as f64 }
                    })
                    .unwrap();
                    v
                };
                for (k, c) in COLOURS.iter().enumerate() {
                    let want = want(*c, (kr, kb), levels, bits);
                    // the middle 16×16 of a patch
                    let (mut sum, mut lo, mut hi) = ([0.0f64; 3], [f64::MAX; 3], [f64::MIN; 3]);
                    let mut n = [0.0f64; 3];
                    for y in 8..24 {
                        for x in k * 32 + 8..k * 32 + 24 {
                            let mut add = |i: usize, v: f64| {
                                sum[i] += v;
                                n[i] += 1.0;
                                lo[i] = lo[i].min(v);
                                hi[i] = hi[i].max(v)
                            };
                            add(0, code(0, x, y, 0));
                            if x % cw == 0 && y % ch == 0 {
                                add(1, code(1, x / cw, y / ch, 0));
                                add(2, code(1, x / cw, y / ch, 1))
                            }
                        }
                    }
                    for i in 0..3 {
                        let mean = sum[i] / n[i];
                        let at = format!("{name} {levels:?} matrix {matrix} {c:?} plane {i}");
                        assert!((mean - want[i]).abs() < 0.2, "{at}: {mean:.2}, the standard has {:.2}", want[i]);
                        assert!(lo[i] >= want[i].floor() - 1.0 && hi[i] <= want[i].ceil() + 1.0, "{at}: {} to {}", lo[i], hi[i]);
                        // black, white and the middle of chroma are integers: no noise on them
                        if (want[i] - want[i].round()).abs() < 1e-9 && k < 2 {
                            assert_eq!((lo[i], hi[i]), (want[i], want[i]), "{at}");
                        }
                    }
                }
            }
        }
    }
}
