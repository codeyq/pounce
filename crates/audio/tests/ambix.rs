//! aud-ambisonics, a field mix: recordings of sound fields of orders 1 to 3, in AmbiX, FuMa and N3D, mixed into one field of AmbiX (ACN, SN3D) of an
//! order 1 to 3, each as it is heard (its volume, the fader of its track, turned as its clip says), sound that is no field left out; written as CAF
//! with the channel layout of AmbiX and read back equal; decoded for 5.1.4 and 7.1.4 into WAV, its sources heard where they were.
mod common;
use common::*;
use pn_audio::Assets;
use pn_audio::field::{self, Format, channels, sh};
use pn_audio::field_mix::{self, FieldMix, Out};
use pn_base::Time;
use pn_model::*;
use std::sync::Arc;

/// A second of noise from a direction (degrees), as a field of an order written in a format; and the noise itself.
fn source(order: usize, az: f64, el: f64, format: Format, seed: u64) -> (Vec<f32>, Vec<f32>) {
    let c = channels(order);
    let mut y = vec![0.0; c];
    sh(order, az.to_radians(), el.to_radians(), &mut y);
    // the format's channel k is AmbiX channel `at` times `gain`: written as AmbiX / gain
    let mut g = vec![0.0; c];
    for k in 0..c {
        let mut e = vec![0f32; c];
        e[k] = 1.0;
        let mut o = vec![0f32; c];
        field::to_ambix(format, order, &e, &mut o);
        let (at, gain) = o.iter().enumerate().find(|x| *x.1 != 0.0).map(|(i, v)| (i, *v as f64)).unwrap();
        g[k] = y[at] / gain;
    }
    let s = noise(seed, 0.2, SR as usize);
    (s.iter().flat_map(|v| g.iter().map(move |k| (*v as f64 * k) as f32)).collect(), s)
}
const NAMES: [(Format, &str); 3] = [(Format::AmbiX, ""), (Format::FuMa, " b-format"), (Format::N3D, " n3d")];
/// Three recordings of fields and one of a voice that is none, each on a track of its own: (order, azimuth, elevation, format, gain in dB).
fn scene(srcs: &[(usize, f64, f64, Format, f64)]) -> (Rig, Vec<Vec<f32>>) {
    let mut r = Rig::new(srcs.len() + 1);
    let mut plain = vec![];
    for (i, &(order, az, el, format, db)) in srcs.iter().enumerate() {
        let (data, s) = source(order, az, el, format, 3 + i as u64);
        let m = r.media(channels(order) as u32, data);
        let tail = NAMES.iter().find(|x| x.0 == format).unwrap().1;
        r.p.media_mut(m).unwrap().info.audio[0].layout = format!("ambisonic {order}{tail}");
        let clip = r.clip(i, m, 0.0, 1.0, 0.0);
        r.clip_audio(clip, &[("volume", db as f32)]);
        plain.push(s);
    }
    // a voice that is no field, panned to the left
    let v = r.mono(noise(99, 0.3, SR as usize));
    let c = r.clip(srcs.len(), v, 0.0, 1.0, 0.0);
    r.clip_audio(c, &[("pan", -60.0)]);
    (r, plain)
}
#[test]
fn a_field_mix_is_every_field_as_it_is_heard_in_ambix() {
    let srcs = [(1, 60.0, 0.0, Format::FuMa, 0.0), (2, -120.0, 30.0, Format::N3D, -6.0), (3, 10.0, -20.0, Format::AmbiX, -12.0)];
    for to in 1..=3 {
        let (mut r, plain) = scene(&srcs);
        let c = channels(to);
        let (from, n) = (SR as i64 / 4, SR as usize / 4);
        let x = {
            let (p, s) = r.snap();
            let assets: Arc<dyn Assets> = Arc::new(std::mem::take(&mut r.assets));
            let mut m = FieldMix::new(&p, &s, SR, Out::Ambix(to), assets).unwrap();
            assert_eq!(m.channels(), c);
            let mut x = vec![0.0; n * c];
            m.render(from, &mut x).unwrap();
            x
        };
        // what each recording is in AmbiX, at its level, summed: the voice is not in it
        let mut worst = 0.0f64;
        for i in 0..n {
            for j in 0..c {
                let mut want = 0.0;
                for (k, &(order, az, el, _, db)) in srcs.iter().enumerate() {
                    if j < channels(order) {
                        let mut y = vec![0.0; channels(order)];
                        sh(order, f64::to_radians(az), f64::to_radians(el), &mut y);
                        want += plain[k][from as usize + i] as f64 * y[j] * 10f64.powf(db / 20.0);
                    }
                }
                worst = worst.max((x[i * c + j] as f64 - want).abs());
            }
        }
        println!("order {to}: worst difference {worst:.2e}");
        assert!(worst < 1e-5, "order {to}: {worst}");
        assert_eq!(field_mix::left_out(&r.p, &r.snap().1), 1, "the voice is said to be left out");
    }
}

