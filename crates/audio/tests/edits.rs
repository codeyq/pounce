//! Edits while playing: no clicks, state survives.
mod common;
use common::*;
use pn_audio::{Mixer, RenderOpts};
use pn_base::Time;
use pn_model::*;

/// Plays `blocks` blocks of 512; `edit` may change the rig before any block. Returns the left channel.
fn play(r: &mut Rig, blocks: usize, mut edit: impl FnMut(usize, &mut Rig)) -> Vec<f32> {
    let o = RenderOpts::default();
    let mut m = Mixer::new(SR);
    let mut out = vec![];
    let (mut p, mut s) = r.snap();
    for k in 0..blocks {
        let before = r.p.clone();
        edit(k, r);
        if r.p != before {
            (p, s) = r.snap();
        }
        let mut b = vec![0.0; 1024];
        m.render(&p, &s, k as i64 * 512, &mut b, &r.assets, &o);
        out.extend(left(&b));
    }
    out
}
/// A 110 Hz tone of amplitude 0.4 has second differences of 8e-5; anything above this limit is a click.
const CLICK: f32 = 2.5e-3;
fn tone_rig() -> Rig {
    let mut r = Rig::new(2);
    let a = r.mono(sine(110.0, 0.4, 48000 * 20));
    let b = r.mono(sine(146.83, 0.2, 48000 * 20));
    r.clip(0, a, 0.0, 10.0, 0.0);
    r.clip(1, b, 0.0, 10.0, 0.0);
    r
}

#[test]
fn parameter_edits_glide() {
    let mut r = tone_rig();
    let y = play(&mut r, 400, |k, r| match k {
        50 => r.strip(0, &[("volume", -18.0)]),
        80 => r.strip(0, &[("volume", 3.0)]),
        100 => r.strip(0, &[("pan", -70.0)]),
        120 => r.strip(0, &[("eq_on", 1.0), ("eq2_gain", 9.0), ("eq1_freq", 80.0)]),
        140 => r.strip(0, &[("eq2_freq", 300.0), ("eq2_gain", -9.0)]),
        160 => r.strip(0, &[("eq3_type", 4.0), ("eq3_gain", 6.0)]),
        180 => r.strip(0, &[("comp_on", 1.0), ("comp_threshold", -30.0), ("comp_makeup", 6.0)]),
        200 => r.strip(0, &[("comp_on", 0.0)]),
        220 => r.strip(0, &[("eq_on", 0.0)]),
        240 => r.strip(0, &[("gate_on", 1.0), ("gate_threshold", -10.0)]),
        260 => r.strip(0, &[("gate_on", 0.0)]),
        280 => r.strip(0, &[("width", 0.0)]),
        300 => r.strip(0, &[("phase", 1.0)]),
        320 => r.master(&[("volume", -9.0)]),
        340 => r.master(&[("lim_on", 1.0), ("lim_ceiling", -20.0)]),
        360 => r.strip(0, &[("lim_on", 1.0), ("lim_ceiling", -20.0)]),
        _ => {}
    });
    for (k, c) in y[4608..].chunks(512 * 10).enumerate() {
        let (v, i, b) = roughest(c);
        if v > 2e-4 {
            println!("block {}: {v:.5} at {i} ({b})", 9 + k * 10 + b);
        }
    }
    let q = roughness(&y[4800..]);
    assert!(q < CLICK, "{q}");
    assert!(rms(&y[180000..]) > 1e-3);
}

