//! Silence, speech and class detection on synthetic material, measurement of sequences and assets.
mod common;
use common::*;
use pn_audio::analysis::activity::{NOT_SILENCE, SilenceOpts, SoundClass, SpeechOpts, classify, silence, silence_map, speech};
use pn_audio::analysis::measure::{Target, measure_asset, measure_sequence, normalize};
use pn_audio::analysis::{Span, invert, read_mono};
use pn_audio::dsp::math::Rng;
use std::f64::consts::PI;

/// A talking voice model: syllables with gliding pitch through moving formants, consonant noise. Active inside `on` (seconds).
fn voice(frames: usize, on: &[(f64, f64)], noise_floor: f32) -> Vec<f32> {
    let (mut ph, mut z) = (0.0f64, [[0.0f64; 2]; 4]);
    let mut r = Rng(4);
    let mut pitch = 1.0f64;
    (0..frames)
        .map(|i| {
            let t = i as f64 / 48000.0;
            let talk = on.iter().find(|s| t >= s.0 && t < s.1);
            let u = talk.map_or(0.0, |s| t - s.0);
            let syl = (u * 4.2).fract();
            if i % 2400 == 0 {
                pitch = 0.85 + 0.3 * r.unit();
            }
            let f = 118.0 * pitch * (1.0 + 0.1 * (2.0 * PI * 0.7 * t).sin());
            ph += f / 48000.0;
            let pulse = if ph >= 1.0 {
                ph -= 1.0;
                1.0
            } else {
                0.0
            };
            let env = talk.map_or(0.0, |s| ((t - s.0).min(s.1 - t) * 60.0).clamp(0.0, 1.0));
            let ex = if syl > 0.18 && syl < 0.88 { pulse * env * (PI * (syl - 0.18) / 0.7).sin().powf(0.5) } else { 0.0 };
            let v = (u * 4.2).floor();
            let mv = |a: f64, b: f64| a + b * (v * 2.399).sin();
            let mut o = 0.0;
            for (k, (fc, bw)) in
                [(mv(520.0, 180.0), 80.0), (mv(1400.0, 400.0), 110.0), (mv(2500.0, 250.0), 150.0), (3500.0, 200.0)].iter().enumerate()
            {
                let rr = (-PI * bw / 48000.0f64).exp();
                let y = ex + 2.0 * rr * (2.0 * PI * fc / 48000.0).cos() * z[k][0] - rr * rr * z[k][1];
                z[k][1] = z[k][0];
                z[k][0] = y;
                o += y * [1.0, 0.6, 0.35, 0.2][k];
            }
            let hiss = if syl < 0.12 { r.gauss() as f64 * 0.04 * env } else { 0.0 };
            (o * 0.2 + hiss) as f32 + r.gauss() * noise_floor
        })
        .collect()
}
const TALK: [(f64, f64); 4] = [(0.8, 3.1), (4.0, 7.5), (8.4, 9.2), (11.0, 14.6)];

#[test]
fn silence_ranges_are_exact_to_the_millisecond() {
    let x = voice(48000 * 16, &TALK, 0.0004);
    let o = SilenceOpts { pad: 0.0, ..Default::default() };
    let s = invert(&silence(&x, SR, &o), x.len() as i64);
    assert_eq!(s.len(), TALK.len(), "{s:?}");
    for (a, t) in s.iter().zip(TALK) {
        let (d0, d1) = (a.start as f64 / 48000.0 - t.0, a.end as f64 / 48000.0 - t.1);
        // the model's first and last syllables start and end quietly
        assert!(d0.abs() < 0.06 && d1.abs() < 0.2, "{a:?} vs {t:?}");
    }
    // steps in level are found within 10 ms
    let mut y = vec![0.0f32; 48000 * 6];
    let mut r = Rng(1);
    for (i, v) in y.iter_mut().enumerate() {
        let t = i as f64 / 48000.0;
        *v = r.gauss() * if (1.0..2.5).contains(&t) || (4.0..5.0).contains(&t) { 0.1 } else { 0.0005 };
    }
    let s = silence(&y, SR, &SilenceOpts { pad: 0.0, ..Default::default() });
    let want = [Span { start: 0, end: 48000 }, Span { start: 120000, end: 192000 }, Span { start: 240000, end: 288000 }];
    assert_eq!(s.len(), 3);
    for (a, b) in s.iter().zip(want) {
        assert!((a.start - b.start).abs() <= 480 && (a.end - b.end).abs() <= 480, "{a:?} {b:?}");
    }
    // padding keeps 80 ms around every sound; clicks do not break a silence
    let s = silence(&y, SR, &SilenceOpts::default());
    assert!((s[1].start - 120000 - 3840).abs() <= 480);
    y[150000] = 0.5;
    assert_eq!(silence(&y, SR, &SilenceOpts::default()).len(), 3);
}

