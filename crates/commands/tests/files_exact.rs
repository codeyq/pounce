//! cm-output, "reference patches exact", in the files: 64 patches of 16 bits (a PNG) go through a timeline into PNG, TIFF, DPX and EXR of every output, by each
//! way that writes a picture (`frame_save`, `still_export`, a render of one frame, a sequence), and the codes in the file, read by ffmpeg where it is there and
//! by Pounce, are those of the standard, worked out here. Codecs (ProRes, H.264, HEVC, JPEG) cannot be exact: they round coefficients of blocks, not codes.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

type V3 = [f64; 3];
/// 16×4 patches of 16×16.
const W: u32 = 256;
const H: u32 = 64;
/// Codes of 16 bits: greys, primaries and their halves, colours at random.
fn codes() -> Vec<[u16; 3]> {
    let mut v: Vec<[u16; 3]> = (0..=16).map(|i| [(i * 65535 / 16) as u16; 3]).collect();
    for k in 1..7u32 {
        for x in [65535, 32768] {
            v.push(std::array::from_fn(|i| if k >> i & 1 == 1 { x } else { 0 }));
        }
    }
    let mut s = 7u32;
    let mut r = || {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (s >> 16) as u16
    };
    while v.len() < 64 {
        v.push([r(), r(), r()]);
    }
    v
}
/// D65 primaries to XYZ (SMPTE RP 177), and its inverse.
fn to_xyz(p: [[f64; 2]; 3]) -> [V3; 3] {
    let xyz = |c: [f64; 2]| [c[0] / c[1], 1.0, (1.0 - c[0] - c[1]) / c[1]];
    let c = p.map(xyz);
    let m: [V3; 3] = std::array::from_fn(|i| std::array::from_fn(|j| c[j][i]));
    let s = mul(inv(m), xyz([0.3127, 0.3290]));
    std::array::from_fn(|i| std::array::from_fn(|j| m[i][j] * s[j]))
}
fn mul(m: [V3; 3], v: V3) -> V3 {
    std::array::from_fn(|i| (0..3).map(|k| m[i][k] * v[k]).sum())
}
fn inv(m: [V3; 3]) -> [V3; 3] {
    let c = |i: usize, j: usize| {
        let (a, b, d, e) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
        m[a][d] * m[b][e] - m[a][e] * m[b][d]
    };
    let det: f64 = (0..3).map(|j| m[0][j] * c(0, j)).sum();
    std::array::from_fn(|i| std::array::from_fn(|j| c(j, i) / det))
}
const BT709: [[f64; 2]; 3] = [[0.640, 0.330], [0.300, 0.600], [0.150, 0.060]];
const BT2020: [[f64; 2]; 3] = [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]];
const P3: [[f64; 2]; 3] = [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060]];
fn srgb(v: f64) -> f64 {
    if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}
