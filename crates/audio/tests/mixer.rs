//! Mixer behaviour: null tests, determinism, seeking, transitions, routing, edits.
mod common;
use common::*;
use pn_audio::{Mixer, RenderOpts};
use pn_base::Time;
use pn_model::*;
use std::sync::Arc;

#[test]
fn neutral_mix_is_bit_exact() {
    let mut r = Rig::new(2);
    let x = stereo_noise(1, 0.2, 48000);
    let m = r.media(2, x.clone());
    r.clip(0, m, 0.0, 1.0, 0.0);
    let y = r.render(0, 48000);
    assert_eq!(x, y);
    // starting anywhere, also before zero
    let y = r.render(-100, 1000);
    assert!(y[..200].iter().all(|v| *v == 0.0));
    assert_eq!(&y[200..], &x[..1800]);
    let y = r.render(12345, 1000);
    assert_eq!(&y[..], &x[24690..26690]);
    // a mono source reaches both sides at unity
    let mut r = Rig::new(1);
    let x = noise(2, 0.2, 9600);
    let m = r.mono(x.clone());
    r.clip(0, m, 0.1, 0.2, 0.0);
    let y = r.render(4800, 9600);
    assert_eq!(left(&y), x);
    assert_eq!(right(&y), x);
}

#[test]
fn strip_latency_is_compensated() {
    // a limiter that never acts must not move or change anything, on tracks or on the master
    let mut r = Rig::new(2);
    let x = stereo_noise(3, 0.05, 48000);
    let m = r.media(2, x.clone());
    r.clip(0, m, 0.0, 1.0, 0.0);
    let neg: Vec<f32> = x.iter().map(|v| -v).collect();
    let m2 = r.media(2, neg);
    r.clip(1, m2, 0.0, 1.0, 0.0);
    r.strip(0, &[("lim_on", 1.0), ("lim_ceiling", -1.0)]);
    r.master(&[("lim_on", 1.0)]);
    let y = r.render(0, 48000);
    assert!(peak(&y) == 0.0, "tracks with and without limiter cancel exactly");
}

fn busy_rig() -> Rig {
    let mut r = Rig::new(4);
    let a = r.media(2, music(1, 48000 * 12));
    let b = r.media(2, music(2, 48000 * 12));
    let n = r.mono(noise(5, 0.05, 48000 * 12));
    let c1 = r.clip(0, a, 0.0, 2.0, 1.0);
    let c2 = r.clip(0, b, 2.0, 3.0, 2.0);
    r.edit(c2, |c| c.head = Some(Transition { kind: "audio_fade".into(), dur: Time::from_secs(0.4), align: 0.5, ..Default::default() }));
    r.edit(c1, |c| c.fade_in = Time::from_secs(0.3));
    let c3 = r.clip(1, b, 0.3, 4.0, 0.5);
    r.edit(c3, |c| {
        c.speed = 1.37;
        c.preserve_pitch = false;
    });
    let c4 = r.clip(2, n, 0.5, 1.0, 0.0);
    r.edit(c4, |c| c.reverse = true);
    let s = schemas::clip_audio();
    r.edit(c3, |c| {
        c.audio
            .set_keys(
                s,
                "volume",
                vec![
                    Keyframe::new(Time::ZERO, -6.0),
                    Keyframe::new(Time::from_secs(1.0), 2.0),
                    Keyframe::new(Time::from_secs(2.0), -20.0).with(Interp::Bezier),
                    Keyframe::new(Time::from_secs(3.0), 0.0),
                ],
            )
            .unwrap();
        c.audio.set_f(s, "pan", -30.0).unwrap();
    });
    r.clip(3, a, 0.0, 5.0, 4.0);
    r.strip(
        0,
        &[
            ("eq_on", 1.0),
            ("eq2_gain", 4.0),
            ("eq5_gain", -6.0),
            ("comp_on", 1.0),
            ("comp_threshold", -24.0),
            ("comp_ratio", 4.0),
            ("volume", -3.0),
        ],
    );
    r.strip(1, &[("eq_on", 1.0), ("eq3_gain", -5.0), ("gate_on", 1.0), ("gate_threshold", -50.0), ("width", 140.0)]);
    r.strip(3, &[("duck_on", 1.0), ("duck_source", 0.0), ("duck_threshold", -30.0), ("lim_on", 1.0), ("lim_ceiling", -9.0)]);
    r.master(&[("lim_on", 1.0), ("lim_ceiling", -1.0), ("comp_on", 1.0), ("comp_threshold", -20.0), ("comp_ratio", 2.0)]);
    r
}

