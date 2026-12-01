//! out-still: the profile tag. A still of a timeline whose output is this or that space says so in its file: the ICC profile, taken out of it by the
//! system, has the primaries, the white and the tone curve of the standard (worked out here); EXR has the chromaticities; what a profile cannot
//! express is said another way. And the numbers in the file are those that the profile is about.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
fn kit(name: &str) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-profiles-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let mut c = Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND, ..Default::default() };
    c.gen_params.set(schemas::generator("solid").unwrap(), "color", [0.6, 0.3, 0.15, 1.0], None).unwrap();
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 64, height: 36, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() });
    Kit { app: App::new(Engine::with(Document::new(p))), d }
}
impl Kit {
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn still(&self, space: &str, ext: &str) -> PathBuf {
        self.ok("color_manage", json!({"op": "set", "values": {"output": space}}));
        let f = self.d.join(format!("{space}.{ext}"));
        self.ok("frame_save", json!({"op": "frame", "at": ["0f"], "path": f, "overwrite": true}));
        f
    }
}
type V3 = [f64; 3];
fn mul(m: [V3; 3], v: V3) -> V3 {
    std::array::from_fn(|i| (0..3).map(|k| m[i][k] * v[k]).sum())
}
fn mm(a: [V3; 3], b: [V3; 3]) -> [V3; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}
fn inv(m: [V3; 3]) -> [V3; 3] {
    let c = |a: usize, b: usize, c: usize, d: usize| m[a][b] * m[c][d] - m[a][d] * m[c][b];
    let det = m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1);
    let x = [
        [c(1, 1, 2, 2), -c(0, 1, 2, 2), c(0, 1, 1, 2)],
        [-c(1, 0, 2, 2), c(0, 0, 2, 2), -c(0, 0, 1, 2)],
        [c(1, 0, 2, 1), -c(0, 0, 2, 1), c(0, 0, 1, 1)],
    ];
    x.map(|r| r.map(|v| v / det))
}
fn xyz((x, y): (f64, f64)) -> V3 {
    [x / y, 1.0, (1.0 - x - y) / y]
}
const D65: (f64, f64) = (0.3127, 0.3290);
/// Columns of the matrix of a space, adapted to D50 (Bradford), as a profile has them.
fn colorants(p: [(f64, f64); 3]) -> [V3; 3] {
    let cols = p.map(xyz);
    let m: [V3; 3] = std::array::from_fn(|i| std::array::from_fn(|j| cols[j][i]));
    let s = mul(inv(m), xyz(D65));
    let to: [V3; 3] = std::array::from_fn(|i| std::array::from_fn(|j| m[i][j] * s[j]));
    let b = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];
    let (w, d) = (mul(b, xyz(D65)), mul(b, [0.9642, 1.0, 0.8249]));
    let k: [V3; 3] = std::array::from_fn(|i| std::array::from_fn(|j| if i == j { d[i] / w[i] } else { 0.0 }));
    let a = mm(mm(inv(b), mm(k, b)), to);
    // columns
    std::array::from_fn(|j| std::array::from_fn(|i| a[i][j]))
}
const REC709: [(f64, f64); 3] = [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)];
const P3: [(f64, f64); 3] = [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060)];
const REC2020: [(f64, f64); 3] = [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046)];
const ADOBE: [(f64, f64); 3] = [(0.64, 0.33), (0.21, 0.71), (0.15, 0.06)];
fn srgb(v: f64) -> f64 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
type Standard = (&'static str, [(f64, f64); 3], fn(f64) -> f64);
const ALL: [Standard; 7] = [
    ("srgb", REC709, srgb),
    ("rec709", REC709, |v| v.powf(2.4)),
    ("rec709-g22", REC709, |v| v.powf(2.2)),
    ("display-p3", P3, srgb),
    ("p3d65-g26", P3, |v| v.powf(2.6)),
    ("rec2020", REC2020, |v| v.powf(2.4)),
    ("adobe-rgb", ADOBE, |v| v.powf(2.199_218_75)),
];
struct Icc(Vec<u8>);
impl Icc {
    /// Taken out of a picture by the system; None: the file has none.
    fn of(f: &Path) -> Option<Icc> {
        let to = f.with_extension("icc");
        let _ = std::fs::remove_file(&to);
        let o = Command::new("sips").arg("--extractProfile").arg(&to).arg(f).output().expect("sips");
        std::fs::read(&to).ok().map(Icc).or_else(|| {
            assert!(!String::from_utf8_lossy(&o.stderr).contains("not a valid file"), "{}", String::from_utf8_lossy(&o.stderr));
            None
        })
    }
    fn u32(&self, at: usize) -> u32 {
        u32::from_be_bytes(self.0[at..at + 4].try_into().unwrap())
    }
    fn tag(&self, name: &str) -> Option<&[u8]> {
        (0..self.u32(128) as usize).map(|i| 132 + i * 12).find(|a| &self.0[*a..*a + 4] == name.as_bytes()).map(|a| &self.0[self.u32(a + 4) as usize..][..self.u32(a + 8) as usize])
    }
    fn xyz(&self, name: &str) -> V3 {
        let t = self.tag(name).unwrap_or_else(|| panic!("no {name}"));
        std::array::from_fn(|i| i32::from_be_bytes(t[8 + i * 4..12 + i * 4].try_into().unwrap()) as f64 / 65536.0)
    }
    /// The tone curve of a channel at `v`.
    fn curve(&self, name: &str, v: f64) -> f64 {
        let t = self.tag(name).unwrap_or_else(|| panic!("no {name}"));
        let s = |a: usize| i32::from_be_bytes(t[a..a + 4].try_into().unwrap()) as f64 / 65536.0;
        if &t[..4] == b"para" {
            let p: Vec<f64> = (0..(t.len() - 12) / 4).map(|i| s(12 + i * 4)).collect();
            return match u16::from_be_bytes([t[8], t[9]]) {
                0 => v.powf(p[0]),
                3 => if v >= p[4] { (p[1] * v + p[2]).powf(p[0]) } else { p[3] * v },
                n => panic!("parametric curve {n}"),
            };
        }
        assert_eq!(&t[..4], b"curv");
        let n = u32::from_be_bytes(t[8..12].try_into().unwrap()) as usize;
        let at = |i: usize| u16::from_be_bytes([t[12 + i * 2], t[13 + i * 2]]) as f64;
        match n {
            0 => v,
            1 => v.powf(at(0) / 256.0),
            _ => {
                let x = v * (n - 1) as f64;
                let i = (x as usize).min(n - 2);
                (at(i) + (at(i + 1) - at(i)) * (x - i as f64)) / 65535.0
            }
        }
    }
}
#[test]
fn a_still_says_which_space_it_is_in() {
    let k = kit("icc");
    for (space, primaries, tone) in ALL {
        let want = colorants(primaries);
        for ext in ["png", "tif", "jpg"] {
            let f = k.still(space, ext);
            let p = Icc::of(&f).unwrap_or_else(|| panic!("{space} .{ext} has no profile"));
            assert_eq!(&p.0[12..24], b"mntrRGB XYZ ", "{space} .{ext}: a display profile");
            for (name, w) in ["rXYZ", "gXYZ", "bXYZ"].iter().zip(want) {
                let got = p.xyz(name);
                assert!((0..3).all(|i| (got[i] - w[i]).abs() < 6e-4), "{space} .{ext} {name}: {got:?} and {w:?}");
            }
            for name in ["rTRC", "gTRC", "bTRC"] {
                for i in 1..=20 {
                    let v = i as f64 / 20.0;
                    assert!((p.curve(name, v) - tone(v)).abs() < 1.5e-3, "{space} .{ext} {name} at {v}: {} and {}", p.curve(name, v), tone(v));
                }
            }
            // read again it is the same space, and the same numbers in all of them
            let img = pn_media::load_image(&f).unwrap();
            assert_eq!(img.color_space, space, "{ext}");
        }
    }
}
/// The same light in different spaces is another number in each: what the profile says and what the pixels are belong together.
#[test]
fn the_numbers_are_those_of_the_space() {
    let k = kit("numbers");
    let light = |space: &str| -> V3 {
        let (_, p, tone) = *ALL.iter().find(|x| x.0 == space).unwrap();
        let img = pn_media::load_image(&k.still(space, "tif")).unwrap();
        let v = img.px[img.px.len() / 2];
        let cols = p.map(xyz);
        let m: [V3; 3] = std::array::from_fn(|i| std::array::from_fn(|j| cols[j][i]));
        let s = mul(inv(m), xyz(D65));
        let to: [V3; 3] = std::array::from_fn(|i| std::array::from_fn(|j| m[i][j] * s[j]));
        mul(to, [tone(v[0] as f64), tone(v[1] as f64), tone(v[2] as f64)])
    };
    // two spaces that hold the colour, shown alike
    let (a, b) = (light("rec709"), light("rec709-g22"));
    assert!((0..3).all(|i| (a[i] - b[i]).abs() < 0.02 * a[1]), "{a:?} {b:?}");
    let (a, b) = (light("srgb"), light("display-p3"));
    assert!((0..3).all(|i| (a[i] - b[i]).abs() < 0.02 * a[1]), "{a:?} {b:?}");
}
/// HDR, and formats without profiles: PQ is said by the profile that the system knows; EXR has the chromaticities of its primaries, DPX its codes.
#[test]
fn what_a_profile_cannot_say() {
    let k = kit("other");
    let f = k.still("pq", "png");
    let p = Icc::of(&f).expect("a PNG in PQ has a profile");
    // the code points of H.273 (BT.2020, PQ), in a profile of version 4.4 or beside it
    let b = std::fs::read(&f).unwrap();
    let chunk = b.windows(8).find(|w| &w[..4] == b"cICP").map(|w| w[4..7].to_vec());
    let tag = p.tag("cicp").map(|t| t[8..11].to_vec());
    assert!(chunk.as_deref() == Some(&[9, 16, 0]) || tag.as_deref() == Some(&[9, 16, 0]), "{chunk:?} {tag:?}");
    assert_eq!(pn_media::load_image(&f).unwrap().color_space, "pq");
    for (space, primaries) in [("rec709", REC709), ("rec2020", REC2020), ("acescg", [(0.713, 0.293), (0.165, 0.830), (0.128, 0.044)])] {
        let b = std::fs::read(k.still(space, "exr")).unwrap();
        let at = b.windows(15).position(|w| w == b"chromaticities\0").unwrap_or_else(|| panic!("{space}: no chromaticities"));
        // name, type, size, then eight floats
        let at = at + 15 + b"chromaticities\0".len() + 4;
        let v: Vec<f32> = (0..8).map(|i| f32::from_le_bytes(b[at + i * 4..at + 4 + i * 4].try_into().unwrap())).collect();
        for (i, (x, y)) in primaries.iter().enumerate() {
            assert!((v[i * 2] as f64 - x).abs() < 1e-3 && (v[i * 2 + 1] as f64 - y).abs() < 1e-3, "{space}: {v:?}");
        }
    }
}
/// A render of one frame, and a sequence, have the same tag; a job that writes another space has that of its own.
#[test]
fn renders_say_it_too() {
    let k = kit("render");
    k.ok("color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
    for (kind, file, at) in [("still", "a.png", "a.png"), ("image_sequence", "s.tif", "s_00000000.tif")] {
        for (space, primaries) in [("", REC709), ("display-p3", P3)] {
            let o = k.ok("render", json!({"op": "add", "path": k.d.join(file), "overwrite": true, "from": "0f", "to": "2f", "settings": {"kind": kind, "image_format": if kind == "still" { "png16" } else { "tiff16" }, "color_space": space}}));
            let w = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
            assert_eq!(w["state"], "done", "{w}");
            let f = if kind == "still" { k.d.join(at) } else { std::fs::read_dir(&k.d).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "tif")).min().unwrap() };
            let p = Icc::of(&f).unwrap_or_else(|| panic!("{}", f.display()));
            let (got, want) = (p.xyz("rXYZ"), colorants(primaries)[0]);
            assert!((0..3).all(|i| (got[i] - want[i]).abs() < 6e-4), "{kind} {space}: {got:?} {want:?}");
        }
    }
}
