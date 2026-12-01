//! Synthesizes a 30 second piece of music, mixes it through the real mixer (clips, crossfades, reverse, stretch, effects, ducking, automation,
//! program bus) and writes a WAV, so that the engine can be auditioned and measured.
//! `cargo run --release -p pn-audio --example render_demo -- <out.wav>`
use pn_audio::analysis::{measure, rhythm, spectrum};
use pn_audio::dsp::biquad::{Biquad, highpass, lowpass};
use pn_audio::dsp::math::Rng;
use pn_audio::{Assets, MemAsset, RenderOpts, offline};
use pn_base::{Id, Time};
use pn_media::AudioAsset;
use pn_model::*;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

const SR: f64 = 48000.0;
const BPM: f64 = 96.0;
const BEAT: f64 = 60.0 / BPM;
const BAR: f64 = 4.0 * BEAT;
const SECS: f64 = 12.0 * BAR;

#[derive(Default)]
struct Bank(HashMap<Id, Arc<dyn AudioAsset>>);
impl Assets for Bank {
    fn get(&self, m: &MediaItem, _: u32, _: u32) -> Option<Arc<dyn AudioAsset>> {
        self.0.get(&m.id).cloned()
    }
}
fn hz(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}
/// Stereo canvas of `secs`.
struct Canvas(Vec<f32>);
impl Canvas {
    fn new(secs: f64) -> Canvas {
        Canvas(vec![0.0; (secs * SR) as usize * 2])
    }
    fn add(&mut self, t: f64, len: f64, pan: f64, mut f: impl FnMut(f64) -> f64) {
        let a = (t * SR).round() as usize;
        let th = (pan + 1.0) * PI / 4.0;
        let (gl, gr) = (th.cos() * 1.414, th.sin() * 1.414);
        for i in 0..(len * SR) as usize {
            if let Some(o) = self.0.get_mut(2 * (a + i)..2 * (a + i) + 2) {
                let v = f(i as f64 / SR);
                o[0] += (v * gl) as f32;
                o[1] += (v * gr) as f32;
            }
        }
    }
}
/// Band-limited saw (PolyBLEP).
struct Saw(f64);
impl Saw {
    fn next(&mut self, f: f64) -> f64 {
        let d = f / SR;
        self.0 = (self.0 + d).fract();
        let t = self.0;
        let blep = if t < d {
            let x = t / d;
            2.0 * x - x * x - 1.0
        } else if t > 1.0 - d {
            let x = (t - 1.0) / d;
            x * x + 2.0 * x + 1.0
        } else {
            0.0
        };
        2.0 * t - 1.0 - blep
    }
}
const CHORDS: [(f64, [f64; 4]); 4] = [
    (45.0, [57.0, 60.0, 64.0, 71.0]),
    (41.0, [57.0, 60.0, 65.0, 67.0]),
    (48.0, [55.0, 60.0, 64.0, 71.0]),
    (43.0, [55.0, 59.0, 62.0, 69.0]),
];