#[test]
fn block_size_does_not_change_a_single_sample() {
    let r = busy_rig();
    let n = 48000 * 4;
    let a = r.render(0, n);
    assert!(rms(&a) > 0.02);
    for sizes in [&[512usize][..], &[64], &[1, 7, 333, 1024, 4096, 63, 65], &[4801]] {
        let b = r.render_blocks(0, n, sizes);
        assert_eq!(max_diff(&a, &b), 0.0, "{sizes:?}");
    }
    let p = r.render_opts(0, n, &RenderOpts { parallel: true, ..Rig::opts() });
    assert_eq!(max_diff(&a, &p), 0.0, "parallel rendering is identical");
}

#[test]
fn seeking_matches_a_continuous_render() {
    let r = busy_rig();
    let n = 48000 * 5;
    let full = r.render(0, n);
    for at in [24000usize, 48001, 96000, 100003, 150000, 190017] {
        let o = RenderOpts { offline: false, ..Default::default() };
        let y = r.render_opts(at as i64, 24000, &o);
        let k = 2400; // 50 ms
        let d = null_db(&full[(at + k) * 2..(at + 24000) * 2], &y[k * 2..]);
        assert!(d < -60.0, "seek to {at}: {d:.1} dB");
    }
}

#[test]
fn blade_cuts_are_transparent() {
    let mut whole = Rig::new(1);
    let m = whole.media(2, music(3, 48000 * 6));
    whole.clip(0, m, 0.0, 5.0, 0.5);
    whole.strip(0, &[("comp_on", 1.0), ("comp_threshold", -30.0), ("eq_on", 1.0), ("eq2_gain", 6.0)]);
    let a = whole.render(0, 48000 * 5);
    let mut cut = Rig::new(1);
    let m = cut.media(2, music(3, 48000 * 6));
    cut.clip(0, m, 0.0, 1.2, 0.5);
    let c = cut.clip(0, m, 1.2, 1.4, 1.7);
    cut.edit(c, |c| c.key_origin = Time::from_secs(1.2));
    let c = cut.clip(0, m, 2.6, 2.4, 3.1);
    cut.edit(c, |c| c.key_origin = Time::from_secs(2.6));
    cut.strip(0, &[("comp_on", 1.0), ("comp_threshold", -30.0), ("eq_on", 1.0), ("eq2_gain", 6.0)]);
    let b = cut.render(0, 48000 * 5);
    assert_eq!(max_diff(&a, &b), 0.0);
}

#[test]
fn reverse_is_exact_and_hard_edges_are_declicked() {
    let mut r = Rig::new(1);
    let x = noise(9, 0.3, 48000);
    let m = r.mono(x.clone());
    let c = r.clip(0, m, 0.0, 1.0, 0.0);
    r.edit(c, |c| c.reverse = true);
    let y = left(&r.render(0, 48000));
    let mut rev = x.clone();
    rev.reverse();
    assert_eq!(y, rev);
    // trimmed tone: the 1 ms ramps tame the edges, edge_ms 0 gives the raw cut
    let mut r = Rig::new(1);
    let m = r.mono(sine(100.0, 0.5, 96000));
    r.clip(0, m, 0.1, 0.5, 0.2525);
    let soft = r.render(0, 48000);
    let raw = r.render_opts(0, 48000, &RenderOpts { edge_ms: 0.0, ..Rig::opts() });
    let (a, b) = (roughness(&left(&soft)), roughness(&left(&raw)));
    assert!(b > 0.4 && a < 0.05, "soft {a} raw {b}");
    assert_eq!(left(&raw)[4800], 0.5 * (2.0 * std::f64::consts::PI * 100.0 * 0.2525).sin() as f32);
}