#[test]
fn clip_edits_crossfade() {
    for (name, f) in [
        ("slip", (|r: &mut Rig, c: u64| r.edit(c, |c| c.src_in = Time::from_secs(0.7777))) as fn(&mut Rig, u64)),
        ("move", |r, c| r.edit(c, |c| c.start = Time::from_secs(0.1234))),
        ("delete", |r, c| r.track_mut(0).clips.retain(|x| x.id != c)),
        ("trim tail before playhead", |r, c| r.edit(c, |c| c.dur = Time::from_secs(1.0))),
        ("trim head past playhead", |r, c| {
            r.edit(c, |c| {
                c.start = Time::from_secs(3.0);
                c.src_in = Time::from_secs(3.0);
                c.dur = Time::from_secs(5.0);
            })
        }),
        ("disable", |r, c| r.edit(c, |c| c.enabled = false)),
        ("speed", |r, c| {
            r.edit(c, |c| {
                c.speed = 1.25;
                c.preserve_pitch = false
            })
        }),
        ("reverse", |r, c| r.edit(c, |c| c.reverse = true)),
        ("fade under the playhead", |r, c| r.edit(c, |c| c.fade_in = Time::from_secs(4.0))),
        ("volume", |r, c| r.clip_audio(c, &[("volume", -20.0)])),
        ("pan", |r, c| r.clip_audio(c, &[("pan", 60.0)])),
        ("media offline", |r, c| {
            let m = r.p.seq(1).unwrap().clip(c).unwrap().media;
            r.p.media_mut(m).unwrap().path = "/gone".into();
        }),
        ("mute", |r, _| r.track_mut(0).muted = true),
        ("solo other", |r, _| r.track_mut(1).solo = true),
        ("remove track", |r, _| {
            r.seq_mut().audio.remove(0);
        }),
        ("add track", |r, _| {
            let m = r.mono(sine(98.0, 0.2, 48000 * 12));
            let c = std::sync::Arc::new(Clip { id: 5000, media: m, dur: Time::from_secs(10.0), ..Default::default() });
            r.seq_mut().audio.push(std::sync::Arc::new(Track { id: 99, kind: TrackKind::Audio, clips: vec![c], ..Default::default() }));
        }),
        ("reorder tracks", |r, _| r.seq_mut().audio.swap(0, 1)),
    ] {
        let mut r = tone_rig();
        let c = r.p.seq(1).unwrap().audio[0].clips[0].id;
        // 220 blocks = 2.35 s; the edit happens at block 150 = 1.6 s
        let y = play(&mut r, 220, |k, r| {
            if k == 150 {
                f(r, c)
            }
        });
        let q = roughness(&y[2400..]);
        assert!(q < CLICK, "{name}: {q}");
    }
}

#[test]
fn untouched_dsp_state_survives_edits() {
    // edits on other tracks, blade cuts and far-away clips must not change a single sample of a compressed track
    let build = || {
        let mut r = tone_rig();
        r.strip(0, &[("comp_on", 1.0), ("comp_threshold", -35.0), ("eq_on", 1.0), ("eq2_gain", 5.0)]);
        r.track_mut(1).muted = true;
        r
    };
    let a = play(&mut build(), 200, |_, _| {});
    let mut r = build();
    let c = r.p.seq(1).unwrap().audio[0].clips[0].id;
    let b = play(&mut r, 200, |k, r| match k {
        60 => {
            // blade at 0.9 s, right behind and in front of the playhead
            r.edit(c, |c| c.dur = Time::from_secs(0.9));
            let m = r.p.seq(1).unwrap().clip(c).unwrap().media;
            let d = r.clip(0, m, 0.9, 9.1, 0.9);
            r.edit(d, |d| d.key_origin = Time::from_secs(0.9));
        }
        80 => r.strip(1, &[("volume", -30.0)]),
        90 => {
            let m = r.p.seq(1).unwrap().clip(c).unwrap().media;
            r.clip(0, m, 11.0, 1.0, 0.0);
        }
        100 => r.seq_mut().markers.push(Marker::default()),
        _ => {}
    });
    assert_eq!(max_diff(&a, &b), 0.0);
}