#[test]
fn a_turned_clip_and_a_fader_are_in_the_field_mix() {
    let srcs = [(1, 0.0, 0.0, Format::AmbiX, 0.0)];
    let (mut r, plain) = scene(&srcs);
    // its clip turned 90 degrees to the left, its track 6 dB down and panned, which a field does not know
    let clip = r.snap().1.audio[0].clips[0].id;
    r.clip_audio(clip, &[("field_yaw", 90.0)]);
    r.strip(0, &[("volume", -6.0), ("pan", 100.0)]);
    let (p, s) = r.snap();
    let assets: Arc<dyn Assets> = Arc::new(std::mem::take(&mut r.assets));
    let mut m = FieldMix::new(&p, &s, SR, Out::Ambix(1), assets).unwrap();
    let n = SR as usize / 4;
    let mut x = vec![0.0; n * 4];
    m.render(SR as i64 / 2, &mut x).unwrap();
    // now at the left: W and Y, no X
    let gain = 10f64.powf(-6.0 / 20.0);
    let mut worst = 0.0f64;
    for i in 0..n {
        let v = plain[0][SR as usize / 2 + i] as f64 * gain;
        for (j, want) in [v, v, 0.0, 0.0].iter().enumerate() {
            worst = worst.max((x[i * 4 + j] as f64 - want).abs());
        }
    }
    assert!(worst < 1e-4, "{worst}");
    let _ = Time::ZERO;
}

/// Bytes of a written file read back by the reader of the application.
fn read_back(path: &std::path::Path) -> (String, usize, Vec<f32>) {
    let info = pn_media::probe(path).unwrap();
    let a = &info.audio[0];
    let asset = pn_media::open_audio(path, 0, SR).unwrap();
    asset.wait_ready(asset.frames()).unwrap();
    let n = asset.frames() as usize;
    assert_eq!(asset.ready(), asset.frames());
    let mut x = vec![0.0; n * a.channels as usize];
    asset.read(0, &mut x);
    (a.layout.clone(), a.channels as usize, x)
}

