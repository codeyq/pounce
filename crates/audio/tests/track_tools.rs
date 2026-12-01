//! aud-track-tools: polarity is an exact null, the delay is exact to the sample, width and mid/side are their formulas, the stereo fixer puts right what
//! it is for, and listening in mono is heard and is in no render.
mod common;
use common::*;
use pn_audio::fx::FxChain;
use pn_audio::listen::ListenMode;
use pn_audio::{DeviceChoice, Mixer, Player, PlayerConfig};
use pn_audio::{dsp::Block, dsp::Q};
use pn_base::Time;
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

const N: usize = 48000 * 4;
fn rig(tracks: usize, x: &[f32]) -> Rig {
    let mut r = Rig::new(tracks);
    let m = r.media(2, x.to_vec());
    for t in 0..tracks {
        r.clip(t, m, 0.0, N as f64 / 48000.0, 0.0);
    }
    r
}
/// A track against itself turned over: nothing, not a single bit; alone it is the sound with its sign changed.
#[test]
fn polarity_is_a_null() {
    let x = stereo_noise(5, 0.3, N);
    let mut r = rig(2, &x);
    let both = r.render(0, N);
    assert!(peak(&both) > 0.4);
    r.strip(1, &[("phase", 1.0)]);
    assert!(r.render(0, N).iter().all(|v| *v == 0.0), "the two are no null");
    r.track_mut(0).muted = true;
    let y = r.render(0, N);
    assert!(y.iter().zip(&x).all(|(a, b)| *a == -b), "its sign, and nothing else");
}
/// Milliseconds, later and earlier, to the sample that is nearest, at every rate; nothing else changes, and the clips stay where they are.
#[test]
fn the_delay_is_exact() {
    let x = stereo_noise(6, 0.3, N);
    for ms in [0.0f32, 0.0209, 0.5, 1.0, 10.0, 123.4, 2000.0, -0.0209, -0.5, -10.0, -77.7, -2000.0] {
        for rate in [44100u32, 48000, 96000] {
            let mut r = rig(1, &x);
            r.strip(0, &[("delay", ms)]);
            let (p, s) = r.snap();
            let mut m = Mixer::new(rate);
            let n = N / 2;
            let mut y = vec![0f32; n * 2];
            m.render(&p, &s, 0, &mut y, &r.assets, &Rig::opts());
            let by = (ms as f64 * 1e-3 * rate as f64).round() as i64;
            // (the first and last milliseconds of a clip that begins inside are faded)
            for i in (by.max(0) as usize + 300)..n.min(((N as i64).min(N as i64 / 48000 * rate as i64) + by - 300).max(0) as usize) {
                for c in 0..2 {
                    assert_eq!(y[i * 2 + c], x[((i as i64 - by) as usize) * 2 + c], "{ms} ms at {rate} Hz: sample {i}");
                }
            }
            if by > 0 {
                assert!(y[..(by as usize).min(n) * 2].iter().all(|v| *v == 0.0), "{ms} ms: silence before it");
            }
        }
    }
    // two tracks with the same delay are in time with each other, and a third one is not touched
    let mut r = rig(3, &x);
    r.strip(0, &[("delay", 25.0)]);
    r.strip(1, &[("delay", 25.0), ("phase", 1.0)]);
    let y = r.render(0, N / 2);
    assert!(max_diff(&y[600..], &x[600..N]) == 0.0, "the two are a null, the third is what it was");
}
/// Width: the middle stays, the sides are multiplied; 0 is mono, 100 changes nothing.
#[test]
fn width_is_its_formula() {
    let x = stereo_noise(7, 0.3, N);
    for w in [0.0f32, 25.0, 100.0, 150.0, 200.0] {
        let mut r = rig(1, &x);
        r.strip(0, &[("width", w)]);
        let y = r.render(0, N);
        for (a, b) in y.chunks(2).zip(x.chunks(2)).skip(300) {
            let (m, s) = ((b[0] + b[1]) * 0.5, (b[0] - b[1]) * 0.5 * w * 0.01);
            assert!((a[0] - (m + s)).abs() < 2e-6 && (a[1] - (m - s)).abs() < 2e-6, "{w}: {a:?} of {b:?}");
        }
        if w == 100.0 {
            assert!(y == x, "100 % is nothing at all");
        }
        if w == 0.0 {
            assert!(y.chunks(2).all(|f| f[0] == f[1]), "mono");
        }
    }
}
fn tool(mode: &str, set: &[(&str, f32)], x: &[f32]) -> Vec<f32> {
    let s = schemas::audio_fx("stereo_tool").unwrap();
    let mut e = Effect::new(1, "stereo_tool");
    e.params.set_json(s, "mode", &mode.into(), None).unwrap();
    for (k, v) in set {
        e.params.set_f(s, k, *v).unwrap();
    }
    let mut c = FxChain::new(std::slice::from_ref(&e), SR as f64);
    let late = c.latency();
    c.reset(0, Time::ZERO);
    let (mut out, mut i) = (vec![], 0);
    while out.len() < x.len() + 2 * late {
        let mut b = Block::ZERO;
        for k in 0..Q {
            for ch in 0..2 {
                b.ch[ch][k] = x.get(2 * (i + k) + ch).copied().unwrap_or(0.0);
            }
        }
        c.process(&mut b, i as i64 - late as i64, Time::ZERO);
        let mut o = [0.0f32; 2 * Q];
        b.interleave(&mut o);
        out.extend(o);
        i += Q;
    }
    out.drain(..2 * late);
    out.truncate(x.len());
    out
}
/// Mid and side are the half sum and the half difference; together they are the left side again, against each other the right one.
#[test]
fn mid_and_side_come_apart_and_together() {
    let x = stereo_noise(8, 0.3, N / 4);
    let (m, s) = (tool("mid", &[], &x), tool("side", &[], &x));
    for i in 300..x.len() / 2 {
        let (l, r) = (x[i * 2], x[i * 2 + 1]);
        for c in 0..2 {
            assert!((m[i * 2 + c] - (l + r) * 0.5).abs() < 1e-6 && (s[i * 2 + c] - (l - r) * 0.5).abs() < 1e-6, "sample {i}");
        }
        assert!((m[i * 2] + s[i * 2] - l).abs() < 1e-6 && (m[i * 2] - s[i * 2] - r).abs() < 1e-6);
    }
}
/// What a recording needs: one side on both, sides exchanged, one side turned over, one side late, uneven sides.
#[test]
fn the_fixer_puts_it_right() {
    let x = stereo_noise(9, 0.3, N / 4);
    type Of = fn(&[f32], usize) -> [f32; 2];
    let cases: [(&str, Vec<(&str, f32)>, Of); 7] = [
        ("left", vec![], |x, i| [x[i * 2]; 2]),
        ("right", vec![], |x, i| [x[i * 2 + 1]; 2]),
        ("swap", vec![], |x, i| [x[i * 2 + 1], x[i * 2]]),
        ("mono", vec![], |x, i| [(x[i * 2] + x[i * 2 + 1]) * 0.5; 2]),
        ("stereo", vec![("invert_l", 1.0)], |x, i| [-x[i * 2], x[i * 2 + 1]]),
        ("stereo", vec![("invert_r", 1.0)], |x, i| [x[i * 2], -x[i * 2 + 1]]),
        // a right side that came half a millisecond early
        ("stereo", vec![("delay", 0.5)], |x, i| [x[i * 2], x[(i - 24) * 2 + 1]]),
    ];
    for (mode, set, of) in cases {
        let y = tool(mode, &set, &x);
        for i in 2400..x.len() / 2 - 2400 {
            let want = of(&x, i);
            assert!((y[i * 2] - want[0]).abs() < 1e-4 && (y[i * 2 + 1] - want[1]).abs() < 1e-4, "{mode} {set:?}: sample {i}");
        }
    }
    // a recording with one side turned over is silence in mono, and put right it is not
    let bad: Vec<f32> = x.chunks(2).flat_map(|f| [f[0], -f[0]]).collect();
    let (a, b) = (tool("mono", &[], &bad), tool("mono", &[], &tool("stereo", &[("invert_r", 1.0)], &bad)));
    assert!(peak(&a[4800..]) < 1e-6 && rms(&b[4800..]) > 0.1);
    // balance to one side takes the other away, and nothing of its own
    let y = tool("stereo", &[("balance", 100.0)], &x);
    assert!(y.chunks(2).skip(2400).all(|f| f[0].abs() < 1e-6));
    assert!(rms(&right(&y)[4800..]) > 0.9 * rms(&right(&x)[4800..]));
}
/// Mono check: what the device gets is the half sum on both sides; side, left, right, exchanged; the mix, the meters and what is rendered know nothing of it.
#[test]
fn listening_in_mono_is_heard_and_is_in_no_render() {
    let x = stereo_noise(10, 0.3, N);
    let r = rig(1, &x);
    let modes: [(ListenMode, [f32; 4]); 6] = [
        (ListenMode::Stereo, [1.0, 0.0, 0.0, 1.0]),
        (ListenMode::Mono, [0.5, 0.5, 0.5, 0.5]),
        (ListenMode::Side, [0.5, -0.5, 0.5, -0.5]),
        (ListenMode::Left, [1.0, 0.0, 1.0, 0.0]),
        (ListenMode::Right, [0.0, 1.0, 0.0, 1.0]),
        (ListenMode::Swap, [0.0, 1.0, 1.0, 0.0]),
    ];
    for (mode, k) in modes {
        let a = Arc::new(TestAssets(r.assets.0.clone()));
        let p = Player::new(PlayerConfig { rate: SR, device: DeviceChoice::Manual, ..Default::default() }, a).unwrap();
        let (proj, seq) = r.snap();
        p.set_project(&proj, &seq);
        p.listen().set_mode(mode);
        p.play(Time::ZERO, 1.0);
        let t = Instant::now();
        while !p.is_playing() {
            assert!(t.elapsed() < Duration::from_secs(20), "it does not start");
            std::thread::sleep(Duration::from_millis(1));
        }
        let (mut host, mut y, mut buf) = (10_000_000_000u64, vec![], vec![0f32; 1024]);
        while y.len() < 48000 {
            let t = Instant::now();
            while p.stats().queued < 512 {
                assert!(t.elapsed() < Duration::from_secs(20), "the supply ends");
                std::thread::sleep(Duration::from_micros(50));
            }
            p.pump(&mut buf, host);
            host += 512 * 1_000_000_000 / SR as u64;
            y.extend_from_slice(&buf);
        }
        // (a change of it glides over the first buffers)
        for i in 4800..y.len() / 2 {
            let (l, r) = (x[i * 2], x[i * 2 + 1]);
            let want = [k[0] * l + k[1] * r, k[2] * l + k[3] * r];
            assert!((y[i * 2] - want[0]).abs() < 2e-6 && (y[i * 2 + 1] - want[1]).abs() < 2e-6, "{mode:?}: sample {i}");
        }
        assert!(r.render(0, 4800)[..] == x[..9600], "{mode:?}: the mix is the mix");
    }
}
