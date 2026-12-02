//! Main outputs of 5.1 and 7.1: what is in which channel, against a panner law written down here once more; what nobody has placed is the stereo mix to
//! the bit; moves and changes of format without clicks; what it costs.
mod common;
use common::*;
use pn_audio::Mixer;
use pn_base::{Id, Time};
use pn_model::ChannelFormat::*;
use pn_model::*;
use std::f64::consts::{FRAC_PI_2, SQRT_2};
use std::sync::Arc;

fn bed(r: &Rig, start: i64, frames: usize) -> Vec<f32> {
    let (p, s) = r.snap();
    let mut m = Mixer::new(SR);
    let mut out = vec![0.0; frames * s.main_format.channels()];
    m.render_bed(&p, &s, start, &mut out, &r.assets, &Rig::opts());
    out
}
fn channel(x: &[f32], n: usize, k: usize) -> Vec<f32> {
    x.iter().skip(k).step_by(n).copied().collect()
}
fn bus(r: &mut Rig, out: Id) -> Id {
    let id = r.p.new_id();
    r.seq_mut().buses.push(Arc::new(Bus { id, feed: Feed { out, ..Default::default() }, ..Default::default() }));
    id
}
/// Tracks, sends, a group, buses with effects, strips: all that goes through the stereo law.
fn busy() -> Rig {
    let mut r = Rig::new(4);
    let n = SR as usize * 2;
    let (a, b, c) = (r.media(2, music(3, n)), r.media(2, stereo_noise(5, 0.08, n)), r.mono(sine(330.0, 0.2, n)));
    for (t, m) in [a, b, c, a].into_iter().enumerate() {
        r.clip(t, m, 0.0, 1.8, 0.0);
    }
    r.strip(0, &[("volume", -3.0), ("pan", 20.0), ("eq_on", 1.0), ("eq2_gain", 4.0), ("comp_on", 1.0)]);
    r.strip(1, &[("width", 60.0), ("pan", -70.0)]);
    r.strip(2, &[("duck_on", 1.0), ("duck_source", 0.0)]);
    let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
    r.track_mut(3).audio.set_keys(schemas::track_audio(), "pan", vec![key(0.2, -60.0), key(1.5, 80.0)]).unwrap();
    let sub = bus(&mut r, 0);
    let wet = bus(&mut r, sub);
    r.track_mut(1).feed.out = sub;
    r.seq_mut().bus_mut(sub).unwrap().audio.set_f(schemas::track_audio(), "volume", -2.0).unwrap();
    let id = r.p.new_id();
    let mut s = SendTo { id, bus: wet, ..Default::default() };
    s.params.set_f(schemas::send(), "pan", 30.0).unwrap();
    r.track_mut(0).feed.sends.push(s);
    let g = r.p.new_id();
    let mut v = Vca { id: g, ..Default::default() };
    v.params.set_keys(schemas::vca(), "volume", vec![key(0.0, 0.0), key(1.0, -9.0)]).unwrap();
    r.seq_mut().vcas.push(v);
    r.track_mut(3).feed.vca = g;
    r.master(&[("volume", -1.0), ("width", 90.0), ("pan", 10.0), ("eq_on", 1.0), ("eq3_gain", -3.0)]);
    r
}