#[test]
fn automation_is_zipper_free() {
    let mut r = tone_rig();
    let s = schemas::track_audio();
    let keys = (0..80).map(|i| Keyframe::new(Time::from_secs(i as f64 * 0.05), if i % 2 == 0 { 0.0 } else { -24.0 })).collect::<Vec<_>>();
    r.track_mut(0).audio.set_keys(s, "volume", keys).unwrap();
    r.track_mut(0).audio.set_keys(s, "pan", vec![Keyframe::new(Time::ZERO, -100.0), Keyframe::new(Time::from_secs(4.0), 100.0)]).unwrap();
    r.strip(0, &[("eq_on", 1.0)]);
    r.track_mut(0)
        .audio
        .set_keys(s, "eq3_gain", vec![Keyframe::new(Time::ZERO, -12.0), Keyframe::new(Time::from_secs(2.0), 12.0)])
        .unwrap();
    r.track_mut(0)
        .audio
        .set_keys(s, "eq3_freq", vec![Keyframe::new(Time::ZERO, 60.0), Keyframe::new(Time::from_secs(2.0), 2000.0)])
        .unwrap();
    let y = play(&mut r, 360, |_, _| {});
    assert!(roughness(&y) < CLICK, "{:?}", roughest(&y));
    // a linear dB ramp is followed exactly (compare with the ideal at a few points of a DC signal)
    let mut r = Rig::new(1);
    let m = r.mono(vec![0.5; 96000]);
    r.clip(0, m, 0.0, 2.0, 0.0);
    r.track_mut(0).audio.set_keys(s, "volume", vec![Keyframe::new(Time::ZERO, -30.0), Keyframe::new(Time::from_secs(1.0), 0.0)]).unwrap();
    let y = left(&r.render(0, 48000));
    for i in [0usize, 777, 10000, 24000, 47000] {
        let want = 0.5 * 10f64.powf((-30.0 + 30.0 * i as f64 / 48000.0) / 20.0);
        assert!((y[i] as f64 / want - 1.0).abs() < 2e-4, "{i}: {} {want}", y[i]);
    }
}

#[test]
fn effect_chains_change_without_clicks() {
    let fx = |id: u64, kind: &str| Effect::new(id, kind);
    for (name, f) in [
        ("track: add a compressor", (|r: &mut Rig| r.track_mut(0).afx.push(Effect::new(1, "compressor"))) as fn(&mut Rig)),
        ("track: add noise reduction (latency)", |r| r.track_mut(0).afx.push(Effect::new(1, "noise_reduction"))),
        ("track: remove", |r| r.track_mut(0).afx.clear()),
        ("track: reorder", |r| r.track_mut(0).afx.reverse()),
        ("track: disable", |r| r.track_mut(0).afx[0].enabled = false),
        ("master: add eq", |r| r.seq_mut().master_fx.push(Effect::new(2, "eq"))),
        ("master: add limiter (latency)", |r| r.seq_mut().master_fx.push(Effect::new(2, "limiter"))),
        ("master: remove", |r| r.seq_mut().master_fx.clear()),
        ("clip: add chorus", |r| {
            let c = r.p.seq(1).unwrap().audio[0].clips[0].id;
            r.edit(c, |c| c.afx.push(Effect::new(3, "chorus")))
        }),
        ("clip: add leveler (latency)", |r| {
            let c = r.p.seq(1).unwrap().audio[0].clips[0].id;
            r.edit(c, |c| c.afx.push(Effect::new(3, "leveler")))
        }),
    ] {
        let mut r = tone_rig();
        r.track_mut(0).afx = vec![fx(10, "eq"), fx(11, "limiter")];
        r.seq_mut().master_fx = vec![fx(12, "filter")];
        let y = play(&mut r, 260, |k, r| {
            if k == 150 {
                f(r)
            }
        });
        assert!(y.iter().all(|v| v.is_finite()));
        let q = roughness(&y[2400..]);
        assert!(q < 2.0 * CLICK, "{name}: {:?}", roughest(&y[2400..]));
        // and it keeps sounding
        assert!(rms(&y[250 * 512..]) > 0.05, "{name}: {}", rms(&y[250 * 512..]));
    }
}

