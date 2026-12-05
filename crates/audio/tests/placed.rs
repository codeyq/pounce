//! aud-ambisonics, "mix": a clip that is no sound field is put into one, at a direction and a height and with a spread, also keyed. It is heard where it was
//! put, as loud as it was, on the loudspeakers of its track, binaurally and in the field mix; one that is not put there is what it was.
mod common;
use common::*;
use pn_audio::field::{Binaural, channels, sh};
use pn_audio::field_mix::{self, FieldMix, Out};
use pn_audio::sound_field::set_monitor;
use pn_audio::{Assets, Mixer, RenderOpts};
use pn_base::{Id, Time};
use pn_model::ChannelFormat::{self, *};
use pn_model::*;
use std::sync::Arc;

/// The monitor is one for all: whoever listens binaurally does so alone.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
const S51: [Option<f64>; 6] = [Some(30.0), Some(-30.0), Some(0.0), None, Some(110.0), Some(-110.0)];
const S71: [Option<f64>; 8] = [Some(30.0), Some(-30.0), Some(0.0), None, Some(90.0), Some(-90.0), Some(135.0), Some(-135.0)];

/// A second of sound on a track of a format: 1 or 2 channels.
fn rig(ch: u32, data: Vec<f32>, f: ChannelFormat, set: &[(&str, f32)]) -> (Rig, Id) {
    let mut r = Rig::new(1);
    let m = r.media(ch, data);
    let c = r.clip(0, m, 0.0, 1.0, 0.0);
    r.clip_audio(c, set);
    r.track_mut(0).feed.format = f;
    r.seq_mut().main_format = f;
    (r, c)
}
fn bed(r: &Rig, from: f64, frames: usize, live: bool) -> Vec<f32> {
    let (p, s) = r.snap();
    let mut out = vec![0.0; frames * s.main_format.channels()];
    Mixer::new(SR).render_bed(&p, &s, (from * SR as f64) as i64, &mut out, &r.assets, &RenderOpts { offline: !live, ..Rig::opts() });
    out
}
/// Azimuth of the energy vector, its length, the energy.
fn heard(x: &[f32], at: &[Option<f64>]) -> (f64, f64, f64) {
    let (mut v, mut e) = ([0.0; 2], 0.0);
    for (k, a) in at.iter().enumerate() {
        let g: f64 = x.iter().skip(k).step_by(at.len()).map(|s| (*s as f64).powi(2)).sum();
        let Some(a) = a else {
            assert!(g < 1e-9, "the LFE is silent");
            continue;
        };
        e += g;
        (v[0], v[1]) = (v[0] + g * a.to_radians().cos(), v[1] + g * a.to_radians().sin());
    }
    (v[1].atan2(v[0]).to_degrees(), v[0].hypot(v[1]) / e, e)
}
fn off(a: f64, b: f64) -> f64 {
    ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}
fn mono() -> Vec<f32> {
    noise(5, 0.2, SR as usize)
}
/// Two channels, each a noise of its own (0.0: silent).
fn two(l: f32, r: f32) -> Vec<f32> {
    let (a, b) = (noise(5, 0.2, SR as usize), noise(6, 0.2, SR as usize));
    a.iter().zip(&b).flat_map(|(x, y)| [x * l, y * r]).collect()
}

