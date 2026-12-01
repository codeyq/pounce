//! afx-delay-mod and afx-deesser, the rest of what they claim: the filters of the echoes, the rates and depths of chorus and flanger (a hundredth), their
//! sides, the comb of the flanger; the de-esser's band, its wide mode, what it leaves alone.
mod common;
use common::*;
use pn_audio::fx::FxChain;
use pn_audio::{dsp::Block, dsp::Q};
use pn_base::Time;
use pn_model::*;
use std::f64::consts::TAU;

fn fx(kind: &str, set: &[(&str, f32)]) -> Effect {
    let mut e = Effect::new(1, kind);
    for (k, v) in set {
        e.params.set_f(schemas::audio_fx(kind).unwrap(), k, *v).unwrap();
    }
    e
}
/// Interleaved stereo through a chain, in time with the input.
fn through(fx: &Effect, x: &[f32]) -> Vec<f32> {
    let mut c = FxChain::new(std::slice::from_ref(fx), SR as f64);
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
fn stereo(x: &[f32]) -> Vec<f32> {
    x.iter().flat_map(|v| [*v, *v]).collect()
}
fn amp(x: &[f32], hz: f64) -> f64 {
    let (mut c, mut s) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let (w, h) = (TAU * hz * i as f64 / 48000.0, 1.0 - (TAU * i as f64 / x.len() as f64).cos());
        c += *v as f64 * w.cos() * h;
        s += *v as f64 * w.sin() * h;
    }
    2.0 * (c * c + s * s).sqrt() / x.len() as f64
}
/// One impulse: the spectrum of its first echo, dB at some frequencies.
fn echo(set: &[(&str, f32)], hz: &[f64], which: usize) -> Vec<f64> {
    let mut x = vec![0f32; 48000 * 3];
    x[4800] = 1.0;
    let all: Vec<(&str, f32)> = [("time", 400.0), ("feedback", 100.0 * 0.5), ("mix", 100.0)].iter().copied().chain(set.iter().copied()).collect();
    let y = left(&through(&fx("delay", &all), &stereo(&x)));
    let from = 4800 + 19200 * which - 200;
    hz.iter()
        .map(|f| {
            let (c, s) = y[from..from + 12000].iter().enumerate().fold((0.0, 0.0), |m, (i, v)| { let w = TAU * f * i as f64 / 48000.0; (m.0 + *v as f64 * w.cos(), m.1 + *v as f64 * w.sin()) });
            db((c * c + s * s).sqrt())
        })
        .collect()
}
/// The filters work on what comes back: a low cut of one pole, a high cut of two; every echo has gone through them once more, and loses the feedback.
#[test]
fn echoes_go_through_their_filters() {
    let hz = [60.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
    let open = echo(&[("low_cut", 20.0), ("high_cut", 20000.0)], &hz, 1);
    for cut in [200.0f32, 500.0, 1000.0] {
        let y = echo(&[("low_cut", cut), ("high_cut", 20000.0)], &hz, 1);
        for (k, f) in hz.iter().enumerate() {
            // one pole: 6 dB an octave, 3 dB at its frequency
            let want = -10.0 * (1.0 + (cut as f64 / f).powi(2)).log10();
            assert!((y[k] - open[k] - want).abs() < 0.6, "low cut {cut}, {f} Hz: {:.2} and {want:.2} dB", y[k] - open[k]);
        }
    }
    for cut in [1000.0f32, 2000.0, 5000.0] {
        let y = echo(&[("low_cut", 20.0), ("high_cut", cut)], &hz, 1);
        let at = |f: f64| { let k = hz.iter().position(|h| *h == f).unwrap(); y[k] - open[k] };
        assert!(at(60.0).abs() < 0.3 && at(250.0).abs() < 0.5, "high cut {cut}");
        // two poles: 12 dB an octave, far above
        let far = -40.0 * (8000.0 / cut as f64).log10();
        if cut < 3000.0 {
            assert!((at(8000.0) - far).abs() < 2.5, "high cut {cut}: {:.1} and {far:.1} dB at 8 kHz", at(8000.0));
        }
        assert!(cut == 5000.0 || (at(cut as f64) + 4.4).abs() < 1.0, "high cut {cut}: {:.1} dB there", at(cut as f64));
    }
    // the second echo: the feedback, and the filters again
    let set = [("low_cut", 500.0), ("high_cut", 20000.0)];
    let (a, b) = (echo(&set, &hz, 1), echo(&set, &hz, 2));
    for (k, f) in hz.iter().enumerate() {
        let once = a[k] - open[k];
        assert!((b[k] - a[k] - (once - 6.02)).abs() < 0.8, "{f} Hz: the second is {:.2} dB below the first", a[k] - b[k]);
    }
}
/// Delay of one impulse after the other, in milliseconds, of an effect that moves a delay line.
fn delays(e: &Effect, secs: usize, every: usize, side: usize) -> Vec<f64> {
    let n = 48000 * secs;
    let mut x = vec![0f32; n];
    (0..n).step_by(every).skip(1).for_each(|i| x[i] = 1.0);
    let y = through(e, &stereo(&x));
    (1..n / every - 1)
        .map(|k| {
            let w: Vec<f64> = (k * every..(k + 1) * every).map(|i| (y[i * 2 + side] as f64).powi(2)).collect();
            let peak = (0..w.len()).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap();
            // the middle of its energy
            let (a, b) = (peak.saturating_sub(6), (peak + 7).min(w.len()));
            let (e, m) = (a..b).fold((0.0, 0.0), |s, i| (s.0 + w[i], s.1 + w[i] * i as f64));
            m / e / 48.0
        })
        .collect()
}
/// Frequency of a series by its strongest component, refined; and how far it swings.
fn swing(v: &[f64], per_second: f64, near: f64) -> (f64, f64) {
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    let power = |f: f64| {
        let (mut c, mut s) = (0.0, 0.0);
        for (i, x) in v.iter().enumerate() {
            let (w, h) = (TAU * f * i as f64 / per_second, 1.0 - (TAU * i as f64 / v.len() as f64).cos());
            c += (x - mean) * w.cos() * h;
            s += (x - mean) * w.sin() * h;
        }
        c * c + s * s
    };
    let f = (0..4000).map(|k| near * (0.8 + k as f64 * 1e-4)).max_by(|a, b| power(*a).total_cmp(&power(*b))).unwrap();
    (f, v.iter().fold(0f64, |m, x| m.max(*x)) - v.iter().fold(f64::MAX, |m, x| m.min(*x)))
}
/// Chorus and flanger: the delay moves at the rate that was set (a hundredth), by the depth, from the delay on; the other side as late as it should be.
#[test]
fn delay_lines_swing_as_they_say() {
    for (rate, depth, delay) in [(0.5f32, 3.0f32, 18.0f32), (1.0, 6.0, 10.0), (2.5, 2.0, 20.0)] {
        let e = fx("chorus", &[("rate", rate), ("depth", depth), ("delay", delay), ("voices", 1.0), ("spread", 100.0), ("mix", 100.0)]);
        let (l, r) = (delays(&e, 16, 2400, 0), delays(&e, 16, 2400, 1));
        for (side, v) in [("left", &l), ("right", &r)] {
            let (f, s) = swing(&v[10..], 20.0, rate as f64);
            assert!((f / rate as f64 - 1.0).abs() < 0.01, "chorus {side}: {f:.4} Hz, not {rate}");
            assert!((s - depth as f64).abs() < 0.12 * depth as f64, "chorus {side}: it swings by {s:.2} ms, not {depth}");
            let low = v[10..].iter().fold(f64::MAX, |m, x| m.min(*x));
            assert!((low - delay as f64).abs() < 0.4, "chorus {side}: from {low:.2} ms, not {delay}");
        }
        // a quarter of a turn apart: when the one is in the middle, the other is at an end
        let mid = |v: &[f64]| delay as f64 + depth as f64 * 0.5 - v.iter().sum::<f64>() / v.len() as f64;
        assert!(mid(&l).abs() < 0.4 && mid(&r).abs() < 0.4);
        let c = l[10..].iter().zip(&r[10..]).map(|(a, b)| (a - delay as f64 - depth as f64 * 0.5) * (b - delay as f64 - depth as f64 * 0.5)).sum::<f64>();
        let e: f64 = l[10..].iter().map(|a| (a - delay as f64 - depth as f64 * 0.5).powi(2)).sum();
        assert!((c / e).abs() < 0.1, "a quarter of a turn: {:.3}", c / e);
    }
    for (rate, depth, delay) in [(0.25f32, 4.0f32, 2.0f32), (1.0, 8.0, 1.0), (3.0, 2.0, 5.0)] {
        let e = fx("flanger", &[("rate", rate), ("depth", depth), ("delay", delay), ("feedback", 0.0), ("phase", 180.0), ("mix", 100.0)]);
        let (l, r) = (delays(&e, 20, 2400, 0), delays(&e, 20, 2400, 1));
        let (f, s) = swing(&l[10..], 20.0, rate as f64);
        assert!((f / rate as f64 - 1.0).abs() < 0.01, "flanger: {f:.4} Hz, not {rate}");
        assert!((s - depth as f64).abs() < 0.12 * depth as f64, "flanger: it swings by {s:.2} ms, not {depth}");
        // half a turn apart: the sum stands still
        assert!(l[10..].iter().zip(&r[10..]).all(|(a, b)| (a + b - 2.0 * delay as f64 - depth as f64).abs() < 0.35), "half a turn");
    }
}
/// A flanger that stands still is a comb: with half of it notches at odd multiples of half the inverse of its delay; feedback of either sign makes peaks or
/// takes them away.
#[test]
fn a_flanger_is_a_comb() {
    let x = noise(4, 0.2, 48000 * 6);
    let gain = |set: &[(&str, f32)], f: f64| {
        let all: Vec<(&str, f32)> = [("depth", 0.0), ("delay", 2.0), ("mix", 50.0)].iter().copied().chain(set.iter().copied()).collect();
        let y = left(&through(&fx("flanger", &all), &stereo(&x)));
        db(amp(&y[48000..], f) / amp(&x[48000..], f))
    };
    for k in [1.0, 3.0] {
        let (notch, peak) = (gain(&[("feedback", 0.0)], 250.0 * k), gain(&[("feedback", 0.0)], 250.0 * (k + 1.0)));
        assert!(peak - notch > 15.0, "{k}: {notch:.1} and {peak:.1} dB");
    }
    // 2 ms: peaks at 500, 1000, …
    let (a, b) = (gain(&[("feedback", 80.0), ("mix", 100.0)], 500.0) - gain(&[("feedback", 80.0), ("mix", 100.0)], 750.0), gain(&[("feedback", -80.0), ("mix", 100.0)], 500.0) - gain(&[("feedback", -80.0), ("mix", 100.0)], 750.0));
    // 1/(1−0.8) against 1/(1+0.8)
    assert!((a - 19.1).abs() < 2.5 && (b + 19.1).abs() < 2.5, "{a:.1} {b:.1}");
}
/// The de-esser: its band is where its frequency is, as wide as its width; in wide mode all of the sound goes down by as much; what is not at the band's
/// frequency does not set it off; below its threshold it is not there at all.
#[test]
fn the_de_esser_listens_to_its_band() {
    let n = 48000 * 2;
    let run = |set: &[(&str, f32)], x: &[f32]| left(&through(&fx("de_esser", set), &stereo(x)));
    let level = |x: &[f32], y: &[f32], f: f64| db(amp(&y[24000..], f) / amp(&x[24000..], f));
    for f0 in [4000.0f64, 6500.0, 9000.0] {
        let set = [("freq", f0 as f32), ("width", 0.7), ("threshold", -30.0), ("range", 12.0)];
        for (f, want) in [(f0, -12.0), (f0 / 3.0, 0.0), (f0 / 6.0, 0.0)] {
            let x = sine(f, 0.3, n);
            let g = level(&x, &run(&set, &x), f);
            assert!(if want == 0.0 { g.abs() < 0.3 } else { (g - want).abs() < 0.6 }, "band at {f0}: {f:.0} Hz has {g:.2} dB");
        }
    }
    // a wider band takes what a narrow one leaves
    let x = sine(4600.0, 0.3, n);
    let (narrow, wide) = (level(&x, &run(&[("freq", 6500.0), ("width", 0.3), ("threshold", -30.0), ("range", 12.0)], &x), 4600.0), level(&x, &run(&[("freq", 6500.0), ("width", 2.0), ("threshold", -30.0), ("range", 12.0)], &x), 4600.0));
    assert!(wide < narrow - 3.0, "{narrow:.1} {wide:.1}");
    // an s over a low voice: split takes the s alone, wide takes both alike
    let x: Vec<f32> = sine(6500.0, 0.2, n).iter().zip(&sine(400.0, 0.2, n)).map(|(a, b)| a + b).collect();
    let y = run(&[("threshold", -30.0), ("range", 9.0)], &x);
    let (s, v) = (level(&x, &y, 6500.0), level(&x, &y, 400.0));
    assert!((s + 9.0).abs() < 0.7 && v.abs() < 0.3, "split: {s:.2} and {v:.2} dB");
    let y = run(&[("threshold", -30.0), ("range", 9.0), ("split", 0.0)], &x);
    let (s, v) = (level(&x, &y, 6500.0), level(&x, &y, 400.0));
    assert!((s - v).abs() < 0.3 && (s + 9.0).abs() < 0.7, "wide: {s:.2} and {v:.2} dB");
    // what it can take, it takes no more of
    for range in [0.0f32, 3.0, 18.0] {
        let x = sine(6500.0, 0.7, n);
        let g = level(&x, &run(&[("threshold", -60.0), ("range", range)], &x), 6500.0);
        assert!((g + range as f64).abs() < 0.6, "{range}: {g:.2} dB");
    }
    let x = noise(6, 0.001, n);
    assert!(max_diff(&run(&[("threshold", -30.0)], &x), &x) < 1e-6, "below its threshold it is not there");
    // listening is the band itself
    let x: Vec<f32> = sine(6500.0, 0.2, n).iter().zip(&sine(400.0, 0.2, n)).map(|(a, b)| a + b).collect();
    let y = run(&[("listen", 1.0)], &x);
    assert!(level(&x, &y, 6500.0).abs() < 0.3 && level(&x, &y, 400.0) < -25.0);

}
