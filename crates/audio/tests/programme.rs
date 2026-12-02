//! Loudness of a programme of one channel, and of recordings of 5.1 and 7.1, as BS.1770 counts them.
mod common;
use common::*;
use pn_audio::analysis::measure::{measure_asset_bed, measure_sequence};
use pn_audio::{MemAsset, Mixer, RenderOpts};
use pn_model::*;

/// A sine of 997 Hz at -20 dBFS (peak 0.1) on one channel reads -23.0 LUFS (BS.1770-5: -3.01 for full scale at 997 Hz... on one channel of a stereo pair).
fn tone(n: usize, a: f64) -> Vec<f32> {
    (0..n).map(|i| ((i as f64 * 997.0 / SR as f64 * std::f64::consts::TAU).sin() * a) as f32).collect()
}
#[test]
fn a_mono_programme_is_one_loudspeaker() {
    let n = SR as usize * 6;
    let mut r = Rig::new(1);
    let m = r.mono(tone(n, 0.1));
    r.clip(0, m, 0.0, 6.0, 0.0);
    let loud = |r: &Rig| {
        let (p, s) = r.snap();
        let off = measure_sequence(&p, &s, SR, (0, n as i64), &r.assets, &mut |_| true).unwrap().loudness.integrated;
        // the meters say the same
        let mut mx = Mixer::new(SR);
        let mut out = vec![0.0; 2 * 4800];
        let mut live = 0.0;
        for k in 0..60 {
            live = mx.render(&p, &s, k * 4800, &mut out, &r.assets, &RenderOpts { offline: true, ..Default::default() }).loudness.integrated;
        }
        (off, live)
    };
    let near = |v: (f32, f32), w: f32| (v.0 - w).abs() < 0.05 && (v.1 - w).abs() < 0.05;
    // on both sides of a stereo programme it is two loudspeakers
    let two = loud(&r);
    assert!(near(two, -20.0), "{two:?}");
    r.seq_mut().main_format = ChannelFormat::Mono;
    let one = loud(&r);
    assert!(near(one, -23.0), "{one:?}");
    // and back
    r.seq_mut().main_format = ChannelFormat::Stereo;
    assert!(near(loud(&r), -20.0));
    // a change while it plays begins the measurement again, by the new rule
    let (p, s) = r.snap();
    let mut q = (*s).clone();
    q.main_format = ChannelFormat::Mono;
    let q = std::sync::Arc::new(q);
    let mut mx = Mixer::new(SR);
    let mut out = vec![0.0; 2 * 4800];
    let o = RenderOpts { offline: true, ..Default::default() };
    (0..20).for_each(|k| _ = mx.render(&p, &s, k * 4800, &mut out, &r.assets, &o));
    let mut last = 0.0;
    for k in 20..60 {
        last = mx.render(&p, &q, k * 4800, &mut out, &r.assets, &o).loudness.integrated;
    }
    assert!((last + 23.0).abs() < 0.1, "{last}");
}
/// Every channel of a file counts by its place, wherever the file has it; the LFE does not.
#[test]
fn a_file_of_more_channels_is_measured_as_it_is() {
    let n = SR as usize * 5;
    let x = tone(n, 0.1);
    let put = |channels: usize, k: usize| {
        let mut v = vec![0.0f32; n * channels];
        v.iter_mut().skip(k).step_by(channels).zip(&x).for_each(|(a, b)| *a = *b);
        MemAsset::new(SR, channels as u32, v)
    };
    let of = |channels: usize, k: usize, layout: &str| measure_asset_bed(&put(channels, k), layout, 0, n as i64).unwrap();
    let want = |place: usize, seven: bool| match (place, seven) {
        (3, _) => None,
        // BS.1770-5 table 4: 1.41 for what stands at 60 to 120 degrees, 1 elsewhere
        (4 | 5, _) => Some(-23.0 + 10.0 * 1.41f32.log10()),
        _ => Some(-23.0),
    };
    for (channels, layout, places) in [
        (6usize, "5.1", vec![0, 1, 2, 3, 4, 5]),
        (6, "", vec![0, 1, 2, 3, 4, 5]),
        (6, "L C R Ls Rs LFE", vec![0, 2, 1, 4, 5, 3]),
        (6, "FL FR FC LFE BL BR", vec![0, 1, 2, 3, 4, 5]),
        (8, "7.1", vec![0, 1, 2, 3, 4, 5, 6, 7]),
        (8, "FL FR FC LFE BL BR SL SR", vec![0, 1, 2, 3, 6, 7, 4, 5]),
    ] {
        for (k, place) in places.iter().enumerate() {
            let (f, b) = of(channels, k, layout).unwrap();
            assert_eq!(f, if channels == 6 { ChannelFormat::Surround51 } else { ChannelFormat::Surround71 });
            let is = b.all.loudness.integrated;
            match want(*place, channels == 8) {
                Some(w) => assert!((is - w).abs() < 0.05, "{layout} channel {k}: {is} of {w}"),
                None => assert!(is < -69.0, "{layout} channel {k}: {is}"),
            }
            for (c, m) in b.channels.iter().enumerate() {
                assert!(if c == *place { (m.peak + 20.0).abs() < 0.1 } else { m.peak < -100.0 }, "{layout} channel {k} place {c}: {}", m.peak);
            }
            // its true peak is that of the loudest channel
            assert!((b.all.true_peak + 20.0).abs() < 0.2);
        }
    }
    for (channels, layout) in [(2, "stereo"), (4, "quad"), (6, "ambisonic"), (8, "discrete")] {
        assert!(of(channels, 0, layout).is_none(), "{channels} {layout}");
    }
}