fn pad() -> Vec<f32> {
    let mut c = Canvas::new(SECS + 1.0);
    for bar in 0..12 {
        for (n, m) in CHORDS[bar % 4].1.iter().enumerate() {
            for (k, det) in [-0.07, 0.06].iter().enumerate() {
                let (f, mut s) = (hz(m + det), Saw(0.13 * (n * 2 + k) as f64 + 0.07 * bar as f64));
                let mut lp = [Biquad::new(lowpass(SR, 1900.0, 0.7)), Biquad::new(lowpass(SR, 4200.0, 0.6))];
                let len = BAR + 0.5;
                c.add(bar as f64 * BAR, len, if k == 0 { -0.7 } else { 0.7 }, |t| {
                    let env = (t / 0.45).min(1.0) * ((len - t) / 0.5).clamp(0.0, 1.0);
                    let y = lp[0].tick1(s.next(f));
                    lp[1].tick1(y) * env * 0.05
                });
            }
        }
    }
    c.0
}
fn bass() -> Vec<f32> {
    let mut c = Canvas::new(SECS + 0.5);
    for bar in 3..12 {
        let root = CHORDS[bar % 4].0;
        for (at, m, len) in [(0.0, 0.0, 1.4), (1.5, 0.0, 0.45), (2.0, 12.0, 0.45), (2.75, 7.0, 0.7), (3.5, 10.0, 0.45)] {
            let (f, mut s, mut lp) = (hz(root - 12.0 + m), Saw(0.0), Biquad::new(lowpass(SR, 800.0, 0.9)));
            let len = len * BEAT;
            c.add(bar as f64 * BAR + at * BEAT, len, 0.0, |t| {
                let env = (t / 0.006).min(1.0) * ((len - t) / 0.03).clamp(0.0, 1.0) * (0.75 + 0.25 * (-t * 6.0).exp());
                (lp.tick1(s.next(f)) * 0.22 + (TAU * f * t).sin() * 0.2) * env
            });
        }
    }
    c.0
}
fn kick() -> Vec<f32> {
    let mut c = Canvas::new(SECS + 0.5);
    for bar in 2..12 {
        for at in if bar % 4 == 3 { &[0.0, 1.5, 2.0, 3.25][..] } else { &[0.0, 2.0, 2.5][..] } {
            c.add(bar as f64 * BAR + at * BEAT, 0.35, 0.0, |t| {
                ((TAU * (48.0 * t + 5.2 * (1.0 - (-t * 42.0).exp()))).sin() * (-t * 9.0).exp() * 0.62 + (-t * 900.0).exp() * 0.12)
                    * (t / 0.001).min(1.0)
            });
        }
    }
    c.0
}
fn drums() -> Vec<f32> {
    let mut c = Canvas::new(SECS + 0.5);
    let mut r = Rng(8);
    for bar in 2..12 {
        for at in [1.0, 3.0] {
            let mut hp = Biquad::new(highpass(SR, 900.0, 0.7));
            c.add(bar as f64 * BAR + at * BEAT, 0.28, 0.05, |t| {
                hp.tick1(r.gauss() as f64) * (-t * 22.0).exp() * 0.24 + (TAU * 192.0 * t).sin() * (-t * 30.0).exp() * 0.22
            });
        }
        for k in 0..16 {
            let (open, g) = (k == 14 && bar % 2 == 1, [0.055, 0.02, 0.036, 0.024][k % 4]);
            let mut hp = [Biquad::new(highpass(SR, 5200.0, 0.7)), Biquad::new(lowpass(SR, 9500.0, 0.6))];
            let swing = if k % 2 == 1 { 0.018 } else { 0.0 };
            c.add(bar as f64 * BAR + k as f64 * BEAT / 4.0 + swing, if open { 0.3 } else { 0.08 }, 0.35, |t| {
                let y = hp[0].tick1(r.gauss() as f64);
                hp[1].tick1(y) * (-t * if open { 11.0 } else { 70.0 }).exp() * g * 2.6
            });
        }
    }
    c.0
}
/// Karplus-Strong arpeggio.
fn pluck() -> Vec<f32> {
    let mut c = Canvas::new(SECS + 1.5);
    let mut r = Rng(21);
    let pattern = [0, 2, 1, 3, 2, 1, 3, 2];
    for bar in 0..11 {
        for (k, p) in pattern.iter().enumerate() {
            let f = hz(CHORDS[bar % 4].1[*p] + 12.0);
            let n = (SR / f) as usize;
            let frac = SR / f - n as f64;
            let mut line: Vec<f64> = (0..=n).map(|_| r.bipolar() as f64).collect();
            // a soft pick: smooth the excitation
            for i in 1..line.len() {
                line[i] = 0.5 * (line[i] + line[i - 1]);
            }
            let (mut i, mut last) = (0, 0.0);
            let vel = if k % 4 == 0 { 0.26 } else { 0.17 };
            c.add(bar as f64 * BAR + k as f64 * BEAT / 2.0, 1.4, (k as f64 / 3.5 - 1.0) * 0.5, |t| {
                let a = line[i % (n + 1)];
                let b = line[(i + n) % (n + 1)];
                let y = a + (b - a) * frac;
                line[i % (n + 1)] = 0.9965 * 0.5 * (y + last);
                last = y;
                i += 1;
                y * vel * (1.0 - t / 1.4).min(1.0) * (t / 0.002).min(1.0)
            });
        }
    }
    c.0
}
/// FM bell melody.
fn bell() -> Vec<f32> {
    let mut c = Canvas::new(SECS + 2.5);
    let tune = [
        (4, 0.0, 76.0, 1.5),
        (4, 1.5, 74.0, 0.5),
        (4, 2.0, 72.0, 2.0),
        (5, 0.0, 72.0, 1.0),
        (5, 1.0, 69.0, 1.0),
        (5, 2.0, 67.0, 2.0),
        (6, 0.0, 71.0, 1.5),
        (6, 1.5, 72.0, 0.5),
        (6, 2.0, 74.0, 2.0),
        (7, 0.0, 74.0, 1.0),
        (7, 1.0, 71.0, 3.0),
        (8, 0.0, 76.0, 1.5),
        (8, 1.5, 79.0, 0.5),
        (8, 2.0, 76.0, 2.0),
        (9, 0.0, 72.0, 1.0),
        (9, 1.0, 74.0, 1.0),
        (9, 2.0, 72.0, 2.0),
        (10, 0.0, 71.0, 2.0),
        (10, 2.0, 67.0, 2.0),
        (11, 0.0, 69.0, 4.0),
    ];
    for (bar, at, m, len) in tune {
        let f = hz(m);
        c.add(bar as f64 * BAR + at * BEAT, len * BEAT + 1.2, -0.15, |t| {
            let idx = 2.4 * (-t * 4.0).exp() + 0.35;
            let vib = 1.0 + 0.0025 * (TAU * 5.2 * t).sin() * (t / 0.6).min(1.0);
            ((TAU * f * vib * t + idx * (TAU * f * 2.0 * t).sin()).sin() + 0.3 * (TAU * f * 3.01 * t).sin() * (-t * 9.0).exp())
                * (-t * 2.1).exp()
                * 0.16
                * (t / 0.004).min(1.0)
        });
    }
    c.0
}
fn cymbal() -> Vec<f32> {
    let mut c = Canvas::new(2.4);
    let mut r = Rng(3);
    let mut hp = Biquad::new(highpass(SR, 3500.0, 0.7));
    c.add(0.0, 2.4, 0.0, |t| hp.tick1(r.gauss() as f64) * (-t * 2.0).exp() * 0.12 * (1.0 - t / 2.4));
    c.0
}

