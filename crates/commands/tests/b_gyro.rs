//! clip-gyro-stabilize: recordings whose motion is known, as cameras of five makers and telephones write them, at every rate, with rolling shutter, cut,
//! retimed and turned. What is left of the shake is measured in the pictures that come out.
mod cutting;
mod recorded;
use cutting::*;
use pn_vision::gyro::{self, Quat, V3};
use recorded::*;
use serde_json::{Value, json};
use std::sync::OnceLock;

const W: usize = 640;
const H: usize = 360;
/// Focal length in heights, unless a test has another.
const F: f64 = 1.1;

/// How a hand holds a camera: turns about its axes in radians, at a time in seconds.
fn hand(t: f64) -> V3 {
    let s = |f: f64, p: f64| (t * f * std::f64::consts::TAU + p).sin();
    [
        0.006 * s(1.3, 0.2) + 0.004 * s(3.7, 1.1) + 0.0018 * s(7.9, 2.0),
        0.007 * s(1.1, 2.2) + 0.004 * s(4.3, 0.4) + 0.0016 * s(8.7, 0.9),
        0.009 * s(0.9, 1.7) + 0.005 * s(3.1, 2.6) + 0.0015 * s(7.1, 0.1),
    ]
}
fn turns(t: f64) -> Quat {
    gyro::turn(hand(t))
}
/// What a gyroscope along the axes of the camera reads.
fn spin(t: f64) -> V3 {
    const E: f64 = 1e-4;
    gyro::axis(gyro::times(turns(t + E), gyro::back(turns(t - E)))).map(|v| -v / (2.0 * E))
}
/// What stands around the camera: detail over the directions.
fn around(d: V3) -> f32 {
    static T: OnceLock<Vec<f32>> = OnceLock::new();
    const N: usize = 256;
    let t = T.get_or_init(|| {
        let mut x = 0x1234_5678_9abc_def1u64;
        (0..N * N).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 40) as f32 / (1 << 24) as f32 }).collect()
    });
    let (u, v) = (d[0].atan2(d[2]), d[1].atan2(d[0].hypot(d[2])));
    let noise = |k: f64, o: f64| -> f32 {
        let (x, y) = (u * k + o, v * k + o * 1.7);
        let (a, b) = (x.floor(), y.floor());
        let s = |t: f64| (t * t * (3.0 - 2.0 * t)) as f32;
        let (p, q) = (s(x - a), s(y - b));
        let at = |i: i64, j: i64| t[((b as i64 + j).rem_euclid(N as i64) as usize) * N + (a as i64 + i).rem_euclid(N as i64) as usize];
        (at(0, 0) * (1.0 - p) + at(1, 0) * p) * (1.0 - q) + (at(0, 1) * (1.0 - p) + at(1, 1) * p) * q
    };
    0.12 + 0.5 * noise(18.0, 3.3) + 0.3 * noise(43.0, 11.1)
}
#[derive(Clone)]
struct Shot {
    frames: usize,
    rate: (u32, u32),
    /// Seconds from the first to the last row.
    readout: f64,
    turned: u16,
    focal: f64,
    lens: Option<[f64; 4]>,
    held: Vec<(usize, u32)>,
}
impl Default for Shot {
    fn default() -> Shot {
        Shot { frames: 50, rate: (25, 1), readout: 0.0, turned: 0, focal: F, lens: None, held: vec![] }
    }
}
impl Shot {
    fn period(&self) -> f64 {
        self.rate.1 as f64 / self.rate.0 as f64
    }
    fn at(&self, i: usize) -> f64 {
        (i as f64 + self.held.iter().filter(|h| h.0 < i).map(|h| (h.1 - 1) as f64).sum::<f64>()) * self.period()
    }
    fn secs(&self) -> f64 {
        self.at(self.frames)
    }
    /// The picture of the sensor: rows from above, however the camera was held. `middle`: when its middle row is exposed.
    fn picture(&self, middle: f64) -> Vec<u8> {
        let rows: Vec<Vec<u8>> = std::thread::scope(|s| {
            let n = 8;
            let parts: Vec<_> = (0..n)
                .map(|k| {
                    s.spawn(move || {
                        (H * k / n..H * (k + 1) / n)
                            .map(|j| {
                                let r = (j as f64 + 0.5) / H as f64 - 0.5;
                                let m = gyro::matrix(turns(middle + r * self.readout)).inverse();
                                (0..W)
                                    .flat_map(|i| {
                                        let p = [((i as f64 + 0.5) / W as f64 - 0.5) * W as f64 / H as f64 / self.focal, r / self.focal];
                                        let d = m.apply(gyro::ray(self.lens.as_ref(), p));
                                        [128u8, (16.0 + 219.0 * around(d)).round() as u8]
                                    })
                                    .collect::<Vec<u8>>()
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
        });
        rows.concat()
    }
    fn movie(&self) -> Movie {
        Movie { size: (W, H), rate: self.rate, turned: self.turned, held: self.held.clone(), ..Default::default() }
    }
    /// Writes the recording with its middle row exposed `late` seconds after a frame begins.
    fn write(&self, f: &Kept, name: &str, late: f64, meta: Option<Meta>, tail: Vec<u8>) -> std::path::PathBuf {
        let frames: Vec<Vec<u8>> = (0..self.frames).map(|i| self.picture(self.at(i) + late)).collect();
        let p = f.0.join(name);
        Movie { meta, tail, ..self.movie() }.write(&p, &frames);
        p
    }
}
/// A folder that goes with the test.
struct Kept(std::path::PathBuf);
impl Kept {
    fn new(name: &str) -> Kept {
        let d = std::env::temp_dir().join(format!("pn-gyro-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Kept(d)
    }
}
impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// A timeline with the recording on it.
fn film(p: &std::path::Path, size: (usize, usize), rate: &str) -> Film {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let mut f = picture_film(&format!("gyro{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)), 1, (16, 16), (16, 16), |_, _, _| [0.0; 3]);
    f.call("timeline", json!({"op": "create", "name": "m", "rate": rate, "size": [size.0, size.1]}));
    f.media = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    f.clip = f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    f
}
fn length(f: &Film) -> i64 {
    f.app.project().active().unwrap().rate.to_frame_round(f.clip().dur)
}
/// How far the pictures of a timeline are from the one in their middle: the mean difference of code values away from the border, the largest of all.
fn moves(f: &Film, size: (usize, usize)) -> f64 {
    let n = length(f);
    let (w, h) = size;
    let first = f.picture(n / 2);
    let mut m = 0f64;
    for i in (0..n).step_by((n as usize / 18).max(1)) {
        let p = f.picture(i);
        let v: Vec<f64> = (h / 6..h * 5 / 6).step_by(2).flat_map(|y| (w / 6..w * 5 / 6).step_by(2).map(move |x| y * w + x)).map(|k| (p[k][1] - first[k][1]).abs() as f64).collect();
        m = m.max(v.iter().sum::<f64>() / v.len() as f64);
    }
    m
}
/// Stabilises with the camera held still: (before, after, what the command says).
fn steady(f: &Film, size: (usize, usize), more: Value) -> (f64, f64, Value) {
    let before = moves(f, size);
    let mut a = json!({"op": "analyze", "clips": [f.clip], "mode": "gyro", "lock": true, "max_zoom": 1.35, "handles": 0, "again": true});
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let o = f.call("stabilize", a);
    (before, moves(f, size), o["clips"][0].clone())
}

// ------------------------------------------------------------------ as cameras write it
fn tag(t: u16, v: &[u8]) -> Vec<u8> {
    [&t.to_be_bytes()[..], &(v.len() as u16).to_be_bytes(), v].concat()
}
/// SMPTE 16-bit decimal float.
fn f16dec(v: f64) -> u16 {
    let e = v.log10().floor() as i32 - 2;
    (((e & 15) as u16) << 12) | (v / 10f64.powi(e)).round() as u16
}
/// How the readings of a sensor that lies so are told from those along the axes of the camera.
fn lying(axes: [[f64; 3]; 3], w: V3) -> V3 {
    std::array::from_fn(|k| (0..3).map(|r| axes[r][k] * w[r]).sum())
}
const COMMON: [[f64; 3]; 3] = [[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]];
/// Axes of the camera of a sensor that says these letters.
fn letters(l: &str) -> [[f64; 3]; 3] {
    let c: Vec<[f64; 3]> = l.bytes().map(|b| { let mut r = [0.0; 3]; r[(b.to_ascii_uppercase() - b'X') as usize] = if b.is_ascii_lowercase() { -1.0 } else { 1.0 }; r }).collect();
    std::array::from_fn(|r| std::array::from_fn(|k| (0..3).map(|j| COMMON[r][j] * c[j][k]).sum()))
}
/// Sony: one sample a frame. `late`: seconds that the clock of the readings is wrong.
fn sony(s: &Shot, hz: f64, late: f64, focal: Option<f64>) -> Meta {
    // "XYZ" of a sensor: x and y change places and z turns round
    let axes = letters("YXz");
    let lsb = 100.0;
    let samples = (0..s.frames)
        .map(|i| {
            let (a, b) = (s.at(i), s.at(i + 1));
            let (j0, j1) = ((a * hz).ceil() as i64, (b * hz).ceil() as i64);
            let mut data = vec![];
            for j in j0..j1 {
                let w = lying(axes, spin(j as f64 / hz + late));
                w.iter().for_each(|v| data.extend(((v.to_degrees() * lsb).round() as i16).to_be_bytes()));
            }
            let n = (data.len() / 6) as u32;
            let mut d = vec![0u8; 0x1c];
            d[..2].copy_from_slice(&0x1cu16.to_be_bytes());
            if let Some(f) = focal {
                // a full frame of 36 mm: 6000 pixels of 6000 nm
                let mm = f * 36.0 * H as f64 / W as f64;
                d.extend(tag(0x8005, &f16dec(mm / 1000.0).to_be_bytes()));
                d.extend(tag(0xe407, &[6000u16.to_be_bytes(), 6000u16.to_be_bytes()].concat()));
                d.extend(tag(0xe40a, &[6000u32.to_be_bytes(), 3375u32.to_be_bytes()].concat()));
            }
            d.extend(tag(0xe40c, &((0.004 * 1e6) as i32).to_be_bytes()));
            d.extend(tag(0xe40e, &((s.readout * 1e6).round() as i32).to_be_bytes()));
            d.extend(tag(0xe435, &(hz as i32).to_be_bytes()));
            d.extend(tag(0xe437, &(((j0 as f64 / hz - a) * 1e6).round() as i32).to_be_bytes()));
            d.extend(tag(0xe439, &(lsb as f32).to_be_bytes()));
            d.extend(tag(0xe43a, &0x420u16.to_be_bytes()));
            d.extend(tag(0xe43b, &[&n.to_be_bytes()[..], &6u32.to_be_bytes(), &data].concat()));
            (s.rate.1 * s.held.iter().find(|h| h.0 == i).map_or(1, |h| h.1), d)
        })
        .collect();
    Meta { entry: *b"rtmd", handler: *b"meta", scale: s.rate.0, samples }
}
/// The middle row of a Sony recording: exposed from 4 ms after its frame begins.
fn sony_late(s: &Shot) -> f64 {
    0.004 + s.readout * 0.5
}
fn varint(mut v: u64) -> Vec<u8> {
    let mut o = vec![];
    while v >= 128 {
        o.push(v as u8 | 128);
        v >>= 7
    }
    o.push(v as u8);
    o
}
fn pb(f: u32, d: &[u8]) -> Vec<u8> {
    [varint((f as u64) << 3 | 2), varint(d.len() as u64), d.to_vec()].concat()
}
fn pf(f: u32, v: f32) -> Vec<u8> {
    [varint((f as u64) << 3 | 5), v.to_le_bytes().to_vec()].concat()
}
fn pi(f: u32, v: u64) -> Vec<u8> {
    [varint((f as u64) << 3), varint(v)].concat()
}
/// DJI: orientations of the body, 200 a second at least; `world`: those of the world for the body.
fn dji(s: &Shot, per_frame: usize, several: bool, world: bool, eis: u64) -> Meta {
    let p = s.period();
    // the sensor looks along x, its z points up
    let lie = gyro::axis_of(&pn_color::Mat3([0.0, -1.0, 0.0, 0.0, 0.0, -1.0, 1.0, 0.0, 0.0]));
    let lie = gyro::turn(lie);
    let samples = (0..s.frames)
        .map(|i| {
            let mut att = vec![];
            att.extend(pi(1, 1000 * i as u64));
            for k in 0..per_frame {
                // the first one lies half a step before the first row
                let t = s.at(i) + (k as f64 - 0.5) * p / per_frame as f64;
                let q = gyro::times(gyro::back(lie), turns(t));
                let q = if world { q } else { gyro::back(q) };
                att.extend(pb(3, &[pf(1, q[0] as f32), pf(2, q[1] as f32), pf(3, q[2] as f32), pf(4, q[3] as f32)].concat()))
            }
            att.extend(pf(4, 0.5));
            let imu = if several { pb(1, &att) } else { att };
            let frame = [pb(1, &[pi(1, i as u64), pi(2, (s.at(i) * 1e6) as u64)].concat()), pb(3, &pb(2, &imu))].concat();
            let mut d = vec![];
            if i == 0 {
                let mut clip = pb(1, &[pb(1, b"dvtm_oq101.proto"), pb(10, b"DJI Osmo Action")].concat());
                if let Some(k) = s.lens {
                    let packed: Vec<u8> = k.iter().flat_map(|v| (*v as f32).to_le_bytes()).collect();
                    clip.extend(pb(3, &pb(1, &packed)))
                }
                clip.extend(pb(4, &pi(1, (s.readout * 1e9) as u64)));
                clip.extend(pb(8, &pf(1, (s.focal * H as f64) as f32)));
                clip.extend(pb(9, &pi(1, eis)));
                d.extend(pb(1, &clip));
                d.extend(pb(2, &pb(3, &[pi(1, W as u64), pi(2, H as u64), pf(3, (1.0 / p) as f32)].concat())))
            }
            d.extend(pb(3, &frame));
            (s.rate.1, d)
        })
        .collect();
    Meta { entry: *b"djmd", handler: *b"meta", scale: s.rate.0, samples }
}
fn klv(k: &[u8; 4], ty: u8, size: usize, n: usize, d: &[u8]) -> Vec<u8> {
    let mut o = [&k[..], &[ty, size as u8], &(n as u16).to_be_bytes(), d].concat();
    while o.len() % 4 != 0 {
        o.push(0)
    }
    o
}
/// GoPro: a packet a second.
fn gopro(s: &Shot, hz: f64, poly: Option<(Vec<f32>, f32)>) -> Meta {
    let (mut samples, mut t) = (vec![], 0.0);
    // ORIN yxZ, ORIO ZXY: what comes out is Z, X, Y
    let (orin, orio) = ("YxZ", "ZXY");
    let axes = letters("Zyx".chars().map(|c| c).collect::<String>().as_str());
    let _ = axes;
    while t < s.secs() - 1e-9 {
        let dur = 1.0f64.min(s.secs() - t);
        let n = (dur * hz).round() as usize;
        let data: Vec<u8> = (0..n)
            .flat_map(|k| {
                let w = lying(gopro_lies(orin, orio), spin(t + k as f64 * dur / n as f64));
                w.iter().flat_map(|v| ((v * 3755.0).round() as i16).to_be_bytes()).collect::<Vec<u8>>()
            })
            .collect();
        let strm = [klv(b"ORIN", b'c', 1, 3, orin.as_bytes()), klv(b"ORIO", b'c', 1, 3, orio.as_bytes()), klv(b"SCAL", b's', 2, 1, &3755i16.to_be_bytes()), klv(b"GYRO", b's', 6, n, &data)].concat();
        let mut dev = [klv(b"DVNM", b'c', 1, 11, b"HERO9 Black"), klv(b"STRM", 0, 1, strm.len(), &strm)].concat();
        if let Some((p, z)) = &poly {
            dev.extend(klv(b"POLY", b'f', 4 * p.len(), 1, &p.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>()));
            dev.extend(klv(b"ZMPL", b'f', 4, 1, &z.to_be_bytes()));
            dev.extend(klv(b"VRES", b'L', 4, 2, &[(W as u32).to_be_bytes(), (H as u32).to_be_bytes()].concat()));
        }
        let d = klv(b"DEVC", 0, 1, dev.len(), &dev);
        samples.push(((dur * 90000.0).round() as u32, d));
        t += dur
    }
    Meta { entry: *b"gpmd", handler: *b"meta", scale: 90000, samples }
}
/// The axes of a GoPro sensor in the camera: row i of the output is the input of that name, small letters turned round.
fn gopro_lies(orin: &str, orio: &str) -> [[f64; 3]; 3] {
    let l: String = orio.bytes().map(|o| { let (j, n) = orin.bytes().enumerate().find(|(_, n)| n.eq_ignore_ascii_case(&o)).unwrap(); let c = [b'X', b'Y', b'Z'][j] as char; if n == o { c } else { c.to_ascii_lowercase() } }).collect();
    letters(&l)
}
fn camm(s: &Shot, hz: f64) -> Meta {
    let n = (s.secs() * hz) as usize;
    let axes = letters("yxz");
    let mut samples: Vec<(u32, Vec<u8>)> = vec![];
    for k in 0..n {
        let w = lying(axes, spin(k as f64 / hz));
        let mut d = vec![0, 0, 2, 0];
        w.iter().for_each(|v| d.extend((*v as f32).to_le_bytes()));
        samples.push(((90000.0 / hz) as u32, d));
    }
    let mut first = vec![0, 0, 1, 0];
    first.extend(10_000_000i32.to_le_bytes());
    first.extend(((s.readout * 1e9) as i32).to_le_bytes());
    samples.push((0, first));
    Meta { entry: *b"camm", handler: *b"camm", scale: 90000, samples }
}
/// Insta360: records behind the movie.
fn insta(s: &Shot, hz: f64, raw: bool) -> Vec<u8> {
    let first = 5_000_000u64;
    let axes = letters("XYZ");
    let mut data = vec![];
    for k in 0..(s.secs() * hz) as u64 {
        let t = k as f64 / hz;
        let w = lying(axes, spin(t));
        if raw {
            data.extend((first + (t * 1e6).round() as u64).to_le_bytes());
            [0u16; 3].iter().for_each(|v| data.extend((v + 32768).to_le_bytes()));
            w.iter().for_each(|v| data.extend(((v.to_degrees() / 500.0 * 32768.0).round() as i32 + 32768).clamp(0, 65535).to_le_bytes()[..2].to_vec()));
        } else {
            data.extend((first + (t * 1e3).round() as u64).to_le_bytes());
            [0f64; 3].iter().for_each(|v| data.extend(v.to_le_bytes()));
            w.iter().for_each(|v| data.extend(v.to_le_bytes()));
        }
    }
    let mut about = [pb(2, b"Insta360 GO 3"), pi(24, first), [varint(25 << 3 | 1), (s.readout * 1e3).to_le_bytes().to_vec()].concat()].concat();
    if raw {
        about.extend(pi(62, 1));
        about.extend(pb(65, &pi(2, 500)));
    }
    let mut o = vec![];
    for (id, d) in [(3u8, &data), (1u8, &about)] {
        o.extend(d);
        o.extend([0, id]);
        o.extend((d.len() as u32).to_le_bytes());
    }
    let size = (o.len() + 72) as u32;
    o.extend([0u8; 32]);
    o.extend(size.to_le_bytes());
    o.extend(3u32.to_le_bytes());
    o.extend(b"8db42d694ccc418790edff439fe026bf");
    o
}

/// "synthetic gyro+shake residual <= 10 %", at every rate, with the rolling shutter that the file names.
#[test]
fn every_rate_with_a_rolling_shutter() {
    let k = Kept::new("rates");
    let mut said = vec![];
    for (rate, name) in [((24000, 1001), "23.976"), ((24, 1), "24"), ((25, 1), "25"), ((30000, 1001), "29.97"), ((30, 1), "30"), ((50, 1), "50"), ((60000, 1001), "59.94"), ((60, 1), "60"), ((100, 1), "100"), ((120000, 1001), "119.88"), ((120, 1), "120")] {
        let hz = if rate.0 / rate.1 > 60 { 4000.0 } else { 1000.0 };
        let s = Shot { frames: (rate.0 / rate.1 * 3 / 2).clamp(40, 100) as usize, rate, readout: 0.6 * rate.1 as f64 / rate.0 as f64, ..Default::default() };
        let p = s.write(&k, &format!("{name}.mov"), sony_late(&s), Some(sony(&s, hz, 0.0, Some(F))), vec![]);
        let f = film(&p, (W, H), name);
        let (a, b, o) = steady(&f, (W, H), json!({}));
        println!("{name}: {a:.4} before, {b:.4} after, {:.3}; {}", b / a, o["gyro"]);
        assert!((o["gyro"]["focal_mm"][0].as_f64().unwrap() / (F * 36.0 * H as f64 / W as f64) - 1.0).abs() < 0.01 && o["gyro"]["focal_from"] == "file", "{o}");
        assert!((o["readout_ms"].as_f64().unwrap() - s.readout * 1e3).abs() < 0.05, "{o}");
        said.push((name, a, b));
        let _ = std::fs::remove_file(&p);
    }
    assert!(said.iter().all(|s| s.1 > 0.02 && s.2 <= 0.1 * s.1), "{said:?}");
    // every row is of its own moment (as one moment it is 7 to 9 % at 24 to 30 frames, 3 to 4 % at 60)
    assert!(said.iter().all(|s| s.2 <= 0.025 * s.1), "{said:?}");
}

/// The same of every maker, of telephones and of a log beside the file, with what each says and what each does not.
#[test]
fn every_maker() {
    let k = Kept::new("makers");
    let s = Shot { frames: 60, rate: (30, 1), readout: 0.015, ..Default::default() };
    let mut said = vec![];
    let mut look = |name: &str, late: f64, meta: Option<Meta>, tail: Vec<u8>, from: &str, focal: &str, axes: &str| {
        let p = s.write(&k, &format!("{}.mov", name.replace(' ', "-")), late, meta, tail);
        let f = film(&p, (W, H), "30");
        let (a, b, o) = steady(&f, (W, H), json!({}));
        println!("{name}: {a:.4} before, {b:.4} after, {:.3}; {} {}", b / a, o["readout_ms"], o["gyro"]);
        let g = &o["gyro"];
        assert_eq!((g["from"].as_str(), g["focal_from"].as_str(), g["axes_from"].as_str()), (Some(from), Some(focal), Some(axes)), "{name}: {o}");
        assert!((g["focal_mm"][0].as_f64().unwrap() / (F * 36.0 * H as f64 / W as f64) - 1.0).abs() < 0.04, "{name}: {o}");
        assert!((o["readout_ms"].as_f64().unwrap_or(0.0) - 15.0).abs() < 2.5, "{name}: {o}");
        said.push((name.to_string(), a, b))
    };
    look("Sony", sony_late(&s), Some(sony(&s, 1000.0, 0.0, Some(F))), vec![], "Sony", "file", "file");
    look("Sony without a lens", sony_late(&s), Some(sony(&s, 1000.0, 0.0, None)), vec![], "Sony", "picture", "file");
    look("Sony with a clock that is late", sony_late(&s), Some(sony(&s, 1000.0, 0.021, Some(F))), vec![], "Sony", "file", "file");
    look("DJI", s.readout * 0.5, Some(dji(&s, 33, false, false, 0)), vec![], "DJI", "file", "picture");
    look("DJI of three frames", s.readout * 0.5, Some(dji(&s, 33, true, true, 0)), vec![], "DJI", "file", "picture");
    look("GoPro", 0.0, Some(gopro(&s, 200.0, None)), vec![], "GoPro", "picture", "file");
    look("CAMM", 0.0, Some(camm(&s, 400.0)), vec![], "CAMM", "picture", "file");
    look("Insta360", 0.0, None, insta(&s, 1000.0, false), "Insta360", "picture", "file");
    look("Insta360 raw", 0.0, None, insta(&s, 1000.0, true), "Insta360", "picture", "file");
    // a log that was begun 1.7 s before the recording
    let axes = letters("xzY");
    let mut log = String::from("GYROFLOW IMU LOG\nversion,1.3\nid,made_here\norientation,xzY\nframe_readout_time,15\ngscale,0.00122173047\ntscale,0.001\nt,gx,gy,gz\n");
    for i in 0..4000 {
        let t = i as f64 * 0.001;
        let w = lying(axes, spin(t - 1.7)).map(|v| (v.to_degrees() / 0.00122173047).round());
        log += &format!("{},{},{},{}\n", i, w[0], w[1], w[2]);
    }
    std::fs::write(k.0.join("gcsv.gcsv"), log).unwrap();
    look("gcsv", 0.0, None, vec![], "gcsv", "picture", "file");
    assert!(said.iter().all(|s| s.1 > 0.02 && s.2 <= 0.1 * s.1), "{said:?}");
}
/// A lens that bends: as the file describes it, the picture is steady to its border; taken for a pinhole it is not.
#[test]
fn through_a_lens() {
    let k = Kept::new("lens");
    let bend = [0.05, 0.02, -0.01, 0.002];
    let s = Shot { frames: 50, rate: (30, 1), readout: 0.012, focal: 0.72, lens: Some(bend), ..Default::default() };
    let border = |f: &Film| -> f64 {
        let n = length(f);
        let first = f.picture(n / 2);
        let mut m = 0f64;
        for i in (0..n).step_by(4) {
            let p = f.picture(i);
            let v: Vec<f64> = (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).filter(|(x, y)| *x < W / 7 || *x > W * 6 / 7 || *y < H / 8 || *y > H * 7 / 8).step_by(3).map(|(x, y)| (p[y * W + x][1] - first[y * W + x][1]).abs() as f64).collect();
            m = m.max(v.iter().sum::<f64>() / v.len() as f64);
        }
        m
    };
    let p = s.write(&k, "lens.mov", s.readout * 0.5, Some(dji(&s, 33, true, false, 0)), vec![]);
    let f = film(&p, (W, H), "30");
    let before = border(&f);
    let (a, b, o) = steady(&f, (W, H), json!({}));
    let through = border(&f);
    println!("lens: {a:.4} {b:.4}, border {before:.4} {through:.4}; {}", o["gyro"]);
    assert!(b <= 0.1 * a && through <= 0.1 * before, "{before} {through}");
    assert!((o["gyro"]["lens"][0].as_f64().unwrap() - bend[0]).abs() < 1e-6);
    // the same as a pinhole
    let plain = Shot { lens: None, ..s.clone() };
    let p = s.write(&k, "plain.mov", s.readout * 0.5, Some(dji(&plain, 33, true, false, 0)), vec![]);
    let f = film(&p, (W, H), "30");
    steady(&f, (W, H), json!({}));
    let pinhole = border(&f);
    println!("as a pinhole: border {pinhole:.4}");
    assert!(pinhole > 2.0 * through, "{pinhole} {through}");
    // GoPro writes the angle as a polynomial of the distance from the middle
    let diag = (W as f64).hypot(H as f64) / 2.0 / H as f64;
    let zoom = (0.9 / 1.0) as f32;
    // r over the half diagonal is x; p = x zoom; the angle is poly(p). f = half diagonal / (r1 zoom)
    let r1 = diag / (s.focal * zoom as f64);
    let g = Shot { lens: None, ..s.clone() };
    let third = 0.15f64;
    // angle a = r1 p (1 + third p^2): the lens that the test draws with has to be the same, so it is fitted the other way round
    let poly = vec![0.0f32, r1 as f32, 0.0, (r1 * third) as f32];
    let glass: Vec<(f64, f64)> = (1..=100).map(|i| { let p = i as f64 / 100.0 * zoom as f64 * 1.1; (r1 * p * (1.0 + third * p * p), p * r1) }).collect();
    let bend = fitted(&glass);
    let g = Shot { lens: Some(bend), ..g };
    let p = g.write(&k, "gopro.mov", 0.0, Some(gopro(&g, 200.0, Some((poly, zoom)))), vec![]);
    let f = film(&p, (W, H), "30");
    let before = border(&f);
    let (a, b, o) = steady(&f, (W, H), json!({"rolling_shutter": "12"}));
    let after = border(&f);
    println!("GoPro: {a:.4} {b:.4}, border {before:.4} {after:.4}; {}", o["gyro"]);
    assert!(b <= 0.1 * a && after <= 0.12 * before && o["gyro"]["focal_from"] == "file", "{before} {after} {o}");
}
/// Least squares of r = a + k0 a^3 + ...
fn fitted(v: &[(f64, f64)]) -> [f64; 4] {
    let mut m = [[0f64; 5]; 4];
    for (a, r) in v {
        let t: [f64; 4] = std::array::from_fn(|k| a.powi(3 + 2 * k as i32));
        for x in 0..4 {
            for y in 0..4 { m[x][y] += t[x] * t[y] }
            m[x][4] += t[x] * (r - a);
        }
    }
    for i in 0..4 {
        let p = (i..4).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs())).unwrap();
        m.swap(i, p);
        for r in 0..4 {
            if r != i {
                let k = m[r][i] / m[i][i];
                for c in i..5 { m[r][c] -= k * m[i][c] }
            }
        }
    }
    std::array::from_fn(|i| m[i][4] / m[i][i])
}
/// Cut, slow, fast, backwards, ramped, at another rate than it was recorded at, and with frames that last longer: every frame has its own turn.
#[test]
fn cut_and_retimed() {
    let k = Kept::new("retimed");
    let s = Shot { frames: 90, rate: (30, 1), readout: 0.014, ..Default::default() };
    let p = s.write(&k, "a.mov", sony_late(&s), Some(sony(&s, 1000.0, 0.0, Some(F))), vec![]);
    let mut said = vec![];
    for how in ["cut", "trimmed", "slow", "fast", "backwards", "a ramp", "at half its rate", "at twice its rate", "a blend of frames"] {
        let mut f = film(&p, (W, H), "30");
        match how {
            "cut" => {
                f.call("edit", json!({"op": "split", "clips": [f.clip], "at": "37f"}));
                let seq = f.app.project().active().unwrap().clone();
                f.clip = format!("clip:{}", seq.video[0].clips[1].id);
                let first = seq.video[0].clips[0].id;
                f.call("edit", json!({"op": "ripple_delete", "clips": [format!("clip:{first}")]}));
            }
            "trimmed" => drop(f.call("trim", json!({"op": "ripple", "clip": f.clip, "edge": "head", "delta": "21f"}))),
            "slow" => drop(f.call("speed", json!({"op": "set", "clips": [f.clip], "percent": 50}))),
            "fast" => drop(f.call("speed", json!({"op": "set", "clips": [f.clip], "percent": 200}))),
            "backwards" => drop(f.call("speed", json!({"op": "set", "clips": [f.clip], "percent": -100}))),
            "a ramp" => drop(f.call("speed", json!({"op": "ramp", "clip": f.clip, "preset": "hero"}))),
            "at half its rate" | "at twice its rate" => {
                f.call("media_set", json!({"op": "set", "ids": [f.media], "values": {"conform_rate": if how.contains("half") { "15" } else { "60" }}}));
                f.call("edit", json!({"op": "delete", "clips": [f.clip]}));
                f.clip = f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
            }
            _ => {
                f.call("speed", json!({"op": "set", "clips": [f.clip], "percent": 62}));
                f.call("speed", json!({"op": "quality", "clips": [f.clip], "mode": "blend"}));
            }
        }
        let (a, b, o) = steady(&f, (W, H), json!({}));
        println!("{how}: {} frames, {a:.4} before, {b:.4} after, {:.3}; {}", length(&f), b / a, o["frames"]);
        said.push((how, a, b));
    }
    // frames that last longer (a camera that left some out): times are those of the file
    let s = Shot { held: vec![(11, 2), (30, 3), (44, 2)], frames: 70, ..s };
    let p = s.write(&k, "held.mov", sony_late(&s), Some(sony(&s, 1000.0, 0.0, Some(F))), vec![]);
    let f = film(&p, (W, H), "30");
    let (a, b, _) = steady(&f, (W, H), json!({}));
    println!("frames that last longer: {a:.4} before, {b:.4} after, {:.3}", b / a);
    said.push(("held", a, b));
    assert!(said.iter().all(|s| s.1 > 0.02 && s.2 <= 0.1 * s.1), "{said:?}");
}
/// Turned by the file and by a person, with a rolling shutter that becomes columns.
#[test]
fn turned() {
    let k = Kept::new("turned");
    let mut said = vec![];
    for (by, turn) in [("file", 90), ("file", 180), ("file", 270), ("person", 90), ("person", 180), ("person", 270)] {
        let s = Shot { frames: 50, rate: (30, 1), readout: 0.02, turned: if by == "file" { turn } else { 0 }, ..Default::default() };
        let p = s.write(&k, &format!("{by}{turn}.mov"), sony_late(&s), Some(sony(&s, 1000.0, 0.0, Some(F))), vec![]);
        let size = if turn == 180 { (W, H) } else { (H, W) };
        let mut f = film(&p, size, "30");
        if by == "person" {
            f.call("media_set", json!({"op": "set", "ids": [f.media], "values": {"rotation": turn}}));
            f.call("edit", json!({"op": "delete", "clips": [f.clip]}));
            f.clip = f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
        }
        let (a, b, o) = steady(&f, size, json!({}));
        println!("{by} {turn}: {a:.4} before, {b:.4} after, {:.3}; {}", b / a, o["gyro"]);
        assert!(o["gyro"]["axes_from"] == "file" && o["gyro"]["focal_from"] == "file", "{o}");
        // without the columns straightened more is left
        f.call("stabilize", json!({"op": "set", "clips": [f.clip], "rolling_shutter": "off"}));
        let bent = moves(&f, size);
        println!("    rows as they are: {bent:.4}");
        said.push((by, turn, a, b, bent));
    }
    assert!(said.iter().all(|s| s.2 > 0.02 && s.3 <= 0.1 * s.2 && s.4 > 1.5 * s.3), "{said:?}");
}
/// What cannot be used is said and nothing is guessed; what a person says is taken; what is shown never has a border.
#[test]
fn what_is_not_there_is_said() {
    let k = Kept::new("said");
    let s = Shot { frames: 50, rate: (30, 1), readout: 0.01, ..Default::default() };
    let ask = |f: &Film, more: Value| {
        // (whatever was measured of such a file before)
        let mut a = json!({"op": "analyze", "clips": [f.clip], "mode": "gyro", "handles": 0, "again": true});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    // a file without any (Nikon writes none)
    let p = s.write(&k, "none.mov", 0.0, None, vec![]);
    let f = film(&p, (W, H), "30");
    assert!(f.no("stabilize", ask(&f, json!({}))).contains("holds no readings of a gyroscope"));
    // metadata without readings
    let mut m = sony(&s, 1000.0, 0.0, Some(F));
    for x in &mut m.samples {
        let i = x.1.windows(2).position(|w| w == 0xe43bu16.to_be_bytes()).unwrap();
        x.1.truncate(i)
    }
    let p = s.write(&k, "empty.mov", sony_late(&s), Some(m), vec![]);
    let f = film(&p, (W, H), "30");
    let e = f.no("stabilize", ask(&f, json!({})));
    assert!(e.contains("Sony metadata has no readings"), "{e}");
    // readings of something else
    let other = { let mut m = sony(&s, 1000.0, 0.0, Some(F)); m.samples.reverse(); m };
    let p = s.write(&k, "other.mov", sony_late(&s), Some(other), vec![]);
    let f = film(&p, (W, H), "30");
    let e = f.no("stabilize", ask(&f, json!({})));
    assert!(e.contains("the picture moves otherwise than its Sony readings say"), "{e}");
    // the camera has steadied it
    let p = s.write(&k, "eis.mov", s.readout * 0.5, Some(dji(&s, 33, false, false, 1)), vec![]);
    let f = film(&p, (W, H), "30");
    let e = f.no("stabilize", ask(&f, json!({})));
    assert!(e.contains("has steadied these pictures itself"), "{e}");
    // readings of a part of it
    let mut m = sony(&s, 1000.0, 0.0, Some(F));
    for x in m.samples.iter_mut().skip(20) {
        let i = x.1.windows(2).position(|w| w == 0xe43bu16.to_be_bytes()).unwrap();
        x.1.truncate(i)
    }
    let p = s.write(&k, "part.mov", sony_late(&s), Some(m), vec![]);
    let f = film(&p, (W, H), "30");
    let e = f.no("stabilize", ask(&f, json!({})));
    assert!(e.contains("of 50 frames; nothing is made up"), "{e}");
    // what a person says: a focal length and a delay in place of the file's, and back
    let p = s.write(&k, "good.mov", sony_late(&s), Some(sony(&s, 1000.0, 0.0, Some(F))), vec![]);
    let f = film(&p, (W, H), "30");
    let mm = F * 36.0 * H as f64 / W as f64;
    let g = |o: Value| o["clips"][0]["gyro"].clone();
    let o = g(f.call("stabilize", ask(&f, json!({"focal": mm * 0.99, "sync": 2, "again": true}))));
    assert!((o["focal_mm"][0].as_f64().unwrap() - mm * 0.99).abs() < 0.02 && o["focal_from"] == "given" && o["sync_ms"] == 2.0, "{o}");
    // (kept until they are taken back)
    let o = g(f.call("stabilize", ask(&f, json!({"again": true}))));
    assert!(o["sync_ms"] == 2.0, "{o}");
    let o = g(f.call("stabilize", ask(&f, json!({"focal": 0, "sync": "auto", "again": true}))));
    assert!(o["focal_from"] == "file" && o["sync_ms"].as_f64().unwrap().abs() < 1.0, "{o}");
    let e = f.no("stabilize", ask(&f, json!({"focal": mm * 3.0})));
    assert!(e.contains("otherwise than its Sony readings say"), "{e}");
    // a measurement in the picture is none of recorded motion, and the other way round
    let e = f.no("stabilize", json!({"op": "set", "clips": [f.clip], "mode": "similarity"}));
    assert!(e.contains("as its camera recorded it") && e.contains("mode=similarity"), "{e}");
    let e = f.no("stabilize", json!({"op": "set", "clips": [f.clip], "focal": 20}));
    assert!(e.contains("does not take focal"), "{e}");
    let e = f.no("param_set", json!({"target": f.clip, "values": {"stab_mode": "perspective"}}));
    assert!(e.contains("as its camera recorded it"), "{e}");
    f.call("stabilize", json!({"op": "analyze", "clips": [f.clip], "mode": "similarity", "handles": 0}));
    let e = f.no("stabilize", json!({"op": "set", "clips": [f.clip], "mode": "gyro"}));
    assert!(e.contains("in its picture") && e.contains("mode=gyro"), "{e}");
    let e = f.no("stabilize", json!({"op": "analyze", "clips": [f.clip], "mode": "similarity", "focal": 20}));
    assert!(e.contains("recorded motion"), "{e}");
    // the picture that comes out is never enlarged further than was asked for, and has no border
    for (max, smooth) in [(1.05, 0.0), (1.1, 0.0), (1.2, 0.5), (1.3, 0.0)] {
        let o = f.call("stabilize", ask(&f, json!({"max_zoom": max, "smooth": smooth, "again": true})))["clips"][0].clone();
        println!("{max}: {}", o["zoom"]);
        assert!(o["zoom"].as_f64().unwrap() <= max * 1.03, "{o}");
        let seq = f.app.project().active().unwrap().clone();
        for i in (0..length(&f)).step_by(7) {
            let o = pn_render::RenderOpts { transparent: true, ..pn_render::RenderOpts::new(seq.width, seq.height) };
            let px = pn_gpu::autorelease(|| f.app.engine.render_frame(&seq, seq.rate.from_frame(i), &o).unwrap().px);
            let least = px.iter().map(|c| c[3]).fold(1f32, f32::min);
            assert!(least > 0.99, "{max}, frame {i}: {least}");
        }
    }
}
/// A picture that stands still shows nothing: the file is taken at its word where it says everything, and refused where it does not.
#[test]
fn a_still_picture() {
    let k = Kept::new("still");
    let s = Shot { frames: 30, rate: (30, 1), ..Default::default() };
    let grey: Vec<Vec<u8>> = (0..30).map(|_| recorded::grey((W, H), |x, y| 0.4 + 0.2 * ((x / 40 + y / 40) % 2) as f32)).collect();
    for (name, focal) in [("all", Some(F)), ("no-lens", None)] {
        let p = k.0.join(format!("{name}.mov"));
        Movie { meta: Some(sony(&Shot { frames: 30, ..s.clone() }, 1000.0, 0.0, focal)), ..s.movie() }.write(&p, &grey);
        let f = film(&p, (W, H), "30");
        let a = json!({"op": "analyze", "clips": [f.clip], "mode": "gyro", "handles": 0, "again": true});
        match focal {
            Some(_) => {
                let o = f.call("stabilize", a)["clips"][0].clone();
                assert!(o["gyro"]["agrees"].is_null() && o["gyro"]["axes_from"] == "file" && o["warning"].as_str().unwrap().contains("too still"), "{o}");
            }
            None => assert!(f.no("stabilize", a).contains("too still to find the focal length")),
        }
    }
}
/// A measurement is kept, read again and made the same once more.
#[test]
fn it_is_kept() {
    let k = Kept::new("kept");
    let s = Shot { frames: 40, rate: (30, 1), readout: 0.01, lens: Some([0.04, 0.0, 0.0, 0.0]), focal: 0.8, ..Default::default() };
    let p = s.write(&k, "a.mov", s.readout * 0.5, Some(dji(&s, 33, false, false, 0)), vec![]);
    let f = film(&p, (W, H), "30");
    f.call("stabilize", json!({"op": "analyze", "clips": [f.clip], "mode": "gyro", "handles": 0, "again": true}));
    let c = f.clip();
    let m = f.app.project().media[&c.media].clone();
    let a = pn_render::steady::analysis(&c, Some(&m)).unwrap().unwrap();
    let b = pn_vision::stabilize::Stabilization::from_bytes(&a.to_bytes()).unwrap();
    assert!(*a == b && a.to_bytes() == b.to_bytes());
    let g = a.gyro.as_ref().unwrap();
    assert!(g.lens.is_some_and(|l| (l[0] - 0.04).abs() < 1e-6 && l[1..] == [0.0; 3]) && g.turns.len() == 40 && g.focal.iter().all(|f| (f - 0.8).abs() < 1e-6), "{:?}", g.lens);
    let mut bad = a.to_bytes();
    let n = bad.len() - 300;
    bad[n] ^= 4;
    assert!(pn_vision::stabilize::Stabilization::from_bytes(&bad).unwrap_err().to_string().contains("damaged"));
    let t0 = a.transform(7, 1.0, 0.0);
    f.call("stabilize", json!({"op": "analyze", "clips": [f.clip], "mode": "gyro", "handles": 0, "again": true}));
    let again = pn_render::steady::analysis(&f.clip(), Some(&m)).unwrap().unwrap();
    assert!(again.measurement() == a.measurement() && again.transform(7, 1.0, 0.0) == t0);
    // it belongs to what it was made of: other words of a person are another one
    f.call("stabilize", json!({"op": "analyze", "clips": [f.clip], "mode": "gyro", "handles": 0, "sync": 1}));
    assert!(pn_render::steady::place(f.clip().stabilization.as_ref().unwrap(), &m, 0) != pn_render::steady::place(c.stabilization.as_ref().unwrap(), &m, 0));
}
/// A real recording, whose path is in POUNCE_GYRO_FILE: what is found in it.
#[test]
#[ignore]
fn a_real_recording() {
    let Ok(v) = std::env::var("POUNCE_GYRO_FILE") else { return };
    for p in v.split(':') {
        let f = film(std::path::Path::new(p), (W, H), "30");
        let r = pn_gpu::autorelease(|| f.app.call(&pn_commands::Ctx::none(), "stabilize", json!({"op": "analyze", "clips": [f.clip], "mode": "gyro", "handles": 0, "again": true})));
        println!("{p}: {}", r.map_or_else(|e| format!("{e:#}"), |o| o.json["clips"][0].to_string()));
    }
}