#[test]
fn a_clip_is_heard_where_it_is_put_and_as_loud_as_it_was() {
    for (ch, data) in [(1, mono()), (2, two(1.0, 1.0)), (2, mono().iter().flat_map(|v| [*v, *v]).collect())] {
        for (f, at) in [(Surround51, &S51[..]), (Surround71, &S71[..]), (Stereo, &[Some(30.0), Some(-30.0)][..])] {
            let was = heard(&bed(&rig(ch, data.clone(), f, &[]).0, 0.25, SR as usize / 2, false), at).2;
            // (two channels that have nothing in common are 3 dB less where they are one point, as with a width of 0)
            let was = if ch == 2 && data[0] != data[1] { was / 2.0 } else { was };
            let (mut worst, mut loud) = (0.0f64, 0.0f64);
            for k in 0..17 {
                let az = -179.0 + 21.7 * k as f64;
                let az = if f == Stereo { az / 7.0 } else { az };
                let (r, _) = rig(ch, data.clone(), f, &[("field_on", 1.0), ("field_azimuth", az as f32)]);
                let h = heard(&bed(&r, 0.25, SR as usize / 2, false), at);
                worst = worst.max(off(h.0, az));
                loud = loud.max((10.0 * (h.2 / was).log10()).abs());
            }
            println!("{ch} channels on {f:?}: {worst:.2}° off, {loud:.2} dB");
            assert!(worst < 5.0 && loud < 1.0, "{ch} channels on {f:?}: {worst:.2}° off, {loud:.2} dB");
        }
    }
}
/// Its left is half of the spread to the left of its direction, its right to the right; a sound of one channel is wider, and stays where it is.
#[test]
fn spread_parts_two_channels_and_widens_one() {
    for (f, at) in [(Surround51, &S51[..]), (Surround71, &S71[..])] {
        for az in [0.0, 70.0, -130.0, 180.0] {
            let set = [("field_on", 1.0), ("field_azimuth", az as f32), ("field_spread", 60.0)];
            let of = |l: f32, r: f32| heard(&bed(&rig(2, two(l, r), f, &set).0, 0.25, SR as usize / 2, false), at).0;
            let (l, r) = (of(1.0, 0.0), of(0.0, 1.0));
            assert!(off(l, az + 30.0) < 5.0 && off(r, az - 30.0) < 5.0, "{f:?} at {az}: left {l:.1}, right {r:.1}");
        }
    }
    let one = |spread: f32, az: f32| {
        let h = heard(
            &bed(&rig(1, mono(), Surround71, &[("field_on", 1.0), ("field_azimuth", az), ("field_spread", spread)]).0, 0.25, 9600, false),
            &S71,
        );
        (h.0, h.1, 10.0 * h.2.log10())
    };
    for az in [0.0, 100.0] {
        let x = [0.0, 60.0, 120.0, 180.0].map(|s| one(s, az));
        println!("{x:.2?}");
        assert!(x.iter().all(|h| off(h.0, az as f64) < 5.0 && (h.2 - x[0].2).abs() < 0.1), "{az}: {x:?}");
        assert!(x[3].1 < x[0].1 - 0.1, "180° are wider: {x:?}");
    }
}
/// Off by default: what else it says about a field changes not one sample, on every format, with and without effects.
#[test]
fn what_is_not_put_there_is_what_it_was() {
    for f in [Mono, Stereo, Surround51, Surround71] {
        for ch in [1, 2] {
            let data = if ch == 1 { mono() } else { two(0.5, 1.0) };
            let plain = bed(&rig(ch, data.clone(), f, &[("pan", -30.0), ("volume", -3.0)]).0, 0.0, 9600, false);
            let set = [("pan", -30.0), ("volume", -3.0), ("field_azimuth", 90.0), ("field_elevation", 45.0), ("field_spread", 90.0)];
            assert_eq!(plain, bed(&rig(ch, data, f, &set).0, 0.0, 9600, false), "{f:?} {ch}");
        }
    }
    // and one that is there has no pan: its direction says it
    let at = |pan: f32| bed(&rig(1, mono(), Surround51, &[("field_on", 1.0), ("field_azimuth", 100.0), ("pan", pan)]).0, 0.1, 4800, false);
    assert_eq!(at(0.0), at(-100.0));
}
/// A tone that goes half round in half a second, and one that rises and gets wider: no step from sample to sample (the bend of the tone itself), and at
/// every time it is where its keys say. Binaurally too.
#[test]
fn keyed_moves_are_smooth_and_in_time() {
    let _g = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let tone: Vec<f32> = (0..SR as usize).map(|i| (i as f64 * 300.0 * std::f64::consts::TAU / SR as f64).sin() as f32 * 0.35).collect();
    let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
    let keys: [(&str, Vec<Keyframe>); 3] = [
        ("field_azimuth", vec![key(0.2, 0.0), key(0.7, 180.0)]),
        ("field_elevation", vec![key(0.2, -20.0), key(0.7, 80.0)]),
        ("field_spread", vec![key(0.2, 0.0), key(0.7, 180.0)]),
    ];
    let bend = 0.5 * (300.0 * std::f64::consts::TAU / SR as f64).powi(2);
    for (id, keys) in &keys {
        for (f, live) in [(Surround71, false), (Surround51, false), (Stereo, false), (Stereo, true)] {
            let (mut r, c) = rig(1, tone.clone(), f, &[("field_on", 1.0), ("field_azimuth", 20.0)]);
            r.edit(c, |c| c.audio.set_keys(schemas::clip_audio(), id, keys.clone()).unwrap());
            set_monitor(live, false, [0.0; 3]);
            let y = bed(&r, 0.1, SR as usize * 7 / 10, live);
            set_monitor(false, false, [0.0; 3]);
            let n = f.channels();
            let worst = (0..n)
                .map(|k| {
                    let ch: Vec<f64> = y.iter().skip(k).step_by(n).map(|v| *v as f64).collect();
                    // (the filters of the head begin with the tone, not with the move)
                    ch[200..].windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f64::max)
                })
                .fold(0.0, f64::max);
            println!("{id} on {f:?}{}: {:.1} times the bend of the tone", if live { ", binaural" } else { "" }, worst / bend);
            assert!(worst < 3.0 * bend, "{id} on {f:?}, live {live}: {:.1} times the bend of the tone", worst / bend);
        }
    }
    let (mut r, c) = rig(1, mono(), Surround71, &[("field_on", 1.0)]);
    r.edit(c, |c| c.audio.set_keys(schemas::clip_audio(), "field_azimuth", keys[0].1.clone()).unwrap());
    // (the keys are the clip's own: it begins a tenth of a second later)
    r.edit(c, |c| c.start = Time::from_secs(0.1));
    for t in [0.3, 0.45, 0.6] {
        let h = heard(&bed(&r, t + 0.09, SR as usize / 50, false), &S71);
        assert!(off(h.0, (t - 0.2) * 360.0) < 5.0, "at {t}: {:.1}", h.0);
    }
}
/// Changed while it plays, it goes there without a click.
#[test]
fn a_change_while_it_plays_does_not_click() {
    let _g = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let tone: Vec<f32> = (0..SR as usize).map(|i| (i as f64 * 300.0 * std::f64::consts::TAU / SR as f64).sin() as f32 * 0.35).collect();
    let (mut r, c) = rig(1, tone, Stereo, &[("field_on", 1.0), ("field_azimuth", -25.0)]);
    let o = RenderOpts::default();
    let (p, s) = r.snap();
    let mut m = Mixer::new(SR);
    let mut y = vec![0.0; 19200];
    m.render(&p, &s, 4800, &mut y[..4800], &r.assets, &o);
    r.clip_audio(c, &[("field_azimuth", 25.0)]);
    let (p, s) = r.snap();
    m.render(&p, &s, 7200, &mut y[4800..], &r.assets, &o);
    let bend = 0.5 * (300.0 * std::f64::consts::TAU / SR as f64).powi(2);
    let side = |k: usize| y.iter().skip(k).step_by(2).map(|v| *v as f64).collect::<Vec<_>>();
    let worst = (0..2).flat_map(|k| side(k).windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).collect::<Vec<_>>()).fold(0.0, f64::max);
    assert!(worst < 3.0 * bend, "{:.1} times the bend of the tone", worst / bend);
    let e = |x: &[f32], k: usize| x.iter().skip(k).step_by(2).map(|v| (*v as f64).powi(2)).sum::<f64>();
    println!(
        "{:.1} times the bend; left over right {:.1}, then {:.1}",
        worst / bend,
        e(&y[..4800], 0) / e(&y[..4800], 1),
        e(&y[16000..], 0) / e(&y[16000..], 1)
    );
    assert!(e(&y[..4800], 1) > 4.0 * e(&y[..4800], 0) && e(&y[16000..], 0) > 4.0 * e(&y[16000..], 1), "it is at the other side now");
}
/// Headphones are put on and taken off while it plays: what was heard goes over into what is heard.
#[test]
fn switched_to_headphones_while_it_plays() {
    let _g = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let tone: Vec<f32> = (0..SR as usize).map(|i| (i as f64 * 300.0 * std::f64::consts::TAU / SR as f64).sin() as f32 * 0.35).collect();
    let (r, _) = rig(1, tone, Stereo, &[("field_on", 1.0), ("field_azimuth", 80.0)]);
    let (p, s) = r.snap();
    let mut m = Mixer::new(SR);
    let mut y = vec![0.0; 2 * 9600];
    for (k, part) in y.chunks_mut(2 * 2400).enumerate() {
        set_monitor(k % 2 == 1, false, [0.0; 3]);
        m.render(&p, &s, 4800 + 2400 * k as i64, part, &r.assets, &RenderOpts::default());
    }
    set_monitor(false, false, [0.0; 3]);
    // what goes over in 64 samples bends by no more than a level does there; a step is the whole level
    let most = (0..2)
        .flat_map(|k| y.iter().skip(k).step_by(2).copied().collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).collect::<Vec<_>>())
        .fold(0.0, f32::max);
    println!("{most:.3} from sample to sample");
    assert!(most < 0.04, "{most}: it clicks");
    let right = |a: usize| y[2 * a..2 * (a + 1200)].iter().skip(1).step_by(2).fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(right(1000) < 0.2 && right(3400) > 0.3, "the right ear hears it behind the head: {} {}", right(1000), right(3400));
}
/// Binaurally it is what a recording of a field with that sound in it is, with the head wherever it is; the ears of a render are loudspeakers.
#[test]
fn on_headphones_it_is_as_a_field_is() {
    let _g = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    for (az, el, head) in
        [(90.0f64, 0.0f64, [0.0; 3]), (30.0, 40.0, [0.0; 3]), (0.0, 0.0, [90.0, 0.0, 0.0]), (100.0, -20.0, [30.0, 20.0, -40.0])]
    {
        let (r, _) = rig(1, mono(), Stereo, &[("field_on", 1.0), ("field_azimuth", az as f32), ("field_elevation", el as f32)]);
        set_monitor(true, false, head);
        let y = bed(&r, 0.0, 9600, true);
        set_monitor(false, false, [0.0; 3]);
        let mut b = Binaural::new(3, SR as f64);
        b.set_head(head[0].to_radians(), head[1].to_radians(), head[2].to_radians());
        let mut h = vec![0.0; 16];
        sh(3, az.to_radians(), el.to_radians(), &mut h);
        let x: Vec<Vec<f32>> =
            h.iter().map(|g| mono()[..9600].iter().map(|v| (*v as f64 * g * std::f64::consts::SQRT_2) as f32).collect()).collect();
        let (mut l, mut rt) = (vec![0.0; 9600], vec![0.0; 9600]);
        b.process(&x.iter().map(|c| &c[..]).collect::<Vec<_>>(), &mut l, &mut rt);
        let worst = (1000..9000).map(|i| (y[2 * i] - l[i]).abs().max((y[2 * i + 1] - rt[i]).abs())).fold(0.0, f32::max);
        println!("{az}, {el}, head {head:?}: {worst:.1e}");
        assert!(worst < 2e-5, "{az}, {el}, head {head:?}: {worst}");
        set_monitor(true, false, head);
        let render = bed(&r, 0.0, 9600, false);
        set_monitor(false, false, [0.0; 3]);
        assert_eq!(render, bed(&r, 0.0, 9600, false), "a render is never binaural");
    }
}
fn mixed(r: &mut Rig, out: Out, from: i64, n: usize) -> Vec<f32> {
    let (p, s) = r.snap();
    let assets: Arc<dyn Assets> = Arc::new(TestAssets(r.assets.0.clone()));
    let mut m = FieldMix::new(&p, &s, SR, out, assets).unwrap();
    let mut x = vec![0.0; n * m.channels()];
    m.render(from, &mut x).unwrap();
    x
}
/// In a field mix it is the AmbiX of a source there, with its volume; a timeline inside that has it, and one that is put there as a whole.
#[test]
fn it_is_in_the_field_mix_where_it_is() {
    let (az, el) = (-70.0f64, 35.0f64);
    let set = [("field_on", 1.0), ("field_azimuth", az as f32), ("field_elevation", el as f32), ("volume", -6.0), ("pan", 80.0)];
    let n = SR as usize / 10;
    let gain = 10f64.powf(-6.0 / 20.0) * std::f64::consts::SQRT_2;
    let wrong = |x: &[f32], c: usize, gain: f64| {
        let (mut y, s) = (vec![0.0; 16], mono());
        sh(3, az.to_radians(), el.to_radians(), &mut y);
        (0..n * c).map(|i| (x[i] as f64 - s[SR as usize / 2 + i / c] as f64 * gain * y[i % c]).abs()).fold(0.0, f64::max)
    };
    for order in 1..=3 {
        let (mut r, _) = rig(1, mono(), Stereo, &set);
        let x = mixed(&mut r, Out::Ambix(order), SR as i64 / 2, n);
        let w = wrong(&x, channels(order), gain);
        println!("order {order}: {w:.1e}");
        assert!(w < 1e-5, "order {order}: {w}");
        let (p, s) = r.snap();
        assert_eq!(field_mix::heard(&p, &s), (1, 0));
    }
    // a timeline inside that has it in its field; and one whose own sound is panned to the left, put there as a whole (as loud: one side of two, 3 dB up)
    for whole in [false, true] {
        let (mut r, c) = rig(1, mono(), Stereo, if whole { &[("pan", -100.0)] } else { &set });
        let (mut inner, id) = (r.seq_mut().clone(), r.p.new_id());
        inner.id = id;
        r.p.add_sequence(inner);
        r.edit(c, |c| (c.kind, c.sequence, c.media, c.audio) = (ClipKind::Compound, id, 0, Default::default()));
        if whole {
            r.clip_audio(c, &set)
        }
        let x = mixed(&mut r, Out::Ambix(3), SR as i64 / 2, n);
        let gain = if whole { gain / std::f64::consts::SQRT_2 } else { gain };
        println!("inside {whole}: {:.1e}", wrong(&x, 16, gain));
        assert!(wrong(&x, 16, gain) < 1e-5, "as a whole {whole}: {}", wrong(&x, 16, gain));
        let (p, s) = r.snap();
        assert_eq!(field_mix::heard(&p, &s), (1, 0));
    }
    // and on loudspeakers with height, within 5 degrees of where it was put
    let (mut r, _) = rig(1, mono(), Stereo, &set);
    let x = mixed(&mut r, Out::Surround714(3), SR as i64 / 2, n);
    let l = pn_audio::field::Layout::surround_7_1_4();
    let mut v = [0.0; 3];
    for (k, (a, e)) in l.directions().iter().enumerate() {
        let g: f64 = x.iter().skip(k).step_by(12).map(|s| (*s as f64).powi(2)).sum();
        [e.cos() * a.cos(), e.cos() * a.sin(), e.sin()].iter().zip(&mut v).for_each(|(u, v)| *v += g * u);
    }
    let (a, e) = (az.to_radians(), el.to_radians());
    let dot = v[0] * e.cos() * a.cos() + v[1] * e.cos() * a.sin() + v[2] * e.sin();
    let off = (dot / v.iter().map(|x| x * x).sum::<f64>().sqrt()).acos().to_degrees();
    assert!(off < 5.0, "{off:.2}° off");
}
/// Whatever the clip plays and however it plays it: a timeline inside, backwards, slower with its pitch kept, the first channel of four.
#[test]
fn anything_that_sounds_can_be_put_there() {
    let four: Vec<f32> = mono().iter().flat_map(|v| [*v, 0.0, 0.0, 0.0]).collect();
    for what in ["inside", "backwards", "slower", "a channel"] {
        let (ch, data) = if what == "a channel" { (4, four.clone()) } else { (1, mono()) };
        let (mut r, c) = rig(ch, data, Surround51, &[]);
        match what {
            "inside" => {
                let (mut inner, id) = (r.seq_mut().clone(), r.p.new_id());
                inner.id = id;
                r.p.add_sequence(inner);
                r.edit(c, |c| (c.kind, c.sequence, c.media) = (ClipKind::Compound, id, 0));
            }
            "backwards" => r.edit(c, |c| c.reverse = true),
            "slower" => r.edit(c, |c| (c.speed, c.preserve_pitch) = (0.5, true)),
            _ => r.edit(c, |c| c.channel_mode = 1),
        }
        r.clip_audio(c, &[("field_on", 1.0), ("field_azimuth", -150.0), ("field_spread", 20.0)]);
        let h = heard(&bed(&r, 0.3, 9600, false), &S51);
        println!("{what}: {:.1}", h.0);
        assert!(off(h.0, -150.0) < 5.0 && h.2 > 1.0, "{what}: {:.1}, {}", h.0, h.2);
    }
}
/// On loudspeakers it is placed last: an effect of the clip and its fades are those of its own sound, on every loudspeaker the same.
#[test]
fn it_is_its_own_sound_that_is_placed() {
    let make = |on: bool| {
        let (mut r, c) = rig(1, mono(), Surround51, &[("volume", 3.0)]);
        r.edit(c, |c| {
            c.fade_in = Time::from_secs(0.4);
            let mut e = Effect::new(77, "compressor");
            e.params.set_f(schemas::audio_fx("compressor").unwrap(), "threshold", -40.0).unwrap();
            c.afx = vec![e];
        });
        if on {
            r.clip_audio(c, &[("field_on", 1.0), ("field_azimuth", 80.0)])
        }
        bed(&r, 0.1, 9600, false)
    };
    let (plain, placed) = (make(false), make(true));
    // every loudspeaker has the sound of the clip times one number
    for k in [0, 2, 4] {
        let (mut xy, mut xx) = (0.0, 0.0);
        for i in 0..9600 {
            let (x, y) = (plain[6 * i] as f64, placed[6 * i + k] as f64);
            (xy, xx) = (xy + x * y, xx + x * x)
        }
        let g = xy / xx;
        let worst = (0..9600).map(|i| (placed[6 * i + k] as f64 - g * plain[6 * i] as f64).abs()).fold(0.0, f64::max);
        println!("loudspeaker {k}: {g:.3}, {worst:.1e}");
        assert!(worst < 1e-5, "loudspeaker {k}: {worst}");
    }
}

