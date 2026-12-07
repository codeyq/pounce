//! Slots for decoders of camera RAW (fmt-other-raw, fmt-braw, fmt-arriraw, fmt-canon-raw, fmt-xocn): a decoder that is put into one hands out the mosaic of a chart
//! of known light, and it is seen, developed by the settings of every RAW, cut, thumbnailed and measured as any recording; an empty slot is said for what it is.
#![allow(dead_code)]
mod common;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
#[path = "../../demux/tests/common/bmff.rs"]
mod bmff;
use common::*;
use pn_base::*;
use pn_color::{Gamut, Mat3};
use pn_media::adapters::{self, Adapter, SLOTS, Sensor, Slot};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const W: u32 = 256;
const H: u32 = 160;
/// A sensor that nobody has: its colours, its gains for the light it was balanced for, black.
const TO_XYZ: [f64; 9] = [0.646203, 0.233213, 0.070985, 0.177671, 1.009100, -0.186771, 0.125015, -0.438672, 1.402357];
const WB: [f64; 3] = [2.2, 1.0, 1.6];
const GAIN: f64 = 6.0;
const BLACK: u16 = 512;
/// The slots are of the process: one test at a time changes them.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
fn to_2020() -> Mat3 {
    Gamut::Rec2020.to_xyz().inverse().mul(&Mat3(TO_XYZ))
}
fn colour(pattern: u8, x: usize, y: usize) -> usize {
    [[0, 1, 1, 2], [1, 0, 2, 1], [1, 2, 0, 1], [2, 1, 1, 0]][pattern as usize][(y & 1) * 2 + (x & 1)]
}
/// A decoder for a slot. Its recordings are files that say "mock <pattern>".
struct Mock {
    slot: &'static Slot,
    asked: AtomicUsize,
    /// What it says of them, changed.
    bend: fn(&mut Sensor),
    /// The frame that it does not decode.
    hurt: i64,
}
impl Mock {
    fn new(slot: &'static Slot) -> Arc<Mock> {
        Arc::new(Mock { slot, asked: AtomicUsize::new(0), bend: |_| (), hurt: -1 })
    }
}
fn pattern(p: &Path) -> Option<u8> {
    std::fs::read_to_string(p).ok()?.strip_prefix("mock ")?.trim().parse().ok()
}
impl Adapter for Mock {
    fn slot(&self) -> &'static Slot {
        self.slot
    }
    fn name(&self) -> &str {
        "Mock decoder"
    }
    fn opens(&self, path: &Path) -> bool {
        pattern(path).is_some()
    }
    fn sensor(&self, path: &Path) -> Result<Sensor> {
        let gain = [(WB[0] / WB[1]) as f32, 1.0, (WB[2] / WB[1]) as f32, GAIN as f32];
        let mut s = Sensor { width: W, height: H, rate: FrameRate::new(24, 1), frames: 12, start_tc: Some(86400), camera: "Mock One".into(), reel: "A001".into(), iso: 800, pattern: pattern(path).context("no recording of it")?, levels: [BLACK, 65535], gain, matrix: to_2020().0.map(|v| v as f32), kelvin: 5600.0 };
        (self.bend)(&mut s);
        Ok(s)
    }
    fn frame(&self, path: &Path, i: i64, to: &mut [u16]) -> Result<()> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        ensure!(i != self.hurt, "this frame is damaged");
        let p = pattern(path).context("no recording of it")?;
        let back = to_2020().inverse();
        for y in 0..H as usize {
            for x in 0..W as usize {
                let light = Gamut::Rec709.to(Gamut::Rec2020).apply(dng::chart(x as u32, y as u32, W, H));
                let cam = back.apply(light.map(|v| v / GAIN));
                let c = colour(p, x, y);
                to[y * W as usize + x] = (BLACK as f64 + cam[c] / WB[c] * (65535 - BLACK) as f64).round().clamp(0.0, 65535.0) as u16;
            }
        }
        Ok(())
    }
}
struct Film {
    k: Kit,
    media: String,
    clips: Vec<String>,
}
fn file(k: &Kit, s: &Slot, pattern: u8) -> PathBuf {
    let f = k.dir.join(format!("A001.{}", s.exts.first().unwrap_or(&"mxf")));
    std::fs::write(&f, format!("mock {pattern}")).unwrap();
    f
}
fn film(name: &str, s: &Slot, pattern: u8, n: usize) -> Film {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "24", "size": [W, H]}));
    let media = k.ok("media_import", json!({"paths": [file(&k, s, pattern)]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let clips = (0..n).map(|_| k.ok("place", json!({"source": {"media": media, "in": "2f", "out": "10f"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    Film { k, media, clips }
}
impl Film {
    /// The light of a clip in the middle of every patch, as the renderer shows it: linear Rec.2020.
    fn light(&self, clip: usize) -> Vec<[f64; 3]> {
        let p = self.k.p();
        let c = p.active().unwrap().clip(pn_commands::id_of(&json!(self.clips[clip])).unwrap()).unwrap().clone();
        let m = p.read_by(&c).unwrap();
        let q = self.k.app.engine.active().unwrap();
        let t = c.start + c.dur / 2;
        let i = pn_gpu::autorelease(|| self.k.app.engine.render_frame(&q, t, &RenderOpts { quality: Quality::High, raw: true, ..RenderOpts::new(W, H) }).unwrap());
        let space = pn_color::space(&m.info.color_space);
        let to = space.gamut.to(Gamut::Rec2020);
        (0..8u32)
            .map(|k| {
                let (cx, cy) = ((k % 4 * 2 + 1) * i.w / 8, (k / 4 * 2 + 1) * i.h / 4);
                let mut m = [0.0; 3];
                for y in cy - 4..cy + 4 {
                    for x in cx - 4..cx + 4 {
                        let l = to.apply([0, 1, 2].map(|c| space.tf.decode(i.px[(y * i.w + x) as usize][c] as f64)));
                        (0..3).for_each(|c| m[c] += l[c] / 64.0);
                    }
                }
                m
            })
            .collect()
    }
    /// Every patch is the light of the chart, so many stops lighter, within a dE of 1.
    #[track_caller]
    fn golden(&self, clip: usize, stops: f64, what: &str) {
        let l = self.light(clip);
        let lab = |v: [f64; 3]| pn_color_lab(v.map(|x| x / stops.exp2()));
        for k in 0..8 {
            let want = Gamut::Rec709.to(Gamut::Rec2020).apply(dng::CHART[k]);
            let (a, b) = (lab(l[k]), pn_color_lab(want));
            let d = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
            assert!(d < 1.0, "{what}, clip {clip}, patch {k}: dE {d:.2}, {:?} instead of {want:?}", l[k]);
        }
    }
    fn set(&self, target: &str, v: Value) {
        drop(self.k.ok("param_set", json!({"target": target, "values": v})))
    }
}
/// CIE 1976 L*a*b* of linear Rec.2020, white D65.
fn pn_color_lab(l: [f64; 3]) -> [f64; 3] {
    let w = pn_color::white_xyz(pn_color::D65);
    let v = Gamut::Rec2020.to_xyz().apply(l);
    let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let x = [0, 1, 2].map(|i| f(v[i] / w[i]));
    [116.0 * x[1] - 16.0, 500.0 * (x[0] - x[1]), 200.0 * (x[1] - x[2])]
}
/// Every slot, every mosaic: the light of the chart; it is cut, counted and shown as any recording is.
#[test]
fn a_decoder_in_a_slot_is_seen() {
    let _one = alone();
    for (n, s) in SLOTS.iter().enumerate() {
        let a = Mock::new(s);
        adapters::add(a.clone());
        let f = film(&format!("brs-{}", s.id), s, (n % 4) as u8, 1);
        f.golden(0, 0.0, s.name);
        let m = f.k.p().media.values().next().unwrap().clone();
        let v = &m.info.video[0];
        assert_eq!((v.codec.as_str(), v.width, v.height, v.frames, v.rate, v.raw), (s.id, W, H, 12, FrameRate::new(24, 1), true));
        assert_eq!((m.info.start_tc, m.info.reel.as_str(), m.info.meta["iso"].as_str(), m.info.meta["model"].as_str(), m.info.meta["raw.adapter"].as_str()), (Some(86400), "A001", "800", "Mock One", "Mock decoder"));
        assert!(m.is_raw_movie() && !m.offline);
        assert!(a.asked.load(Ordering::Relaxed) > 0);
        // a small picture, bright where the chart is
        let (w, h, px) = pn_media::thumbnail_as(Path::new(&m.path), 0, Time::ZERO, 80, 50, true, &m.source()).unwrap();
        let at = |k: u32| px[(((k / 4 * 2 + 1) * h / 4 * w + (k % 4 * 2 + 1) * w / 8) * 4) as usize..][..3].iter().map(|v| *v as u32).sum::<u32>();
        assert!(at(1) > at(6), "{}", s.name);
        let info = f.k.ok("app_info", json!({"topic": "media_extensions"}));
        let row = info["camera_raw"].as_array().unwrap().iter().find(|r| r["codec"] == s.id).unwrap();
        assert_eq!(row["decoder"], "Mock decoder", "{row}");
        adapters::remove(s.id);
    }
}
/// The settings of RAW are those of every RAW: of the project, of the medium, of the clip, taken back and reset.
#[test]
fn the_settings_of_raw_are_shared() {
    let _one = alone();
    let s = adapters::slot("phantom_cine").unwrap();
    adapters::add(Mock::new(s));
    let f = film("brs-settings", s, 0, 2);
    let raw = f.clips[0].clone();
    f.set(&raw, json!({"raw_exposure": 1.0}));
    f.golden(0, 1.0, "one stop, this clip");
    f.golden(1, 0.0, "the other clip");
    f.k.ok("history", json!({"op": "undo"}));
    f.golden(0, 0.0, "taken back");
    f.set(&f.media, json!({"raw_exposure": -1.0}));
    f.golden(0, -1.0, "the medium");
    f.golden(1, -1.0, "the medium");
    // twice the ISO is a stop
    f.set(&f.media, json!({"raw_exposure": 0.0, "raw_iso": 1600}));
    f.golden(1, 1.0, "ISO");
    f.set(&f.media, json!({"raw_iso": 800}));
    // another balance: red and blue against each other, grey no longer grey
    let before = f.light(0)[0];
    f.set(&raw, json!({"raw_temperature": 3200}));
    let after = f.light(0)[0];
    assert!(after[2] / after[0] > 1.3 * before[2] / before[0], "{before:?} {after:?}");
}
/// A frame that the decoder gives up on is an error of that frame; what it says of a recording and cannot be is refused; the other recordings go on.
#[test]
fn a_decoder_is_not_taken_on_trust() {
    let _one = alone();
    let s = adapters::slot("varicam_raw").unwrap();
    let k = empty("brs-trust");
    let f = file(&k, s, 1);
    adapters::add(Arc::new(Mock { slot: s, asked: AtomicUsize::new(0), bend: |_| (), hurt: 3 }));
    let v = pn_media::open_video(&f, 0, Default::default()).unwrap();
    assert!(v.get(2).is_ok() && v.get(4).is_ok());
    let e = v.get(3).err().unwrap();
    assert!(format!("{e:#}").contains("frame 3 of") && format!("{e:#}").contains("Mock decoder"), "{e:#}");
    drop(v);
    for bend in [(|s: &mut Sensor| s.width = 0) as fn(&mut Sensor), |s| s.height = 99_999, |s| s.frames = -1, |s| s.frames = i64::MAX, |s| s.pattern = 9, |s| s.levels = [9, 9], |s| s.gain[0] = f32::NAN, |s| s.matrix[4] = f32::INFINITY, |s| s.rate = FrameRate { num: 0, den: 0 }] {
        adapters::add(Arc::new(Mock { slot: s, asked: AtomicUsize::new(0), bend, hurt: -1 }));
        assert!(pn_media::probe(&f).is_err());
        assert!(pn_media::open_video(&f, 0, Default::default()).is_err());
    }
    adapters::remove(s.id);
}
/// Without a decoder: what it is, that nothing here decodes it, what to bring instead. One whose container is known is linked all the same.
#[test]
fn an_empty_slot_says_what_it_is() {
    let _one = alone();
    let k = empty("brs-empty");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "24", "size": [64, 36]}));
    for s in SLOTS.iter().filter(|s| !s.exts.is_empty()) {
        adapters::remove(s.id);
        for e in s.exts {
            let f = k.dir.join(format!("B002.{e}"));
            std::fs::write(&f, [0x11u8, 0xfe, 0x80, 1].repeat(2000)).unwrap();
            let x = k.no("media_import", json!({"paths": [f]}));
            assert!(x.contains(&format!("B002.{e} is {}, for which there is no decoder here", s.name)) && x.contains(s.instead), "{e}: {x}");
            assert_eq!(pn_commands::errors::told("media_import", &x)["code"], "unsupported", "{x}");
            assert_eq!(pn_media::MediaError::of(&pn_media::probe(&f).unwrap_err()), Some(pn_media::Fault::Decoder), "{e}");
        }
    }
    // a movie of it: how large and how long it is, is known; it stays in the project and says why it is not seen
    use bmff::*;
    let f = k.dir.join("C003.braw");
    let t = T { w: 4096, h: 2160, ..video(visual(b"brhq", 4096, 2160, &[]), 24, 1, 48, 64, 4096, 2160) };
    std::fs::write(&f, bmff::file(b"qt  ", &[0x5a; 4800], &moov(24, 48, &[t], &[]), &[])).unwrap();
    if pn_media::decoders().iter().any(|d| d.fourcc == "brhq" && d.by != "none") {
        return;
    }
    let o = k.ok("media_import", json!({"paths": [f]}));
    let why = o["no_decoder"][0]["why"].as_str().unwrap();
    assert!(why.contains("C003.braw is Blackmagic RAW") && why.contains("media extension") && why.contains("ProRes"), "{o}");
    let m = k.p().media.values().next().unwrap().clone();
    assert_eq!((m.offline, m.info.video[0].frames, m.info.video[0].width), (false, 48, 4096));
    // (it is no mosaic of a decoder that is not there)
    assert!(!m.is_raw_movie());
    let id = o["imported"][0]["id"].clone();
    k.ok("place", json!({"source": {"media": id}, "mode": "append"}));
    let o = k.ok("frame_get", json!({"op": "frame", "at": "0f"}));
    let x = &o["frames"][0]["no_picture"][0];
    assert!(x["fault"] == "decoder" && x["another_picture_shown"] == false && x["why"].as_str().unwrap().contains("media extension"), "{o}");
}
