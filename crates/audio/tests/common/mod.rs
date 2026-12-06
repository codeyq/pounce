//! Shared test fixtures: in-memory assets, project builder, signal generators, measurements.
#![allow(dead_code)]
use pn_audio::dsp::math::Rng;
use pn_audio::{Assets, MemAsset, Mixer, RenderOpts};
use pn_base::{Id, Time};
use pn_media::AudioAsset;
use pn_model::*;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

pub const SR: u32 = 48000;

#[derive(Default)]
pub struct TestAssets(pub HashMap<Id, Arc<dyn AudioAsset>>);
impl Assets for TestAssets {
    fn get(&self, m: &MediaItem, _: u32, _: u32) -> Option<Arc<dyn AudioAsset>> {
        self.0.get(&m.id).cloned()
    }
}

pub struct Rig {
    pub p: Project,
    pub assets: TestAssets,
    pub seq: Id,
}
impl Rig {
    pub fn new(tracks: usize) -> Rig {
        let mut p = Project { next_id: 1000, ..Default::default() };
        let s = Sequence {
            id: 1,
            rate: pn_base::FrameRate::new(25, 1),
            audio: (0..tracks)
                .map(|i| Arc::new(Track { id: 10 + i as Id, kind: TrackKind::Audio, name: format!("A{}", i + 1), ..Default::default() }))
                .collect(),
            ..Default::default()
        };
        p.add_sequence(s);
        Rig { p, assets: TestAssets::default(), seq: 1 }
    }
    /// Interleaved data.
    pub fn media(&mut self, channels: u32, data: Vec<f32>) -> Id {
        let frames = data.len() as i64 / channels as i64;
        let id = self.p.new_id();
        let info = MediaInfo {
            audio: vec![AudioStream { sample_rate: SR, channels, duration: Time::from_scale(frames, SR as i64), ..Default::default() }],
            ..Default::default()
        };
        self.p.add_media(MediaItem { id, name: format!("m{id}"), path: format!("/mem/{id}.wav"), info, ..Default::default() });
        self.assets.0.insert(id, Arc::new(MemAsset::new(SR, channels, data)));
        id
    }
    pub fn mono(&mut self, data: Vec<f32>) -> Id {
        self.media(1, data)
    }
    pub fn seq_mut(&mut self) -> &mut Sequence {
        let id = self.seq;
        self.p.seq_mut(id).unwrap()
    }
    pub fn track_mut(&mut self, i: usize) -> &mut Track {
        Arc::make_mut(&mut self.seq_mut().audio[i])
    }
    /// Adds a clip (seconds) and returns its id.
    pub fn clip(&mut self, track: usize, media: Id, start: f64, dur: f64, src: f64) -> Id {
        let id = self.p.new_id();
        let c = Clip {
            id,
            media,
            start: Time::from_secs(start),
            dur: Time::from_secs(dur),
            src_in: Time::from_secs(src),
            ..Default::default()
        };
        let t = self.track_mut(track);
        t.clips.push(Arc::new(c));
        t.clips.sort_by_key(|c| c.start);
        id
    }
    pub fn edit(&mut self, clip: Id, f: impl FnOnce(&mut Clip)) {
        let s = self.seq;
        f(self.p.clip_mut(s, clip).unwrap())
    }
    pub fn strip(&mut self, track: usize, set: &[(&str, f32)]) {
        let s = schemas::track_audio();
        for (k, v) in set {
            if *k == "duck_source" {
                let of = self.seq_mut().audio[*v as usize].id;
                pn_model::duck::set_source(&mut self.track_mut(track).audio, Some(of));
                continue;
            }
            // 0 = its own sound, n = the n-th track; 900: one that is not there
            if matches!(*k, "gate_key" | "comp_key") {
                let of = (*v > 0.0).then(|| self.seq_mut().audio.get(*v as usize - 1).map_or(*v as Id, |t| t.id));
                pn_model::duck::set_named(&mut self.track_mut(track).audio, k, of);
                continue;
            }
            self.track_mut(track).audio.set_f(s, k, *v).unwrap();
        }
    }
    pub fn master(&mut self, set: &[(&str, f32)]) {
        let s = schemas::track_audio();
        for (k, v) in set {
            self.seq_mut().master.set_f(s, k, *v).unwrap();
        }
    }
    pub fn clip_audio(&mut self, clip: Id, set: &[(&str, f32)]) {
        let s = schemas::clip_audio();
        self.edit(clip, |c| {
            for (k, v) in set {
                c.audio.set_f(s, k, *v).unwrap();
            }
        });
    }
    pub fn snap(&self) -> (Arc<Project>, Arc<Sequence>) {
        let p = Arc::new(self.p.clone());
        let s = p.seq(self.seq).unwrap().clone();
        (p, s)
    }
    pub fn opts() -> RenderOpts {
        RenderOpts { offline: true, ..Default::default() }
    }
    /// Fresh mixer, one call.
    pub fn render(&self, start: i64, frames: usize) -> Vec<f32> {
        self.render_opts(start, frames, &Self::opts())
    }
    pub fn render_opts(&self, start: i64, frames: usize, o: &RenderOpts) -> Vec<f32> {
        let (p, s) = self.snap();
        let mut m = Mixer::new(SR);
        let mut out = vec![0.0; frames * 2];
        m.render(&p, &s, start, &mut out, &self.assets, o);
        out
    }
    /// Fresh mixer, calls of the given sizes (cycled).
    pub fn render_blocks(&self, start: i64, frames: usize, sizes: &[usize]) -> Vec<f32> {
        let (p, s) = self.snap();
        let mut m = Mixer::new(SR);
        let mut out = vec![0.0; frames * 2];
        let (mut at, mut k) = (0, 0);
        while at < frames {
            let n = sizes[k % sizes.len()].min(frames - at);
            m.render(&p, &s, start + at as i64, &mut out[at * 2..(at + n) * 2], &self.assets, &Self::opts());
            at += n;
            k += 1;
        }
        out
    }
}

