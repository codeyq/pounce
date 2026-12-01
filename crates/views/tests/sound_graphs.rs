//! What the graphs of sound draw: the analyser behind the equaliser (aud-eq) and the history of loudness (aud-loudness). The numbers behind them, and
//! the pixels that they become.
use pn_audio::dsp::eq::response_db;
use pn_audio::loudness::LoudnessStats;
use pn_audio::strip::eq_bands_at;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::loudness::{History, Report};
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::audio::{eq, loud};
use pn_views::{Page, Shell};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

struct Rig {
    sh: Shell,
    h: Headless,
    d: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
const SECS: i64 = 8;
/// A1: white noise; A2: a tone of 1 kHz at -20 dBFS. Both for the whole of it.
fn rig(name: &str, page: Page) -> Rig {
    pn_views::strings::register();
    set_thread_lang(Some(Lang::En));
    let _home = pn_base::Home::new();
    let d = std::env::temp_dir().join(format!("pn-graphs-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let n = 48000 * SECS as usize;
    let mut s = 3u32;
    let noise: Vec<f32> = (0..n)
        .flat_map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            [(s >> 8) as f32 / (1 << 24) as f32 * 0.5 - 0.25; 2]
        })
        .collect();
    let tone: Vec<f32> = (0..n).flat_map(|i| [(i as f64 * 1000.0 * std::f64::consts::TAU / 48000.0).sin() as f32 * 0.1; 2]).collect();
    for (id, x) in [(7, noise), (8, tone)] {
        let f = d.join(format!("{id}.wav"));
        pn_audio::offline::write_wav(&f, 48000, 2, 32, &x).unwrap();
        let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48000, layout: "stereo".into(), duration: Time::SECOND * SECS, ..Default::default() }];
        p.add_media(MediaItem { id, name: format!("{id}"), path: f.to_string_lossy().into(), info: MediaInfo { duration: Time::SECOND * SECS, audio, ..Default::default() }, ..Default::default() });
    }
    let t = |id: Id, media: Id| Arc::new(Track { id, kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: id + 100, media, dur: Time::SECOND * SECS, ..Default::default() })], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 640, height: 360, rate: FrameRate::new(25, 1), audio: vec![t(20, 7), t(21, 8)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let mut h = Headless::new(2000.0, 1400.0, 1.0);
    h.platform().inset = 84.0;
    let mut r = Rig { sh: Shell::new(App::new(e)), h, d, _home };
    r.sh.s.page = page;
    r.settle();
    r
}
impl Rig {
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle();
    }
    fn set(&mut self, target: &str, v: serde_json::Value) {
        self.sh.s.app.call(&Ctx::none(), "param_set", json!({"target": target, "values": v})).unwrap_or_else(|e| panic!("{e:#}"));
        self.settle();
    }
    fn around(&self, id: Id, t: f64) -> eq::Bands {
        let p = self.sh.s.app.engine.doc.snapshot();
        let q = p.active().unwrap().clone();
        eq::around(&p, &q, id, Time::from_secs(t), &*self.sh.s.app.engine.sound.assets)
    }
    #[track_caller]
    fn node(&self, end: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end) && !n.visible.is_empty()).unwrap_or_else(|| panic!("no {end} in\n{}", self.h.dump())).rect
    }
}
fn hz(i: usize, n: usize) -> f64 {
    20.0 * 1000f64.powf((i as f64 + 0.5) / n as f64)
}
/// Before and after the equaliser: the difference of the two is what the equaliser does; a tone stands at its frequency and its level; nobody else is
/// in it; it is what was heard up to the playhead.
#[test]
fn the_analyser_shows_the_strip() {
    let mut r = rig("analyser", Page::Audio);
    // a tone: one band, its level, and nothing anywhere else
    let b = r.around(21, 4.0);
    let top = (0..b.pre.len()).max_by(|x, y| b.pre[*x].total_cmp(&b.pre[*y])).unwrap();
    assert!((hz(top, b.pre.len()) / 1000.0).log2().abs() < 1.0 / 6.0, "the tone is at {} Hz", hz(top, b.pre.len()));
    assert!((b.pre[top] + 20.0).abs() < 1.5, "{} dB", b.pre[top]);
    for (i, v) in b.pre.iter().enumerate() {
        if (hz(i, b.pre.len()) / 1000.0).log2().abs() > 0.5 {
            assert!(*v < -80.0, "{} Hz: {v}: only the tone is on this track", hz(i, b.pre.len()));
        }
    }
    assert_eq!(b.pre, b.post, "without an equaliser");
    // its fader, its pan and a solo elsewhere do not count
    r.set("track:A2", json!({"volume": -30, "pan": 80}));
    r.set("track:A1", json!({"solo": true}));
    assert_eq!(r.around(21, 4.0).pre, b.pre);
    r.set("track:A1", json!({"solo": false}));
    // nor does what stands around the equaliser: the gate, the compressor, the limiter; nor that the track is muted
    r.set("track:A2", json!({"comp_on": true, "comp_threshold": -50, "comp_ratio": 10, "comp_makeup": 6, "gate_on": true, "gate_threshold": 0, "lim_on": true, "lim_ceiling": -20}));
    assert_eq!(r.around(21, 4.0).pre, b.pre);
    r.set("track:A2", json!({"enabled": false}));
    assert_eq!(r.around(21, 4.0).pre, b.pre);
    r.set("track:A2", json!({"enabled": true, "comp_on": false, "gate_on": false, "lim_on": false}));
    // noise through an equaliser: after is before and the curve of it
    r.set("track:A1", json!({"eq_on": true, "eq3_type": "bell", "eq3_freq": 800, "eq3_gain": 12, "eq3_q": 1.0, "eq5_type": "high_shelf", "eq5_freq": 6000, "eq5_gain": -10}));
    let n = r.around(20, 4.0);
    let q = r.sh.s.app.engine.doc.snapshot().active().unwrap().clone();
    let (bands, on) = eq_bands_at(&q.audio[0].audio, Time::from_secs(4.0));
    assert!(on);
    let (mut seen, mut most) = (0, 0.0f32);
    for i in 0..n.pre.len() {
        let f = hz(i, n.pre.len());
        // (below that a band is less than a bin of the transform)
        if f < 120.0 {
            continue;
        }
        let want = response_db(&bands, f, 48000.0) as f32;
        let got = n.post[i] - n.pre[i];
        assert!((got - want).abs() < 1.2, "{f:.0} Hz: {got} and {want}");
        seen += 1;
        most = most.max(want.abs());
    }
    assert!(seen > 35 && most > 9.0);
    // what is off is not in it
    r.set("track:A1", json!({"eq_on": false}));
    let x = r.around(20, 4.0);
    assert_eq!(x.pre, x.post);
    // the main output: both tracks
    r.set("track:A2", json!({"volume": 0, "pan": 0}));
    let m = r.around(0, 4.0);
    assert!(m.pre[top] > -21.5 && m.pre[top + 12] > -60.0, "{:?}", m.pre);
    // up to the playhead: at the beginning there was nothing, and after the end there is nothing
    assert!(r.around(21, 0.0).pre.iter().all(|v| *v < -100.0));
    assert!(r.around(21, SECS as f64 + 1.0).pre.iter().all(|v| *v < -100.0));
}
fn near(a: [u8; 3], b: [u8; 3], d: i32) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= d)
}
/// The history as it is drawn: at the time of every value, at the height of every value; a pull on it places the playhead at that time.
#[test]
fn the_history_is_drawn_where_it_is() {
    let mut r = rig("history", Page::Audio);
    let t = r.h.ui.theme;
    // a staircase: short-term as given per second, momentary 6 above it; peaks above the limit in one second
    let stairs = [-40.0f32, -35.0, -30.0, -25.0, -20.0, -15.0, -30.0, -50.0];
    let n = SECS as usize * 10;
    let h = History {
        start: 0.0,
        momentary: (0..n).map(|i| stairs[i / 10] + 6.0).collect(),
        short_term: (0..n).map(|i| stairs[i / 10]).collect(),
        true_peak: (0..n).map(|i| if i / 10 == 5 { 0.5 } else { -6.0 }).collect(),
    };
    let q = r.sh.s.app.engine.doc.snapshot().active().unwrap().clone();
    let measure = pn_audio::analysis::measure::Measure { loudness: LoudnessStats { integrated: -22.0, ..Default::default() }, ..Default::default() };
    r.sh.s.audio.loud.done = Some(loud::Done { seq: q.id, stamp: loud::stamp(&r.sh.s.app.engine.doc.snapshot(), &q), range: (0.0, SECS as f64), bed: None, report: Arc::new(Report { measure, history: h }) });
    r.sh.s.place_playhead(Time::ZERO, true);
    r.settle();
    let g = r.node("/history");
    assert!(g.w > 120.0 && g.h > 60.0, "{g:?}");
    let px = r.h.pixels().unwrap();
    let (w, _) = r.h.pixel_size();
    let at = |x: f32, y: f32| -> [u8; 3] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    let rgb = |c: pn_ui::prelude::Color| -> [u8; 3] {
        [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)
    };
    let line = rgb(t.text_1);
    let y_of = |v: f32| g.b() - (v + 59.0) / 54.0 * g.h;
    for (k, v) in stairs.iter().enumerate() {
        // (in the middle of the second: the line is level there)
        let x = (g.x + (k as f32 + 0.5) / SECS as f32 * g.w).floor();
        // the line is the whitest there (what is coloured is not); one that lies between two rows covers a part of each
        let white = |y: f32| *at(x, y).iter().min().unwrap() as f32;
        let best = (g.y as i32 + 3..g.b() as i32 - 3).map(|y| y as f32).max_by(|a, b| white(*a).total_cmp(&white(*b))).unwrap();
        let ground = white(best - 3.0).max(white(best + 3.0));
        assert!(white(best) - ground > *line.iter().min().unwrap() as f32 * 0.3, "second {k}: no line");
        let (sum, mass) = (-2..=2).map(|d| best + d as f32).fold((0.0, 0.0), |m, y| (m.0 + (y + 0.5) * (white(y) - ground).max(0.0), m.1 + (white(y) - ground).max(0.0)));
        let mid = sum / mass;
        assert!((mid - y_of(*v)).abs() <= 1.0, "second {k}: the line stands at {mid}, {v} LUFS is at {}", y_of(*v));
        // the area under it begins at the momentary value
        let (above, below) = (at(x, y_of(v + 6.0) - 3.0), at(x, y_of(v + 6.0) + 3.0));
        assert!(!near(above, below, 2), "second {k}: the area of {} begins there: {above:?} {below:?}", v + 6.0);
        // peaks above the limit are marked on top, in that second alone
        let second = |f: f32| (g.x + (k as f32 + f) / SECS as f32 * g.w) as i32;
        let marked = (second(0.1)..second(0.9)).filter(|x| near(at(*x as f32, g.y + 1.0), rgb(t.err), 40)).count();
        assert_eq!(marked > 4, k == 5, "second {k}: {marked} marks of the peak");
        // hovered it says the same numbers
        r.run(&format!("mouse {} {}\nwait 0.7", x + 0.5, g.cy()));
        let Rig { sh, h: hl, .. } = &mut r;
        let tip: Vec<String> = hl.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).filter(|t| t.starts_with("M ")).collect();
        let m = |v: f32| format!("{v:.1}").replace('-', "−");
        assert_eq!(tip, [format!("M {}  S {}", m(v + 6.0), m(*v))], "second {k}");
    }
    // a press places the playhead at that time, on a frame
    let x = g.x + 0.4 * g.w;
    r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", x, g.cy()));
    let want = FrameRate::new(25, 1).snap(Time::from_secs(0.4 * SECS as f64));
    assert!((r.sh.s.f.t - want).secs().abs() <= 0.041, "{} and {}", r.sh.s.f.t.secs(), want.secs());
}
