//! mcp-audio-probe: what an agent without ears and eyes gets of sound: numbers, a picture of the waveform, a short excerpt. Synthetic signals, exact: a
//! column of the picture is the extent of its samples, the excerpt is the mix to the bit (48 kHz), or what is left of it below half its rate.
use pn_base::*;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::f64::consts::TAU;
use std::path::PathBuf;
use std::sync::Arc;

const SR: usize = 48000;
const SECS: usize = 8;
struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
fn kit(name: &str, f: impl Fn(usize) -> [f64; 2]) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-soundings-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("in.wav");
    let x: Vec<f32> = (0..SR * SECS).flat_map(|i| f(i).map(|v| v as f32)).collect();
    pn_audio::offline::write_wav(&path, SR as u32, 2, 32, &x).unwrap();
    let dur = Time::SECOND * SECS as i64;
    let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: SR as u32, layout: "stereo".into(), duration: dur, ..Default::default() }];
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    p.add_media(MediaItem { id: 7, name: "in.wav".into(), path: path.to_string_lossy().into(), info: MediaInfo { duration: dur, audio, ..Default::default() }, ..Default::default() });
    let t = |id: Id, at: f64| Arc::new(Track { id, kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: id + 100, media: 7, start: Time::from_secs(at), dur, ..Default::default() })], ..Default::default() });
    let mut q = Sequence { name: "T".into(), rate: FrameRate::new(25, 1), audio: vec![t(20, 0.0), t(21, 0.0)], ..Default::default() };
    Arc::make_mut(&mut q.audio[1]).muted = true;
    p.active_sequence = p.add_sequence(q);
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { app: App::new(e), d }
}
impl Kit {
    fn out(&self, mut v: Value) -> std::result::Result<Out, String> {
        if v["op"].is_null() {
            v["op"] = json!("picture");
        }
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "audio_measure", v).map_err(|e| format!("{e:#}"))
    }
    fn picture(&self, v: Value) -> (Value, pn_media::Image) {
        let o = self.out(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"));
        assert_eq!((o.images.len(), o.images[0].mime), (1, "image/png"));
        let f = self.d.join("picture.png");
        std::fs::write(&f, &o.images[0].bytes).unwrap();
        (o.json, pn_media::load_image(&f).unwrap())
    }
    /// (rate, channels, samples) of an excerpt.
    fn excerpt(&self, mut v: Value) -> (Value, u32, u16, Vec<i16>) {
        v["op"] = json!("excerpt");
        let o = self.out(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"));
        assert_eq!((o.images.len(), o.images[0].mime), (1, "audio/wav"));
        let b = &o.images[0].bytes;
        assert_eq!((&b[..4], &b[8..16], u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize + 8), (&b"RIFF"[..], &b"WAVEfmt "[..], b.len()));
        let (ch, rate) = (u16::from_le_bytes([b[22], b[23]]), u32::from_le_bytes(b[24..28].try_into().unwrap()));
        assert_eq!((u16::from_le_bytes([b[34], b[35]]), &b[36..40], u32::from_le_bytes(b[40..44].try_into().unwrap()) as usize), (16, &b"data"[..], b.len() - 44));
        (o.json, rate, ch, b[44..].chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]])).collect())
    }
}
/// Red over blue: a column at full scale; brightness of a waveform: anything that is clearly no line and no ground.
fn kind(p: [f32; 4]) -> &'static str {
    if p[0] > 0.6 && p[2] < 0.5 {
        "full"
    } else if p[2] - p[0] > 0.3 {
        "body"
    } else {
        "ground"
    }
}
/// The rows of a lane that belong to the waveform in a column: (first, last).
fn extent(i: &pn_media::Image, x: u32, rows: (u32, u32)) -> Option<(u32, u32)> {
    let v: Vec<u32> = (rows.0..rows.1).filter(|y| kind(i.px[(y * i.w + x) as usize]) != "ground").collect();
    Some((*v.first()?, *v.last()?))
}
/// Every column is the extent of its samples, in both lanes: left above, right below; what is the same on both sides has one lane.
#[test]
fn a_picture_is_its_samples() {
    // steps of half a second: silence, ± levels, only above, only below; the right side quieter
    let level = |i: usize| [[0.0, 0.0], [-0.5, 0.5], [0.0, 0.25], [-0.75, 0.0], [-0.1, 0.1], [0.9, 0.9], [-0.9, 0.3], [-0.02, 0.02]][(i / (SR / 2)) % 8];
    let k = kit("steps", |i| { let [lo, hi] = level(i); let v = if i % 2 == 0 { lo } else { hi }; [v, v * 0.5] });
    for (w, h) in [(1200u32, 300u32), (800, 200), (333, 101)] {
        let (o, img) = k.picture(json!({"width": w, "height": h}));
        assert_eq!((img.w, img.h, o["lanes"].clone()), (w, h, json!(["left", "right"])), "{o}");
        let lane = (h - 12) / 2;
        let (mid, half) = ((lane as f32 - 1.0) / 2.0, (lane as f32 - 3.0) / 2.0);
        for x in 0..w {
            // columns that lie within one step
            let (a, b) = (x as usize * SR * SECS / w as usize, ((x as usize + 1) * SR * SECS / w as usize).max(1) - 1);
            if a / (SR / 2) != b / (SR / 2) {
                continue;
            }
            let [lo, hi] = level(a);
            for (l, by) in [(0u32, 1.0f32), (1, 0.5)] {
                let top = l * lane;
                let want = (mid - hi as f32 * by * half, mid - lo as f32 * by * half);
                match extent(&img, x, (top, top + lane)) {
                    // silence is the line in the middle
                    None => assert!(lo == hi && lo == 0.0, "column {x}, lane {l}: nothing is drawn of {lo}..{hi}"),
                    Some((y0, y1)) => assert!((y0 as f32 - top as f32 - want.0).abs() <= 1.0 && (y1 as f32 - top as f32 - want.1).abs() <= 1.0, "{w}x{h}, column {x}, lane {l}: rows {y0} to {y1}, not {want:?}"),
                }
            }
        }
    }
    // one lane
    let k = kit("mono", |i| { let v = (i as f64 * 0.05).sin() * 0.5; [v, v] });
    let (o, img) = k.picture(json!({}));
    assert_eq!(o["lanes"], json!(["both"]));
    let lane = img.h - 12;
    let (y0, y1) = extent(&img, 600, (0, lane)).unwrap();
    let half = (lane as f32 - 3.0) / 2.0;
    assert!(((y1 - y0) as f32 - half).abs() <= 2.0, "half of full scale: {y0} to {y1} of {lane}");
}
/// What is at full scale is red, there and nowhere else; the part that was asked for is the part that is drawn; ticks are where the answer says.
#[test]
fn full_scale_parts_and_ticks() {
    let hot = [3usize * SR + 100, 5 * SR];
    let k = kit("hot", |i| { let v = if hot.contains(&i) { 1.0 } else { 0.3 * ((i as f64) * 0.1).sin() }; [v, v] });
    let (o, img) = k.picture(json!({"width": 1000}));
    let red: Vec<u32> = (0..1000).filter(|x| (0..img.h - 12).any(|y| kind(img.px[(y * img.w + x) as usize]) == "full")).collect();
    assert_eq!(red, hot.map(|i| (i * 1000 / (SR * SECS)) as u32), "{o}");
    assert_eq!(o["columns_at_full_scale"], 2);
    // a part: 2.5 to 3.5 s; the same from a media item and from a track that is muted
    for target in ["master", "track:A2", "media:7"] {
        let (o, img) = k.picture(json!({"width": 1000, "from": 2.5, "to": 3.5, "target": target}));
        let red: Vec<u32> = (0..1000).filter(|x| (0..img.h - 12).any(|y| kind(img.px[(y * img.w + x) as usize]) == "full")).collect();
        assert_eq!(red, [502], "{target}: {o}");
        assert!((o["seconds_per_px"].as_f64().unwrap() - 0.001).abs() < 1e-9 && o["tick_s"] == 0.05, "{o}");
        // (2.5, 2.55, …: one tick of fifty pixels after the other)
        let tick = |x: u32| kind_line(img.px[((img.h - 12) * img.w + x) as usize]);
        assert!((0..20).all(|k| tick(k * 50)) && !(0..1000).any(|x| x % 50 != 0 && tick(x)), "{target}");
    }
    fn kind_line(p: [f32; 4]) -> bool {
        p[0] > 0.2
    }
}
/// The excerpt is the mix, rounded to 16 bit; at a lower rate it is what lies below half of it, at its level, and nothing of what lies above.
#[test]
fn an_excerpt_is_the_mix() {
    let f = |i: usize| { let t = i as f64 / SR as f64; [(TAU * 440.0 * t).sin() * 0.25 + (TAU * 11000.0 * t).sin() * 0.25, (TAU * 1000.0 * t).sin() * 0.5] };
    let k = kit("excerpt", f);
    let (o, rate, ch, x) = k.excerpt(json!({"from": 1.5, "to": 4.0, "channels": "stereo", "rate": 48000}));
    assert_eq!((rate, ch, x.len()), (48000, 2, 2 * 120_000), "{o}");
    for i in (0..120_000).step_by(7) {
        let want = f(72_000 + i);
        for c in 0..2 {
            assert!((x[i * 2 + c] as f64 - (want[c] * 32767.0)).abs() <= 1.0, "sample {i}, side {c}: {} and {}", x[i * 2 + c], want[c] * 32767.0);
        }
    }
    let (_, _, ch, m) = k.excerpt(json!({"from": 1.5, "to": 4.0, "rate": 48000}));
    assert_eq!((ch, m.len()), (1, 120_000));
    for i in (0..120_000).step_by(11) {
        let want = f(72_000 + i);
        assert!((m[i] as f64 - (want[0] + want[1]) * 0.5 * 32767.0).abs() <= 1.0, "mono, sample {i}");
    }
    let amp = |x: &[i16], rate: f64, hz: f64| {
        let (mut c, mut s) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let (w, h) = (TAU * hz * i as f64 / rate, 1.0 - (TAU * i as f64 / x.len() as f64).cos());
            c += *v as f64 / 32767.0 * w.cos() * h;
            s += *v as f64 / 32767.0 * w.sin() * h;
        }
        2.0 * (c * c + s * s).sqrt() / x.len() as f64
    };
    for target in ["master", "track:A2", "media:7"] {
        let (o, rate, _, y) = k.excerpt(json!({"from": 2.0, "to": 4.0, "target": target}));
        assert_eq!((rate, y.len()), (16000, 32000), "{o}");
        // 440 Hz of the left at half, 1000 Hz of the right at half; 11 kHz would fold to 5 kHz
        for (hz, want) in [(440.0, 0.125), (1000.0, 0.25), (5000.0, 0.0)] {
            let got = amp(&y, 16000.0, hz);
            assert!((got - want).abs() < 0.0015, "{target}: {hz} Hz has {got:.4}, not {want}");
        }
        assert!((o["peak_dbfs"].as_f64().unwrap() + 8.5).abs() < 0.3, "{o}");
    }
    // in time to a sample: a click
    let k = kit("click", |i| [if i == 3 * SR { 0.9 } else { 0.0 }; 2]);
    let (_, _, _, y) = k.excerpt(json!({"from": 2.5, "to": 3.5, "rate": 24000}));
    let at = (0..y.len()).max_by_key(|i| y[*i].unsigned_abs()).unwrap();
    assert_eq!(at, 12000);
}
/// Bounds and refusals: ten seconds, and the sizes of a picture; what cannot be is refused as everywhere else; nothing is changed by looking.
#[test]
fn bounds_and_refusals() {
    let k = kit("no", |i| [(i as f64 * 0.01).sin() * 1.4; 2]);
    let p = k.app.project();
    let no = |v: Value, why: &str| {
        let e = k.out(v.clone()).err().unwrap_or_else(|| panic!("{v} went through"));
        assert!(e.contains(why), "{v}: {e}");
    };
    no(json!({"op": "excerpt", "target": "media:77"}), "no media:77");
    no(json!({"op": "excerpt", "target": "track:A9"}), "A9");
    no(json!({"op": "excerpt", "from": 2, "to": 2}), "empty");
    no(json!({"op": "excerpt", "from": 0, "to": 1, "rate": 44100}), "16000, 24000 or 48000");
    no(json!({"op": "excerpt", "from": 0, "to": 1, "channels": "left"}), "stereo");
    no(json!({"op": "excerpt", "from": 0, "to": 1, "width": 300}), "does not take width");
    no(json!({"op": "picture", "width": 10}), "64");
    no(json!({"op": "picture", "width": 3000}), "1568");
    no(json!({"op": "picture", "height": 1000}), "784");
    no(json!({"op": "picture", "channels": "mono"}), "does not take channels");
    k.app.engine.doc.edit("long", "", |p| { let s = p.active_sequence; for t in &mut p.seq_mut(s)?.audio { let c = t.clips[0].clone(); Arc::make_mut(t).clips.push(Arc::new(Clip { id: c.id + 50, start: Time::SECOND * 8, ..(*c).clone() })) } Ok(()) }).unwrap();
    no(json!({"op": "excerpt"}), "at most 10 seconds");
    // what passes full scale is limited in the file, and said
    let (o, _, _, y) = k.excerpt(json!({"from": 0, "to": 1}));
    assert!(o["clipped_samples"].as_u64().unwrap() > 1000 && y.iter().all(|v| v.unsigned_abs() <= 32767), "{o}");
    assert!(k.app.project().media == p.media);
}
/// The curves of a tone that goes 12 dB down after four seconds: at 997 Hz the loudness of a tone in both channels is its level (BS.1770), in every tenth of a
/// second that of the 0.4 and of the 3 seconds before it. The same of the mix and of the medium.
#[test]
fn the_curves_of_loudness_are_those_of_a_tone() {
    let (a, b) = (-20.0f64, -32.0f64);
    let k = kit("curves", |i| [10f64.powf(if i < 4 * SR { a } else { b } / 20.0) * (TAU * 997.0 * i as f64 / SR as f64).sin(); 2]);
    for target in ["track:A1", "media:7"] {
        let o = k.out(json!({"op": "loudness", "target": target, "history": true})).unwrap().json;
        let h = &o["history"];
        let of = |n: &str| -> Vec<f64> { h[n].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(f64::NEG_INFINITY)).collect() };
        let (m, s, t) = (of("momentary"), of("short_term"), of("true_peak"));
        assert!(h["step_s"] == 0.1 && h["start_s"] == 0.0 && m.len() >= 10 * SECS && s.len() == m.len() && t.len() == m.len(), "{target}: {} values", m.len());
        // the mean of the light of a window that ends at `end`, when it lies in the sound
        let mean = |end: f64, long: f64| (end >= long - 1e-9).then(|| {
            let loud = (4.0 - (end - long)).clamp(0.0, long) / long;
            10.0 * (loud * 10f64.powf(a / 10.0) + (1.0 - loud) * 10f64.powf(b / 10.0)).log10()
        });
        let mut seen = 0;
        for i in 0..10 * SECS {
            let end = (i + 1) as f64 * 0.1;
            for (name, got, long) in [("momentary", m[i], 0.4), ("short_term", s[i], 3.0)] {
                if let Some(w) = mean(end, long) {
                    assert!((got - w).abs() < 0.11, "{target}: {name} at {end:.1} s is {got}, the tone has {w:.2}");
                    seen += 1;
                }
            }
            // (where the tone changes its level there is a step)
            if !(3.9..4.2).contains(&end) {
                let w = if end < 4.0 { a } else { b };
                assert!((t[i] - w).abs() < 0.11, "{target}: true peak at {end:.1} s is {}, the tone has {w}", t[i]);
            }
        }
        assert_eq!(seen, 10 * SECS - 3 + 10 * SECS - 29);
    }
}
/// The spectrum of two tones is two lines at their levels in their bands, and nothing elsewhere; of the mix, a track and the medium.
#[test]
fn the_spectrum_of_tones_is_their_levels() {
    // (tones of whole periods in a window of 8192)
    let tone = |bin: f64, db: f64, i: usize| 10f64.powf(db / 20.0) * (TAU * bin / 8192.0 * i as f64).sin();
    let tones = [(100.0, -12.0), (800.0, -26.0)];
    let k = kit("spectrum", |i| [tones.iter().map(|t| tone(t.0, t.1, i)).sum(); 2]);
    for target in ["master", "track:A1", "media:7"] {
        let o = k.out(json!({"op": "spectrum", "target": target})).unwrap().json;
        let of = |n: &str| -> Vec<f64> { o[n].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect() };
        let (hz, db) = (of("hz"), of("db"));
        assert_eq!((hz.len(), db.len()), (60, 60));
        let band = |f: f64| ((f / 20.0).ln() / 1000f64.ln() * 60.0) as usize;
        for (bin, level) in tones {
            let f = bin * SR as f64 / 8192.0;
            let b = band(f);
            assert!((hz[b] / f).ln().abs() < 1000f64.ln() / 120.0 + 1e-3, "{target}: band {b} is told as {} Hz, {f:.0} Hz lies in it", hz[b]);
            assert!((db[b] - level).abs() < 0.11, "{target}: {f:.0} Hz at {level} dBFS is told as {}", db[b]);
        }
        for (b, v) in db.iter().enumerate() {
            let near = tones.iter().any(|t| band(t.0 * SR as f64 / 8192.0).abs_diff(b) <= 1);
            assert!(near || *v < -80.0, "{target}: {v} dB at {} Hz, where nothing is", hz[b]);
        }
    }
}
