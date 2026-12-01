//! aud-ducking: music goes down by the amount that was set (within 1 dB) while somebody speaks, begins before it, comes back afterwards; and it does so
//! where the speech is now, whatever happens to its clips. Gains are measured on the sound that comes out, against the same music without a duck.
mod common;
use common::*;
use pn_audio::{DeviceChoice, Player, PlayerConfig};
use pn_base::Time;
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SECS: usize = 12;
/// A voice: 150 ms of sound, 200 ms of pause, over and over, at its level from the first sample on.
fn voice(secs: f64, amp: f32) -> Vec<f32> {
    (0..(secs * SR as f64) as usize)
        .map(|i| {
            let on = (i as f64 / SR as f64 / 0.35).fract() < 0.43;
            if on { (i as f32 * 0.041).sin() * amp + (i as f32 * 0.137).sin() * amp * 0.3 } else { 0.0 }
        })
        .collect()
}
/// A1: the voice; A2: a steady tone that is ducked. The voice is not in the sum (it is measured, not heard).
fn rig(at: &[(f64, f64)], set: &[(&str, f32)]) -> Rig {
    let mut r = Rig::new(2);
    let v = r.mono(voice(SECS as f64, 0.2));
    let m = r.mono(sine(300.0, 0.5, SR as usize * SECS));
    for (a, d) in at {
        r.clip(0, v, *a, *d, 0.0);
    }
    r.clip(1, m, 0.0, SECS as f64, 0.0);
    r.strip(1, &[("duck_on", 1.0), ("duck_source", 0.0)]);
    r.strip(1, set);
    r.track_mut(0).feed.sends_only = true;
    r
}
/// Gain of the music at a time, dB (20 ms around it).
fn gain(y: &[f32], t: f64) -> f64 {
    let i = (t * SR as f64) as usize;
    db(rms(&y[i - 480..i + 480]) / (0.5 / 2f64.sqrt()))
}
fn heard(r: &Rig) -> Vec<f32> {
    left(&r.render(0, SR as usize * SECS))
}
/// The amount is the amount, from 1 to 36 dB, for every speed of it, all through the speech and over its pauses.
#[test]
fn the_amount_is_the_amount() {
    for amount in [1.0f32, 3.0, 6.0, 9.0, 12.0, 18.0, 24.0, 36.0] {
        for (attack, release) in [(10.0f32, 100.0f32), (80.0, 600.0), (200.0, 2000.0)] {
            let y = heard(&rig(&[(3.0, 4.0)], &[("duck_amount", amount), ("duck_attack", attack), ("duck_release", release), ("duck_threshold", -40.0)]));
            let what = format!("{amount} dB, {attack} and {release} ms");
            // settled: three times the attack
            let mut t = 3.0 + attack as f64 * 0.003;
            while t < 6.9 {
                let g = gain(&y, t);
                assert!((g + amount as f64).abs() <= 1.0, "{what}: {g:.2} dB at {t:.2} s");
                t += 0.05;
            }
            // untouched before and after
            assert!(gain(&y, 2.0).abs() < 0.02 && gain(&y, 2.9).abs() < 0.05, "{what}: {:.2} before", gain(&y, 2.9));
            // (the last syllable ends a tenth of a second before the clip does)
            let back = 7.0 + 0.25 + release as f64 * 0.0018;
            assert!(gain(&y, back).abs() < 1.0, "{what}: {:.2} at {back} s", gain(&y, back));
        }
    }
}
/// It listens ahead: with a short attack the music is down when the first sample of the speech comes, with any attack it is on its way.
#[test]
fn it_begins_before_the_speech() {
    let at = |attack: f32, t: f64| gain(&heard(&rig(&[(3.0, 4.0)], &[("duck_amount", 12.0), ("duck_attack", attack), ("duck_threshold", -40.0)])), t);
    assert!((at(10.0, 3.0 + 0.011) + 12.0).abs() < 1.0, "{}", at(10.0, 3.011));
    for (attack, least) in [(10.0f32, 6.0), (40.0, 2.0), (80.0, 1.0), (300.0, 0.2)] {
        let g = at(attack, 3.0 - 0.0);
        assert!(g < -least, "{attack} ms: {g:.2} dB when it begins");
    }
    // not long before it
    assert!(at(10.0, 3.0 - 0.04).abs() < 0.05);
}
/// What is below the threshold does not count; what is above does, by the level it has on its track.
#[test]
fn the_threshold_is_that_of_the_sound_on_its_track() {
    // peaks of 0.26: −11.7 dBFS
    for (volume, down) in [(0.0, true), (-20.0, true), (-27.0, true), (-30.0, false), (-60.0, false)] {
        let mut r = rig(&[(3.0, 4.0)], &[("duck_amount", 12.0), ("duck_threshold", -40.0)]);
        r.strip(0, &[("volume", volume)]);
        let g = gain(&heard(&r), 6.0);
        assert_eq!(g < -11.0, down, "fader at {volume}: {g:.2} dB");
        assert!(down || g.abs() < 0.02, "{volume}: {g}");
    }
}
/// Where the gain is down: the stretches (tenths of a second) in which at least half of the amount is taken.
fn down(y: &[f32]) -> Vec<bool> {
    (1..SECS * 10).map(|k| gain(y, k as f64 * 0.1) < -6.0).collect()
}
fn expect(at: &[(f64, f64)]) -> Vec<(f64, bool)> {
    // what is far enough from every edge to be sure
    (1..SECS * 10)
        .map(|k| k as f64 * 0.1)
        .filter_map(|t| {
            let inside = at.iter().any(|(a, d)| t > a + 0.15 && t < a + d - 0.1);
            let outside = at.iter().all(|(a, d)| t < a - 0.1 || t > a + d + 0.7);
            (inside || outside).then_some((t, inside))
        })
        .collect()
}
#[track_caller]
fn follows(y: &[f32], at: &[(f64, f64)], what: &str) {
    let d = down(y);
    for (t, want) in expect(at) {
        assert_eq!(d[(t * 10.0).round() as usize - 1], want, "{what}: at {t:.1} s the music has {:.1} dB; speech {at:?}", gain(y, t));
    }
}
/// Whatever is done to the clips of the speech, the music goes down where they are then: moved, trimmed, cut out of, doubled, muted, switched off, sped
/// up, made quieter, put onto another track, replaced by silence.
#[test]
fn it_is_where_the_speech_is_now() {
    let set = [("duck_amount", 12.0), ("duck_release", 200.0), ("duck_threshold", -40.0)];
    let base = || rig(&[(3.0, 2.0)], &set);
    let first = |r: &mut Rig| r.track_mut(0).clips[0].id;
    let s = Time::from_secs;
    follows(&heard(&base()), &[(3.0, 2.0)], "as it was");
    let cases: Vec<(&str, Box<dyn Fn(&mut Rig)>, Vec<(f64, f64)>)> = vec![
        ("moved", Box::new(move |r| { let c = first(r); r.edit(c, |c| c.start = s(7.0)) }), vec![(7.0, 2.0)]),
        ("trimmed at its head", Box::new(move |r| { let c = first(r); r.edit(c, |c| (c.start, c.dur, c.src_in) = (s(4.0), s(1.0), s(1.0))) }), vec![(4.0, 1.0)]),
        ("made longer", Box::new(move |r| { let c = first(r); r.edit(c, |c| c.dur = s(6.0)) }), vec![(3.0, 6.0)]),
        ("said twice", Box::new(|r| { let m = r.track_mut(0).clips[0].media; r.clip(0, m, 8.0, 2.0, 0.0); }), vec![(3.0, 2.0), (8.0, 2.0)]),
        ("switched off", Box::new(move |r| { let c = first(r); r.edit(c, |c| c.enabled = false) }), vec![]),
        ("taken away", Box::new(|r| r.track_mut(0).clips.clear()), vec![]),
        ("muted", Box::new(|r| r.track_mut(0).muted = true), vec![]),
        ("twice as fast", Box::new(move |r| { let c = first(r); r.edit(c, |c| { c.speed = 2.0; c.dur = s(1.0) }) }), vec![(3.0, 1.0)]),
        ("far too quiet", Box::new(move |r| { let c = first(r); r.clip_audio(c, &[("volume", -50.0)]) }), vec![]),
        ("of a track that is moved behind the music", Box::new(|r| r.seq_mut().audio.swap(0, 1)), vec![(3.0, 2.0)]),
    ];
    for (what, f, at) in cases {
        let mut r = base();
        f(&mut r);
        follows(&heard(&r), &at, what);
    }
}
/// The same while it plays: the speech is moved, and the music goes down at its new place and no more at the old one, in the sound that the device gets.
#[test]
fn it_follows_while_it_plays() {
    let mut r = rig(&[(3.0, 2.0)], &[("duck_amount", 12.0), ("duck_release", 200.0), ("duck_threshold", -40.0)]);
    let a = Arc::new(TestAssets(r.assets.0.clone()));
    let p = Player::new(PlayerConfig { rate: SR, device: DeviceChoice::Manual, ..Default::default() }, a).unwrap();
    let (proj, seq) = r.snap();
    p.set_project(&proj, &seq);
    p.play(Time::ZERO, 1.0);
    let t = Instant::now();
    while !p.is_playing() {
        assert!(t.elapsed() < Duration::from_secs(20), "it does not start");
        std::thread::sleep(Duration::from_millis(1));
    }
    let (mut host, mut y) = (10_000_000_000u64, vec![]);
    let mut buf = vec![0f32; 1024];
    while y.len() < SR as usize * (SECS - 1) {
        let t = Instant::now();
        while p.stats().queued < 512 {
            assert!(t.elapsed() < Duration::from_secs(20), "the supply ends");
            std::thread::sleep(Duration::from_micros(50));
        }
        // one second in, long before either place
        if y.len() == 512 * 94 {
            let c = r.track_mut(0).clips[0].id;
            r.edit(c, |c| c.start = Time::from_secs(6.0));
            let (proj, seq) = r.snap();
            p.set_project(&proj, &seq);
        }
        p.pump(&mut buf, host);
        host += 512 * 1_000_000_000 / SR as u64;
        y.extend(left(&buf));
    }
    for (t, want) in [(2.0, false), (3.5, false), (4.5, false), (6.5, true), (7.5, true), (9.0, false)] {
        assert_eq!(gain(&y, t) < -6.0, want, "at {t} s: {:.2} dB", gain(&y, t));
    }
}