fn main() {
    let out = std::env::args().nth(1).map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("pounce_render_demo.wav"));
    let mut p = Project { next_id: 1000, ..Default::default() };
    let mut bank = Bank::default();
    let mut media = |p: &mut Project, name: &str, x: Vec<f32>| -> Id {
        let id = p.new_id();
        let info = MediaInfo {
            audio: vec![AudioStream {
                sample_rate: 48000,
                channels: 2,
                duration: Time::from_scale(x.len() as i64 / 2, 48000),
                ..Default::default()
            }],
            ..Default::default()
        };
        p.add_media(MediaItem { id, name: name.into(), path: format!("/demo/{name}.wav"), info, ..Default::default() });
        bank.0.insert(id, Arc::new(MemAsset::new(48000, 2, x)));
        id
    };
    let (m_pad, m_bass, m_kick, m_drums, m_pluck, m_bell, m_cym) = (
        media(&mut p, "pad", pad()),
        media(&mut p, "bass", bass()),
        media(&mut p, "kick", kick()),
        media(&mut p, "drums", drums()),
        media(&mut p, "pluck", pluck()),
        media(&mut p, "bell", bell()),
        media(&mut p, "cymbal", cymbal()),
    );
    let (ta, ca) = (schemas::track_audio(), schemas::clip_audio());
    let mut s = Sequence { id: 1, name: "Demo".into(), rate: pn_base::FrameRate::new(25, 1), ..Default::default() };
    let mut track = |p: &mut Project, name: &str, set: &[(&str, f32)], fx: &[(&str, &[(&str, f32)])]| -> usize {
        let mut t = Track { id: p.new_id(), kind: TrackKind::Audio, name: name.into(), ..Default::default() };
        for (k, v) in set {
            // the first track, the kick
            if *k == "duck_source" {
                pn_model::duck::set_source(&mut t.audio, s.audio.first().map(|t| t.id));
                continue;
            }
            t.audio.set_f(ta, k, *v).unwrap();
        }
        for (kind, ps) in fx {
            let mut e = Effect::new(p.new_id(), kind);
            let sc = schemas::audio_fx(kind).expect("effect schema");
            for (k, v) in *ps {
                e.params.set_f(sc, k, *v).unwrap();
            }
            t.afx.push(e);
        }
        s.audio.push(Arc::new(t));
        s.audio.len() - 1
    };
    let t_kick = track(&mut p, "Kick", &[("eq_on", 1.0), ("eq1_freq", 30.0), ("eq2_freq", 70.0), ("eq2_gain", 2.0), ("volume", -3.0)], &[]);
    let t_drums = track(
        &mut p,
        "Drums",
        &[
            ("eq_on", 1.0),
            ("eq5_gain", 2.0),
            ("comp_on", 1.0),
            ("comp_threshold", -24.0),
            ("comp_ratio", 3.0),
            ("comp_attack", 15.0),
            ("comp_makeup", 2.0),
            ("volume", -4.5),
        ],
        &[("reverb", &[("decay", 0.6), ("mix", 9.0)])],
    );
    // the bass makes room for the kick (track A1)
    let t_bass = track(
        &mut p,
        "Bass",
        &[
            ("duck_on", 1.0),
            ("duck_source", 0.0),
            ("duck_amount", 5.0),
            ("duck_threshold", -26.0),
            ("duck_attack", 15.0),
            ("duck_release", 160.0),
            ("comp_on", 1.0),
            ("comp_threshold", -22.0),
            ("eq_on", 1.0),
            ("eq1_freq", 32.0),
            ("volume", -5.0),
        ],
        &[("distortion", &[("drive", 6.0), ("mix", 40.0), ("tone", 4000.0)])],
    );
    let t_pad = track(
        &mut p,
        "Pad",
        &[
            ("eq_on", 1.0),
            ("eq1_freq", 140.0),
            ("eq1_gain", -24.0),
            ("eq3_gain", -2.0),
            ("width", 130.0),
            ("duck_on", 1.0),
            ("duck_source", 0.0),
            ("duck_amount", 2.5),
            ("duck_threshold", -26.0),
            ("duck_attack", 20.0),
            ("duck_release", 250.0),
            ("volume", -6.0),
        ],
        &[("chorus", &[("mix", 45.0)]), ("reverb", &[("decay", 2.8), ("mix", 30.0), ("size", 70.0)])],
    );
    let t_pluck = track(
        &mut p,
        "Pluck",
        &[("eq_on", 1.0), ("eq1_freq", 180.0), ("eq4_gain", 2.0), ("volume", -5.0)],
        &[
            ("delay", &[("time", (BEAT * 750.0) as f32), ("feedback", 35.0), ("ping_pong", 1.0), ("mix", 18.0)]),
            ("reverb", &[("decay", 1.6), ("mix", 16.0)]),
        ],
    );
    let t_bell = track(
        &mut p,
        "Bell",
        &[("eq_on", 1.0), ("eq1_freq", 250.0), ("volume", -5.0)],
        &[("reverb", &[("decay", 2.4), ("mix", 26.0), ("predelay", 30.0)])],
    );
    let t_fx = track(&mut p, "Cymbals", &[("volume", -7.0)], &[("stereo_tool", &[("width", 140.0)])]);
    let mut clip = |p: &mut Project, t: usize, media: Id, start: f64, dur: f64, src: f64, f: &mut dyn FnMut(&mut Clip)| {
        let mut c = Clip {
            id: p.new_id(),
            media,
            start: Time::from_secs(start),
            dur: Time::from_secs(dur),
            src_in: Time::from_secs(src),
            ..Default::default()
        };
        f(&mut c);
        Arc::make_mut(&mut s.audio[t]).clips.push(Arc::new(c));
    };
    for (t, m) in [(t_kick, m_kick), (t_drums, m_drums), (t_bass, m_bass)] {
        clip(&mut p, t, m, 0.0, SECS, 0.0, &mut |c| c.fade_out = Time::from_secs(0.3));
    }
    // the pad is three pieces joined by crossfades
    for k in 0..3 {
        let a = k as f64 * 4.0 * BAR;
        clip(&mut p, t_pad, m_pad, a, 4.0 * BAR, a, &mut |c| {
            if k == 0 {
                c.fade_in = Time::from_secs(2.0);
            } else {
                c.head = Some(Transition { kind: "audio_fade".into(), dur: Time::from_secs(0.6), align: 0.5, ..Default::default() });
            }
            if k == 2 {
                c.fade_out = Time::from_secs(3.0);
                c.audio.set_f(ca, "fade_out_curve", 2.0).unwrap();
            }
        });
    }
    clip(&mut p, t_pluck, m_pluck, 0.0, SECS, 0.0, &mut |c| {
        c.audio
            .set_keys(
                ca,
                "volume",
                vec![
                    Keyframe::new(Time::ZERO, -8.0),
                    Keyframe::new(Time::from_secs(2.0 * BAR), 0.0),
                    Keyframe::new(Time::from_secs(4.0 * BAR), -3.0),
                ],
            )
            .unwrap();
        c.fade_out = Time::from_secs(2.0);
    });
    clip(&mut p, t_bell, m_bell, 0.0, SECS, 0.0, &mut |c| c.fade_out = Time::from_secs(0.5));
    // reversed cymbal swelling into bar 5, a hit on bar 5, a slowed-down one at the end
    clip(&mut p, t_fx, m_cym, 4.0 * BAR - 2.4, 2.4, 0.0, &mut |c| c.reverse = true);
    clip(&mut p, t_fx, m_cym, 4.0 * BAR, 2.4, 0.0, &mut |_| {});
    clip(&mut p, t_fx, m_cym, 11.0 * BAR, BAR, 0.0, &mut |c| {
        c.speed = 2.4 / BAR;
        c.preserve_pitch = false;
    });
    for (k, v) in [
        ("eq_on", 1.0),
        ("eq1_freq", 28.0),
        ("eq2_gain", 0.8),
        ("eq5_gain", 1.2),
        ("eq5_freq", 10000.0),
        ("comp_on", 1.0),
        ("comp_threshold", -16.0),
        ("comp_ratio", 2.0),
        ("comp_attack", 25.0),
        ("comp_release", 180.0),
        ("lim_on", 1.0),
        ("lim_ceiling", -1.0),
    ] {
        s.master.set_f(ta, k, v).unwrap();
    }
    p.add_sequence(s);
    let range = (0, (SECS * SR) as i64);
    let mix = |p: &Project| {
        let p = Arc::new(p.clone());
        let s = p.seq(1).unwrap().clone();
        offline::render_range(&p, &s, 48000, range, &bank, &RenderOpts::offline(), &mut |_| true).unwrap()
    };
    // bring the programme to -14 LUFS with the bus compressor and limiter in place
    let mut gain = 0.0f32;
    for _ in 0..3 {
        let m = measure::measure(&mix(&p), 48000);
        gain += -14.0 - m.loudness.integrated;
        p.seq_mut(1).unwrap().master.set_f(ta, "volume", gain.clamp(-60.0, 12.0)).unwrap();
    }
    let t0 = std::time::Instant::now();
    let x = mix(&p);
    let el = t0.elapsed().as_secs_f64();
    offline::write_wav(&out, 48000, 2, 24, &x).unwrap();
    let m = measure::measure(&x, 48000);
    println!("{}  {:.1} s rendered in {:.2} s ({:.0}x realtime)", out.display(), SECS, el, SECS / el);
    println!(
        "loudness {:.2} LUFS, range {:.1} LU, true peak {:.2} dBTP, peak {:.2} dBFS, correlation {:.2}, DC {:.5} {:.5}, clipped {}",
        m.loudness.integrated, m.loudness.range, m.true_peak, m.peak, m.correlation, m.dc[0], m.dc[1], m.clipped
    );
    let mono = pn_audio::analysis::to_mono(&x, 2);
    let avg = spectrum::average_spectrum(&mono, 48000, 8192);
    let bin = 48000.0 / 8192.0;
    print!("octave bands (dB):");
    for c in [31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0] {
        let (a, b) = ((c / 1.414 / bin) as usize, (c * 1.414 / bin) as usize);
        let e: f64 = avg[a.max(1)..b.min(avg.len())].iter().map(|v| 10f64.powf(*v as f64 / 10.0)).sum();
        print!(" {c:.0}:{:.1}", 10.0 * e.log10());
    }
    println!();
    if let Some(g) = rhythm::beats(&mono, 48000) {
        println!(
            "beat tracker: {:.2} BPM (composed at {BPM}), {} beats, confidence {:.2}, bars start at beat {}",
            g.bpm,
            g.beats.len(),
            g.confidence,
            g.downbeat
        );
    }
    let rms: Vec<f32> = x.chunks(96000).map(|c| 20.0 * (pn_audio::dsp::block::energy(c) / c.len() as f64).sqrt().log10() as f32).collect();
    println!("level per second (dBFS RMS): {}", rms.iter().map(|v| format!("{v:.0}")).collect::<Vec<_>>().join(" "));
}