#[test]
fn equal_power_crossfade_keeps_power_constant() {
    let mut r = Rig::new(1);
    let a = r.mono(noise(21, 0.1, 48000 * 4));
    let b = r.mono(noise(22, 0.1, 48000 * 4));
    r.clip(0, a, 0.0, 1.5, 0.5);
    let c = r.clip(0, b, 1.5, 1.5, 1.0);
    r.edit(c, |c| c.head = Some(Transition { kind: "audio_fade".into(), dur: Time::from_secs(1.0), align: 0.5, ..Default::default() }));
    let y = left(&r.render(0, 48000 * 3));
    let w = 4800;
    let levels: Vec<f64> = y.chunks(w).map(|c| db(rms(c))).collect();
    let nominal = db(0.1);
    for (i, l) in levels.iter().enumerate() {
        assert!((l - nominal).abs() < 0.45, "window {i}: {l:.2} dB vs {nominal:.2}");
    }
    // the same material on both sides (through edit) crossfades with constant gain
    let mut r = Rig::new(1);
    let x = noise(21, 0.1, 48000 * 4);
    let a = r.mono(x.clone());
    r.clip(0, a, 0.0, 1.5, 0.5);
    let c = r.clip(0, a, 1.5, 1.5, 2.0);
    r.edit(c, |c| {
        c.key_origin = Time::from_secs(1.5);
        c.head = Some(Transition { kind: "audio_fade".into(), dur: Time::from_secs(1.0), align: 0.5, ..Default::default() })
    });
    let y = left(&r.render(100, 48000 * 2));
    assert!(max_diff(&y[..], &x[24100..24100 + 96000]) < 1e-6);
}

#[test]
fn fades_follow_their_curves_sample_accurately() {
    let mut r = Rig::new(1);
    let m = r.mono(vec![1.0; 96000]);
    let c = r.clip(0, m, 0.01, 1.0, 0.0);
    r.edit(c, |c| {
        c.fade_in = Time::from_secs(0.25);
        c.fade_out = Time::from_secs(0.125);
    });
    r.clip_audio(c, &[("fade_in_curve", 0.0), ("fade_out_curve", 2.0)]);
    let y = left(&r.render(0, 48000 + 960));
    for i in [0usize, 1, 100, 6000, 11999] {
        let want = i as f64 / 12000.0;
        assert!((y[480 + i] as f64 - want).abs() < 1e-5, "{i}");
    }
    assert_eq!(y[480 + 12000], 1.0);
    for i in [0usize, 10, 3000, 5999] {
        let x = 1.0 - i as f64 / 6000.0;
        let want = 0.5 - 0.5 * (x * std::f64::consts::PI).cos();
        assert!((y[480 + 42000 + i] as f64 - want).abs() < 1e-5, "{i}");
    }
    assert_eq!(y[480 + 48000], 0.0);
}

#[test]
fn varispeed_changes_pitch_and_is_clean() {
    for speed in [0.5, 0.8, 1.5, 2.0] {
        let mut r = Rig::new(1);
        let m = r.mono(sine(1000.0, 0.5, 48000 * 6));
        let c = r.clip(0, m, 0.0, 2.0, 0.5);
        r.edit(c, |c| {
            c.speed = speed;
            c.preserve_pitch = false;
        });
        let y = left(&r.render(0, 96000));
        let (f, a) = dominant(&y[4096..4096 + 65536]);
        assert!((f - 1000.0 * speed).abs() < 0.05 && (a - 0.5).abs() < 0.015, "{speed}: {f} {a}");
        // sample positions are exact: compare with the ideal signal
        let err = (4800..90000)
            .map(|i| (y[i] as f64 - 0.5 * (2.0 * std::f64::consts::PI * 1000.0 * (0.5 + i as f64 / 48000.0 * speed)).sin()).abs())
            .fold(0.0, f64::max);
        assert!(err < 1e-5, "{speed}: {err}");
    }
}