/// mcp-audio-probe: forty silences that were put into tones and noise, of no sound and of a faint one, are found to the sample, with the gate that found them;
/// a constant noise of -39 dBFS is no silence; and cutting does not take a recording of one level for silence either.
#[test]
fn forty_silences_are_found_to_the_sample() {
    let mut r = Rng(77);
    let mut unit = |a: f64, b: f64| a + (b - a) * r.unit();
    let mut x: Vec<f32> = vec![];
    let mut want: Vec<Span> = vec![];
    for k in 0..41 {
        // sound: a tone that begins and ends at its full height, or noise of one size
        let n = (unit(0.3, 1.4) * 48000.0) as usize;
        let level = unit(0.03, 0.5) as f32;
        let f = unit(80.0, 4000.0) as f32;
        for i in 0..n {
            let t = (i.min(n - 1 - i)) as f32;
            x.push(if k % 3 == 2 { if unit(0.0, 1.0) < 0.5 { level } else { -level } } else { level * (std::f32::consts::TAU * f * t / 48000.0).cos() });
        }
        if k < 40 {
            let n = (unit(0.36, 2.0) * 48000.0) as usize;
            want.push(Span { start: x.len() as i64, end: (x.len() + n) as i64 });
            for _ in 0..n {
                x.push(if k % 2 == 0 { 0.0 } else { 0.0003 * unit(-1.0, 1.0) as f32 });
            }
        }
    }
    let (got, gate) = silence_map(&x, SR, None, 0.35);
    assert_eq!(got, want, "{gate:?}");
    assert!(gate.found && (-65.0..=NOT_SILENCE).contains(&gate.threshold));
    // the same with a gate that is given, and only those that are long enough
    let (got, gate) = silence_map(&x, SR, Some(-58.0), 1.0);
    assert_eq!((got, gate.threshold, gate.found), (want.iter().copied().filter(|s| s.len() >= 48000).collect::<Vec<_>>(), -58.0, false));
    // a click of 20 ms does not end a silence, and its ends stay where they are
    let k = want.iter().position(|s| s.len() > 60000).unwrap();
    let mut y = x.clone();
    for v in &mut y[want[k].start as usize + 30000..want[k].start as usize + 30960] {
        *v = 0.4;
    }
    assert_eq!(silence_map(&y, SR, None, 0.35).0, want);
    // (a pad is of the cutting: 80 ms at both ends)
    let cut = silence(&x, SR, &SilenceOpts::default());
    assert!(cut.iter().zip(&want).all(|(c, w)| (c.start - w.start - 3840).abs() <= 480 && (w.end - c.end - 3840).abs() <= 480));
    // noise all through: none at -39 dBFS RMS, all of it at -70
    for (level, silent) in [(-39.0f32, false), (-48.0, false), (-70.0, true)] {
        let a = 10f32.powf(level / 20.0);
        let y: Vec<f32> = { let mut r = Rng(3); (0..48000 * 6).map(|_| r.gauss() * a).collect() };
        let (got, gate) = silence_map(&y, SR, None, 0.35);
        assert_eq!(got.len(), silent as usize, "{level}: {got:?} {gate:?}");
        assert!((gate.floor - level).abs() < 1.5 && (gate.loud - level).abs() < 1.5, "{gate:?}");
        assert_eq!(silence(&y, SR, &SilenceOpts::default()).len(), silent as usize, "{level}: what is cut");
    }
    // cutting finds pauses in loud noise, which the map does not call silence
    let mut y: Vec<f32> = { let mut r = Rng(3); (0..48000 * 6).map(|_| r.gauss() * 0.01).collect() };
    for i in (48000..96000).chain(144000..240000) {
        y[i] += 0.3 * (i as f32 * 0.05).sin();
    }
    assert_eq!((silence(&y, SR, &SilenceOpts { pad: 0.0, ..Default::default() }).len(), silence_map(&y, SR, None, 0.35).0.len()), (3, 0));
}
#[test]
fn speech_is_found_in_noise_and_not_in_music() {
    for nf in [0.0003f32, 0.004] {
        let x = voice(48000 * 16, &TALK, nf);
        let s = speech(&x, SR, &SpeechOpts::default());
        let hit: f64 = TALK
            .iter()
            .map(|t| {
                s.iter().map(|a| ((a.span.end as f64 / 48000.0).min(t.1) - (a.span.start as f64 / 48000.0).max(t.0)).max(0.0)).sum::<f64>()
            })
            .sum();
        let total: f64 = TALK.iter().map(|t| t.1 - t.0).sum();
        let said: f64 = s.iter().map(|a| a.span.len() as f64 / 48000.0).sum();
        assert!(hit / total > 0.9, "noise {nf}: recall {:.2}", hit / total);
        assert!(hit / said > 0.85, "noise {nf}: precision {:.2}", hit / said);
    }
    let m = left(&music(5, 48000 * 12));
    let said: i64 = speech(&m, SR, &SpeechOpts::default()).iter().map(|s| s.span.len()).sum();
    assert!((said as f64) < 0.15 * m.len() as f64, "music taken for speech: {:.2}", said as f64 / m.len() as f64);
    assert!(speech(&noise(1, 0.05, 48000 * 6), SR, &SpeechOpts::default()).is_empty());
    assert!(speech(&[], SR, &SpeechOpts::default()).is_empty());
}

