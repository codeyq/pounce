//! aud-ambisonics through the mixer: a recording of a sound field (orders 1 to 3, AmbiX, N3D, FuMa) on a track of stereo, 5.1 or 7.1 is decoded for its
//! loudspeakers, its source heard where it was (energy vector within 5°), turned as its clip says (also keyed), and binaural while the listener asks for
//! it, turned against the head; renders never are.
mod common;
use common::*;
use pn_audio::Mixer;
use pn_audio::field::{Format, channels, sh};
use pn_audio::sound_field::set_monitor;
use pn_base::Time;
use pn_model::ChannelFormat::{self, *};
use pn_model::*;

/// The monitor is one for all: whoever listens binaurally does so alone.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A second of noise from one direction (degrees), as a field of an order in a format.
fn field(order: usize, az: f64, el: f64, fuma: bool) -> Vec<f32> {
    let c = channels(order);
    let mut y = vec![0.0; c];
    sh(order, az.to_radians(), el.to_radians(), &mut y);
    if fuma {
        // W 3 dB down, X Y Z in that order (Furse-Malham)
        y = vec![y[0] * std::f64::consts::FRAC_1_SQRT_2, y[3], y[1], y[2]];
    }
    noise(7, 0.25, SR as usize).iter().flat_map(|v| y.iter().map(move |g| (*v as f64 * g) as f32)).collect()
}
fn rig(order: usize, layout: &str, data: Vec<f32>, f: ChannelFormat) -> (Rig, pn_base::Id) {
    let mut r = Rig::new(1);
    let c = if layout.contains("b-format") { 4 } else { channels(order) as u32 };
    let m = r.media(c, data);
    r.p.media_mut(m).unwrap().info.audio[0].layout = layout.into();
    let clip = r.clip(0, m, 0.0, 1.0, 0.0);
    r.track_mut(0).feed.format = f;
    r.seq_mut().main_format = f;
    (r, clip)
}
fn bed(r: &Rig, live: bool) -> Vec<f32> {
    let (p, s) = r.snap();
    let mut m = Mixer::new(SR);
    let n = SR as usize / 2;
    let mut out = vec![0.0; n * s.main_format.channels()];
    m.render_bed(&p, &s, (SR / 4) as i64, &mut out, &r.assets, &pn_audio::RenderOpts { offline: !live, ..Rig::opts() });
    out
}
/// Direction of the energy vector of loudspeakers (degrees; None: the LFE).
fn direction(x: &[f32], speakers: &[Option<f64>]) -> f64 {
    let n = speakers.len();
    let (mut sx, mut sy) = (0.0, 0.0);
    for (k, a) in speakers.iter().enumerate() {
        let Some(a) = a else { continue };
        let e: f64 = x.iter().skip(k).step_by(n).map(|v| (*v as f64).powi(2)).sum();
        sx += e * a.to_radians().cos();
        sy += e * a.to_radians().sin();
    }
    sy.atan2(sx).to_degrees()
}
fn off(a: f64, b: f64) -> f64 {
    ((a - b + 540.0) % 360.0 - 180.0).abs()
}
const S51: [Option<f64>; 6] = [Some(30.0), Some(-30.0), Some(0.0), None, Some(110.0), Some(-110.0)];
const S71: [Option<f64>; 8] = [Some(30.0), Some(-30.0), Some(0.0), None, Some(90.0), Some(-90.0), Some(135.0), Some(-135.0)];

#[test]
fn a_source_is_heard_where_it_was() {
    for order in 1..=3 {
        for (f, speakers) in [(Surround51, &S51[..]), (Surround71, &S71[..])] {
            let mut worst: f64 = 0.0;
            for az in (0..360).step_by(15).map(|a| a as f64 - 180.0) {
                let (r, _) = rig(order, &format!("ambisonic {order}"), field(order, az, 0.0, false), f);
                worst = worst.max(off(direction(&bed(&r, false), speakers), az));
            }
            assert!(worst < 5.0, "order {order} on {f:?}: {worst:.2}°");
        }
        // stereo, between its loudspeakers
        for az in [-25.0, -10.0, 0.0, 15.0, 30.0] {
            let (r, _) = rig(order, &format!("ambisonic {order}"), field(order, az, 0.0, false), Stereo);
            let d = direction(&bed(&r, false), &[Some(30.0), Some(-30.0)]);
            assert!(off(d, az) < 5.0, "order {order} stereo at {az}: {d:.2}");
        }
    }
}

#[test]
fn a_field_is_turned_as_its_clip_says() {
    // 60° to the left, turned 90° further: at 150°
    let (mut r, c) = rig(3, "ambisonic 3", field(3, 60.0, 0.0, false), Surround71);
    r.clip_audio(c, &[("field_yaw", 90.0)]);
    let d = direction(&bed(&r, false), &S71);
    assert!(off(d, 150.0) < 5.0, "{d:.2}");
    // keyed: from 0 to 180° over the clip, so that it is behind at its end
    let (mut r, c) = rig(3, "ambisonic 3", field(3, 0.0, 0.0, false), Surround71);
    let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
    r.edit(c, |c| c.audio.set_keys(schemas::clip_audio(), "field_yaw", vec![key(0.0, 0.0), key(1.0, 180.0)]).unwrap());
    let (p, s) = r.snap();
    let at = |from: f64| {
        let mut out = vec![0.0; 4800 * 8];
        Mixer::new(SR).render_bed(&p, &s, (from * SR as f64) as i64, &mut out, &r.assets, &Rig::opts());
        direction(&out, &S71)
    };
    let (a, b) = (at(0.05), at(0.85));
    // (the middle of each tenth of a second: 0.1 s and 0.9 s)
    assert!(off(a, 18.0) < 10.0 && off(b, 162.0) < 10.0, "{a:.1} {b:.1}");
}

