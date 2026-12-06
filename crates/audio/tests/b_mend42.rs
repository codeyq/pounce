//! What judge 36 found of afx-restore : bursts of air under every voice, and a breath before anybody has spoken, without touching what is said. Voices are spoken into files.
mod common;
use common::*;
use pn_audio::dsp::fft::RealFft;
use pn_audio::dsp::math::{Rng, hann};
use pn_model::*;
use std::f64::consts::PI;

fn run(x: &[f32], kind: &str, set: &[(&str, f32)]) -> Vec<f32> {
    let mut r = Rig::new(1);
    let m = r.media(1, x.to_vec());
    r.clip(0, m, 0.0, x.len() as f64 / SR as f64, 0.0);
    let mut e = Effect::new(500, kind);
    let s = schemas::audio_fx(kind).unwrap();
    set.iter().for_each(|(k, v)| e.params.set_f(s, k, *v).unwrap());
    r.track_mut(0).afx.push(e);
    r.render(0, x.len()).iter().step_by(2).copied().collect()
}
const VOICES: [(&str, &str); 12] = [
    ("Fred", "Put the paper back beside the printer, please. Peter brought a box of apples to the party, and nobody picked the best ones."),
    ("Flo (English (UK))", "Bring both boats to the bay before the bell. People were buying bread, butter and pears at the bakery by the bridge."),
    ("Grandpa (English (US))", "Once upon a time there was a big brown bear. It liked to sit by the pond, and to look at the pale blue sky above the pines."),
    ("Daniel", "Please pack the boxes before breakfast. Both buses were parked behind the post office, and the driver paid for our tickets."),
    ("Samantha", "Pass me the blue pencil. Barbara painted a picture of the bay, with people on the pier and boats by the beach."),
    ("Karen", "Better bring a pullover. By the time the party begins, the porch is cold and the balcony is empty."),
    ("Moira", "Paul and Bridget bought a puppy. Before bed it barks at the postman, at passing bikes, and at pigeons."),
    ("Rishi", "Buy a packet of biscuits, please. The bakery behind the bank opens before eight, but the bread is gone by ten."),
    ("Ralph", "Big doors were built for big boats. Behind them people put barrels, poles and broken planks."),
    ("Junior", "Poor Bobby bumped his bike into a pole. Patty brought a bandage, and both of them played ball again."),
    ("Kathy", "Paint the back of the bench before you paint its base. Purple is prettier than brown, but brown is practical."),
    ("Reed (English (UK))", "Pick a point on the map and begin there. Perhaps the path by the brook is better than the paved one."),
];
/// (one at a time: the file that it is spoken into is called by the voice)
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// A voice that speaks (peaks of 0.5) in a room that is heard 60 dB below that, and where it speaks.
fn voice(i: usize) -> Option<(Vec<(usize, usize)>, Vec<f32>)> {
    let mut x = {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        say(VOICES[i].0, VOICES[i].1)?
    };
    x.resize(x.len() / 1024 * 1024 + 48_000, 0.0);
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let mut r = Rng(91 + i as u64);
    let mut low = 0.0f32;
    x.iter_mut().for_each(|v| {
        low += 0.2 * (r.bipolar() - low);
        *v = *v * 0.5 / peak + low * 0.001
    });
    // words: louder than -40 dB of the top, with no stop longer than a tenth of a second
    let mut on: Vec<(usize, usize)> = vec![];
    for (k, h) in x.chunks(480).enumerate() {
        if h.iter().any(|v| v.abs() > 0.006) {
            match on.last_mut() {
                Some(l) if k * 480 - l.1 < 4800 => l.1 = k * 480 + 480,
                _ => on.push((k * 480, k * 480 + 480)),
            }
        }
    }
    Some((on, x))
}
fn over(x: &[f32], clean: &[f32], at: &[(usize, usize)]) -> f64 {
    at.iter().flat_map(|s| s.0..s.1.min(x.len())).map(|i| ((x[i] - clean[i]) as f64).powi(2)).sum::<f64>().sqrt()
}
/// Distance of two sounds in dB over bands, where the first is within 40 dB of its loudest (as restore.rs measures it).
fn distance(a: &[f32], b: &[f32], spans: &[(usize, usize)]) -> f64 {
    let n = 2048;
    let mut f = RealFft::<f32>::new(n);
    let mut bands = |x: &[f32]| -> Vec<f64> {
        let w: Vec<f32> = x.iter().enumerate().map(|(i, v)| v * hann(i, n) as f32).collect();
        let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
        f.forward(&w, &mut re, &mut im);
        (0..36)
            .map(|k| {
                let at = |h: f64| (h * n as f64 / SR as f64) as usize;
                let (lo, hi) = (at(150.0 * 2f64.powf(k as f64 / 6.0)), at(150.0 * 2f64.powf((k + 1) as f64 / 6.0)));
                (lo..hi.max(lo + 1)).map(|i| (re[i] as f64).powi(2) + (im[i] as f64).powi(2)).sum::<f64>()
            })
            .collect()
    };
    let mut rows = vec![];
    for (s, t) in spans {
        let mut at = *s;
        while at + n <= (*t).min(a.len()) {
            rows.push((bands(&a[at..at + n]), bands(&b[at..at + n])));
            at += n / 2
        }
    }
    let top = rows.iter().flat_map(|r| &r.0).fold(0.0f64, |m, v| m.max(*v));
    let v: Vec<f64> = rows.iter().flat_map(|(x, y)| x.iter().zip(y).filter(|v| *v.0 > 1e-4 * top).map(|(p, q)| (10.0 * (q.max(1e-12) / p).log10()).abs()).collect::<Vec<_>>()).collect();
    v.iter().sum::<f64>() / v.len().max(1) as f64
}
/// Bursts of air under the beginnings of words: four fifths and more of them go, of every voice, also of one right at the beginning; the words stay.
#[test]
fn bursts_go_from_under_every_voice() {
    let mut bad = vec![];
    for i in 0..VOICES.len() {
        let Some((words, clean)) = voice(i) else { return pn_base::skips::missing("the voices of macOS") };
        let (mut dirty, mut r, mut spots) = (clean.clone(), Rng(44 + i as u64), vec![]);
        for w in words.iter().filter(|w| w.0 > 2000) {
            let hz = 28.0 + 45.0 * r.unit() as f64;
            for j in 0..4800 {
                let t = j as f64 / SR as f64;
                dirty[w.0 - 600 + j] += (0.5 * (t / 0.008).min(1.0) * (-t / 0.03).exp() * (2.0 * PI * hz * t).sin()) as f32
            }
            spots.push((w.0 - 600, w.0 + 4200));
        }
        let set = [("amount", 48.0), ("sensitivity", 70.0)];
        let y = run(&dirty, "de_plosive", &set);
        let left = over(&y, &clean, &spots) / over(&dirty, &clean, &spots);
        let d = distance(&clean, &y, &words);
        // one right at the beginning of the recording, where nothing is known of the voice (of a deep one, whose fundamental is as low, more is left)
        let mut start = clean[words[0].0.max(700) - 600..].to_vec();
        let cut = start.clone();
        for j in 0..4800 {
            let t = j as f64 / SR as f64;
            start[j] += (0.5 * (t / 0.008).min(1.0) * (-t / 0.03).exp() * (2.0 * PI * 45.0 * t).sin()) as f32
        }
        let at_once = over(&run(&start, "de_plosive", &set), &cut, &[(0, 4800)]) / over(&start, &cut, &[(0, 4800)]);
        // speech without any is left as it is
        let z = run(&clean, "de_plosive", &set);
        let m = clean.len() - 24_000;
        let touched = over(&z, &clean, &[(0, m)]) / over(&vec![0.0; m], &clean, &[(0, m)]);
        let told = format!("{}: {:.1} % left of {} bursts, {:.0} % of one at the beginning; words {d:.2} dB from clean; clean speech {:.1} % another", VOICES[i].0, 100.0 * left, spots.len(), 100.0 * at_once, 100.0 * touched);
        println!("{told}");
        if left > 0.2 || at_once > 0.4 || d > 0.5 || touched > 0.01 {
            bad.push(told)
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A hum that comes on under somebody who speaks is no burst: after a moment it is left alone, for as long as it goes on.
#[test]
fn what_goes_on_is_no_burst() {
    let Some((_, clean)) = voice(4) else { return pn_base::skips::missing("the voices of macOS") };
    let on = 96_000;
    let dirty: Vec<f32> = clean.iter().enumerate().map(|(i, v)| v + if i >= on { 0.2 * (2.0 * PI * 50.0 * i as f64 / SR as f64).sin() as f32 } else { 0.0 }).collect();
    let y = run(&dirty, "de_plosive", &[("amount", 48.0), ("sensitivity", 70.0)]);
    let m = clean.len() - 24_000;
    let d = over(&y, &dirty, &[(on + 24_000, m)]) / over(&vec![0.0; m], &dirty, &[(on + 24_000, m)]);
    println!("half a second after it came on {:.1} % of the sound is another", 100.0 * d);
    assert!(d < 0.02, "{d}");
}
/// Before anybody has spoken air is a breath; the beginning of a first word is none, and neither is somebody who whispers.
#[test]
fn air_before_the_first_word() {
    let set = [("amount", 40.0)];
    let mut bad = vec![];
    let say = |voice: &str, words: &str| {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        say(voice, words)
    };
    for (name, words) in [("Samantha", "She sells sea shells by the sea shore."), ("Daniel", "Surely she should sit down first."), ("Karen", "Fish is sold from six to seven."), ("Fred", "Sure, the shop has shoes for her."), ("Moira", "Shall we see the fields first?")] {
        let Some(x) = say(name, words) else { return pn_base::skips::missing("the voices of macOS") };
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        for gain in [0.5 / peak, 0.25 / peak, 0.12 / peak] {
            let mut x: Vec<f32> = vec![0.0; 4800].into_iter().chain(x.iter().map(|v| v * gain)).collect();
            x.resize(x.len() / 1024 * 1024 + 24_000, 0.0);
            // the first third of a second of it, and what a later word of the same kind loses
            let from = x.iter().position(|v| v.abs() > 0.002 * gain * peak).unwrap();
            let y = run(&x, "de_breath", &set);
            let lost = over(&y, &x, &[(from, from + 14_400)]) / over(&vec![0.0; x.len()], &x, &[(from, from + 14_400)]);
            println!("{name}, peaks of {:.2}: {:.1} % of the first word is another", gain * peak, 100.0 * lost);
            if lost > 0.1 {
                bad.push(format!("{name}, peaks of {:.2}: {:.1} %", gain * peak, 100.0 * lost))
            }
        }
    }
    if let Some(x) = say("Whisper", "Nobody must hear us. Come closer, I have to tell you something before they are back.") {
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let mut x: Vec<f32> = x.iter().map(|v| v * 0.5 / peak).collect();
        x.resize(x.len() / 1024 * 1024 + 24_000, 0.0);
        let y = run(&x, "de_breath", &set);
        let m = x.len() - 24_000;
        let lost = over(&y, &x, &[(0, m)]) / over(&vec![0.0; m], &x, &[(0, m)]);
        println!("whispered: {:.1} % is another", 100.0 * lost);
        if lost > 0.1 {
            bad.push(format!("whispered: {:.1} %", 100.0 * lost))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Reverberation of a room whose reflections begin at once: the tail goes, and words, their ends too, are no further from clean ones than with it.
#[test]
fn words_in_a_room() {
    let mut bad = vec![];
    for (i, t60) in [(0, 0.5f64), (1, 0.8), (2, 0.6), (3, 0.7), (4, 1.2)] {
        let Some((words, clean)) = voice(i) else { return pn_base::skips::missing("the voices of macOS") };
        let mut r = Rng(3 + i as u64);
        let n = (t60 * SR as f64 * 1.2) as usize;
        let h: Vec<f32> = (0..n).map(|k| if k < 240 { 0.0 } else { r.gauss() * (-6.91 * k as f64 / (t60 * SR as f64)).exp() as f32 }).collect();
        let e = h.iter().map(|v| v * v).sum::<f32>().sqrt();
        let size = (clean.len() + n).next_power_of_two();
        let mut f = RealFft::<f32>::new(size);
        let mut spec = |v: &[f32]| {
            let mut p = v.to_vec();
            p.resize(size, 0.0);
            let (mut re, mut im) = (vec![0.0; size / 2 + 1], vec![0.0; size / 2 + 1]);
            f.forward(&p, &mut re, &mut im);
            (re, im)
        };
        let (a, b) = (spec(&clean), spec(&h.iter().map(|v| v * 0.45 / e).collect::<Vec<_>>()));
        let re: Vec<f32> = (0..=size / 2).map(|k| a.0[k] * b.0[k] - a.1[k] * b.1[k]).collect();
        let im: Vec<f32> = (0..=size / 2).map(|k| a.0[k] * b.1[k] + a.1[k] * b.0[k]).collect();
        let mut tail = vec![0.0; size];
        f.inverse(&re, &im, &mut tail);
        let wet: Vec<f32> = clean.iter().zip(&tail).map(|(a, b)| a + b).collect();
        let y = run(&wet, "de_reverb", &[("amount", 80.0), ("decay", t60 as f32), ("depth", 30.0)]);
        let gaps: Vec<(usize, usize)> = words.windows(2).map(|w| (w[0].1 + 2880, w[1].0.saturating_sub(1200))).chain([(words.last().unwrap().1 + 2880, clean.len() - 8192)]).filter(|g| g.1 > g.0 + 1200).collect();
        let left = over(&y, &clean, &gaps) / over(&wet, &clean, &gaps);
        let (before, after) = (distance(&clean, &wet, &words), distance(&clean, &y, &words));
        let ends: Vec<(usize, usize)> = words.iter().map(|w| (w.1.saturating_sub(9600).max(w.0), w.1)).collect();
        let (eb, ea) = (distance(&clean, &wet, &ends), distance(&clean, &y, &ends));
        println!("{}, {t60} s: {:.1} % of the tail left; words {before:.2} dB before, {after:.2} dB after; their ends {eb:.2}, {ea:.2}", VOICES[i].0, 100.0 * left);
        if left > 0.2 || after > before + 0.1 || ea > eb + 0.1 {
            bad.push(format!("{}: {:.1} %, words {before:.2} dB and then {after:.2} dB, their ends {eb:.2} and {ea:.2}", VOICES[i].0, 100.0 * left))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