#[test]
fn ambix_is_written_as_caf_and_read_back_equal() {
    let dir = std::env::temp_dir().join(format!("pn-ambix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for to in 1..=3 {
        let srcs = [(to, 40.0, 20.0, Format::AmbiX, 0.0), (1, -90.0, 0.0, Format::FuMa, -3.0)];
        let (mut r, _) = scene(&srcs);
        let (p, s) = r.snap();
        let assets: Arc<dyn Assets> = Arc::new(std::mem::take(&mut r.assets));
        let c = channels(to);
        let mut whole = vec![0.0; SR as usize * c];
        FieldMix::new(&p, &s, SR, Out::Ambix(to), assets.clone()).unwrap().render(0, &mut whole).unwrap();
        let path = dir.join(format!("mix{to}.caf"));
        let at = field_mix::write(&path, &p, &s, SR, (0, SR as i64), Out::Ambix(to), assets, pn_base::Taken::Replace, &mut |_| true).unwrap();
        assert_eq!(at, path);
        let (layout, ch, x) = read_back(&path);
        assert_eq!((layout.as_str(), ch), (format!("ambisonic {to}").as_str(), c), "the file says what it is");
        assert_eq!(pn_audio::sound_field::of(&layout, ch), Some((to, Format::AmbiX)));
        assert_eq!(x.len(), whole.len());
        assert!(x.iter().zip(&whole).all(|(a, b)| a == b), "order {to}: what is read back is what was mixed, sample for sample");
        let _ = std::fs::remove_file(&path);
    }
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn a_field_mix_decoded_for_loudspeakers_with_height_is_heard_where_its_sources_are() {
    let dir = std::env::temp_dir().join(format!("pn-ambix-height-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (out, name, mask, places) in [
        (
            Out::Surround514(3),
            "5.1.4",
            0x2d60fu32,
            vec![
                (30.0f64, 0.0f64),
                (-30.0, 0.0),
                (0.0, 0.0),
                (f64::NAN, 0.0),
                (110.0, 0.0),
                (-110.0, 0.0),
                (30.0, 30.0),
                (-30.0, 30.0),
                (110.0, 30.0),
                (-110.0, 30.0),
            ],
        ),
        (
            Out::Surround714(3),
            "7.1.4",
            0x2d63f,
            vec![
                (30.0, 0.0),
                (-30.0, 0.0),
                (0.0, 0.0),
                (f64::NAN, 0.0),
                (135.0, 0.0),
                (-135.0, 0.0),
                (90.0, 0.0),
                (-90.0, 0.0),
                (45.0, 30.0),
                (-45.0, 30.0),
                (135.0, 30.0),
                (-135.0, 30.0),
            ],
        ),
    ] {
        for (az, el) in [(0.0, 0.0), (75.0, 10.0), (-150.0, 0.0), (20.0, 60.0), (0.0, 89.0)] {
            let (mut r, _) = scene(&[(3, az, el, Format::AmbiX, 0.0)]);
            let (p, s) = r.snap();
            let assets: Arc<dyn Assets> = Arc::new(std::mem::take(&mut r.assets));
            let path = dir.join(format!("{name}.wav"));
            field_mix::write(&path, &p, &s, SR, (0, SR as i64), out, assets, pn_base::Taken::Replace, &mut |_| true).unwrap();
            // the file names its loudspeakers
            let b = std::fs::read(&path).unwrap();
            let fmt = b.windows(4).position(|w| w == b"fmt ").unwrap() + 8;
            assert_eq!(u32::from_le_bytes(b[fmt + 20..fmt + 24].try_into().unwrap()), mask, "{name}");
            let (_, ch, x) = read_back(&path);
            assert_eq!(ch, places.len());
            // where each loudspeaker of the mask is in the file: in the order of its bits (FL FR FC LFE BL BR SL SR TFL TFR TBL TBR)
            let mut v = [0.0f64; 3];
            for (at, &(a, e)) in places.iter().enumerate() {
                let (a, e): (f64, f64) = (a, e);
                let en: f64 = x.iter().skip(at).step_by(ch).map(|s| (*s as f64).powi(2)).sum();
                if a.is_nan() {
                    assert_eq!(en, 0.0, "{name}: the LFE is silent");
                    continue;
                }
                let u = [e.to_radians().cos() * a.to_radians().cos(), e.to_radians().cos() * a.to_radians().sin(), e.to_radians().sin()];
                (0..3).for_each(|d| v[d] += en * u[d]);
            }
            let want =
                [el.to_radians().cos() * az.to_radians().cos(), el.to_radians().cos() * az.to_radians().sin(), el.to_radians().sin()];
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let off = ((v[0] * want[0] + v[1] * want[1] + v[2] * want[2]) / len).clamp(-1.0, 1.0).acos().to_degrees();
            println!("{name}: a source at {az}, {el} is heard {off:.2} degrees off");
            assert!(off < 5.0, "{name}: a source at {az}, {el} is heard {off} degrees off");
            let _ = std::fs::remove_file(&path);
        }
    }
    let _ = std::fs::remove_dir(&dir);
}