#[test]
fn classes_of_a_mixed_programme() {
    let mut x = vec![];
    x.extend(voice(48000 * 8, &[(0.2, 2.6), (3.0, 5.4), (5.8, 7.9)], 0.0005));
    x.extend(vec![0.0; 48000 * 3]);
    x.extend(left(&music(5, 48000 * 8)));
    x.extend(noise(7, 0.04, 48000 * 6));
    let c = classify(&x, SR);
    let share = |class: SoundClass, a: f64, b: f64| {
        c.iter()
            .filter(|s| s.class == class)
            .map(|s| ((s.span.end as f64 / 48000.0).min(b) - (s.span.start as f64 / 48000.0).max(a)).max(0.0))
            .sum::<f64>()
            / (b - a)
    };
    assert!(share(SoundClass::Speech, 0.5, 7.5) > 0.8, "{c:?}");
    assert!(share(SoundClass::Silence, 8.5, 10.5) > 0.9, "{c:?}");
    assert!(share(SoundClass::Music, 11.5, 18.5) > 0.8, "{c:?}");
    assert!(share(SoundClass::Noise, 19.5, 24.5) > 0.9, "{c:?}");
}

#[test]
fn sequences_and_assets_measure_alike() {
    let mut r = Rig::new(1);
    let x = music(2, 48000 * 6);
    let m = r.media(2, x.clone());
    r.clip(0, m, 0.0, 6.0, 0.0);
    let (p, s) = r.snap();
    let a = measure_sequence(&p, &s, SR, (0, 48000 * 6), &r.assets, &mut |_| true).unwrap();
    let b = measure_asset(&*r.assets.0[&m], "", 0, 48000 * 6).unwrap();
    assert!((a.loudness.integrated - b.loudness.integrated).abs() < 0.01 && (a.true_peak - b.true_peak).abs() < 0.01 && a.peak == b.peak);
    // gain from the analysis brings the mix to its target
    let n = normalize(&a, Target::Lufs { lufs: -23.0, max_true_peak: -1.0 }).unwrap();
    r.master(&[("volume", n.gain.clamp(-100.0, 12.0))]);
    let (p, s) = r.snap();
    let c = measure_sequence(&p, &s, SR, (0, 48000 * 6), &r.assets, &mut |_| true).unwrap();
    assert!((c.loudness.integrated + 23.0).abs() < 0.1, "{}", c.loudness.integrated);
    assert_eq!(read_mono(&*r.assets.0[&m], 10, 100).unwrap().len(), 100);
}