#[test]
fn edits_inside_a_playing_compound_glide() {
    let mut r = Rig::new(1);
    let m = r.mono(sine(110.0, 0.4, 48000 * 20));
    let mut inner = Sequence {
        id: 2,
        audio: vec![std::sync::Arc::new(Track { id: 50, kind: TrackKind::Audio, ..Default::default() })],
        ..Default::default()
    };
    std::sync::Arc::make_mut(&mut inner.audio[0]).clips.push(std::sync::Arc::new(Clip {
        id: 77,
        media: m,
        dur: Time::SECOND * 18,
        ..Default::default()
    }));
    r.p.add_sequence(inner);
    let id = r.p.new_id();
    r.track_mut(0).clips.push(std::sync::Arc::new(Clip {
        id,
        kind: ClipKind::Compound,
        sequence: 2,
        dur: Time::SECOND * 18,
        ..Default::default()
    }));
    let y = play(&mut r, 260, |k, r| {
        let s = schemas::track_audio();
        match k {
            100 => r.p.seq_mut(2).unwrap().track_mut(50).unwrap().audio.set_f(s, "volume", -18.0).unwrap(),
            180 => r.p.seq_mut(2).unwrap().track_mut(50).unwrap().audio.set_f(s, "eq_on", 1.0).unwrap(),
            _ => {}
        }
    });
    assert!(roughness(&y[300..]) < CLICK, "{:?}", roughest(&y[300..]));
    let end = rms(&y[150 * 512..170 * 512]) * 2f64.sqrt();
    assert!((db(end) - (db(0.4) - 18.0)).abs() < 0.2, "{}", db(end));
}

#[test]
fn transitions_and_fades_added_under_the_playhead() {
    let mut r = Rig::new(1);
    let a = r.mono(sine(110.0, 0.3, 48000 * 20));
    let b = r.mono(sine(146.83, 0.3, 48000 * 20));
    r.clip(0, a, 0.0, 2.0, 1.0);
    let c = r.clip(0, b, 2.0, 4.0, 1.0);
    let y = play(&mut r, 300, |k, r| {
        // the playhead is at 1.6 s: a transition that has already begun appears, then disappears again
        if k == 150 {
            r.edit(c, |c| {
                c.head = Some(Transition { kind: "audio_fade".into(), dur: Time::from_secs(1.4), align: 0.5, ..Default::default() })
            });
        }
        if k == 175 {
            r.edit(c, |c| c.head = None);
        }
    });
    let q = roughest(&y[2400..]);
    assert!(q.0 < 2.0 * CLICK, "{q:?}");
}