// ------------------------------------------------------------------ signals
pub fn sine(f: f64, amp: f64, frames: usize) -> Vec<f32> {
    (0..frames).map(|i| ((2.0 * PI * f * i as f64 / SR as f64).sin() * amp) as f32).collect()
}
pub fn noise(seed: u64, amp: f32, frames: usize) -> Vec<f32> {
    let mut r = Rng(seed);
    (0..frames).map(|_| r.gauss() * amp).collect()
}
pub fn stereo_noise(seed: u64, amp: f32, frames: usize) -> Vec<f32> {
    noise(seed, amp, frames * 2)
}
/// Something like music: chords with beats and noise, stereo interleaved.
pub fn music(seed: u64, frames: usize) -> Vec<f32> {
    let mut r = Rng(seed);
    let notes: Vec<f64> = [110.0, 138.59, 164.81, 220.0, 329.63].iter().map(|f| f * (1.0 + 0.5 * (r.unit() * 4.0).floor())).collect();
    let mut out = vec![0.0; frames * 2];
    for i in 0..frames {
        let t = i as f64 / SR as f64;
        let beat = t % 0.5;
        let mut v = 0.0;
        for (k, f) in notes.iter().enumerate() {
            v += (2.0 * PI * f * t + k as f64).sin() * 0.06 * (1.0 + 0.3 * (2.0 * PI * 0.7 * t + k as f64).sin());
        }
        let kick = (2.0 * PI * (50.0 + 90.0 * (-beat * 30.0).exp()) * beat).sin() * (-beat * 12.0).exp() * 0.5;
        let hat = if t % 0.25 < 0.03 { r.gauss() as f64 * 0.12 * (1.0 - (t % 0.25) / 0.03) } else { 0.0 };
        out[2 * i] = (v + kick + hat) as f32;
        out[2 * i + 1] = (v * 0.8 + kick - hat * 0.5 + (2.0 * PI * 523.25 * t).sin() * 0.03) as f32;
    }
    out
}
// ------------------------------------------------------------------ measurements
pub fn left(x: &[f32]) -> Vec<f32> {
    x.iter().step_by(2).copied().collect()
}
pub fn right(x: &[f32]) -> Vec<f32> {
    x.iter().skip(1).step_by(2).copied().collect()
}
pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}
pub fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
pub fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}
pub fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0, |m, (a, b)| m.max((a - b).abs()))
}
/// RMS of the difference relative to the RMS of `a`, in dB.
pub fn null_db(a: &[f32], b: &[f32]) -> f64 {
    let d: Vec<f32> = a.iter().zip(b).map(|(a, b)| a - b).collect();
    db(rms(&d)) - db(rms(a))
}
/// Largest |second difference|: a smooth low-frequency signal has tiny values, a click does not.
pub fn roughness(x: &[f32]) -> f32 {
    x.windows(3).fold(0.0, |m, w| m.max((w[0] - 2.0 * w[1] + w[2]).abs()))
}
/// Roughness with its position (in samples and 512-frame blocks), for diagnostics.
pub fn roughest(x: &[f32]) -> (f32, usize, usize) {
    let (i, v) = x.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    (v, i, i / 512)
}
/// Amplitude and frequency of the strongest component by parabolic FFT interpolation.
pub fn dominant(x: &[f32]) -> (f64, f64) {
    let n = x.len().next_power_of_two() / if x.len().is_power_of_two() { 1 } else { 2 };
    let w: Vec<f32> = (0..n).map(|i| (x[i] as f64 * pn_audio::dsp::math::hann(i, n)) as f32).collect();
    let mut f = pn_audio::dsp::fft::RealFft::<f32>::new(n);
    let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
    f.forward(&w, &mut re, &mut im);
    let m: Vec<f64> = re.iter().zip(&im).map(|(a, b)| ((*a as f64).powi(2) + (*b as f64).powi(2)).sqrt()).collect();
    let k = (1..n / 2).max_by(|a, b| m[*a].total_cmp(&m[*b])).unwrap();
    let (a, b, c) = (m[k - 1].ln(), m[k].ln(), m[k + 1].ln());
    let d = 0.5 * (a - c) / (a - 2.0 * b + c);
    ((k as f64 + d) * SR as f64 / n as f64, (b - 0.25 * (a - c) * d).exp() * 4.0 / n as f64)
}

/// Words spoken by a synthesiser of the system into a file (48 kHz mono), never to a loudspeaker; the voice is the usual one where it is not there. None: no synthesiser.
pub fn say(voice: &str, words: &str) -> Option<Vec<f32>> {
    // (two tests may let the same voice speak at once)
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let f = std::env::temp_dir().join(format!("pn-say-{voice}-{}-{n}.wav", std::process::id()));
    let run = |more: &[&str]| std::process::Command::new("/usr/bin/say").args(more).args(["--data-format=LEF32@48000", "-o"]).arg(&f).arg(words).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    let ok = run(&["-v", voice]) || run(&[]);
    let b = std::fs::read(&f).ok().filter(|_| ok);
    let _ = std::fs::remove_file(&f);
    let b = b?;
    let d = b.windows(4).position(|w| w == b"data")? + 8;
    Some(b[d..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect())
}