/// A bus that is a sound field: what goes into it is heard all around on the main output, whatever its track and the bus are called: a clip that was put
/// somewhere within 5 degrees, a recorded field too, a plain one ahead. It sounds as the loudspeakers of the main output do, one strip for all.
#[test]
fn a_bus_is_a_sound_field() {
    for (f, at) in [(Surround51, &S51[..]), (Surround71, &S71[..]), (Stereo, &[Some(30.0), Some(-30.0)][..])] {
        for track in [Stereo, Mono] {
            for az in [0.0, 25.0, -100.0, 160.0] {
                if f == Stereo && f64::abs(az) > 30.0 {
                    continue;
                }
                let make = |field: bool, volume: f32| {
                    let (mut r, _) = rig(1, mono(), track, &[("field_on", 1.0), ("field_azimuth", az as f32)]);
                    r.seq_mut().main_format = f;
                    let mut b = Bus { id: 60, name: "Field".into(), ..Default::default() };
                    b.feed.format = if field { Ambisonic } else { f };
                    b.audio.set_f(schemas::track_audio(), "volume", volume).unwrap();
                    r.seq_mut().buses.push(Arc::new(b));
                    r.track_mut(0).feed.out = 60;
                    if !field {
                        r.track_mut(0).feed.format = f;
                    }
                    bed(&r, 0.25, SR as usize / 4, false)
                };
                let x = make(true, 0.0);
                let h = heard(&x, at);
                assert!(off(h.0, az) < 5.0, "{f:?}, {track:?} track, at {az}: {:.1}", h.0);
                // as a bus and a track of these loudspeakers; its fader is the fader of all of them
                assert!(max_diff(&x, &make(false, 0.0)) < 1e-6, "{f:?} {track:?}");
                let down = 10.0 * (heard(&make(true, -6.0), at).2 / h.2).log10();
                assert!((down + 6.0).abs() < 0.01, "{down}");
            }
        }
    }
    // a mono track makes one sound of two channels, also into a field: its left is not at the left
    let (mut r, _) = rig(2, two(1.0, 0.0), Mono, &[("field_on", 1.0), ("field_spread", 60.0)]);
    r.seq_mut().main_format = Surround51;
    r.seq_mut().buses.push(Arc::new(Bus { id: 60, feed: Feed { format: Ambisonic, ..Default::default() }, ..Default::default() }));
    r.track_mut(0).feed.out = 60;
    assert!(off(heard(&bed(&r, 0.25, 9600, false), &S51).0, 0.0) < 1.0);
    // what says nothing is ahead, its left at L and its right at R, and is in a field mix there; into a stereo bus and from there into the field as well
    for by in [60, 61] {
        let (mut r, _) = rig(2, two(1.0, 0.0), Stereo, &[]);
        r.seq_mut().main_format = Surround51;
        let mut b = Bus { id: 60, name: "Field".into(), ..Default::default() };
        b.feed.format = Ambisonic;
        r.seq_mut().buses.push(Arc::new(b));
        r.seq_mut().buses.push(Arc::new(Bus {
            id: 61,
            name: "Sub".into(),
            feed: Feed { out: 60, ..Default::default() },
            ..Default::default()
        }));
        r.track_mut(0).feed.out = by;
        assert!(off(heard(&bed(&r, 0.25, 9600, false), &S51).0, 30.0) < 1.0);
        let (p, s) = r.snap();
        assert_eq!(field_mix::heard(&p, &s), (1, 0));
        let x = mixed(&mut r, Out::Ambix(3), SR as i64 / 4, 4800);
        // W and Y of a source 30 degrees to the left
        let (mut w, mut wy) = (0.0, 0.0);
        x.chunks(16).for_each(|f| (w, wy) = (w + (f[0] as f64).powi(2), wy + f[0] as f64 * f[1] as f64));
        assert!((wy / w - 0.5).abs() < 1e-4, "{}", wy / w);
    }
}
