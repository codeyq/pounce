//! The key of music: chords of a key, a melody over them, in major and in minor, found by what they hold; a noise has none.
use pn_audio::analysis::key::{NAMES, key};

const SR: u32 = 48000;
fn hz(midi: i32) -> f64 {
    440.0 * 2f64.powf((midi - 69) as f64 / 12.0)
}
/// Chords of a second each (MIDI notes), as tones with a few overtones, and a melody above them.
fn play(chords: &[&[i32]], melody: &[i32]) -> Vec<f32> {
    let n = SR as usize;
    let mut x = vec![0.0f32; n * chords.len()];
    for (k, c) in chords.iter().enumerate() {
        for (i, v) in x[k * n..(k + 1) * n].iter_mut().enumerate() {
            let t = i as f64 / SR as f64;
            let fade = (t * 20.0).min(1.0) * ((1.0 - t) * 20.0).min(1.0);
            let mut s = 0.0;
            for m in c.iter() {
                for h in 1..=4 {
                    s += (std::f64::consts::TAU * hz(*m) * h as f64 * t).sin() / h as f64;
                }
            }
            if let Some(m) = melody.get(k) {
                s += 0.8 * (std::f64::consts::TAU * hz(*m) * t).sin();
            }
            *v = (0.08 * fade * s) as f32;
        }
    }
    x
}
#[test]
fn keys_of_chords_and_melodies() {
    // G major: G, C, D, G (with the F sharp of D)
    let g = play(&[&[55, 59, 62], &[48, 52, 55], &[50, 54, 57], &[55, 59, 62], &[52, 55, 59], &[48, 52, 55], &[50, 54, 57], &[55, 59, 62]], &[71, 72, 74, 79, 71, 76, 78, 79]);
    // A minor: Am, Dm, E (with G sharp), Am
    let a = play(&[&[57, 60, 64], &[50, 53, 57], &[52, 56, 59], &[57, 60, 64], &[53, 57, 60], &[50, 53, 57], &[52, 56, 59], &[57, 60, 64]], &[69, 72, 71, 69, 72, 74, 68, 69]);
    // E flat major
    let e = play(&[&[51, 55, 58], &[56, 60, 63], &[58, 62, 65], &[51, 55, 58]], &[67, 68, 70, 75]);
    for (x, want) in [(&g, "G major"), (&a, "A minor"), (&e, "E♭ major")] {
        let k = key(x, SR).expect("a key");
        println!("{} ({:.2}), {want} wanted", k.name(), k.confidence);
        assert_eq!(k.name(), want);
        assert!(k.confidence > 0.0);
    }
    assert_eq!(NAMES.len(), 12);
}
#[test]
fn noise_and_silence_have_none() {
    assert!(key(&vec![0.0; SR as usize * 4], SR).is_none());
    let mut s = 12345u32;
    let noise: Vec<f32> = (0..SR as usize * 4)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s as f32 / u32::MAX as f32 - 0.5) * 0.3
        })
        .collect();
    let k = key(&noise, SR);
    assert!(k.is_none_or(|k| k.confidence < 0.2), "{k:?}");
}