#[test]
fn speed_ramp_follows_the_remap() {
    let mut r = Rig::new(1);
    let m = r.mono(sine(500.0, 0.5, 48000 * 8));
    let c = r.clip(0, m, 0.0, 3.0, 0.0);
    r.edit(c, |c| {
        c.preserve_pitch = false;
        c.remap = vec![
            RemapPoint { t: Time::ZERO, src: Time::ZERO, interp: Interp::Linear, ..Default::default() },
            RemapPoint { t: Time::SECOND, src: Time::SECOND, interp: Interp::Linear, ..Default::default() },
            RemapPoint { t: Time::SECOND * 2, src: Time::SECOND * 3, interp: Interp::Linear, ..Default::default() },
            RemapPoint { t: Time::SECOND * 3, src: Time::from_secs(3.5), interp: Interp::Linear, ..Default::default() },
        ];
    });
    let y = left(&r.render(0, 48000 * 3));
    for (from, want) in [(8000, 500.0), (56000, 1000.0), (104000, 250.0)] {
        let (f, a) = dominant(&y[from..from + 32768]);
        assert!((f - want).abs() < 0.05 && (a - 0.5).abs() < 0.015, "{from}: {f} {a}");
    }
}

#[test]
fn pan_volume_mute_solo_and_phase() {
    let mut r = Rig::new(3);
    let m = r.mono(vec![0.25; 48000]);
    for t in 0..3 {
        r.clip(t, m, 0.0, 1.0, 0.0);
    }
    r.strip(0, &[("volume", -6.0206)]);
    r.strip(1, &[("pan", -100.0)]);
    r.strip(2, &[("phase", 1.0)]);
    let y = r.render(0, 4800);
    let (l, rr) = (y[4000], y[4001]);
    assert!((l - (0.125 + 0.25 * 2f32.sqrt() - 0.25)).abs() < 1e-4 && (rr - (0.125 - 0.25)).abs() < 1e-4, "{l} {rr}");
    r.track_mut(2).muted = true;
    let y = r.render(0, 4800);
    assert!((y[4001] - 0.125).abs() < 1e-4);
    r.track_mut(1).solo = true;
    let y = r.render(0, 4800);
    assert!(y[4001].abs() < 1e-6 && (y[4000] - 0.25 * 2f32.sqrt()).abs() < 1e-4);
}

#[test]
fn channel_modes_and_downmix() {
    let mut r = Rig::new(1);
    let mut d = vec![];
    for _ in 0..4800 {
        d.extend([0.1, 0.2, 0.3, 0.4, 0.05, 0.06]);
    }
    let m = r.media(6, d);
    let c = r.clip(0, m, 0.0, 0.1, 0.0);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let y = r.render(0, 4800);
    assert!((y[2000] - (0.1 + 0.3 * h + 0.05 * h)).abs() < 1e-6 && (y[2001] - (0.2 + 0.3 * h + 0.06 * h)).abs() < 1e-6);
    for (mode, want) in [(1u8, 0.1f32), (2, 0.2), (4 + 2, 0.3), (4 + 5, 0.06)] {
        r.edit(c, |c| c.channel_mode = mode);
        let y = r.render(0, 4800);
        assert!((y[2000] - want).abs() < 1e-6 && (y[2001] - want).abs() < 1e-6, "{mode}");
    }
}

#[test]
fn compound_clips_null_against_the_flat_timeline() {
    let build = |nested: bool| {
        let mut r = Rig::new(1);
        let m = r.media(2, music(7, 48000 * 6));
        if nested {
            let mut inner = Sequence {
                id: 2,
                audio: vec![Arc::new(Track { id: 50, kind: TrackKind::Audio, ..Default::default() })],
                ..Default::default()
            };
            let c = Clip {
                id: 77,
                media: m,
                start: Time::from_secs(0.1),
                dur: Time::from_secs(4.0),
                src_in: Time::from_secs(1.0),
                ..Default::default()
            };
            Arc::make_mut(&mut inner.audio[0]).clips.push(Arc::new(c));
            inner.master.set_f(schemas::track_audio(), "volume", -4.0).unwrap();
            r.p.add_sequence(inner);
            let id = r.p.new_id();
            let c = Clip {
                id,
                kind: ClipKind::Compound,
                sequence: 2,
                start: Time::from_secs(0.3377),
                dur: Time::from_secs(3.0),
                src_in: Time::from_secs(0.5),
                ..Default::default()
            };
            r.track_mut(0).clips.push(Arc::new(c));
        } else {
            let c = r.clip(0, m, 0.3377, 3.0, 1.4);
            r.clip_audio(c, &[("volume", -4.0)]);
        }
        r.render(0, 48000 * 4)
    };
    let (a, b) = (build(true), build(false));
    assert!(rms(&a) > 0.02);
    assert!(max_diff(&a, &b) < 1e-6, "{}", max_diff(&a, &b));
}

