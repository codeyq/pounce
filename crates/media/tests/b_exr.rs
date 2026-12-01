//! OpenEXR (fmt-exr): scan lines and tiles, every compression, several parts and layers, data windows, whole numbers, half and float. The files are
//! written here (`common/exr.rs`); another program (ffmpeg) reads them as a judge of both.
mod common;
#[path = "common/exr.rs"]
mod exr;
use common::*;
use exr::{Part, ch};
use half::f16;
use pn_media::*;
use std::path::{Path, PathBuf};

fn out(name: &str) -> PathBuf {
    home();
    let d = dir().join("out").join(format!("{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn write(f: &Path, parts: &[Part]) {
    std::fs::write(f, exr::file(parts, false, &pn_media::zlib)).unwrap();
}
/// Noise, a ramp, a flat field, values above white and below black: in a place always the same.
fn scene(c: &str, x: i32, y: i32) -> f32 {
    let k = c.bytes().last().unwrap_or(0) as u32;
    let mut n = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ k.wrapping_mul(0xc2b2_ae3d);
    n = (n ^ n >> 15).wrapping_mul(0x2c1b_3c6d);
    n ^= n >> 13;
    let noise = (n & 0xffff) as f32 / 65536.0;
    match (x.rem_euclid(120) / 40, y.rem_euclid(80) / 40) {
        (0, 0) => noise * 4.0 - 0.5,
        (1, 0) => x as f32 / 64.0 + k as f32 * 0.01,
        (2, 0) => 0.18,
        (0, _) => (y as f32 * 0.11 + x as f32 * 0.07).sin() * 0.4 + 0.5 + noise * 0.02,
        (1, _) => 1000.0 + noise * 100.0,
        _ => 0.0,
    }
}
fn stored(kind: u32, v: f32) -> f32 {
    match kind { 1 => f16::from_f32(v).to_f32(), 0 => (v.max(0.0) as u32) as f32, _ => v }
}
/// What ffmpeg reads of a file: red, green, blue, alpha.
fn judge(f: &Path, w: usize, h: usize, alpha: bool) -> Vec<[f32; 4]> {
    // as it decodes them, without a conversion: planes of green, blue, red, alpha in half or float
    let b = run("ffmpeg", &["-v", "error", "-i", f.to_str().unwrap(), "-f", "rawvideo", "-"]);
    let half = b.len() == w * h * if alpha { 8 } else { 6 };
    let v: Vec<f32> = if half { b.as_chunks::<2>().0.iter().map(|b| f16::from_le_bytes(*b).to_f32()).collect() } else { b.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect() };
    assert_eq!(v.len(), w * h * if alpha { 4 } else { 3 }, "{}", f.display());
    (0..w * h).map(|i| [v[i + 2 * w * h], v[i], v[i + w * h], if alpha { v[i + 3 * w * h] } else { 1.0 }]).collect()
}
/// What is stored without a loss is read without one: every mode that has none, halves and floats, lines and tiles, sizes of any kind.
#[test]
fn modes_without_loss_are_exact() {
    let d = out("exr-exact");
    for compression in [0u8, 1, 2, 3, 4] {
        for kind in [1u32, 2] {
            for (w, h, tiles) in [(211, 97, None), (64, 64, None), (1, 1, None), (7, 33, None), (211, 97, Some((64u32, 48u32))), (130, 40, Some((32, 32)))] {
                let f = d.join(format!("{compression}-{kind}-{w}-{}.exr", tiles.is_some()));
                write(&f, &[Part { tiles, ..Part::new(w, h, compression, vec![ch("R", kind), ch("G", kind), ch("B", kind)], scene) }]);
                let i = load_image(&f).unwrap_or_else(|e| panic!("{}: {e:#}", f.display()));
                assert_eq!((i.w as i32, i.h as i32), (w, h));
                let seen = judge(&f, w as usize, h as usize, false);
                for y in 0..h {
                    for x in 0..w {
                        let at = (y * w + x) as usize;
                        let want = ["R", "G", "B"].map(|c| stored(kind, scene(c, x, y)));
                        assert_eq!(i.px[at][..3], want, "{} at {x} {y}", f.display());
                        assert_eq!(i.px[at][3], 1.0);
                        assert_eq!(seen[at][..3], want, "the judge: {} at {x} {y}", f.display());
                    }
                }
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// Alpha of its own kind, colours of another one, whole numbers beside them: each is what was stored.
#[test]
fn kinds_lie_beside_each_other() {
    let d = out("exr-kinds");
    let (w, h) = (90, 70);
    for compression in [0u8, 1, 3, 4, 5, 6, 7, 8, 9] {
        let f = d.join(format!("{compression}.exr"));
        // (floats that 24 bits hold; flat blocks that nothing is lost of)
        let value = |c: &str, x: i32, y: i32| match c {
            "A" => [0.0, 0.25, 0.5, 1.0][(x / 16 % 4) as usize],
            "Z" => 100.0 + (y / 8) as f32,
            "id" => (x / 4 * 64 + y / 4) as f32,
            _ => [0.5f32, 0.25, 1.5, 0.0][(x / 16 % 4) as usize] * [0.0, 0.25, 0.5, 1.0][(x / 16 % 4) as usize],
        };
        write(&f, &[Part::new(w, h, compression, vec![ch("R", 1), ch("G", 1), ch("B", 1), ch("A", 1), ch("Z", 2), ch("id", 0)], value)]);
        let list = layers(&f).unwrap();
        assert_eq!(list.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["", "Z", "id"], "{compression}");
        let m = probe(&f).unwrap();
        assert!(m.video[0].alpha && m.color_space == "linear-rec709", "{m:?}");
        let lossy = compression >= 8;
        let i = load_image(&f).unwrap();
        for y in 0..h {
            for x in 0..w {
                let p = i.px[(y * w + x) as usize];
                let a = value("A", x, y);
                assert_eq!(p[3], a, "{compression} at {x} {y}");
                let want = if a > 0.0 { value("R", x, y) / a } else { 0.0 };
                let off = (p[0] - want).abs();
                assert!(off <= if lossy { 0.02 } else { 0.0 } || lossy && x % 16 > 7 && off < 0.2, "{compression} at {x} {y}: {} {want}", p[0]);
            }
        }
        // whole numbers and depth, each a layer of its own
        for (part, c) in [(2u16, "Z"), (3, "id")] {
            let decode = pn_model::Decode { part, ..Default::default() };
            let v = probe_as(&f, &decode).unwrap();
            assert!(!v.video[0].alpha && v.meta["layer"] == c, "{:?}", v.meta);
            let p = read_layer(&f, part);
            for (x, y) in [(0, 0), (w - 1, h - 1), (40, 33), (3, 69)] {
                assert_eq!(p.px[(y * w + x) as usize], [value(c, x, y), value(c, x, y), value(c, x, y), 1.0], "{compression} {c} at {x} {y}");
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// Through the source, as a timeline has it; values that half floats hold.
fn read_layer(f: &Path, part: u16) -> Image {
    let s = open_video(f, 0, OpenOptions { downscale: 0, decode: pn_model::Decode { part, ..Default::default() }, ..Default::default() }).unwrap();
    let v = s.get(0).unwrap();
    let (w, h) = (v.pb.width(), v.pb.height());
    let px = v
        .pb
        .map_read(0, |b, row| {
            (0..h as usize).flat_map(|y| b[y * row..y * row + w as usize * 8].as_chunks::<8>().0.iter().map(|c| std::array::from_fn(|i| f16::from_le_bytes([c[i * 2], c[i * 2 + 1]]).to_f32()))).collect()
        })
        .unwrap();
    Image { w, h, px, color_space: String::new() }
}
/// What loses something loses what the format says: as another program reads it, and near what was stored.
#[test]
fn modes_with_loss_are_read_as_others_read_them() {
    let d = out("exr-lossy");
    let smooth = |c: &str, x: i32, y: i32| {
        let k = c.bytes().last().unwrap() as f32;
        ((x as f32 * 0.05 + k).sin() * 0.3 + (y as f32 * 0.04).cos() * 0.3 + 0.7) * if (40..80).contains(&x) { 3.0 } else { 1.0 }
    };
    for compression in [5u8, 6, 7, 8, 9] {
        for kind in [1u32, 2] {
            for tiles in [None, Some((40u32, 24u32))] {
                for (deflate, flat) in [(false, false), (true, false), (false, true)] {
                    if compression < 8 && deflate {
                        continue;
                    }
                    let f = d.join(format!("{compression}-{kind}-{}-{deflate}-{flat}.exr", tiles.is_some()));
                    let value = |c: &str, x: i32, y: i32| if flat { 0.25 + (x / 8) as f32 * 0.0 } else { smooth(c, x, y) };
                    // (ffmpeg reads DWA of whole blocks of 8 alone)
                    let (w, h) = if compression < 8 { (157, 289) } else { (160, 304) };
                    std::fs::write(&f, exr::file(&[Part { tiles, ..Part::new(w, h, compression, vec![ch("R", kind), ch("G", kind), ch("B", kind)], value) }], deflate, &pn_media::zlib)).unwrap();
                    let i = load_image(&f).unwrap_or_else(|e| panic!("{}: {e:#}", f.display()));
                    let seen = judge(&f, w as usize, h as usize, false);
                    let (mut far, mut apart) = (0f32, 0f32);
                    for y in 0..h {
                        for x in 0..w {
                            let at = (y * w + x) as usize;
                            for (k, c) in ["R", "G", "B"].into_iter().enumerate() {
                                let want = value(c, x, y);
                                far = far.max((i.px[at][k] - want).abs() / want.max(0.1));
                                apart = apart.max((i.px[at][k] - seen[at][k]).abs() / want.max(0.1));
                            }
                        }
                    }
                    let (most, other) = match compression { 5 => (1e-3, 0.0), 6 | 7 => (0.04, 0.0), _ => (0.08, 0.004) };
                    assert!(far <= most && apart <= other, "{}: {far} from what was stored, {apart} from what the judge reads", f.display());
                }
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// The list of layers is that of the file, over parts and names; each is its own picture.
#[test]
fn parts_and_layers() {
    let d = out("exr-layers");
    let f = d.join("parts.exr");
    let value = |part: f32| move |c: &str, x: i32, y: i32| part + c.bytes().map(|b| b as f32).sum::<f32>() / 1024.0 + (x + y) as f32 / 64.0;
    let rgb = |l: &str| ["R", "G", "B"].map(|c| ch(&if l.is_empty() { c.to_string() } else { format!("{l}.{c}") }, 1)).to_vec();
    let mut first = rgb("");
    first.extend(rgb("diffuse"));
    first.extend([ch("A", 1), ch("depth.Z", 2), ch("normal.X", 1), ch("normal.Y", 1), ch("normal.Z", 1)]);
    let (w, h) = (48, 40);
    write(
        &f,
        &[
            Part { name: "beauty", ..Part::new(w, h, 3, first, value(1.0)) },
            Part { name: "matte", tiles: Some((16, 16)), ..Part::new(w, h, 4, vec![ch("Y", 1)], value(2.0)) },
            Part { name: "spec", ..Part::new(w, h, 1, rgb("light.key"), value(3.0)) },
        ],
    );
    let list = layers(&f).unwrap();
    let got: Vec<(&str, String, &str)> = list.iter().map(|l| (l.name.as_str(), l.channels.join(""), l.compression.as_str())).collect();
    assert_eq!(
        got,
        [
            ("beauty", "ABGR".to_string(), "ZIP"),
            ("beauty.depth", "Z".into(), "ZIP"),
            ("beauty.diffuse", "BGR".into(), "ZIP"),
            ("beauty.normal", "XYZ".into(), "ZIP"),
            ("matte", "Y".into(), "PIZ"),
            ("spec.light.key", "BGR".into(), "RLE"),
        ]
    );
    let sum = |s: &str| s.bytes().map(|b| b as f32).sum::<f32>() / 1024.0;
    for (part, base, names) in [(2u16, 1.0f32, ["depth.Z"; 3]), (3, 1.0, ["diffuse.R", "diffuse.G", "diffuse.B"]), (4, 1.0, ["normal.X", "normal.Y", "normal.Z"]), (5, 2.0, ["Y"; 3]), (6, 3.0, ["light.key.R", "light.key.G", "light.key.B"])] {
        let i = read_layer(&f, part);
        for (x, y) in [(0, 0), (47, 39), (20, 11)] {
            let want = names.map(|n| f16::from_f32(base + sum(n) + (x + y) as f32 / 64.0).to_f32());
            let p = i.px[(y * w + x) as usize];
            assert!((0..3).all(|k| (p[k] - want[k]).abs() < 2e-3), "layer {part} at {x} {y}: {p:?} {want:?}");
        }
    }
    // the first one stands for the file; there is no seventh
    assert_eq!(read_layer(&f, 0).px, read_layer(&f, 1).px);
    let e = probe_as(&f, &pn_model::Decode { part: 7, ..Default::default() }).unwrap_err();
    assert!(format!("{e:#}").contains("6 layers, not 7"), "{e:#}");
    // what is of one part is of no other: the same without names
    let g = d.join("layers.exr");
    write(&g, &[Part::new(w, h, 3, [rgb("a.b"), rgb("c")].concat(), value(0.0))]);
    assert_eq!(layers(&g).unwrap().iter().map(|l| l.name.clone()).collect::<Vec<_>>(), ["a.b", "c"]);
    // luminance and differences of colour at half the size
    let y = d.join("yc.exr");
    let part = |n: &str, _: i32, _: i32| match n { "Y" => 0.5, "RY" => 0.6, _ => -0.2 };
    write(&y, &[Part::new(w, h, 3, vec![ch("Y", 1), exr::Ch { s: 2, ..ch("RY", 1) }, exr::Ch { s: 2, ..ch("BY", 1) }], part)]);
    let p = load_image(&y).unwrap().px[(h / 2 * w + w / 2) as usize];
    let (r, b) = (0.8, 0.4);
    let g = (0.5 - 0.2126 * r - 0.0722 * b) / 0.7152;
    assert!((p[0] - r).abs() < 1e-3 && (p[1] - g).abs() < 1e-3 && (p[2] - b).abs() < 1e-3, "{p:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// The picture is the display window: a data window that is larger is cut, one that is smaller has nothing around it, wherever it lies.
#[test]
fn windows_lie_where_they_lie() {
    let d = out("exr-windows");
    let value = |c: &str, x: i32, y: i32| c.as_bytes()[0] as f32 / 128.0 + x as f32 / 256.0 + y as f32 / 1024.0;
    for (i, (data, display, tiles)) in [
        ([0, 0, 63, 47], [0, 0, 63, 47], None),
        ([-16, -8, 80, 60], [0, 0, 63, 47], None),
        ([10, 12, 40, 30], [0, 0, 63, 47], None),
        ([100, 200, 163, 247], [100, 200, 163, 247], None),
        ([-40, 20, 10, 90], [-20, 0, 43, 47], None),
        ([-16, -8, 80, 60], [0, 0, 63, 47], Some((32u32, 32u32))),
        ([200, 200, 210, 210], [0, 0, 63, 47], None),
    ]
    .into_iter()
    .enumerate()
    {
        for compression in [3u8, 4, 7, 8] {
            let f = d.join(format!("{i}-{compression}.exr"));
            write(&f, &[Part { data, display, tiles, ..Part::new(1, 1, compression, vec![ch("R", 1), ch("G", 1), ch("B", 1), ch("A", 1)], |c, x, y| if c == "A" { 1.0 } else { value(c, x, y) }) }]);
            let img = load_image(&f).unwrap_or_else(|e| panic!("{i} {compression}: {e:#}"));
            let (w, h) = (display[2] - display[0] + 1, display[3] - display[1] + 1);
            assert_eq!((img.w as i32, img.h as i32), (w, h), "{i}");
            let tol = if compression < 5 { 1e-3 } else { 0.06 };
            for y in 0..h {
                for x in 0..w {
                    let (ax, ay) = (display[0] + x, display[1] + y);
                    let inside = (data[0]..=data[2]).contains(&ax) && (data[1]..=data[3]).contains(&ay);
                    let p = img.px[(y * w + x) as usize];
                    if inside {
                        let want = ["R", "G", "B"].map(|c| value(c, ax, ay));
                        assert!((0..3).all(|k| (p[k] - want[k]).abs() < tol) && p[3] == 1.0, "{i} {compression} at {ax} {ay}: {p:?} {want:?}");
                    } else {
                        assert_eq!(p, [0.0; 4], "{i} {compression} at {ax} {ay}");
                    }
                }
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// Cut anywhere and changed anywhere: an error in words or a picture, never an end of the program, never half a picture that is told as whole.
#[test]
fn damage_is_said() {
    let d = out("exr-damage");
    let f = d.join("x.exr");
    let value = |c: &str, x: i32, y: i32| scene(c, x, y);
    for (n, compression) in [1u8, 3, 4, 5, 7, 8, 9].into_iter().enumerate() {
        for tiles in [None, Some((32u32, 16u32))] {
            let whole = exr::file(&[Part { tiles, ..Part::new(70, 40, compression, vec![ch("R", 1), ch("G", 1), ch("B", 1), ch("A", 1), ch("Z", 2)], value) }], n % 2 == 0, &pn_media::zlib);
            std::fs::write(&f, &whole).unwrap();
            load_image(&f).unwrap();
            let cuts: Vec<usize> = (0..40).map(|i| whole.len() * i / 40).chain([whole.len() - 1, whole.len() - 9]).collect();
            for k in cuts {
                std::fs::write(&f, &whole[..k]).unwrap();
                let e = load_image(&f).err().unwrap_or_else(|| panic!("{compression}: {k} of {} bytes gave a picture", whole.len()));
                assert!(format!("{e:#}").contains("x.exr"), "{e:#}");
            }
            let mut r = Rng(compression as u64 * 77 + tiles.is_some() as u64);
            for _ in 0..400 {
                let mut x = whole.clone();
                for _ in 0..1 + r.below(4) {
                    let at = if r.below(2) == 0 { r.below(700.min(x.len())) } else { r.below(x.len()) };
                    x[at] = match r.below(4) { 0 => 0, 1 => 0xff, 2 => x[at] ^ 1 << r.below(8), _ => r.below(256) as u8 };
                }
                std::fs::write(&f, &x).unwrap();
                let _ = layers(&f);
                let _ = load_image(&f);
            }
        }
    }
    // a deep picture is told as one
    let mut deep = exr::file(&[Part::new(16, 16, 3, vec![ch("R", 1), ch("G", 1), ch("B", 1)], value)], false, &pn_media::zlib);
    deep[5] |= 0x08;
    std::fs::write(&f, &deep).unwrap();
    assert!(format!("{:#}", probe(&f).unwrap_err()).contains("deep"));
    assert!(layers(&f).unwrap()[0].deep);
    // a file that claims more than it can hold
    let mut huge = exr::file(&[Part::new(16, 16, 3, vec![ch("R", 1), ch("G", 1), ch("B", 1)], value)], false, &pn_media::zlib);
    for what in [b"dataWindow".as_slice(), b"displayWindow"] {
        let at = huge.windows(what.len()).position(|w| w == what).unwrap() + what.len() + 1 + 6 + 4 + 8;
        huge[at..at + 4].copy_from_slice(&11_000i32.to_le_bytes());
        huge[at + 4..at + 8].copy_from_slice(&11_000i32.to_le_bytes());
    }
    std::fs::write(&f, &huge).unwrap();
    assert!(format!("{:#}", load_image(&f).unwrap_err()).contains("ends before its picture data"));
    std::fs::remove_dir_all(&d).unwrap();
}
/// What is written is read back, here and by another program: exactly in every mode without a loss, and near to it in the others, which are smaller.
#[test]
fn what_is_written_is_read_back() {
    let d = out("exr-write");
    let (w, h) = (208u32, 304u32);
    let smooth = |x: u32, y: u32, c: f32| ((x as f32 * 0.03 + c).sin() * 0.3 + (y as f32 * 0.02).cos() * 0.3 + 0.7) * if x > 100 { 4.0 } else { 1.0 };
    for alpha in [false, true] {
        for float in [false, true] {
            let mut sizes = std::collections::BTreeMap::new();
            for (name, compression, exact) in [
                ("none", ExrCompression::None, true),
                ("zip", ExrCompression::Zip, true),
                ("zips", ExrCompression::Zips, true),
                ("piz", ExrCompression::Piz, true),
                ("rle", ExrCompression::Rle, true),
                ("dwaa", ExrCompression::Dwaa, false),
                ("dwab", ExrCompression::Dwab, false),
            ] {
                for noise in [false, true] {
                    if noise && !exact {
                        continue;
                    }
                    let a = |x: u32, y: u32| if alpha { [1.0, 0.5, 0.25, 0.0][((x / 24 + y / 24) % 4) as usize] } else { 1.0 };
                    let px: Vec<[f32; 4]> = (0..w * h)
                        .map(|i| {
                            let (x, y) = (i % w, i / w);
                            let v = if noise { ["R", "G", "B"].map(|c| scene(c, x as i32, y as i32)) } else { [0.0, 1.0, 2.0].map(|c| smooth(x, y, c)) };
                            [v[0], v[1], v[2], a(x, y)]
                        })
                        .collect();
                    let img = Image { w, h, px, color_space: "linear-rec709".into() };
                    let data = encode_exr(&img, alpha, Exr { compression, float }).unwrap();
                    assert_eq!(data, encode_exr(&img, alpha, Exr { compression, float }).unwrap(), "{name}: the same again");
                    let f = d.join(format!("{name}-{alpha}-{float}-{noise}.exr"));
                    std::fs::write(&f, &data).unwrap();
                    if !noise {
                        sizes.insert(name, data.len());
                    }
                    let l = &layers(&f).unwrap()[0];
                    assert_eq!((l.channels.len(), l.compression.to_lowercase().as_str()), (3 + alpha as usize, name));
                    let (got, seen) = (load_image(&f).unwrap(), judge(&f, w as usize, h as usize, alpha));
                    for (i, p) in img.px.iter().enumerate() {
                        let kept = |v: f32| if float { v } else { f16::from_f32(v).to_f32() };
                        assert_eq!(got.px[i][3], p[3], "{name}");
                        for c in 0..3 {
                            // as it is stored: multiplied
                            let want = kept(p[c] * p[3]);
                            let mine = got.px[i][c] * p[3];
                            let tol = if exact { if alpha { want.abs() * 1e-6 } else { 0.0 } } else { 0.025 * want.abs().max(0.2) };
                            assert!((mine - want).abs() <= tol || p[3] == 0.0, "{name} {alpha} {float} at {i}: {mine} {want}");
                            assert!((seen[i][c] - want).abs() <= if exact { 0.0 } else { 0.025 * want.abs().max(0.2) }, "the judge: {name} {alpha} {float} at {i}: {} {want}", seen[i][c]);
                        }
                    }
                }
            }
            println!("alpha {alpha}, float {float}: {sizes:?}");
            assert!(sizes["zip"] < sizes["none"] && sizes["piz"] < sizes["none"] && sizes["dwaa"] * 3 < sizes["zip"] * 2 && sizes["dwab"] < sizes["dwaa"], "{sizes:?}");
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