#[test]
fn a_bed_that_nobody_has_placed_is_the_stereo_mix() {
    let mut r = busy();
    let n = SR as usize;
    let stereo = r.render(3000, n);
    for f in [Surround51, Surround71] {
        r.seq_mut().main_format = f;
        let c = f.channels();
        let x = bed(&r, 3000, n);
        let front: Vec<f32> = x.chunks(c).flat_map(|f| [f[0], f[1]]).collect();
        assert!(front.iter().zip(&stereo).all(|(a, b)| a.to_bits() == b.to_bits()), "{f:?}: {}", max_diff(&front, &stereo));
        assert!(x.chunks(c).all(|f| f[2..].iter().all(|v| *v == 0.0)), "{f:?}");
        // and the stereo that every other part of the program gets is it too
        let down = r.render(3000, n);
        assert!(down.iter().zip(&stereo).all(|(a, b)| a == b), "{f:?}: {}", max_diff(&down, &stereo));
        // in any pieces
        let (p, s) = r.snap();
        let mut m = Mixer::new(SR);
        let mut y = vec![0.0; n * c];
        let mut at = 0;
        for k in [511usize, 64, 1, 3000, 777].into_iter().cycle() {
            let k = k.min(n - at);
            m.render_bed(&p, &s, 3000 + at as i64, &mut y[at * c..(at + k) * c], &r.assets, &Rig::opts());
            at += k;
            if at == n {
                break;
            }
        }
        assert!(x == y, "{f:?}");
    }
    // two channels are what `render` gives, one is their mean
    r.seq_mut().main_format = Stereo;
    assert!(bed(&r, 3000, n) == stereo);
    r.seq_mut().main_format = Mono;
    let one = bed(&r, 3000, n);
    assert_eq!(one.len(), n);
    let both = r.render(3000, n);
    assert!(both.chunks(2).zip(&one).all(|(f, m)| f[0] == f[1] && f[0] == *m));
    assert!(stereo.chunks(2).zip(&one).all(|(f, m)| (0.5 * (f[0] + f[1]) - m).abs() < 1e-6));
}
/// Power of every channel that a point of unit power has at a place, from the definition: constant power between neighbours.
fn law(f: ChannelFormat, pan: f64, depth: f64, divergence: f64) -> [f64; 8] {
    let x = pan / 100.0;
    // L and R as a pair
    let th = (x + 1.0) / 2.0 * FRAC_PI_2;
    let (pl, pr) = (th.cos().powi(2), th.sin().powi(2));
    // L and C, C and R
    let t = x.abs() * FRAC_PI_2;
    let (near, mid) = (t.sin().powi(2), t.cos().powi(2));
    let (tl, tr) = if x < 0.0 { (near, 0.0) } else { (0.0, near) };
    let front = [divergence * pl + (1.0 - divergence) * tl, divergence * pr + (1.0 - divergence) * tr, (1.0 - divergence) * mid];
    let u = (depth + 100.0) / 200.0;
    let cross = |u: f64| ((u * FRAC_PI_2).cos().powi(2), (u * FRAC_PI_2).sin().powi(2));
    let (a, b, c) = match f {
        Surround71 if u <= 0.5 => (cross(2.0 * u).0, cross(2.0 * u).1, 0.0),
        Surround71 => (0.0, cross(2.0 * u - 1.0).0, cross(2.0 * u - 1.0).1),
        _ => (cross(u).0, cross(u).1, 0.0),
    };
    [front[0] * a, front[1] * a, front[2] * a, 0.0, pl * b, pr * b, pl * c, pr * c]
}
#[test]
fn channel_gains_equal_the_law_of_the_panner() {
    let n = SR as usize / 4;
    let mut r = Rig::new(1);
    let m = r.mono(sine(1000.0, 0.25, n * 2));
    r.clip(0, m, 0.0, 0.5, 0.0);
    r.strip(0, &[("volume", -6.0)]);
    let dry = rms(&sine(1000.0, 0.25, n)) * 10f64.powf(-6.0 / 20.0);
    for f in [Surround51, Surround71] {
        r.seq_mut().main_format = f;
        let c = f.channels();
        for pan in [-100.0, -62.0, -20.0, 0.0, 45.0, 100.0] {
            for depth in [-100.0, -55.0, 0.0, 30.0, 100.0] {
                for divergence in [0.0, 35.0, 100.0] {
                    r.strip(0, &[("pan", pan), ("pan_depth", depth), ("divergence", divergence)]);
                    let x = bed(&r, 4800, n);
                    let want = law(f, pan as f64, depth as f64, divergence as f64 / 100.0);
                    let mut sum = 0.0;
                    for (k, w) in want.iter().enumerate().take(c) {
                        // (the same sound on both sides has the power of two: the level that stereo gives it)
                        let g = rms(&channel(&x, c, k)) / (dry * SQRT_2);
                        sum += g * g;
                        assert!((g - w.sqrt()).abs() < 2e-3, "{f:?} pan {pan} depth {depth} divergence {divergence}: channel {k} has {g}, by the law {}", w.sqrt());
                    }
                    assert!((10.0 * sum.log10()).abs() < 0.02, "the powers add up to {sum}");
                }
            }
        }
        // the LFE has its own level, wherever the sound is
        r.strip(0, &[("pan", 45.0), ("pan_depth", 30.0), ("divergence", 100.0), ("lfe", -10.0)]);
        let x = bed(&r, 4800, n);
        let g = rms(&channel(&x, c, 3)) / dry;
        assert!((20.0 * g.log10() + 10.0).abs() < 0.02, "{g}");
        r.strip(0, &[("lfe", -100.0)]);
        assert!(peak(&channel(&bed(&r, 4800, n), c, 3)) == 0.0);
    }
}
#[test]
fn a_stereo_track_keeps_its_sides() {
    // left and right are two tones: what they differ in stays left against right wherever the track is
    let n = SR as usize / 4;
    let mut r = Rig::new(1);
    let (a, b) = (sine(500.0, 0.2, n * 2), sine(700.0, 0.2, n * 2));
    let x: Vec<f32> = a.iter().zip(&b).flat_map(|(a, b)| [*a, *b]).collect();
    let m = r.media(2, x);
    r.clip(0, m, 0.0, 0.5, 0.0);
    r.seq_mut().main_format = Surround51;
    let tone = |x: &[f32], f: f64| -> f64 {
        let (mut s, mut c) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let t = std::f64::consts::TAU * f * i as f64 / SR as f64;
            s += *v as f64 * t.sin();
            c += *v as f64 * t.cos();
        }
        2.0 * (s * s + c * c).sqrt() / x.len() as f64 / 0.2
    };
    r.strip(0, &[("pan_depth", 100.0)]);
    let y = bed(&r, 4800, n);
    let (ls, rs) = (channel(&y, 6, 4), channel(&y, 6, 5));
    assert!((tone(&ls, 500.0) - 1.0).abs() < 1e-3 && tone(&ls, 700.0) < 1e-3 && (tone(&rs, 700.0) - 1.0).abs() < 1e-3 && tone(&rs, 500.0) < 1e-3);
    assert!((0..4).all(|k| peak(&channel(&y, 6, k)) < 1e-6));
    // without divergence the centre has the middle, the sides what is left; stereo is made of it as it was
    r.strip(0, &[("pan_depth", -100.0), ("divergence", 0.0)]);
    let y = bed(&r, 4800, n);
    assert!((tone(&channel(&y, 6, 2), 500.0) - 0.5 * SQRT_2).abs() < 1e-3);
    let down = r.render(4800, n);
    r.seq_mut().main_format = Stereo;
    assert!(max_diff(&down, &r.render(4800, n)) < 1e-6);
}
#[test]
fn buses_groups_and_mutes_act_on_all_channels() {
    let n = SR as usize / 4;
    let make = |f: &dyn Fn(&mut Rig)| -> Vec<f32> {
        let mut r = Rig::new(2);
        let m = r.media(2, stereo_noise(4, 0.1, n * 3));
        r.clip(0, m, 0.0, 0.7, 0.0);
        r.seq_mut().main_format = Surround71;
        r.strip(0, &[("pan", -30.0), ("pan_depth", 40.0), ("divergence", 20.0), ("lfe", 0.0)]);
        f(&mut r);
        bed(&r, 4800, n)
    };
    let x = make(&|_| {});
    assert!((4..8).chain([3]).all(|k| peak(&channel(&x, 8, k)) > 0.01));
    // a group of -6 dB is -6 dB of every channel
    let g = make(&|r| {
        let id = r.p.new_id();
        let mut v = Vca { id, ..Default::default() };
        v.params.set_f(schemas::vca(), "volume", -6.0).unwrap();
        r.seq_mut().vcas.push(v);
        r.track_mut(0).feed.vca = id;
    });
    let half = 10f32.powf(-6.0 / 20.0);
    assert!(x.iter().zip(&g).all(|(a, b)| (a * half - b).abs() < 1e-5));
    // through a neutral bus it is where the bus is: placed by the panner of the bus, not by that of the track
    let front = make(&|r| {
        let id = bus(r, 0);
        r.track_mut(0).feed.out = id;
    });
    assert!((2..8).all(|k| peak(&channel(&front, 8, k)) == 0.0) && peak(&channel(&front, 8, 0)) > 0.01);
    let back = make(&|r| {
        let id = bus(r, 0);
        r.track_mut(0).feed.out = id;
        r.strip(0, &[("pan", 0.0)]);
        r.seq_mut().bus_mut(id).unwrap().audio.set_f(schemas::track_audio(), "pan_depth", 100.0).unwrap();
    });
    assert!((0..6).all(|k| peak(&channel(&back, 8, k)) < 1e-6) && peak(&channel(&back, 8, 6)) > 0.01);
    // mutes: track, main
    assert!(peak(&make(&|r| r.track_mut(0).muted = true)) == 0.0 && peak(&make(&|r| r.seq_mut().master_muted = true)) == 0.0);
    // the fader of the main output is for all of them
    let m = make(&|r| r.master(&[("volume", -6.0)]));
    assert!(x.iter().zip(&m).all(|(a, b)| (a * half - b).abs() < 1e-5));
    // a track that goes nowhere but into a send is not in it by its fader
    let only = make(&|r| {
        let id = bus(r, 0);
        let sid = r.p.new_id();
        r.track_mut(0).feed.sends_only = true;
        r.track_mut(0).feed.sends.push(SendTo { id: sid, bus: id, ..Default::default() });
    });
    assert!((2..8).all(|k| peak(&channel(&only, 8, k)) == 0.0) && peak(&channel(&only, 8, 0)) > 0.01);
}
/// Largest step between two samples that are side by side.
fn jump(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}
#[test]
fn a_move_through_the_room_is_smooth_and_exact_at_its_keys() {
    let n = SR as usize * 2;
    let mut r = Rig::new(1);
    let m = r.mono(sine(200.0, 0.3, n));
    r.clip(0, m, 0.0, 1.9, 0.0);
    r.seq_mut().main_format = Surround51;
    let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
    let s = schemas::track_audio();
    r.track_mut(0).audio.set_keys(s, "pan_depth", vec![key(0.2, -100.0), key(1.0, 100.0), key(1.6, -100.0)]).unwrap();
    r.track_mut(0).audio.set_keys(s, "pan", vec![key(0.2, -100.0), key(1.6, 100.0)]).unwrap();
    let x = bed(&r, 0, SR as usize * 17 / 10);
    let own = jump(&sine(200.0, 0.3, 4800)) * SQRT_2 as f32;
    for k in [0, 1, 4, 5] {
        let c = channel(&x, 6, k);
        assert!(jump(&c[480..]) < own * 1.1, "channel {k}: {} of {own}", jump(&c[480..]));
    }
    // at 1.0 s it is behind, a little right of the middle (pan 14.3)
    let at = |t: f64, k: usize| { let i = (t * SR as f64) as usize; rms(&channel(&x[(i - 240) * 6..(i + 240) * 6], 6, k)) / (0.3 / SQRT_2 * SQRT_2) };
    let w = law(Surround51, 14.2857, 100.0, 1.0);
    assert!((at(1.0, 4) - w[4].sqrt()).abs() < 0.02 && (at(1.0, 5) - w[5].sqrt()).abs() < 0.02 && at(1.0, 0) < 0.03, "{} {}", at(1.0, 4), at(1.0, 5));
    assert!(at(0.15, 0) > 0.97 && at(1.65, 1) > 0.97);
    // wherever the playback begins it is there
    let y = bed(&r, 48_000, 4800);
    assert!(max_diff(&y, &x[48_000 * 6..52_800 * 6]) < 2e-3, "{}", max_diff(&y, &x[48_000 * 6..52_800 * 6]));
}
#[test]
fn formats_change_while_it_plays() {
    let n = 9600;
    let mut r = Rig::new(1);
    let m = r.mono(sine(200.0, 0.3, SR as usize * 4));
    r.clip(0, m, 0.0, 4.0, 0.0);
    r.strip(0, &[("pan_depth", 100.0)]);
    let mut mix = Mixer::new(SR);
    let mut all = vec![];
    let mut at = 0i64;
    let own = jump(&sine(200.0, 0.3, 4800));
    for f in [Stereo, Surround51, Surround71, Mono, Surround51, Stereo, Mono, Stereo] {
        r.seq_mut().main_format = f;
        let (p, s) = r.snap();
        let mut x = vec![0.0; n * 2];
        mix.render(&p, &s, at, &mut x, &r.assets, &Rig::opts());
        at += n as i64;
        // in the end it is what a mixer gives that never was anything else
        let fresh = r.render(at - 2400, 2400);
        assert!(max_diff(&x[(n - 2400) * 2..], &fresh) < 1e-5, "{f:?}: {}", max_diff(&x[(n - 2400) * 2..], &fresh));
        all.extend(x);
    }
    // (a resync fades in six quanta: its steps are small beside a click)
    let l = left(&all);
    assert!(jump(&l) < own * 1.25, "{} of {own}", jump(&l));
    // the bed itself: never what another format had in those places
    let mut mix = Mixer::new(SR);
    for f in [Surround71, Surround51] {
        r.seq_mut().main_format = f;
        let (p, s) = r.snap();
        let mut x = vec![9.0; n * f.channels()];
        mix.render_bed(&p, &s, if f == Surround71 { 0 } else { n as i64 }, &mut x, &r.assets, &Rig::opts());
        let fresh = bed(&r, if f == Surround71 { n as i64 - 2400 } else { 2 * n as i64 - 2400 }, 2400);
        assert!(max_diff(&x[(n - 2400) * f.channels()..], &fresh) < 1e-5 && x.iter().all(|v| v.abs() < 1.0), "{f:?}");
    }
}
#[test]
fn a_stereo_main_costs_what_it_did() {
    // by counts: one strip of the main output a quantum, nothing placed, one sum for each way that ends there
    let r = busy();
    let (p, s) = r.snap();
    let n = 64 * 100;
    let count = |s: &Arc<Sequence>, p: &Arc<Project>, bed: bool| -> [u64; 3] {
        let mut m = Mixer::new(SR);
        let mut x = vec![0.0; 64 * s.main_format.channels()];
        m.render_bed(p, s, 48_000, &mut x, &r.assets, &Rig::opts());
        let a = m.work();
        let mut x = vec![0.0; n * if bed { s.main_format.channels() } else { 2 }];
        match bed {
            true => m.render_bed(p, s, 48_064, &mut x, &r.assets, &Rig::opts()),
            false => m.render(p, s, 48_064, &mut x, &r.assets, &Rig::opts()),
        };
        let b = m.work();
        std::array::from_fn(|k| b[k] - a[k])
    };
    // three tracks go to the main output, and one bus
    let ways = 3 + 1;
    assert_eq!(count(&s, &p, false), [100, 0, 100 * ways]);
    assert_eq!(count(&s, &p, true), [100, 0, 100 * ways]);
    // a bed of three pairs: three strips, and what is placed in front takes one pair of each way
    let mut r2 = busy();
    r2.seq_mut().main_format = Surround51;
    let (p, s) = r2.snap();
    assert_eq!(count(&s, &p, false), [300, 100 * 3, 100 * ways]);
    // one that is behind takes the pair of the surrounds only
    r2.strip(2, &[("pan_depth", 100.0)]);
    let (p, s) = r2.snap();
    assert_eq!(count(&s, &p, false)[1], 100 * 3);
    r2.strip(2, &[("pan_depth", 0.0), ("lfe", 0.0)]);
    let (p, s) = r2.snap();
    assert_eq!(count(&s, &p, false)[1], 100 * 5);
}
#[test]
fn a_timeline_inside_another_gives_its_stereo() {
    let n = SR as usize / 2;
    let mut r = Rig::new(1);
    let m = r.media(2, stereo_noise(4, 0.1, n * 3));
    r.clip(0, m, 0.0, 1.0, 0.0);
    r.seq_mut().main_format = Surround51;
    r.strip(0, &[("pan_depth", 100.0), ("lfe", 0.0)]);
    let alone = r.render(0, n);
    let inner = r.seq;
    let outer = Sequence { id: 2, rate: pn_base::FrameRate::new(25, 1), audio: vec![Arc::new(Track { id: 900, kind: TrackKind::Audio, ..Default::default() })], ..Default::default() };
    r.p.add_sequence(outer);
    r.seq = 2;
    let id = r.p.new_id();
    let c = Clip { id, kind: ClipKind::Compound, sequence: inner, dur: Time::from_secs(1.0), ..Default::default() };
    r.track_mut(0).clips.push(Arc::new(c));
    assert!(max_diff(&r.render(0, n), &alone) < 1e-6 && peak(&alone) > 0.05);
}
#[test]
fn one_gain_for_all_channels() {
    // quiet everywhere, a loud burst on one channel: what is beside it goes down by as much, whichever channel it is
    let n = SR as usize;
    let make = |loud: usize, dyn_set: &[(&str, f32)]| -> Vec<f32> {
        let mut r = Rig::new(3);
        r.seq_mut().main_format = Surround71;
        let quiet = r.mono(sine(997.0, 0.02, n * 2));
        let burst = r.mono(sine(400.0, 0.9, n * 2));
        // a bit of the quiet one everywhere: in front, at the sides, behind
        for (t, d) in [(0, -100.0), (1, 100.0)] {
            r.clip(t, quiet, 0.0, 1.5, 0.0);
            r.strip(t, &[("pan_depth", d)]);
        }
        r.clip(2, burst, 0.5, 0.6, 0.0);
        let (pan, depth, div, lfe, vol) = match loud {
            0 => (-100.0, -100.0, 100.0, -100.0, 0.0),
            2 => (0.0, -100.0, 0.0, -100.0, 0.0),
            5 => (100.0, 0.0, 100.0, -100.0, 0.0),
            _ => (-100.0, 100.0, 100.0, -100.0, 0.0),
        };
        r.strip(2, &[("pan", pan), ("pan_depth", depth), ("divergence", div), ("lfe", lfe), ("volume", vol)]);
        r.master(dyn_set);
        bed(&r, 0, n * 12 / 10)
    };
    let level = |x: &[f32], k: usize, t: f64| { let a = (t * SR as f64) as usize; rms(&channel(&x[a * 8..(a + 4800) * 8], 8, k)) };
    for set in [&[("comp_on", 1.0), ("comp_threshold", -20.0), ("comp_ratio", 10.0), ("comp_knee", 0.0)][..], &[("lim_on", 1.0), ("lim_ceiling", -12.0)][..]] {
        for loud in [0usize, 2, 5, 6] {
            let x = make(loud, set);
            // (Rrs has nothing but the quiet tone, whichever is loud but 6 and 7; L has it when 5 or 6 is)
            let still = if loud == 6 { 1 } else { 7 };
            let (before, during) = (level(&x, still, 0.2), level(&x, still, 0.85));
            assert!(during < before * 0.7, "{set:?}: {loud} is loud, {still} goes from {before} to {during}");
            let other = if loud == 6 { 0 } else { 6 };
            let g = level(&x, other, 0.85) / level(&x, other, 0.2);
            assert!((g - during / before).abs() < 0.02, "{set:?} {loud}: {g} and {}", during / before);
        }
    }
    // a limiter holds every channel
    let x = make(6, &[("lim_on", 1.0), ("lim_ceiling", -12.0)]);
    let most = 10f32.powf(-12.0 / 20.0);
    assert!(peak(&x) <= most * 1.001 && peak(&x) > most * 0.8, "{}", peak(&x));
}
#[test]
fn meters_of_a_bed_are_of_all_its_channels() {
    let n = SR as usize * 2;
    let mut r = Rig::new(1);
    r.seq_mut().main_format = Surround51;
    let m = r.mono(sine(1000.0, 0.25, n * 2));
    r.clip(0, m, 0.0, 3.0, 0.0);
    r.strip(0, &[("pan", 100.0), ("pan_depth", 100.0), ("lfe", -6.0)]);
    let (p, s) = r.snap();
    let mut mix = Mixer::new(SR);
    let mut x = vec![0.0; n * 2];
    let f = mix.render(&p, &s, 0, &mut x, &r.assets, &Rig::opts()).clone();
    let a = 0.25 * SQRT_2 as f32;
    assert_eq!(f.bed.channels, 6);
    assert!((f.bed.peak[5] - a).abs() < 1e-3 && f.bed.peak[0] == 0.0 && f.bed.peak[2] == 0.0 && (f.bed.peak[3] - 0.25 * 10f32.powf(-0.3)).abs() < 1e-3, "{:?}", f.bed);
    // -3 dB of it in the stereo, and it counts by 1.41 in the loudness
    assert!((f.master.peak[1] - 0.25).abs() < 1e-3 && f.master.peak[0] < 1e-6, "{:?}", f.master.peak);
    let one = pn_audio::analysis::measure::measure(&x.iter().map(|v| v * SQRT_2 as f32).collect::<Vec<_>>(), SR).loudness.integrated;
    assert!((f.loudness.integrated - one - 10.0 * 1.41f32.log10()).abs() < 0.03, "{} and {one}", f.loudness.integrated);
    let d = pn_audio::analysis::measure::measure_bed(&p, &s, SR, (0, n as i64), &r.assets, &mut |_| true).unwrap();
    assert!((d.all.loudness.integrated - f.loudness.integrated).abs() < 0.02 && (d.channels[5].peak - 20.0 * a.log10()).abs() < 0.01 && (d.channels[5].kept_stereo - 1.0).abs() < 1e-3 && (d.channels[5].kept_mono - 1.0).abs() < 1e-3, "{d:?}");
    assert!(d.channels[3].kept_stereo == 0.0 && (d.stereo.peak - 20.0 * 0.25f32.log10()).abs() < 0.01 && (d.mono.peak - d.stereo.peak + 6.02).abs() < 0.02);
}
#[test]
fn what_stereo_and_mono_lose_is_found() {
    // the same sound against itself: behind on the left, turned over in front on the left; and L against R
    let n = SR as usize;
    let mut r = Rig::new(2);
    r.seq_mut().main_format = Surround51;
    let m = r.mono(sine(440.0, 0.2, n * 2));
    r.clip(0, m, 0.0, 1.5, 0.0);
    r.clip(1, m, 0.0, 1.5, 0.0);
    r.strip(0, &[("pan", -100.0), ("pan_depth", 100.0)]);
    r.strip(1, &[("pan", -100.0), ("phase", 1.0), ("volume", -3.01)]);
    let (p, s) = r.snap();
    let d = pn_audio::analysis::measure::measure_bed(&p, &s, SR, (4800, n as i64), &r.assets, &mut |_| true).unwrap();
    assert!(d.channels[0].kept_stereo < 0.01 && d.channels[4].kept_stereo < 0.01 && d.stereo.peak < -60.0, "{d:?}");
    r.strip(0, &[("pan", -100.0), ("pan_depth", -100.0)]);
    r.strip(1, &[("pan", 100.0), ("volume", 0.0)]);
    let (p, s) = r.snap();
    let d = pn_audio::analysis::measure::measure_bed(&p, &s, SR, (4800, n as i64), &r.assets, &mut |_| true).unwrap();
    assert!((d.channels[0].kept_stereo - 1.0).abs() < 0.01 && d.channels[0].kept_mono < 0.01 && d.channels[1].kept_mono < 0.01 && d.mono.peak < -60.0, "{d:?}");
}
fn bed_bus(r: &mut Rig, f: ChannelFormat, out: Id) -> Id {
    let id = bus(r, out);
    r.seq_mut().bus_mut(id).unwrap().feed.format = f;
    id
}
#[test]
fn a_bus_of_more_channels_is_the_main_output_once_more() {
    let n = SR as usize / 2;
    // three tracks in different places of the room
    let make = |main: ChannelFormat, of: Option<ChannelFormat>| -> Rig {
        let mut r = Rig::new(3);
        r.seq_mut().main_format = main;
        for (t, (pan, depth, div, lfe)) in [(-40.0, -100.0, 30.0, -100.0), (70.0, 100.0, 100.0, -6.0), (10.0, 20.0, 0.0, -100.0)].into_iter().enumerate() {
            let m = r.media(2, stereo_noise(t as u64 + 2, 0.1, n * 3));
            r.clip(t, m, 0.0, 1.0, 0.0);
            r.strip(t, &[("pan", pan), ("pan_depth", depth), ("divergence", div), ("lfe", lfe)]);
        }
        if let Some(f) = of {
            let id = bed_bus(&mut r, f, 0);
            (0..3).for_each(|t| r.track_mut(t).feed.out = id);
        }
        r
    };
    for f in [Surround51, Surround71] {
        let direct = bed(&make(f, None), 4800, n);
        let by_bus = bed(&make(f, Some(f)), 4800, n);
        assert!(max_diff(&direct, &by_bus) < 1e-6, "{f:?}: {}", max_diff(&direct, &by_bus));
        assert!((0..f.channels()).all(|k| peak(&channel(&direct, f.channels(), k)) > 0.005), "something everywhere");
        // into stereo: the stereo that the main output of that format makes
        let down = make(f, None).render(4800, n);
        assert!(max_diff(&down, &make(Stereo, Some(f)).render(4800, n)) < 1e-6, "{f:?}");
    }
    // 5.1 in 7.1: its channels, the rear ones silent; 7.1 in 5.1: both pairs of surrounds 3 dB down in one
    let x = bed(&make(Surround71, Some(Surround51)), 4800, n);
    let y = bed(&make(Surround51, None), 4800, n);
    assert!((0..6).all(|k| max_diff(&channel(&x, 8, k), &channel(&y, 6, k)) < 1e-6) && (6..8).all(|k| peak(&channel(&x, 8, k)) == 0.0));
    let x = bed(&make(Surround51, Some(Surround71)), 4800, n);
    let y = bed(&make(Surround71, None), 4800, n);
    for k in 4..6 {
        let want: Vec<f32> = channel(&y, 8, k).iter().zip(&channel(&y, 8, k + 2)).map(|(a, b)| (a + b) * std::f32::consts::FRAC_1_SQRT_2).collect();
        assert!(max_diff(&channel(&x, 6, k), &want) < 1e-6);
    }
    // with everything on the bus: it is what the main output does with the same strip
    let strip = [("volume", -4.0), ("eq_on", 1.0), ("eq2_gain", 6.0), ("comp_on", 1.0), ("comp_threshold", -30.0), ("lim_on", 1.0), ("lim_ceiling", -14.0), ("width", 60.0), ("pan", 20.0)];
    let mut on_main = make(Surround71, None);
    on_main.master(&strip);
    let mut on_bus = make(Surround71, Some(Surround71));
    let id = on_bus.seq_mut().buses[0].id;
    for (k, v) in strip {
        on_bus.seq_mut().bus_mut(id).unwrap().audio.set_f(schemas::track_audio(), k, v).unwrap();
    }
    // (the limiter of a bus is in front of its fader, that of the main output behind it: without it they are the same)
    for r in [&mut on_main, &mut on_bus] {
        let set = |p: &mut ParamSet| p.set_f(schemas::track_audio(), "lim_on", 0.0).unwrap();
        set(&mut r.seq_mut().master);
        if let Some(b) = r.seq_mut().buses.first().map(|b| b.id) {
            set(&mut r.seq_mut().bus_mut(b).unwrap().audio);
        }
    }
    let (a, b) = (bed(&on_main, 24_000, n), bed(&on_bus, 24_000, n));
    assert!(max_diff(&a, &b) < 2e-4, "{}", max_diff(&a, &b));
}
#[test]
fn sends_to_and_from_a_bus_of_more_channels() {
    let n = SR as usize / 4;
    let mut r = Rig::new(1);
    let x = stereo_noise(4, 0.1, n * 4);
    let m = r.media(2, x.clone());
    r.clip(0, m, 0.0, 0.9, 0.0);
    r.seq_mut().main_format = Surround51;
    let a = bed_bus(&mut r, Surround51, 0);
    // a send goes to L and R of it, wherever the track is
    let id = r.p.new_id();
    r.track_mut(0).feed.sends_only = true;
    r.track_mut(0).feed.sends.push(SendTo { id, bus: a, ..Default::default() });
    r.strip(0, &[("pan_depth", 100.0)]);
    let y = bed(&r, 4800, n);
    let front: Vec<f32> = y.chunks(6).flat_map(|f| [f[0], f[1]]).collect();
    assert!(max_diff(&front, &x[9600..9600 + 2 * n]) < 1e-6 && (2..6).all(|k| peak(&channel(&y, 6, k)) == 0.0));
    // what its own send takes is the stereo of it
    let b = bus(&mut r, 0);
    r.track_mut(0).feed.sends_only = false;
    r.track_mut(0).feed.sends.clear();
    r.track_mut(0).feed.out = a;
    let id = r.p.new_id();
    let f = &mut r.seq_mut().bus_mut(a).unwrap().feed;
    f.sends_only = true;
    f.sends.push(SendTo { id, bus: b, ..Default::default() });
    let y = bed(&r, 4800, n);
    let front: Vec<f32> = y.chunks(6).flat_map(|f| [f[0], f[1]]).collect();
    let want: Vec<f32> = x[9600..9600 + 2 * n].iter().map(|v| v * std::f32::consts::FRAC_1_SQRT_2).collect();
    assert!(max_diff(&front, &want) < 1e-6, "{}", max_diff(&front, &want));
    // in front of its fader too
    let bus = r.seq_mut().bus_mut(a).unwrap();
    bus.feed.sends[0].params.set_f(schemas::send(), "pre", 1.0).unwrap();
    bus.audio.set_f(schemas::track_audio(), "volume", -100.0).unwrap();
    let y = bed(&r, 4800, n);
    let front: Vec<f32> = y.chunks(6).flat_map(|f| [f[0], f[1]]).collect();
    assert!(max_diff(&front, &want) < 1e-6, "{}", max_diff(&front, &want));
}
#[test]
fn a_mono_bus_is_one_channel() {
    let n = SR as usize / 4;
    let mut r = Rig::new(1);
    let x = stereo_noise(4, 0.1, n * 4);
    let m = r.media(2, x.clone());
    r.clip(0, m, 0.0, 0.9, 0.0);
    let a = bed_bus(&mut r, Mono, 0);
    r.track_mut(0).feed.out = a;
    let y = r.render(4800, n);
    let want: Vec<f32> = x[9600..9600 + 2 * n].chunks(2).flat_map(|f| [0.5 * (f[0] + f[1]); 2]).collect();
    assert!(max_diff(&y, &want) < 1e-6 && y.chunks(2).all(|f| f[0] == f[1]));
    // panned it is a point
    r.seq_mut().bus_mut(a).unwrap().audio.set_f(schemas::track_audio(), "pan", 100.0).unwrap();
    let y = r.render(4800, n);
    assert!(y.chunks(2).all(|f| f[0].abs() < 1e-6) && peak(&y) > 0.1);
}
#[test]
fn a_strip_goes_to_the_channels_that_are_named() {
    let n = SR as usize / 4;
    let mut r = Rig::new(1);
    let x = stereo_noise(4, 0.1, n * 4);
    let m = r.media(2, x.clone());
    r.clip(0, m, 0.0, 0.9, 0.0);
    // (the panner is somewhere else)
    r.strip(0, &[("pan_depth", 40.0), ("divergence", 20.0), ("lfe", 0.0)]);
    let x = &x[9600..9600 + 2 * n];
    for f in [Surround51, Surround71] {
        r.seq_mut().main_format = f;
        let c = f.channels();
        for to in BED_CHANNELS.into_iter().skip(1) {
            r.track_mut(0).feed.channels = to;
            let y = bed(&r, 4800, n);
            let pair = match to {
                BedChannels::Front => Some(0),
                BedChannels::Surround => Some(4),
                BedChannels::Rear => Some(if c == 8 { 6 } else { 4 }),
                _ => None,
            };
            let one = match to { BedChannels::Center => Some(2), BedChannels::Lfe => Some(3), _ => None };
            for k in 0..c {
                let want: Vec<f32> = match (pair, one) {
                    (Some(p), _) if k == p || k == p + 1 => x.iter().skip(k - p).step_by(2).copied().collect(),
                    (_, Some(o)) if k == o => x.chunks(2).map(|f| 0.5 * (f[0] + f[1])).collect(),
                    _ => vec![0.0; n],
                };
                assert!(max_diff(&channel(&y, c, k), &want) < 1e-6, "{f:?} {to:?} channel {k}");
            }
        }
    }
    // in stereo it says nothing
    r.seq_mut().main_format = Stereo;
    r.track_mut(0).feed.channels = BedChannels::Lfe;
    let y = r.render(4800, n);
    assert!(max_diff(&y, x) < 1e-6);
}
#[test]
fn a_bus_changes_its_format_while_it_plays() {
    let n = 9600;
    let mut r = Rig::new(1);
    let m = r.mono(sine(200.0, 0.3, SR as usize * 4));
    r.clip(0, m, 0.0, 4.0, 0.0);
    let a = bus(&mut r, 0);
    r.track_mut(0).feed.out = a;
    r.strip(0, &[("pan_depth", 100.0)]);
    let mut mix = Mixer::new(SR);
    let (mut all, mut at) = (vec![], 0i64);
    for f in [Stereo, Surround51, Surround71, Mono, Surround51, Stereo] {
        r.seq_mut().bus_mut(a).unwrap().feed.format = f;
        let (p, s) = r.snap();
        let mut x = vec![0.0; n * 2];
        mix.render(&p, &s, at, &mut x, &r.assets, &Rig::opts());
        at += n as i64;
        let fresh = r.render(at - 2400, 2400);
        assert!(max_diff(&x[(n - 2400) * 2..], &fresh) < 1e-5, "{f:?}: {}", max_diff(&x[(n - 2400) * 2..], &fresh));
        all.extend(x);
    }
    let own = jump(&sine(200.0, 0.3, 4800));
    assert!(jump(&left(&all)) < own * 1.25, "{} of {own}", jump(&left(&all)));
    // a track that goes from a bus of two channels to one of more, and back
    let b = bus(&mut r, 0);
    r.seq_mut().bus_mut(b).unwrap().feed.format = Surround51;
    r.seq_mut().bus_mut(a).unwrap().feed.format = Stereo;
    let mut mix = Mixer::new(SR);
    let (mut all, mut at) = (vec![], 0i64);
    for out in [a, b, a, 0, b, 0] {
        r.track_mut(0).feed.out = out;
        let (p, s) = r.snap();
        let mut x = vec![0.0; n * 2];
        mix.render(&p, &s, at, &mut x, &r.assets, &Rig::opts());
        at += n as i64;
        let fresh = r.render(at - 2400, 2400);
        assert!(max_diff(&x[(n - 2400) * 2..], &fresh) < 1e-4, "{out}: {}", max_diff(&x[(n - 2400) * 2..], &fresh));
        all.extend(x);
    }
    assert!(jump(&left(&all)) < own * 1.4, "{} of {own}", jump(&left(&all)));
}
/// Tracks of 5.1 and 7.1 keep their channels where they go into more than two, to the sample, with one strip for all of them; in a stereo main output they
/// are folded down as ever, and what a track of two channels plays is no different on them.
#[test]
fn tracks_of_more_channels_keep_them() {
    let n = SR as usize / 2;
    let many = |ch: usize, seed: u64| -> Vec<f32> {
        let each: Vec<Vec<f32>> = (0..ch).map(|k| noise(seed + k as u64, 0.05 + 0.02 * k as f32, 4 * n)).collect();
        (0..4 * n).flat_map(|i| each.iter().map(move |c| c[i]).collect::<Vec<_>>()).collect()
    };
    for (f, ch) in [(Surround51, 6usize), (Surround71, 8)] {
        let mut r = Rig::new(2);
        let x = many(ch, 10);
        let m = r.media(ch as u32, x.clone());
        r.clip(0, m, 0.0, 1.8, 0.0);
        r.track_mut(0).feed.format = f;
        let part = &x[4800 * ch..(4800 + n) * ch];
        // stereo: Lo/Ro of it (BS.775), and a mixer that never knew of more says the same to the bit
        let two = r.render(4800, n);
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let want: Vec<f32> = part.chunks(ch).flat_map(|c| { let more = if ch == 8 { [c[6], c[7]] } else { [0.0; 2] }; [c[0] + h * (c[2] + c[4] + more[0]), c[1] + h * (c[2] + c[5] + more[1])] }).collect();
        assert!(max_diff(&two, &want) < 1e-5, "{f:?}: {}", max_diff(&two, &want));
        // its own bed: every channel where it was; the panner has no say, the fader has
        r.seq_mut().main_format = f;
        assert!(max_diff(&bed(&r, 4800, n), part) < 1e-6, "{f:?}: {}", max_diff(&bed(&r, 4800, n), part));
        assert!(max_diff(&r.render(4800, n), &want) < 1e-5, "{f:?}: its stereo");
        r.strip(0, &[("pan_depth", 100.0), ("divergence", 0.0), ("lfe", 0.0), ("volume", -6.0)]);
        let half: Vec<f32> = part.iter().map(|v| v * 10f32.powf(-0.3)).collect();
        assert!(max_diff(&bed(&r, 4800, n), &half) < 1e-5);
        // the same EQ on every pair: what a track of two channels makes of it
        r.strip(0, &[("volume", 0.0), ("eq_on", 1.0), ("eq2_gain", 9.0), ("eq5_gain", -7.0)]);
        let y = bed(&r, 4800, n);
        for k in 0..ch / 2 {
            let mut one = Rig::new(1);
            let pair: Vec<f32> = x.chunks(ch).flat_map(|c| [c[2 * k], c[2 * k + 1]]).collect();
            let m = one.media(2, pair);
            one.clip(0, m, 0.0, 1.8, 0.0);
            one.strip(0, &[("eq_on", 1.0), ("eq2_gain", 9.0), ("eq5_gain", -7.0)]);
            let want = one.render(4800, n);
            let got: Vec<f32> = y.chunks(ch).flat_map(|c| [c[2 * k], c[2 * k + 1]]).collect();
            assert!(max_diff(&got, &want) < 1e-5, "{f:?} pair {k}: {}", max_diff(&got, &want));
        }
        r.strip(0, &[("eq_on", 0.0)]);
        // a send takes the stereo of it
        let back = bus(&mut r, 0);
        let id = r.p.new_id();
        r.track_mut(0).feed.sends_only = true;
        r.track_mut(0).feed.sends.push(SendTo { id, bus: back, ..Default::default() });
        let y = bed(&r, 4800, n);
        let front: Vec<f32> = y.chunks(ch).flat_map(|c| [c[0], c[1]]).collect();
        assert!(max_diff(&front, &want) < 1e-5 && peak(&channel(&y, ch, 4)) == 0.0, "{}", max_diff(&front, &want));
        r.track_mut(0).feed.sends_only = false;
        r.track_mut(0).feed.sends.clear();
        // stereo and mono on it are L and R; what the clip chose for itself too
        r.track_mut(1).feed.format = f;
        let s = r.media(2, stereo_noise(3, 0.1, 4 * n));
        r.clip(1, s, 0.0, 1.8, 0.0);
        r.track_mut(0).muted = true;
        let y = bed(&r, 4800, n);
        assert!(max_diff(&y.chunks(ch).flat_map(|c| [c[0], c[1]]).collect::<Vec<_>>(), &stereo_noise(3, 0.1, 4 * n)[9600..9600 + 2 * n]) < 1e-6 && (2..ch).all(|k| peak(&channel(&y, ch, k)) == 0.0));
        // certain channels: it is two channels again
        r.track_mut(0).muted = false;
        r.track_mut(1).muted = true;
        r.track_mut(0).feed.channels = BedChannels::Surround;
        let y = bed(&r, 4800, n);
        let got: Vec<f32> = y.chunks(ch).flat_map(|c| [c[4], c[5]]).collect();
        assert!(max_diff(&got, &want) < 1e-5 && peak(&channel(&y, ch, 0)) == 0.0);
    }
    // 7.1 into 5.1: the two pairs of surrounds are one; 5.1 into 7.1: those at the sides
    let mut r = Rig::new(1);
    let x = many(8, 40);
    let m = r.media(8, x.clone());
    r.clip(0, m, 0.0, 1.8, 0.0);
    r.track_mut(0).feed.format = Surround71;
    r.seq_mut().main_format = Surround51;
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let want: Vec<f32> = x[4800 * 8..(4800 + n) * 8].chunks(8).flat_map(|c| [c[0], c[1], c[2], c[3], h * (c[4] + c[6]), h * (c[5] + c[7])]).collect();
    assert!(max_diff(&bed(&r, 4800, n), &want) < 1e-5);
    r.track_mut(0).feed.format = Surround51;
    r.seq_mut().main_format = Surround71;
    let want: Vec<f32> = x[4800 * 8..(4800 + n) * 8].chunks(8).flat_map(|c| [c[0], c[1], c[2], c[3], c[4], c[5], 0.0, 0.0]).collect();
    assert!(max_diff(&bed(&r, 4800, n), &want) < 1e-6);
}
#[test]
fn a_strip_of_more_channels_turns_them_together() {
    // Ls is loud for a moment: the centre goes down by as much, through the compressor and through the limiter
    let n = SR as usize * 2;
    let quiet = sine(997.0, 0.02, n);
    let loud = sine(400.0, 0.8, n);
    let x: Vec<f32> = (0..n).flat_map(|i| [0.0, 0.0, quiet[i], 0.0, if (24_000..48_000).contains(&i) { loud[i] } else { 0.0 }, 0.0]).collect();
    for set in [&[("comp_on", 1.0), ("comp_threshold", -20.0), ("comp_ratio", 10.0), ("comp_knee", 0.0)][..], &[("lim_on", 1.0), ("lim_ceiling", -20.0)][..]] {
        let mut r = Rig::new(1);
        let m = r.media(6, x.clone());
        r.clip(0, m, 0.0, 1.9, 0.0);
        r.track_mut(0).feed.format = Surround51;
        r.seq_mut().main_format = Surround51;
        r.strip(0, set);
        let y = bed(&r, 0, SR as usize);
        let of = |k: usize, a: usize, b: usize| rms(&channel(&y[a * 6..b * 6], 6, k));
        let (c, ls) = (of(2, 36_000, 45_600) / (0.02 / SQRT_2), of(4, 36_000, 45_600) / (0.8 / SQRT_2));
        assert!(ls < 0.4 && (c / ls - 1.0).abs() < 0.03, "{set:?}: {c} and {ls}");
        assert!((of(2, 9600, 19_200) / (0.02 / SQRT_2) - 1.0).abs() < 0.01, "{set:?}: before it is what it was");
    }
}
#[test]
fn a_track_begins_to_keep_its_channels_while_it_plays() {
    let n = 9600;
    let s = sine(200.0, 0.2, SR as usize * 4);
    let x: Vec<f32> = s.iter().flat_map(|v| [*v; 6]).collect();
    let mut r = Rig::new(1);
    let m = r.media(6, x);
    r.clip(0, m, 0.0, 4.0, 0.0);
    r.seq_mut().main_format = Surround51;
    let (mut mix, mut at, mut all) = (Mixer::new(SR), 0i64, vec![]);
    for (f, keep) in [(Stereo, 0), (Surround51, 0), (Surround51, 1), (Surround71, 0), (Stereo, 0)] {
        r.track_mut(0).feed.format = f;
        r.strip(0, &[("volume", -keep as f32)]);
        let (p, q) = r.snap();
        let mut y = vec![0.0; n * 6];
        mix.render_bed(&p, &q, at, &mut y, &r.assets, &Rig::opts());
        at += n as i64;
        let fresh = bed(&r, at - 2400, 2400);
        assert!(max_diff(&y[(n - 2400) * 6..], &fresh) < 1e-4, "{f:?}: {}", max_diff(&y[(n - 2400) * 6..], &fresh));
        all.extend(y);
    }
    let own = jump(&s[..4800]) * 2.5;
    for k in 0..6 {
        assert!(jump(&channel(&all, 6, k)[480..]) < own * 1.3, "channel {k}: {} of {own}", jump(&channel(&all, 6, k)[480..]));
    }
}
/// ITU-R BS.1770-4, annex 3: loudspeakers from 60 to 120 degrees beside the listener weigh 1.41 (+1.5 dB), those behind 120 degrees 1.00. Of 7.1 these are the pair at the
/// sides (Lss Rss, 90 degrees) and the one behind (Lrs Rrs, 135 degrees).
#[test]
fn the_pair_behind_weighs_as_bs_1770_says() {
    assert_eq!(pn_audio::loudness::weights(8), [1.0, 1.0, 1.0, 0.0, 1.41, 1.41, 1.0, 1.0]);
    assert_eq!(pn_audio::loudness::weights(6), [1.0, 1.0, 1.0, 0.0, 1.41, 1.41]);
}
/// Every channel of every main output by itself, in the live meters and in the measuring of the whole: a tone of -20 dBFS counts -23.01 LUFS in front and
/// behind, 1.49 dB more at the sides, and nothing in the LFE (BS.1770-4, annex 1 and table 5 of annex 3: M+030, M+000, M+110 of 5.1, M+090 and M+135 of 7.1).
#[test]
fn every_channel_of_a_main_output_counts_what_its_loudspeaker_does() {
    let n = SR as usize * 4;
    let tone = sine(997.0, 0.1, n);
    for (f, want) in [(Surround51, &[1.0f64, 1.0, 1.0, 0.0, 1.41, 1.41][..]), (Surround71, &[1.0, 1.0, 1.0, 0.0, 1.41, 1.41, 1.0, 1.0])] {
        for (k, w) in want.iter().enumerate() {
            let mut r = Rig::new(1);
            r.seq_mut().main_format = f;
            // a file of so many channels with the tone in one of them, on a track that keeps its channels
            let mut x = vec![0.0f32; n * f.channels()];
            tone.iter().enumerate().for_each(|(i, v)| x[i * f.channels() + k] = *v);
            let m = r.media(f.channels() as u32, x);
            r.clip(0, m, 0.0, 4.0, 0.0);
            r.track_mut(0).feed.format = f;
            let (p, s) = r.snap();
            let d = pn_audio::analysis::measure::measure_bed(&p, &s, SR, (0, n as i64), &r.assets, &mut |_| true).unwrap();
            let mut mix = Mixer::new(SR);
            let mut y = vec![0.0; n * 2];
            let live = mix.render(&p, &s, 0, &mut y, &r.assets, &Rig::opts()).clone();
            let name = pn_audio::bed::names(f)[k];
            for (how, got) in [("measured", d.all.loudness.integrated as f64), ("live", live.loudness.integrated as f64)] {
                if *w == 0.0 {
                    assert!(got < -100.0, "{f:?} {name}, {how}: {got}");
                } else {
                    let want = -23.01 + 10.0 * w.log10();
                    assert!((got - want).abs() < 0.05, "{f:?} {name}, {how}: {got}, {want:.2} by the table");
                }
            }
        }
    }
}
/// The same of the main outputs of one and two channels: each of two counts 1, and a mono one is the one channel that a file of it has.
#[test]
fn a_main_output_of_two_channels_counts_both_of_them() {
    let n = SR as usize * 4;
    let tone = sine(997.0, 0.1, n);
    for (f, side, want) in [(Stereo, 0, -23.01), (Stereo, 1, -23.01), (Stereo, 2, -20.0), (Mono, 2, -23.01)] {
        let mut r = Rig::new(1);
        r.seq_mut().main_format = f;
        let x = tone.iter().flat_map(|v| [if side == 1 { 0.0 } else { *v }, if side == 0 { 0.0 } else { *v }]).collect();
        let m = r.media(2, x);
        r.clip(0, m, 0.0, 4.0, 0.0);
        let (p, s) = r.snap();
        let mut y = vec![0.0; n * 2];
        let live = Mixer::new(SR).render(&p, &s, 0, &mut y, &r.assets, &Rig::opts()).loudness.integrated;
        assert!((live as f64 - want).abs() < 0.05, "{f:?}, side {side}: {live} and {want}");
    }
}