#[test]
fn fuma_n3d_and_ambix_are_the_same_field() {
    let (r, _) = rig(1, "ambisonic 1", field(1, 40.0, 20.0, false), Surround51);
    let ambix = bed(&r, false);
    let (r, _) = rig(1, "ambisonic 1 b-format", field(1, 40.0, 20.0, true), Surround51);
    let fuma = bed(&r, false);
    assert!(max_diff(&ambix, &fuma) < 1e-4, "{}", max_diff(&ambix, &fuma));
    // N3D: every degree sqrt(2l + 1) louder
    let n3d: Vec<f32> = field(2, 40.0, 20.0, false)
        .chunks(9)
        .flat_map(|f| f.iter().enumerate().map(|(k, v)| v * (2.0 * (k as f32).sqrt().floor() + 1.0).sqrt()).collect::<Vec<_>>())
        .collect();
    let (r, _) = rig(2, "ambisonic 2", field(2, 40.0, 20.0, false), Surround71);
    let (q, _) = rig(2, "ambisonic 2 n3d", n3d, Surround71);
    assert!(max_diff(&bed(&r, false), &bed(&q, false)) < 1e-4);
    // a file of a format that is not one is folded as before
    assert!(
        pn_audio::sound_field::of("ambisonic 4", 25).is_none()
            && pn_audio::sound_field::of("ambisonic 1 b-format", 4) == Some((1, Format::FuMa))
    );
}

#[test]
fn binaural_while_the_listener_asks_and_never_in_renders() {
    let _g = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let level = |x: &[f32], k: usize| x.iter().skip(k).step_by(2).map(|v| (*v as f64).powi(2)).sum::<f64>();
    // a source at the left
    let (r, _) = rig(3, "ambisonic 3", field(3, 90.0, 0.0, false), Stereo);
    set_monitor(true, false, [0.0; 3]);
    let heard = bed(&r, true);
    let rendered = bed(&r, false);
    set_monitor(false, false, [0.0; 3]);
    let plain = bed(&r, true);
    assert!(level(&heard, 0) > 4.0 * level(&heard, 1), "binaural: the left ear louder");
    assert!(max_diff(&rendered, &plain) < 1e-5, "a render is never binaural");
    assert!(max_diff(&heard, &plain) > 1e-3);
    // in front, the head turned 90° to the left: the source is at the right
    let (r, _) = rig(3, "ambisonic 3", field(3, 0.0, 0.0, false), Stereo);
    set_monitor(true, false, [90.0, 0.0, 0.0]);
    let turned = bed(&r, true);
    set_monitor(false, false, [0.0; 3]);
    assert!(level(&turned, 1) > 4.0 * level(&turned, 0), "turned: the right ear louder");
}

/// A field that is turned by keys while it plays has no steps: backwards, at another speed, and on headphones (a tone bends by so much from sample to
/// sample; a step shows far above it).
#[test]
fn a_keyed_turn_is_smooth_however_it_is_played() {
    let _g = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut y = vec![0.0; 16];
    sh(3, 0.0, 0.0, &mut y);
    let tone: Vec<f32> = (0..2 * SR as usize)
        .flat_map(|i| {
            let s = (i as f64 * 300.0 * std::f64::consts::TAU / SR as f64).sin() * 0.5;
            y.iter().map(move |g| (s * g) as f32).collect::<Vec<_>>()
        })
        .collect();
    for (what, speed, reverse, live) in
        [("backwards", 1.0, true, false), ("slower", 0.75, false, false), ("on headphones", 1.0, false, true)]
    {
        let (mut r, c) = rig(3, "ambisonic 3", tone.clone(), if live { Stereo } else { Surround71 });
        let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
        r.edit(c, |c| {
            (c.speed, c.reverse) = (speed, reverse);
            c.audio.set_keys(schemas::clip_audio(), "field_yaw", vec![key(0.2, 0.0), key(0.9, 252.0)]).unwrap()
        });
        set_monitor(live, false, [0.0; 3]);
        let y = bed(&r, live);
        set_monitor(false, false, [0.0; 3]);
        let n = if live { 2 } else { 8 };
        let bend = 0.5 * (300.0 * speed * std::f64::consts::TAU / SR as f64).powi(2);
        let worst = (0..n)
            .map(|k| {
                let ch: Vec<f64> = y.iter().skip(k).step_by(n).map(|v| *v as f64).collect();
                ch[200..].windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f64::max)
            })
            .fold(0.0, f64::max);
        println!("{what}: {:.1} times the bend of the tone", worst / bend);
        assert!(worst < 3.0 * bend, "{what}: {:.1} times the bend of the tone", worst / bend);
    }
}
