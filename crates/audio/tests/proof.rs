//! What the definitions of the items of sound claim (aud-engine, aud-meters, aud-clip-gain, aud-fades, aud-mixer), each with an assertion that
//! fails when the claim is false . Formulas are written down here again, not taken from the product.
mod common;
use common::*;
use pn_audio::{DeviceChoice, Mixer, Player, PlayerConfig, RenderOpts};
use pn_base::Time;
use pn_model::*;
use std::f64::consts::{FRAC_PI_2, PI, SQRT_2};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn left(x: &[f32]) -> Vec<f32> {
    x.chunks_exact(2).map(|f| f[0]).collect()
}
fn db(x: f64) -> f64 {
    20.0 * x.abs().max(1e-12).log10()
}
// ------------------------------------------------------------------ aud-engine
/// Tracks with everything that costs something: speeds, strips, a duck, cuts all along the timeline.
fn busy(secs: usize, tracks: usize) -> Rig {
    let mut r = Rig::new(tracks);
    let a = r.media(2, music(1, 48000 * 20));
    let b = r.mono(noise(7, 0.1, 48000 * 20));
    for t in 0..tracks {
        for k in 0..secs / 10 {
            let c = r.clip(t, if t % 2 == 0 { a } else { b }, k as f64 * 10.0 + t as f64 * 0.1, 9.5, 0.2 * t as f64);
            if (t + k) % 3 == 0 {
                r.edit(c, |c| c.speed = 1.25);
            }
        }
        r.strip(t, &[("eq_on", 1.0), ("eq3_gain", 3.0), ("comp_on", 1.0), ("comp_threshold", -30.0), ("lim_on", 1.0), ("volume", -8.0)]);
    }
    r.strip(tracks - 1, &[("duck_on", 1.0), ("duck_source", 0.0)]);
    r.master(&[("lim_on", 1.0)]);
    r
}
/// Ten minutes, pulled like a device pulls: not a sample is missing, none is another one than the mix has there, and the count says so.
#[test]
fn ten_minutes_come_without_a_hole() {
    let secs = 600;
    let r = busy(secs, 2);
    let a = Arc::new(TestAssets(r.assets.0.clone()));
    let p = Player::new(PlayerConfig { rate: SR, device: DeviceChoice::Manual, ..Default::default() }, a.clone()).unwrap();
    let (proj, seq) = r.snap();
    p.set_project(&proj, &seq);
    p.play(Time::ZERO, 1.0);
    let t = Instant::now();
    while !p.is_playing() {
        assert!(t.elapsed() < Duration::from_secs(20), "it does not start");
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut m = Mixer::new(SR);
    let (mut host, mut buf, mut want) = (10_000_000_000u64, vec![0f32; 1024], vec![0f32; 1024]);
    let o = RenderOpts { offline: false, ..Default::default() };
    let mut frames = 0i64;
    while frames < secs as i64 * SR as i64 {
        let t = Instant::now();
        while p.stats().queued < 512 {
            assert!(t.elapsed() < Duration::from_secs(20), "the supply ends after {} s", frames / SR as i64);
            std::thread::sleep(Duration::from_micros(50));
        }
        p.pump(&mut buf, host);
        host += 512 * 1_000_000_000 / SR as u64;
        m.render(&proj, &seq, frames, &mut want, &*a, &o);
        // (the first 5 ms fade in)
        if frames > 480 {
            assert!(buf == want, "another sample than the mix has, in the 512 from {frames}");
        }
        frames += 512;
    }
    let s = p.stats();
    assert_eq!((s.underruns, s.callbacks), (0, (frames / 512) as u64));
}
/// The same on the clock of the silent device, in real time.
fn real_time(secs: u64) {
    let r = busy(secs as usize + 10, 8);
    let a = Arc::new(TestAssets(r.assets.0.clone()));
    let p = Player::new(PlayerConfig { rate: SR, device: DeviceChoice::Null, ..Default::default() }, a).unwrap();
    let (proj, seq) = r.snap();
    p.set_project(&proj, &seq);
    p.play(Time::ZERO, 1.0);
    let t = Instant::now();
    while !p.is_playing() {
        assert!(t.elapsed() < Duration::from_secs(20), "it does not start");
        std::thread::sleep(Duration::from_millis(1));
    }
    let (t0, c0) = (Instant::now(), p.stats().callbacks);
    let mut worst = 0;
    while t0.elapsed() < Duration::from_secs(secs) {
        std::thread::sleep(Duration::from_millis(200));
        worst = worst.max(p.stats().underruns);
    }
    let (wall, s) = (t0.elapsed().as_secs_f64(), p.stats());
    // a clock that stands still has no underruns either: it asked for all of it, and the position went along
    let asked = (s.callbacks - c0) as f64 * 256.0 / SR as f64;
    assert!((asked - wall).abs() < 0.5, "asked for {asked} s in {wall} s");
    assert!((p.clock().0.secs() - wall).abs() < 1.0, "{} {wall}", p.clock().0.secs());
    println!("{wall:.0} s, {} callbacks, {} underruns, load {:.3}", s.callbacks, s.underruns, s.load);
    assert_eq!((s.underruns, worst), (0, 0));
}
#[test]
#[ignore = "ten minutes in real time; on a machine that does nothing else"]
fn ten_minutes_in_real_time_without_an_underrun() {
    real_time(600)
}
#[test]
#[ignore = "real time; on a machine that does nothing else"]
fn twenty_seconds_in_real_time_without_an_underrun() {
    real_time(20)
}
/// Latency compensation: a limiter that looks ahead, on a track, on the main output or on both, delays nothing: sound below the ceiling comes out
/// as it went in, at its place; what is above comes out at its place and below the ceiling.
#[test]
fn limiters_delay_nothing() {
    let n = 48000;
    let mut x = sine(997.0, 0.25, n);
    let places = [5000usize, 12345, 30001];
    for p in places {
        x[p] = 0.6;
    }
    let make = |track: bool, main: bool, x: &[f32]| {
        let mut r = Rig::new(1);
        let m = r.mono(x.to_vec());
        r.clip(0, m, 0.0, 1.0, 0.0);
        if track {
            r.strip(0, &[("lim_on", 1.0), ("lim_ceiling", -1.0)]);
        }
        if main {
            r.master(&[("lim_on", 1.0), ("lim_ceiling", -1.0)]);
        }
        left(&r.render(0, n))
    };
    let plain = make(false, false, &x);
    assert_eq!(plain[12345], 0.6);
    for (track, main) in [(true, false), (false, true), (true, true)] {
        let y = make(track, main, &x);
        let worst = plain.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-6, "track {track} main {main}: {worst}");
        // above it
        let mut loud = vec![0f32; n];
        for p in places {
            loud[p] = 2.0;
        }
        let y = make(track, main, &loud);
        let ceiling = 10f32.powf(-1.0 / 20.0) + 1e-3;
        for p in places {
            let at = (p - 2000..p + 2000).max_by(|a, b| y[*a].abs().total_cmp(&y[*b].abs())).unwrap();
            assert_eq!(at, p, "track {track} main {main}");
            assert!(y[p] > 0.5 && y[p] <= ceiling, "{}", y[p]);
        }
    }
}
// ------------------------------------------------------------------ aud-meters
/// Bursts of a sine: the peak is its amplitude, the RMS is that of 300 ms (a one-pole average), within 0.1 dB, on the track and on the main output.
#[test]
fn bursts_read_what_they_are() {
    for level in [0.0, -3.0, -6.0, -20.0, -50.0f64] {
        for ms in [5usize, 20, 100, 300, 900] {
            let amp = 10f64.powf(level / 20.0);
            let (on, n) = (24000, ms * 48);
            let mut x = vec![0f32; 48000 * 2];
            // whole periods of 1 kHz, with a sample on the top of each
            for (i, v) in x[on..on + n].iter_mut().enumerate() {
                *v = ((2.0 * PI * 1000.0 * i as f64 / 48000.0).sin() * amp) as f32;
            }
            let mut r = Rig::new(2);
            let m = r.mono(x);
            r.clip(1, m, 0.0, 2.0, 0.0);
            let (p, s) = r.snap();
            let mut mix = Mixer::new(SR);
            // silence first, then to the end of the burst (what is measured of tracks is ahead by what the main output looks ahead)
            let before = on - 9600;
            let mut out = vec![0f32; before * 2];
            let f = mix.render(&p, &s, 0, &mut out, &r.assets, &Rig::opts()).clone();
            assert_eq!((f.master.peak[0], f.tracks[1].bus.peak[0]), (0.0, 0.0));
            let mut out = vec![0f32; (9600 + n.next_multiple_of(64)) * 2];
            let f = mix.render(&p, &s, before as i64, &mut out, &r.assets, &Rig::opts()).clone();
            let want_rms = level - db(SQRT_2) + 10.0 * (1.0 - (-(ms as f64) / 300.0).exp()).log10();
            for (name, b) in [("main", &f.master), ("track", &f.tracks[1].bus)] {
                assert!((db(b.peak[0] as f64) - level).abs() < 0.1, "{name}: {ms} ms at {level}: peak {}", db(b.peak[0] as f64));
                assert!((db(b.rms[0] as f64) - want_rms).abs() < 0.1, "{name}: {ms} ms at {level}: rms {} not {want_rms}", db(b.rms[0] as f64));
            }
            assert_eq!(f.tracks[0].bus.peak, [0.0; 2], "another track");
            // the peak is that of the last frame only
            let mut out = vec![0f32; 9600];
            let at = (on + n.next_multiple_of(64)) as i64;
            mix.render(&p, &s, at, &mut out, &r.assets, &Rig::opts());
            let f = mix.render(&p, &s, at + 4800, &mut out, &r.assets, &Rig::opts()).clone();
            assert!(f.master.peak[0] < 1e-6, "{}", f.master.peak[0]);
        }
    }
}
// ------------------------------------------------------------------ aud-clip-gain
/// The level that is measured is the one that was set, from −60 to +30 dB, for every clip by itself; silence is silence.
#[test]
fn clip_gain_is_what_was_set() {
    let sets = [-60.0f64, -23.5, -6.0, -0.1, 0.0, 0.1, 6.0, 12.0, 30.0];
    let mut r = Rig::new(1);
    let m = r.mono(sine(1000.0, 0.01, 48000 * 12));
    for (i, v) in sets.iter().enumerate() {
        let c = r.clip(0, m, i as f64, 1.0, 0.0);
        r.clip_audio(c, &[("volume", *v as f32)]);
    }
    let y = left(&r.render(0, 48000 * sets.len()));
    for (i, v) in sets.iter().enumerate() {
        let part = &y[i * 48000 + 4800..i * 48000 + 43200];
        let rms = (part.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / part.len() as f64).sqrt();
        assert!((db(rms * SQRT_2 / 0.01) - v).abs() < 0.05, "{v}: {}", db(rms * SQRT_2 / 0.01));
    }
    let c = r.clip(0, m, sets.len() as f64, 1.0, 0.0);
    r.clip_audio(c, &[("volume", -100.0)]);
    let y = left(&r.render(48000 * sets.len() as i64, 48000));
    assert!(y[4800..43200].iter().all(|x| *x == 0.0), "−∞");
}
// ------------------------------------------------------------------ aud-fades
/// The definition names four curves: linear, S, logarithmic and exponential. (The engine knows the logarithmic one for crossfades, `FadeCurve::Logarithmic`.)
#[test]
fn a_fade_of_sound_can_be_logarithmic() {
    let d = schemas::clip_audio().def("fade_in_curve").unwrap();
    for name in ["linear", "s_curve", "logarithmic", "exponential"] {
        let k = d.choices.iter().position(|c| *c == name);
        assert!(k.is_some(), "'{name}' is not among {:?}", d.choices);
        let mut r = Rig::new(1);
        let m = r.mono(vec![1.0; 96000]);
        let c = r.clip(0, m, 0.5, 1.0, 0.1);
        r.edit(c, |c| c.fade_in = Time::from_secs(0.5));
        r.clip_audio(c, &[("fade_in_curve", k.unwrap() as f32)]);
        let y = left(&r.render(0, 96000));
        // half way: 0.5, 0.5, 20 log 5.5, and 30 dB down
        let half = match name { "linear" | "s_curve" => 0.5, "logarithmic" => 5.5f64.log10(), _ => (10f64.powf(1.5) - 1.0) / 999.0 };
        assert!((db(y[36000] as f64) - db(half)).abs() < 0.05, "{name}: {} instead of {half}", y[36000]);
    }
}
/// Every curve, at both ends, against its formula: within 0.05 dB, and to the sample at its beginning and end.
#[test]
fn every_fade_is_its_formula() {
    let formulas: [(&str, f32, fn(f64) -> f64); 5] = [
        ("linear", 0.0, |x| x),
        ("equal power", 1.0, |x| (x * FRAC_PI_2).sin()),
        ("s", 2.0, |x| 0.5 * (1.0 - (x * PI).cos())),
        // 60 dB over the fade, from silence to unity
        ("exponential", 3.0, |x| (10f64.powf(3.0 * x) - 1.0) / 999.0),
        // 20 dB of a logarithm, from silence to unity
        ("logarithmic", 4.0, |x| (1.0 + 9.0 * x).log10()),
    ];
    assert_eq!(schemas::clip_audio().def("fade_in_curve").unwrap().choices.len(), formulas.len(), "a curve without a formula here");
    for (name, curve, f) in formulas {
        for (fin, fout) in [(0.25f64, 0.5f64), (0.013, 0.007), (0.5, 0.5)] {
            let mut r = Rig::new(1);
            let m = r.mono(vec![1.0; 96000]);
            let c = r.clip(0, m, 0.5, 1.0, 0.1);
            r.edit(c, |c| (c.fade_in, c.fade_out) = (Time::from_secs(fin), Time::from_secs(fout)));
            r.clip_audio(c, &[("fade_in_curve", curve), ("fade_out_curve", curve)]);
            let y = left(&r.render(0, 96000));
            let (a, b) = (24000usize, 72000usize);
            assert!(y[..a].iter().chain(&y[b..]).all(|x| *x == 0.0), "{name}: nothing outside of the clip");
            let (ni, no) = ((fin * 48000.0).round() as usize, (fout * 48000.0).round() as usize);
            for i in 0..ni {
                check(name, "in", i, y[a + i] as f64, f(i as f64 / ni as f64));
            }
            for i in 0..no {
                check(name, "out", i, y[b - no + i] as f64, f(1.0 - i as f64 / no as f64));
            }
            // unity between them, from the first sample after the one to the last before the other
            assert!(y[a + ni..b - no].iter().all(|x| *x == 1.0), "{name}: {fin} {fout}");
            // (a sine is unity within a float a little earlier)
            if ni + no < 48000 && [0.0, 3.0, 4.0].contains(&curve) {
                assert!(y[a + ni - 1] < 1.0 && y[b - no + 1] < 1.0, "{name}: they last as long as they should");
            }
        }
    }
    fn check(name: &str, end: &str, i: usize, got: f64, want: f64) {
        if want < 1e-4 {
            assert!(got.abs() < 2e-4, "{name} {end} {i}: {got} not {want}");
        } else {
            assert!((db(got) - db(want)).abs() < 0.05, "{name} {end} {i}: {} dB not {} dB", db(got), db(want));
        }
    }
}
// ------------------------------------------------------------------ aud-mixer
/// The pan law: unity in the middle, a sine law of constant power to +3 dB at a side, the other side silent.
#[test]
fn the_pan_law() {
    for pan in [-100.0f64, -71.0, -50.0, -12.5, 0.0, 12.5, 50.0, 71.0, 100.0] {
        let mut r = Rig::new(1);
        let m = r.mono(vec![0.25; 48000]);
        r.clip(0, m, 0.0, 1.0, 0.0);
        r.strip(0, &[("pan", pan as f32)]);
        let y = r.render(0, 24000);
        let t = (pan / 100.0 + 1.0) * PI / 4.0;
        for (c, want) in [(0, SQRT_2 * t.cos()), (1, SQRT_2 * t.sin())] {
            let got = y[20000 * 2 + c] as f64 / 0.25;
            assert!((got - want.max(0.0)).abs() < 1e-5, "{pan} {c}: {got} not {want}");
        }
    }
}
/// The main fader is a gain of everything, after the tracks' own.
#[test]
fn the_main_fader() {
    for v in [-100.0f64, -60.0, -20.0, -6.0, 0.0, 6.0, 12.0] {
        let mut r = Rig::new(2);
        let m = r.mono(vec![0.1; 48000]);
        r.clip(0, m, 0.0, 1.0, 0.0);
        r.clip(1, m, 0.0, 1.0, 0.0);
        r.strip(1, &[("volume", -6.0)]);
        r.master(&[("volume", v as f32)]);
        let got = left(&r.render(0, 24000))[20000] as f64 / (0.1 * (1.0 + 10f64.powf(-6.0 / 20.0)));
        if v <= -100.0 {
            assert_eq!(got, 0.0);
        } else {
            assert!((db(got) - v).abs() < 0.01, "{v}: {}", db(got));
        }
    }
}