#[test]
fn multicam_plays_the_selected_angle_and_recursion_is_bounded() {
    let mut r = Rig::new(1);
    let (a, b) = (r.mono(vec![0.1; 48000]), r.mono(vec![0.3; 48000]));
    let mut inner = Sequence { id: 2, multicam: true, ..Default::default() };
    for (i, m) in [a, b].into_iter().enumerate() {
        let c = Clip { id: 70 + i as u64, media: m, dur: Time::SECOND, ..Default::default() };
        inner.audio.push(Arc::new(Track { id: 50 + i as u64, kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() }));
    }
    r.p.add_sequence(inner);
    let id = r.p.new_id();
    r.track_mut(0).clips.push(Arc::new(Clip {
        id,
        kind: ClipKind::Multicam,
        sequence: 2,
        angle: 1,
        dur: Time::SECOND,
        ..Default::default()
    }));
    assert!((r.render(0, 2400)[2000] - 0.3).abs() < 1e-6);
    r.edit(id, |c| c.angle = 0);
    assert!((r.render(0, 2400)[2000] - 0.1).abs() < 1e-6);
    // a sequence that contains itself must neither crash nor hang
    r.edit(id, |c| {
        c.kind = ClipKind::Compound;
        c.sequence = 1;
    });
    r.render(0, 2400);
}

#[test]
fn reversed_and_varispeed_compounds() {
    let mut r = Rig::new(1);
    let x = noise(4, 0.2, 48000 * 2);
    let m = r.mono(x.clone());
    let mut inner =
        Sequence { id: 2, audio: vec![Arc::new(Track { id: 50, kind: TrackKind::Audio, ..Default::default() })], ..Default::default() };
    Arc::make_mut(&mut inner.audio[0]).clips.push(Arc::new(Clip { id: 77, media: m, dur: Time::SECOND * 2, ..Default::default() }));
    r.p.add_sequence(inner);
    let id = r.p.new_id();
    r.track_mut(0).clips.push(Arc::new(Clip {
        id,
        kind: ClipKind::Compound,
        sequence: 2,
        dur: Time::SECOND * 2,
        reverse: true,
        ..Default::default()
    }));
    let y = left(&r.render(0, 96000));
    let mut rev = x.clone();
    rev.reverse();
    assert!(max_diff(&y, &rev) < 1e-6, "{}", max_diff(&y, &rev));
}

#[test]
fn ducking_lowers_the_music_before_the_voice_starts() {
    let mut r = Rig::new(2);
    let voice = r.mono(noise(3, 0.1, 48000));
    let music = r.mono(sine(330.0, 0.5, 48000 * 4));
    r.clip(0, voice, 1.0, 1.0, 0.0);
    r.clip(1, music, 0.0, 4.0, 0.0);
    r.strip(
        1,
        &[
            ("duck_on", 1.0),
            ("duck_source", 0.0),
            ("duck_amount", 12.0),
            ("duck_attack", 40.0),
            ("duck_release", 300.0),
            ("duck_threshold", -40.0),
        ],
    );
    r.strip(0, &[("volume", -20.0)]);
    let y = left(&r.render(0, 48000 * 4));
    let lv = |t: f64| {
        let i = (t * 48000.0) as usize;
        db(rms(&y[i..i + 2400]) * 2f64.sqrt())
    };
    assert!((lv(0.5) - db(0.5)).abs() < 0.05);
    let just_before = lv(1.0 - 0.05 / 2.0 - 0.02);
    assert!(just_before < db(0.5) - 0.5 || lv(0.96) < db(0.5) - 0.2, "{just_before}");
    assert!((lv(1.5) - (db(0.5) - 12.0)).abs() < 1.5, "{}", lv(1.5));
    assert!((lv(3.8) - db(0.5)).abs() < 0.1);
}

