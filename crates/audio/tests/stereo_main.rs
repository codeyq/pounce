//! The stereo main output is what it always was: a timeline with everything that stands between a clip and the output, against samples of what it was
//! before main outputs had more channels (2026-11-30; that day it was the same to the bit).
mod common;
use common::*;
use pn_audio::Mixer;
use pn_base::{Id, Time};
use pn_model::*;
use std::sync::Arc;

fn bits(x: &[f32]) -> u64 {
    x.iter().fold(0xcbf2_9ce4_8422_2325, |h, v| (h ^ v.to_bits() as u64).wrapping_mul(0x100_0000_01b3))
}
fn fx(r: &mut Rig, kind: &str, set: &[(&str, f32)]) -> Effect {
    let mut e = Effect::new(r.p.new_id(), kind);
    for (k, v) in set {
        e.params.set_f(schemas::audio_fx(kind).unwrap(), k, *v).unwrap();
    }
    e
}
/// Four tracks with strips, effects, automation, ducking and keys; two buses, one with an effect and one that gets sends before and behind the fader;
/// a group; a main output with strip, effect and limiter.
pub fn everything() -> Rig {
    let mut r = Rig::new(4);
    let n = SR as usize * 3;
    let a = r.media(2, music(3, n));
    let b = r.media(2, stereo_noise(5, 0.08, n));
    let c = r.mono(sine(330.0, 0.2, n));
    let d = r.media(2, music(9, n));
    for (t, m) in [a, b, c, d].into_iter().enumerate() {
        r.clip(t, m, 0.0, 1.6, 0.0);
        r.clip(t, m, 1.6, 1.0, 0.3);
    }
    r.strip(0, &[("volume", -3.0), ("pan", 20.0), ("eq_on", 1.0), ("eq2_gain", 4.0), ("comp_on", 1.0)]);
    r.strip(1, &[("width", 60.0), ("gate_on", 1.0), ("lim_on", 1.0), ("pan", -70.0)]);
    r.strip(2, &[("phase", 1.0), ("duck_on", 1.0), ("duck_source", 0.0)]);
    r.strip(3, &[("width", 150.0), ("volume", 2.0)]);
    let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
    r.track_mut(3).audio.set_keys(schemas::track_audio(), "pan", vec![key(0.2, -60.0), key(1.5, 80.0)]).unwrap();
    r.track_mut(3).audio.set_keys(schemas::track_audio(), "volume", vec![key(0.0, 0.0), key(1.0, -9.0), key(2.0, 1.0)]).unwrap();
    let e = fx(&mut r, "reverb", &[]);
    let x = fx(&mut r, "delay", &[]);
    let bus = |r: &mut Rig, fx: Vec<Effect>, out: Id| -> Id {
        let id = r.p.new_id();
        r.seq_mut().buses.push(Arc::new(Bus { id, afx: fx, feed: Feed { out, ..Default::default() }, ..Default::default() }));
        id
    };
    let sub = bus(&mut r, vec![], 0);
    let wet = bus(&mut r, vec![e], sub);
    r.track_mut(1).feed.out = sub;
    for (t, pre) in [(0, 0.0), (2, 1.0)] {
        let id = r.p.new_id();
        let mut s = SendTo { id, bus: wet, ..Default::default() };
        s.params.set_f(schemas::send(), "level", -8.0).unwrap();
        s.params.set_f(schemas::send(), "pre", pre).unwrap();
        s.params.set_f(schemas::send(), "pan", 30.0).unwrap();
        r.track_mut(t).feed.sends.push(s);
    }
    let g = r.p.new_id();
    let mut v = Vca { id: g, ..Default::default() };
    v.params.set_f(schemas::vca(), "volume", -2.0).unwrap();
    r.seq_mut().vcas.push(v);
    r.track_mut(3).feed.vca = g;
    r.seq_mut().bus_mut(sub).unwrap().audio.set_f(schemas::track_audio(), "pan", -10.0).unwrap();
    r.seq_mut().master_fx.push(x);
    r.master(&[("volume", -1.0), ("width", 90.0), ("eq_on", 1.0), ("eq3_gain", -3.0), ("comp_on", 1.0), ("lim_on", 1.0), ("lim_ceiling", -6.0)]);
    r
}
#[test]
fn the_stereo_main_is_what_it_was() {
    let r = everything();
    let n = SR as usize * 2;
    let x = r.render(0, n);
    assert!(peak(&x) > 0.2, "{}", peak(&x));
    let y = r.render_blocks(12_345, 48_000, &[512, 77, 1024]);
    // while it plays, edited: a track is muted, a bus goes, an effect comes to the main output
    let mut m = Mixer::new(SR);
    let (p, s) = r.snap();
    let mut z = vec![0.0; 2 * 60_000];
    let (a, rest) = z.split_at_mut(2 * 20_000);
    let (b, c) = rest.split_at_mut(2 * 20_000);
    m.render(&p, &s, 0, a, &r.assets, &Rig::opts());
    let mut e = everything();
    e.track_mut(0).muted = true;
    let gone = e.seq_mut().buses[1].id;
    e.seq_mut().remove_bus(gone);
    let (p, s) = e.snap();
    m.render(&p, &s, 20_000, b, &r.assets, &Rig::opts());
    let mut x2 = fx(&mut e, "chorus", &[]);
    x2.id = 4711;
    e.seq_mut().master_fx.push(x2);
    let (p, s) = e.snap();
    m.render(&p, &s, 40_000, c, &r.assets, &Rig::opts());
    let some: Vec<f32> = [&x, &y, &z].into_iter().flat_map(|v| v.iter().skip(1500).step_by(4001).copied()).collect();
    println!("{:?}\n{some:?}", [bits(&x), bits(&y), bits(&z)]);
    assert_eq!(some.len(), WAS.len());
    for (k, (a, b)) in some.iter().zip(&WAS).enumerate() {
        assert!((a - b).abs() < 2e-5, "sample {k}: {a}, it was {b}");
    }
}
#[rustfmt::skip]
const WAS: [f32; 102] = [
    -0.124697104, 0.066062815, -0.048024416, -0.04177222, -0.056572314, 0.014155513, 0.040570304, -0.034372944, -0.001792509, 0.02060431,
    0.06898902, 0.0045742574, -0.16571015, 0.05817165, -0.09172105, -0.04124518, 0.053105995, -0.04415057, -0.0036980885, -0.038257286,
    -0.0069997674, 0.03856499, -0.027071917, 0.003645257, -0.08075205, 0.087042905, 0.050229393, -0.030049931, 0.004132969, -0.043328222,
    0.012637952, 0.01775095, 0.010374423, -0.03427319, 0.0031481124, 0.0009720763, -0.04508172, 0.031491034, -0.0011610565, -0.0087046325,
    0.026879437, 0.025211802, -0.045796376, -0.016452087, -0.10116807, 0.052718688, 0.042570494, 0.045882616, -0.061595052, 0.04732635,
    -0.0017302193, -0.037215933, 0.053039, 0.016890848, 0.11069426, -0.030611448, 0.06790354, 0.018844958, 0.0065295547, -0.045926806,
    -0.059509568, 0.04882978, 0.0119027095, -0.047455713, -0.004389314, 0.061769, 0.053801935, 0.00882936, 0.05010319, 0.038661867,
    0.046144083, -0.020511637, -0.124697104, 0.066062815, -0.048024416, -0.04177222, -0.056572314, 0.014155513, 0.040570304, -0.034372944,
    -0.001792509, 0.02060431, 0.094325036, -6.763371e-5, -0.16197516, 0.021605598, -0.074298285, -0.001130813, 0.040728915, 0.0058700927,
    0.008756725, -0.032162044, -0.046738844, 0.01655271, 0.039272618, 0.011291649, -0.0614614, 0.0014086256, 0.07232681, 0.036960907,
    -0.0498402, 0.010796543,
];
