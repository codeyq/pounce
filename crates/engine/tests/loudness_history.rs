//! aud-loudness: the history that its graph draws. Momentary (400 ms) and short-term (3 s) every tenth of a second against ITU-R BS.1770-4 with the
//! filters of its tables, computed here; the true peak of every step; the time that each value belongs to.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::loudness::{self, History, STEP};
use pn_model::*;
use std::path::PathBuf;
use std::sync::Arc;

const SR: usize = 48000;
struct Biquad([f64; 5], [f64; 2]);
impl Biquad {
    fn tick(&mut self, x: f64) -> f64 {
        let [b0, b1, b2, a1, a2] = self.0;
        let y = b0 * x + self.1[0];
        self.1 = [b1 * x - a1 * y + self.1[1], b2 * x - a2 * y];
        y
    }
}
/// Mean square of both channels behind the K weighting, sample by sample.
fn weighted(x: &[f32]) -> Vec<f64> {
    let mut out = vec![0.0; x.len() / 2];
    for c in 0..2 {
        let mut shelf = Biquad([1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585], [0.0; 2]);
        let mut pass = Biquad([1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621], [0.0; 2]);
        for (o, f) in out.iter_mut().zip(x.chunks_exact(2)) {
            let y = pass.tick(shelf.tick(f[c] as f64));
            *o += y * y;
        }
    }
    out
}
fn loudness(w: &[f64], to: usize, n: usize) -> f64 {
    -0.691 + 10.0 * (w[to - n..to].iter().sum::<f64>() / n as f64).max(1e-30).log10()
}
/// A programme that changes: quiet, loud, silence, a tone whose peaks lie between the samples, a ramp. 14 s.
fn programme() -> Vec<f32> {
    let mut seed = 7u32;
    (0..SR * 14)
        .flat_map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            let t = i as f64 / SR as f64;
            let v = match t {
                t if t < 2.0 => noise * 0.02,
                t if t < 5.0 => noise * 0.3,
                t if t < 6.5 => 0.0,
                // a quarter of the sample rate, 45 degrees off: the peaks are 3 dB above every sample
                t if t < 8.0 => ((i as f64 * 0.25 + 0.125) * std::f64::consts::TAU).sin() as f32 * 0.9,
                t => (t * 997.0 * std::f64::consts::TAU).sin() as f32 * 0.05 * (t - 7.0) as f32,
            };
            [v, v * 0.8]
        })
        .collect()
}
fn measure(name: &str, range: (f64, f64)) -> (History, Vec<f32>, PathBuf) {
    let d = std::env::temp_dir().join(format!("pn-history-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let x = programme();
    let f = d.join("p.wav");
    pn_audio::offline::write_wav(&f, SR as u32, 2, 32, &x).unwrap();
    let mut p = Project::default();
    let len = Time::SECOND * 14;
    let m = p.new_id();
    let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: SR as u32, layout: "stereo".into(), duration: len, ..Default::default() }];
    p.add_media(MediaItem { id: m, name: "p".into(), path: f.to_string_lossy().into(), info: MediaInfo { duration: len, audio, ..Default::default() }, ..Default::default() });
    let c = Clip { id: p.new_id(), media: m, dur: len, ..Default::default() };
    let t = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { rate: FrameRate::new(25, 1), audio: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let p = e.doc.snapshot();
    let s = p.sequences.values().next().unwrap().clone();
    let r = loudness::measure(&e.sound.assets, &p, &s, (Time::from_secs(range.0), Time::from_secs(range.1)), &|_| {}, &|| false).unwrap();
    (r.history, x, d)
}
fn check(h: &History, x: &[f32], from: f64, to_secs: f64) {
    let a = (from * SR as f64) as usize;
    let w = weighted(&x[a * 2..]);
    let step = (STEP * SR as f64) as usize;
    let (mut seen, mut worst) = (0, (0.0f64, 0.0f64));
    for i in 0..h.len() {
        let to = (i + 1) * step;
        assert!((h.time(i) - (from + (i + 1) as f64 * 0.1)).abs() < 1e-9, "step {i} belongs to {}", h.time(i));
        // (from where its window is full; what is silent has no loudness)
        for (n, got, k) in [(4 * step, h.momentary[i], 0), (30 * step, h.short_term[i], 1)] {
            // (the last step may be a part of one)
            if to < n || to as f64 > (to_secs - from) * SR as f64 + 0.5 {
                continue;
            }
            let want = loudness(&w, to, n);
            if want > -70.0 {
                assert!((got as f64 - want).abs() < 0.05, "{:.1} s, {}: {got} and {want}", h.time(i), ["momentary", "short-term"][k]);
                seen += 1;
                let e = (got as f64 - want).abs();
                if k == 0 { worst.0 = worst.0.max(e) } else { worst.1 = worst.1.max(e) }
            } else {
                assert!(got <= -70.0, "{:.1} s: {got} of silence", h.time(i));
            }
        }
    }
    assert!(seen > h.len(), "{seen} values were compared, off by {worst:?} at most");
}
#[test]
fn the_history_is_that_of_the_standard() {
    let (h, x, d) = measure("all", (0.0, 14.0));
    assert_eq!((h.len(), h.short_term.len(), h.true_peak.len(), h.start), (140, 140, 140, 0.0));
    check(&h, &x, 0.0, 14.0);
    // true peaks: between the samples where the tone is, never below the samples, nothing in the silence
    for i in 0..140 {
        let part = &x[i * 9600..(i + 1) * 9600];
        let peak = part.iter().fold(0f32, |m, v| m.max(v.abs()));
        let db = |v: f32| 20.0 * v.max(1e-10).log10();
        assert!(peak == 0.0 || h.true_peak[i] >= db(peak) - 0.05, "{i}: {} and a sample of {}", h.true_peak[i], db(peak));
        if (52..64).contains(&i) {
            assert!(h.true_peak[i] < -90.0, "{i}: {}", h.true_peak[i]);
        }
        if (66..79).contains(&i) {
            assert!((h.true_peak[i] - db(0.9)).abs() < 0.3 && h.true_peak[i] > db(peak) + 2.5, "{i}: {} and {}", h.true_peak[i], db(peak));
        }
    }
    // places above a limit: the steps of that tone and no other
    let overs = h.overs(-1.5);
    assert!(overs.len() >= 13 && overs.iter().all(|t| (6.4..8.05).contains(t)), "{overs:?}");
    assert!(h.overs(0.0).is_empty());
    std::fs::remove_dir_all(d).unwrap();
}
/// A part of it begins where it begins: nothing before it counts, and the times are those of the timeline.
#[test]
fn a_part_has_a_history_of_its_own() {
    let (h, x, d) = measure("part", (4.0, 9.04));
    assert_eq!((h.len(), h.start), (51, 4.0));
    check(&h, &x, 4.0, 9.04);
    std::fs::remove_dir_all(d).unwrap();
}