#[test]
fn meters_report_tracks_and_master() {
    let mut r = Rig::new(2);
    let m = r.mono(sine(1000.0, 0.5, 48000 * 4));
    r.clip(0, m, 0.0, 4.0, 0.0);
    let (p, s) = r.snap();
    let mut x = Mixer::new(SR);
    let mut out = vec![0.0; 48000 * 4 * 2];
    let f = x.render(&p, &s, 0, &mut out, &r.assets, &Rig::opts()).clone();
    assert_eq!((f.end, f.tracks.len(), f.tracks[0].track), (192000, 2, 10));
    assert!((f.tracks[0].bus.peak[0] - 0.5).abs() < 1e-3 && f.tracks[1].bus.peak[0] == 0.0);
    assert!((f.master.rms[1] - 0.5 / 2f32.sqrt()).abs() < 1e-3);
    assert!((f.correlation - 1.0).abs() < 1e-4);
    // 0.5 peak stereo sine: -6.02 dBFS -> -6.02 LUFS
    assert!((f.loudness.integrated + 6.02).abs() < 0.1, "{}", f.loudness.integrated);
    assert!((20.0 * f.true_peak[0].log10() + 6.02).abs() < 0.05);
}
/// A disabled clip is not there: not a sample of it, nothing on the meters, nothing that ducks, also beside clips that fade into it.
#[test]
fn a_disabled_clip_contributes_no_sample() {
    let build = |on: Option<bool>| {
        let mut r = Rig::new(3);
        let bed = r.mono(sine(330.0, 0.3, 48000 * 6));
        let loud = r.mono(noise(5, 0.8, 48000 * 6));
        r.clip(0, bed, 0.0, 2.0, 0.0);
        let after = r.clip(0, bed, 4.0, 2.0, 2.0);
        r.edit(after, |c| c.head = Some(Transition { kind: "audio_fade".into(), dur: Time::from_secs(0.4), align: 0.0, ..Default::default() }));
        r.clip(1, bed, 0.0, 6.0, 0.0);
        // the bed on the second track gives way to the third, where the same clip lies once more
        r.strip(1, &[("duck_on", 1.0), ("duck_source", 2.0), ("duck_amount", 12.0), ("duck_threshold", -40.0)]);
        if let Some(on) = on {
            for k in [0, 2] {
                let c = r.clip(k, loud, 2.0, 2.0, 1.0);
                r.edit(c, |c| c.enabled = on);
            }
        }
        r
    };
    let all = |r: &Rig| r.render(0, 48000 * 6);
    let (gone, off, on) = (build(None), build(Some(false)), build(Some(true)));
    assert!(max_diff(&all(&gone), &all(&on)) > 0.5, "enabled it is heard");
    assert_eq!(max_diff(&all(&gone), &all(&off)), 0.0, "disabled it is not there");
    // the meters of its tracks stand still while the playhead is in it
    let meters = |r: &Rig| {
        let (p, s) = r.snap();
        let mut out = vec![0.0; 48000 * 2];
        let f = Mixer::new(SR).render(&p, &s, 48000 * 5 / 2, &mut out, &r.assets, &Rig::opts()).clone();
        (f.tracks[0].bus.peak[0], f.tracks[2].bus.peak[0], f.master.peak[0], f.loudness.integrated)
    };
    let (g, d, o) = (meters(&gone), meters(&off), meters(&on));
    assert!(o.0 > 0.5 && o.1 > 0.5 && o.2 > 0.5, "{o:?}");
    assert_eq!((d.0, d.1), (0.0, 0.0), "{d:?}");
    assert_eq!((d.2, d.3), (g.2, g.3), "{d:?}");
}