fn pq(v: f64) -> f64 {
    let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0);
    let (c1, c2, c3) = (3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let y = (v * 203.0 / 10_000.0).powf(m1);
    ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
}
fn power(g: f64) -> impl Fn(f64) -> f64 {
    move |v| v.powf(1.0 / g)
}
type Curve = Box<dyn Fn(f64) -> f64>;
fn outputs() -> Vec<(&'static str, [[f64; 2]; 3], Curve)> {
    vec![
        ("rec709", BT709, Box::new(power(2.4))),
        ("rec709-g22", BT709, Box::new(power(2.2))),
        ("srgb", BT709, Box::new(srgb)),
        ("display-p3", P3, Box::new(srgb)),
        ("p3d65-g26", P3, Box::new(power(2.6))),
        ("rec2020", BT2020, Box::new(power(2.4))),
        ("pq", BT2020, Box::new(pq)),
    ]
}
fn want(prims: [[f64; 2]; 3], curve: &dyn Fn(f64) -> f64, c: [u16; 3]) -> V3 {
    let l = c.map(|v| (v as f64 / 65535.0).powf(2.4));
    mul(inv(to_xyz(prims)), mul(to_xyz(BT709), l)).map(|v| curve(if v < 1e-12 { 0.0 } else { v }))
}
struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
impl Kit {
    fn new(name: &str) -> Kit {
        let d = std::env::temp_dir().join(format!("pn-exact-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let k = Kit { app: App::new(Engine::new()), d };
        let c = codes();
        let px = (0..W * H).map(|i| c[(i / W / 16 * 16 + i % W / 16) as usize]).map(|c| [c[0] as f32 / 65535.0, c[1] as f32 / 65535.0, c[2] as f32 / 65535.0, 1.0]).collect();
        let f = k.d.join("patches.png");
        pn_media::save_image(&f, &Image { w: W, h: H, px, color_space: "rec709".into() }, ImageFormat::Png16, 1.0).unwrap();
        k.ok("color_manage", json!({"op": "set", "values": {"working": "rec709", "output": "rec709", "drt": "none"}}));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        k.ok("media_import", json!({"paths": [f]}));
        let m = format!("media:{}", k.app.project().media.keys().next().unwrap());
        k.ok("color_manage", json!({"op": "input", "ids": [m], "space": "rec709"}));
        k.ok("place", json!({"source": {"media": m, "duration": "2"}, "mode": "append"}));
        k
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    /// The four ways to a file of one frame of this kind.
    fn files(&self, space: &str, ext: &str) -> Vec<PathBuf> {
        self.ok("color_manage", json!({"op": "set", "values": {"output": space, "peak_nits": if space == "pq" { 1000 } else { 100 }}}));
        let d = self.d.join(format!("{space}-{ext}"));
        std::fs::create_dir_all(&d).unwrap();
        let one = d.join(format!("saved.{ext}"));
        self.ok("frame_save", json!({"op": "frame", "at": ["10f"], "path": one}));
        self.ok("still_export", json!({"op": "times", "at": ["10f"], "folder": d, "format": ext, "name": "still"}));
        let format = match ext {
            "png" => "png16",
            "tif" => "tiff16",
            "dpx" => "dpx10",
            x => x,
        };
        let mut v = vec![one, d.join(format!("still.{ext}"))];
        for (kind, name) in [("still", "render"), ("image_sequence", "run")] {
            let o = self.ok("render", json!({"op": "add", "path": d.join(format!("{name}.{ext}")), "from": "10f", "to": "12f", "settings": {"kind": kind, "image_format": format}}));
            let w = self.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
            assert_eq!(w["state"], "done", "{w}");
        }
        v.extend(std::fs::read_dir(&d).unwrap().map(|f| f.unwrap().path()).filter(|f| !v.contains(f)).collect::<Vec<_>>());
        assert_eq!(v.len(), 5, "saved, still, rendered, and two of a sequence: {v:?}");
        v
    }
}
/// The codes of 16 bits of the middles of the patches, as ffmpeg reads a file. None without ffmpeg.
fn read_by_ffmpeg(f: &Path) -> Option<Vec<[u16; 3]>> {
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(f).args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb48le", "-"]).output().ok()?;
    assert!(o.status.success() && o.stdout.len() == (W * H * 6) as usize, "{}: {}", f.display(), String::from_utf8_lossy(&o.stderr));
    let at = |k: usize| ((k / 16 * 16 + 8) * W as usize + k % 16 * 16 + 8) * 6;
    Some((0..64).map(|k| std::array::from_fn(|i| u16::from_le_bytes([o.stdout[at(k) + i * 2], o.stdout[at(k) + i * 2 + 1]]))).collect())
}
fn read(f: &Path) -> Vec<V3> {
    let i = pn_media::load_image(f).unwrap_or_else(|e| panic!("{}: {e:#}", f.display()));
    assert_eq!((i.w, i.h), (W, H));
    (0..64).map(|k| i.px[((k / 16 * 16 + 8) * W + k % 16 * 16 + 8) as usize]).map(|p| [0, 1, 2].map(|c| p[c] as f64)).collect()
}
#[test]
fn files_of_sixteen_bits_have_the_codes_of_the_standard() {
    let k = Kit::new("sixteen");
    let mut by_other = 0;
    for (space, prims, curve) in outputs() {
        // (what float numbers can tell of ST 2084 is 12 bits: those codes are exact, of 16 bits they are the same or the next one)
        let off = if space == "pq" { 1.0 } else { 0.0 };
        for ext in ["png", "tif"] {
            for f in k.files(space, ext) {
                let own: Vec<[u16; 3]> = read(&f).iter().map(|p| p.map(|v| (v * 65535.0).round() as u16)).collect();
                let other = read_by_ffmpeg(&f);
                by_other += other.is_some() as usize;
                for got in [Some(own), other].into_iter().flatten() {
                    for (g, c) in got.iter().zip(codes()) {
                        let w = want(prims, &*curve, c).map(|v| v.clamp(0.0, 1.0) * 65535.0);
                        for i in 0..3 {
                            // the nearest code; of one that lies in the middle of two, either
                            let d = (g[i] as f64 - w[i]).abs();
                            assert!(d <= 0.56 + off, "{}: {c:?}.{i} is {}, the standard has {:.3}", f.display(), g[i], w[i]);
                        }
                    }
                }
            }
        }
    }
    println!("{by_other} files were read by ffmpeg too");
}
/// DPX has 10 bits, EXR half floats: the nearest ones.
#[test]
fn files_of_ten_bits_and_of_half_floats_have_the_nearest_ones() {
    let k = Kit::new("ten");
    for (space, prims, curve) in outputs() {
        for ext in ["dpx", "exr"] {
            for f in k.files(space, ext) {
                for (g, c) in read(&f).iter().zip(codes()) {
                    let w = want(prims, &*curve, c);
                    for i in 0..3 {
                        if ext == "dpx" {
                            let d = (g[i] - w[i].clamp(0.0, 1.0)).abs() * 1023.0;
                            assert!(d <= 0.52, "{}: {c:?}.{i} is {}, the standard has {}", f.display(), g[i] * 1023.0, w[i] * 1023.0);
                        } else {
                            let step = 2f64.powf(w[i].abs().max(6.2e-5).log2().floor() - 10.0);
                            assert!((g[i] - w[i]).abs() <= step * 0.5 + 6e-6, "{}: {c:?}.{i} is {}, the standard has {}", f.display(), g[i], w[i]);
                        }
                    }
                }
            }
        }
    }
}
/// What goes in comes out: without any change of space the file has the codes of the other file, bit for bit.
#[test]
fn what_is_not_converted_is_the_same_bits() {
    let k = Kit::new("same");
    for ext in ["png", "tif"] {
        for f in k.files("rec709", ext) {
            let got: Vec<[u16; 3]> = read(&f).iter().map(|p| p.map(|v| (v * 65535.0).round() as u16)).collect();
            assert_eq!(got, codes(), "{}", f.display());
        }
    }
}