#[test]
fn rapid_structural_edits_do_not_click() {
    let mut r = tone_rig();
    r.seq_mut().master_fx = vec![Effect::new(12, "filter")];
    let kinds = ["limiter", "eq", "noise_reduction", "filter", "compressor"];
    let y = play(&mut r, 260, |k, r| {
        // a different program and track chain every 10 to 30 ms
        if (100..160).contains(&k) && (k % 3 != 1) {
            r.seq_mut().master_fx = vec![Effect::new(100 + k as u64, kinds[k % 5]), Effect::new(300 + k as u64, kinds[(k / 2) % 5])];
            r.track_mut(0).afx = vec![Effect::new(500 + k as u64, kinds[(k + 2) % 5])];
        }
    });
    let q = roughest(&y[2400..]);
    assert!(q.0 < 2.0 * CLICK, "{q:?}");
    assert!(rms(&y[240 * 512..]) > 0.05);
}
/// A disabled clip contributes no sample, and no meter sees it: what is heard is what there would be without it, also around it and in a nested
/// timeline.
#[test]
fn a_disabled_clip_is_silent_on_every_meter() {
    let n = 48000 * 6;
    // alone on the first track, beside one on the second
    let build = || {
        let mut r = Rig::new(2);
        let (a, b) = (r.mono(sine(440.0, 0.5, n)), r.mono(sine(146.83, 0.2, n)));
        let x = r.clip(0, a, 1.0, 2.0, 0.5);
        let y = r.clip(0, b, 3.0, 2.0, 0.0);
        let z = r.clip(1, b, 0.0, 5.0, 0.0);
        (r, x, y, z)
    };
    let heard = |r: &Rig| {
        let (p, s) = r.snap();
        let mut m = Mixer::new(SR);
        let mut out = vec![0.0; n * 2];
        let f = m.render(&p, &s, 0, &mut out, &r.assets, &Rig::opts()).clone();
        (out, f)
    };
    let (full, f) = heard(&build().0);
    assert!(f.tracks[0].bus.peak[0] > 0.1 && peak(&full) > 0.1, "there is something to hear");
    // one of three, then both of the track, then everything
    let (mut r, x, y, z) = build();
    let without = |gone: &[pn_base::Id]| {
        let (mut r, ..) = build();
        for t in 0..2 {
            r.track_mut(t).clips.retain(|c| !gone.contains(&c.id));
        }
        heard(&r)
    };
    let mut off = vec![];
    for id in [x, y, z] {
        r.edit(id, |c| c.enabled = false);
        off.push(id);
        let ((got, f), (want, g)) = (heard(&r), without(&off));
        assert_eq!(max_diff(&got, &want), 0.0, "{} disabled: not what there would be without them", off.len());
        for k in 0..2 {
            assert_eq!((f.tracks[k].bus.peak, f.tracks[k].bus.rms), (g.tracks[k].bus.peak, g.tracks[k].bus.rms), "{} disabled: the meter of track {k}", off.len());
        }
        assert_eq!((f.master.peak, f.true_peak), (g.master.peak, g.true_peak));
        if off.len() >= 2 {
            assert_eq!(f.tracks[0].bus.peak, [0.0; 2], "nothing is on its meter");
        }
    }
    let (got, f) = heard(&r);
    assert!(got.iter().all(|v| *v == 0.0), "silence: {}", peak(&got));
    assert!(f.master.peak == [0.0; 2] && f.loudness.integrated < -69.0, "{:?} {}", f.master.peak, f.loudness.integrated);
    // a nested timeline that is disabled is silent too
    let (mut r, ..) = build();
    let inner = r.seq;
    let outer = {
        let t = Track { id: r.p.new_id(), kind: TrackKind::Audio, ..Default::default() };
        r.p.add_sequence(Sequence { name: "outer".into(), rate: r.p.seq(inner).unwrap().rate, audio: vec![std::sync::Arc::new(t)], ..Default::default() })
    };
    r.seq = outer;
    let id = r.p.new_id();
    let c = Clip { id, kind: ClipKind::Compound, sequence: inner, dur: Time::from_secs(5.0), ..Default::default() };
    r.track_mut(0).clips.push(std::sync::Arc::new(c));
    assert!(peak(&heard(&r).0) > 0.1);
    r.edit(id, |c| c.enabled = false);
    assert!(heard(&r).0.iter().all(|v| *v == 0.0));
    r.edit(id, |c| c.enabled = true);
    r.seq = inner;
    for id in [x, y, z] {
        r.edit(id, |c| c.enabled = false);
    }
    r.seq = outer;
    assert!(heard(&r).0.iter().all(|v| *v == 0.0), "what is disabled inside");
}
/// The pitch switch of a speed change: on, a tone keeps its pitch at every speed; off, it is as high as it is fast. Forwards and backwards.
#[test]
fn the_pitch_switch_keeps_or_moves_the_pitch() {
    for speed in [0.5f64, 0.8, 1.25, 1.5, 2.0] {
        for reverse in [false, true] {
            for preserve in [true, false] {
                let mut r = Rig::new(1);
                let m = r.mono(sine(440.0, 0.4, 48000 * 12));
                let c = r.clip(0, m, 0.0, 4.0, 1.0);
                r.edit(c, |c| (c.speed, c.reverse, c.preserve_pitch) = (speed, reverse, preserve));
                let y = left(&r.render(0, 48000 * 4));
                let (hz, amp) = dominant(&y[48000..48000 + 65536]);
                let want = if preserve { 440.0 } else { 440.0 * speed };
                assert!((hz / want - 1.0).abs() < 2e-3 && amp > 0.3, "{speed}x reverse {reverse} preserve {preserve}: {hz:.2} Hz at {amp:.2}, want {want}");
            }
        }
    }
}