/// A tone of its own in every channel, through every mapping: the choices of a clip and of its media, every format of a track, and channels that are
/// put into another order, taken twice or left out. What comes out on either side is what the figures of BS.775 say, channel by channel.
#[test]
fn a_tone_per_channel_through_every_mapping() {
    use pn_model::ChannelFormat::{self, *};
    const N: usize = 4800;
    let hz = |c: usize| 250.0 * (c + 1) as f64;
    let h = std::f32::consts::FRAC_1_SQRT_2;
    // (left, right) of every place of a source with so many channels
    let surround = |n: usize, f: ChannelFormat| -> Vec<[f32; 2]> {
        let six = [[1.0, 0.0], [0.0, 1.0], [h, h], [0.0, 0.0], [h, 0.0], [0.0, h]];
        let all = [six[0], six[1], six[2], six[3], six[4], six[5], [h, 0.0], [0.0, h]];
        let places = if f == Surround51 { 6 } else { 8 };
        (0..n).map(|i| if i < places { all[i] } else { [0.0; 2] }).collect()
    };
    let places = |n: usize, mode: u8, f: ChannelFormat| -> Vec<[f32; 2]> {
        let one = |c: usize| (0..n).map(|i| if i == c { [1.0, 1.0] } else { [0.0; 2] }).collect::<Vec<_>>();
        let mono = |v: Vec<[f32; 2]>| -> Vec<[f32; 2]> { if n == 1 { vec![[1.0, 1.0]] } else { v.into_iter().map(|g| [(g[0] + g[1]) / 2.0; 2]).collect() } };
        match (mode, f) {
            (1, _) => one(0),
            (2, _) => one(if n > 1 { 1 } else { 0 }),
            (3, _) => mono(if n > 2 { surround(n, Surround71) } else { vec![[1.0, 0.0], [0.0, 1.0]] }),
            (m, _) if m >= 4 => one(m as usize - 4),
            (_, Mono) => mono(if n > 2 { surround(n, Surround71) } else { vec![[1.0, 0.0], [0.0, 1.0]] }),
            (_, Adaptive) if n > 2 => (0..n).map(|i| if i % 2 == 0 { [1.0, 0.0] } else { [0.0, 1.0] }).collect(),
            _ if n == 1 => one(0),
            _ if n == 2 => vec![[1.0, 0.0], [0.0, 1.0]],
            (_, Surround51) => surround(n, Surround51),
            _ => surround(n, Surround71),
        }
    };
    let orders: [&[u8]; 8] = [&[], &[2, 1], &[0], &[1, 0], &[2, 2], &[0, 0, 3], &[6, 5, 4, 3, 2, 1], &[1, 2, 0, 0, 5, 6, 7, 8]];
    let (mut checked, mut heard) = (0, 0);
    for n in [1usize, 2, 6, 8] {
        let mut d = vec![0.0f32; N * 2 * n];
        for i in 0..N * 2 {
            for c in 0..n {
                d[i * n + c] = (0.1 * (2.0 * std::f64::consts::PI * hz(c) * i as f64 / 48000.0).sin()) as f32;
            }
        }
        let mut r = Rig::new(1);
        let m = r.media(n as u32, d);
        let c = r.clip(0, m, 0.0, 0.2, 0.0);
        for format in pn_model::CHANNEL_FORMATS {
            r.track_mut(0).feed.format = format;
            for mode in 0..12u8 {
                for order in orders {
                    // as a choice of the clip, and as one of its media; a clip's own wins
                    for by_media in [false, true] {
                        let (own, of_media) = if by_media { (vec![], order.to_vec()) } else { (order.to_vec(), if order.is_empty() { vec![] } else { vec![0] }) };
                        r.edit(c, |c| (c.channel_mode, c.channel_order) = (if by_media { 0 } else { mode }, own));
                        let x = r.p.media_mut(m).unwrap();
                        (x.channel_mode, x.channel_order) = (if by_media { mode } else { 0 }, of_media);
                        let y = r.render(0, N);
                        let g = places(n, mode, format);
                        for k in 0..n {
                            let at = |p: usize| order.get(p).map_or(Some(p), |o| (*o as usize).checked_sub(1));
                            let want: [f32; 2] = std::array::from_fn(|s| (0..n).filter(|p| at(*p) == Some(k)).map(|p| g[p][s]).sum::<f32>() * 0.1);
                            for side in 0..2 {
                                // amplitude of its tone: the window holds whole periods of all of them
                                let w = 2.0 * std::f64::consts::PI * hz(k) / 48000.0;
                                let (mut a, mut b) = (0.0f64, 0.0f64);
                                for i in N / 4..N / 4 + 192 * 12 {
                                    let v = y[i * 2 + side] as f64;
                                    a += v * (w * i as f64).sin();
                                    b += v * (w * i as f64).cos();
                                }
                                let got = (a / (192.0 * 6.0)) as f32;
                                assert!((got - want[side]).abs() < 1e-4 && (b / (192.0 * 6.0)).abs() < 1e-4, "{n} channels, mode {mode}, {format:?}, order {order:?}, by media {by_media}: channel {k} on side {side} is {got}, not {}", want[side]);
                                checked += 1;
                                heard += (want[side] > 0.0) as usize;
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 20_000 && heard > 4000, "{checked} {heard}");
}
