//! Proof that the render path neither allocates nor frees after warm-up (counting global allocator).
mod common;
use common::*;
use pn_audio::listen::{Generator, ListenMode, Signal};
use pn_audio::{DeviceChoice, Mixer, Player, PlayerConfig, RenderOpts, fx};
use pn_base::Time;
use pn_model::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

struct Counting;
thread_local! { static COUNT: Cell<(bool, u64)> = const { Cell::new((false, 0)) }; }
fn hit() {
    let _ = COUNT.try_with(|c| {
        let (on, n) = c.get();
        if on {
            c.set((on, n + 1));
        }
    });
}
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        hit();
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        hit();
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        hit();
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counting = Counting;
fn counted<R>(f: impl FnOnce() -> R) -> (R, u64) {
    COUNT.with(|c| c.set((true, 0)));
    let r = f();
    let n = COUNT.with(|c| c.replace((false, 0)).1);
    (r, n)
}

#[test]
fn render_is_allocation_free() {
    let mut r = Rig::new(7);
    let a = r.media(2, music(1, 48000 * 14));
    let b = r.mono(noise(5, 0.05, 48000 * 14));
    // clips starting and ending all the time, on every kind of path
    for i in 0..6 {
        let t = i as f64;
        let c = r.clip(0, a, t, 1.0, t);
        if i % 2 == 1 {
            r.edit(c, |c| {
                c.head = Some(Transition { kind: "audio_fade".into(), dur: Time::from_secs(0.3), align: 0.5, ..Default::default() })
            });
        }
        let c = r.clip(1, b, t + 0.3, 0.5, t);
        r.edit(c, |c| {
            c.speed = 1.3;
            c.preserve_pitch = false;
            c.fade_in = Time::from_secs(0.1);
        });
        let c = r.clip(2, a, t + 0.1, 0.8, t);
        r.edit(c, |c| c.speed = 0.8);
        let c = r.clip(3, b, t + 0.1, 0.8, t);
        r.edit(c, |c| c.reverse = true);
        let c = r.clip(4, a, t, 1.0, t);
        r.clip_audio(c, &[("pitch", 3.0)]);
        // fast ones, with the pitch kept and without, as fast as is heard and faster, and one that comes to its speed
        let c = r.clip(6, a, t, 0.7, 0.0);
        r.edit(c, |c| (c.speed, c.preserve_pitch) = ([2.0, 8.0, 16.0, 40.0, 16.0, 4.0][i], i != 4));
        let c = r.clip(6, a, t + 0.75, 0.25, t);
        r.edit(c, |c| c.remap = [(0.0, t), (0.1, t + 0.1), (0.2, t + 3.0), (0.25, t + 3.1)].map(|p| RemapPoint { t: Time::from_secs(p.0), src: Time::from_secs(p.1), interp: Interp::Linear, ..Default::default() }).to_vec());
    }
    let mut inner =
        Sequence { id: 2, audio: vec![Arc::new(Track { id: 50, kind: TrackKind::Audio, ..Default::default() })], ..Default::default() };
    Arc::make_mut(&mut inner.audio[0]).clips.push(Arc::new(Clip { id: 77, media: a, dur: Time::SECOND * 6, ..Default::default() }));
    r.p.add_sequence(inner);
    let id = r.p.new_id();
    r.track_mut(5).clips.push(Arc::new(Clip {
        id,
        kind: ClipKind::Compound,
        sequence: 2,
        start: Time::from_secs(0.5),
        dur: Time::SECOND * 5,
        ..Default::default()
    }));
    for t in 0..7 {
        r.strip(t, &[("eq_on", 1.0), ("eq2_gain", 4.0), ("comp_on", 1.0), ("gate_on", 1.0), ("lim_on", 1.0)]);
    }
    r.strip(1, &[("duck_on", 1.0)]);
    let s = schemas::track_audio();
    r.track_mut(0)
        .audio
        .set_keys(s, "volume", (0..60).map(|i| Keyframe::new(Time::from_secs(i as f64 * 0.1), -(i as f32 % 7.0))).collect())
        .unwrap();
    r.master(&[("lim_on", 1.0), ("eq_on", 1.0)]);
    let (p, s) = r.snap();
    let o = RenderOpts::default();
    let mut m = Mixer::new(SR);
    let mut out = vec![0.0f32; 1024];
    m.set_project(&p, &s, &o);
    m.prefetch(&p, 48000, &r.assets, &o);
    m.render(&p, &s, 0, &mut out, &r.assets, &o);
    let mut total = 0;
    for k in 1..560i64 {
        m.prefetch(&p, 24000, &r.assets, &o);
        let (_, n) = counted(|| m.render(&p, &s, k * 512, &mut out, &r.assets, &o).end);
        assert_eq!(n, 0, "block {k} allocated or freed {n} times");
        total += n;
    }
    assert_eq!(total, 0);
    assert!(peak(&out) >= 0.0);
}

#[test]
fn every_effect_and_nested_playback_is_allocation_free() {
    let n = schemas::AUDIO_FX.len();
    let mut r = Rig::new(n + 2);
    // a room that is there
    let room = std::env::temp_dir().join(format!("pn-noalloc-{}.wav", std::process::id()));
    let h: Vec<f32> = (0..20_000).map(|i| (i as f32 * 1.7).sin() * (-i as f32 / 4000.0).exp() * 0.1).collect();
    pn_audio::offline::write_wav(&room, SR, 1, 32, &h).unwrap();
    let a = r.media(2, music(1, 48000 * 6));
    for (i, s) in schemas::AUDIO_FX.iter().enumerate() {
        r.clip(i, a, 0.0, 4.0, 0.0);
        r.track_mut(i).afx.push(Effect::new(900 + i as u64, s.id));
        if s.id == pn_audio::ir::KIND {
            r.track_mut(i).afx[0].params.set_text("ir", &room.to_string_lossy());
        }
        // what others have in a text
        let own = match s.id {
            "match_eq" => Some(("curve", pn_audio::analysis::tone::curve_text(&std::array::from_fn(|i| if i % 2 == 0 { 5.0 } else { -5.0 })))),
            "room_tone" => Some(("profile", fx::NoiseProfile { db: std::array::from_fn(|_| -50.0) }.to_text())),
            "sample_repair" => {
                // of the recording that the clip plays too, and it plays it stretched
                let c = Arc::make_mut(&mut r.track_mut(i).clips[0]);
                let of = pn_model::samples::Recording::Media { media: c.media, stream: 0, holds: 0 };
                let v: Vec<_> = (0..2000).map(|i| pn_model::samples::SampleEdit { start: i * 61, channel: (i % 3) as u8, values: vec![0.1; 9] }).collect();
                let mut e = Effect::new(990, s.id);
                e.params.set_text("edits", &pn_model::samples::to_text(Some(&of), &v));
                c.afx.push(e);
                c.speed = 1.25;
                let v: Vec<_> = (0..2000).map(|i| pn_model::samples::SampleEdit { start: i * 97, channel: (i % 3) as u8, values: vec![0.2; 12] }).collect();
                Some(("edits", pn_model::samples::to_text(None, &v)))
            }
            _ => None,
        };
        if let Some((k, t)) = own {
            r.track_mut(i).afx[0].params.set_text(k, &t);
        }
        // one animated parameter per effect
        if let Some(d) = s.defs.iter().find(|d| d.ty == ParamType::Float) {
            let k = vec![Keyframe::new(Time::ZERO, d.smin), Keyframe::new(Time::from_secs(2.0), d.smax)];
            r.track_mut(i).afx[0].params.set_keys(s, d.id, k).unwrap();
        }
    }
    // clip effects starting in the middle
    for k in 0..3 {
        let c = r.clip(n, a, 0.4 + k as f64, 0.8, 1.0);
        r.edit(c, |c| {
            c.afx = vec![Effect::new(40 + k, "compressor"), Effect::new(50 + k, "reverb"), Effect::new(60 + k, "noise_reduction")]
        });
    }
    // a reversed compound with an inner effect
    let mut inner = Sequence {
        id: 2,
        audio: vec![Arc::new(Track { id: 50, kind: TrackKind::Audio, afx: vec![Effect::new(70, "eq")], ..Default::default() })],
        ..Default::default()
    };
    Arc::make_mut(&mut inner.audio[0]).clips.push(Arc::new(Clip { id: 77, media: a, dur: Time::SECOND * 4, ..Default::default() }));
    inner.master_fx.push(Effect::new(71, "limiter"));
    r.p.add_sequence(inner);
    let id = r.p.new_id();
    r.track_mut(n + 1).clips.push(Arc::new(Clip {
        id,
        kind: ClipKind::Compound,
        sequence: 2,
        start: Time::from_secs(0.5),
        dur: Time::SECOND * 3,
        reverse: true,
        ..Default::default()
    }));
    r.seq_mut().master_fx = vec![Effect::new(80, "leveler"), Effect::new(81, "limiter")];
    let (p, s) = r.snap();
    let o = RenderOpts::default();
    let mut m = Mixer::new(SR);
    let mut out = vec![0.0f32; 1024];
    let slots = pn_audio::ir::settle(&p, &s, SR);
    assert!(slots.len() == 1 && slots[0].get().is_some_and(|x| x.is_ok()));
    let _ = std::fs::remove_file(&room);
    m.set_project(&p, &s, &o);
    m.prefetch(&p, 48000, &r.assets, &o);
    m.render(&p, &s, 0, &mut out, &r.assets, &o);
    for k in 1..340i64 {
        m.prefetch(&p, 48000, &r.assets, &o);
        let (_, n) = counted(|| m.render(&p, &s, k * 512, &mut out, &r.assets, &o).end);
        assert_eq!(n, 0, "block {k} allocated or freed {n} times");
    }
}

/// The callback of the device: at every speed there is, while one turns into another, when it pauses and when it begins.
#[test]
fn the_callback_of_the_device_is_allocation_free() {
    const NS: u64 = 1_000_000_000;
    let mut r = Rig::new(2);
    let a = r.media(2, music(1, 48000 * 14));
    let b = r.mono(noise(5, 0.05, 48000 * 14));
    for i in 0..200 {
        let t = i as f64 * 1.2;
        r.clip(0, a, t, 1.1, (i % 5) as f64);
        r.clip(1, b, t + 0.3, 1.0, (i % 7) as f64);
    }
    let p = Player::new(PlayerConfig { rate: SR, device: DeviceChoice::Manual, ..Default::default() }, Arc::new(TestAssets(r.assets.0.clone()))).unwrap();
    let (proj, seq) = r.snap();
    p.set_project(&proj, &seq);
    let (mut host, mut buffer, mut heard, mut calls) = (10 * NS, vec![0.0f32; 512], 0f32, 0);
    let mut pull = |secs: f64, what: &str| {
        heard = 0.0;
        for _ in 0..(secs * SR as f64 / 256.0) as usize {
            let t = std::time::Instant::now();
            while p.is_playing() && p.stats().queued < 256 && t.elapsed().as_secs() < 20 {
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
            let (_, n) = counted(|| p.pump(&mut buffer, host));
            assert_eq!(n, 0, "{what}: the callback allocated or freed {n} times");
            (host, calls, heard) = (host + 256 * NS / SR as u64, calls + 1, buffer.iter().fold(heard, |m, v| m.max(v.abs())));
        }
        (heard, host)
    };
    for (from, speeds) in [(1.0, [1.0, 2.0, 0.25, 4.0, 8.0, 16.0, 20.0, 1.5]), (200.0, [-1.0, -2.0, -0.25, -4.0, -8.0, -16.0, -20.0, -1.5])] {
        p.play(Time::from_secs(from), speeds[0]);
        let t = std::time::Instant::now();
        while !p.is_playing() && t.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let mut now = pull(0.2, "the beginning").1;
        for v in speeds {
            p.set_speed(v, p.position_at(now) + Time::from_secs(0.4 * p.speed()));
            let (h, at) = pull(1.0, &format!("to {v}"));
            now = at;
            // (there is no speed above 16)
            assert_eq!(p.speed(), v.clamp(-16.0, 16.0), "it has turned");
            assert!(h > 0.01, "{v}: {h}");
        }
        assert_eq!(p.stats().underruns, 0);
        p.pause();
        pull(0.1, "the pause");
    }
    // the control room: the generator, what is heard of it, trims and delays, while they change
    let l = p.listen().clone();
    for (k, signal) in [Signal::Tone, Signal::Pink, Signal::White, Signal::Beep, Signal::Off].into_iter().enumerate() {
        l.set_generator(Generator { signal, level: -12.0, every: 0.2, to: [k % 2 == 0, true], ..Default::default() });
        l.set_speakers([-1.0 - k as f32, 2.0], [k as f32 * 7.0, 3.0]);
        l.set_level(-3.0 * k as f32);
        l.set_mode(if k % 2 == 0 { ListenMode::Mono } else { ListenMode::Side });
        l.set_mute(k == 3);
        pull(0.3, &format!("the control room, {signal:?}"));
    }
    // the sampler: more keys than voices, choke groups, sounds that nobody else holds and that end while they are heard
    for k in 0..48u64 {
        let sound: pn_audio::pads::Sound = vec![0.1f32; 2 * (400 + 300 * k as usize)].into();
        assert!(l.pads.hit(pn_audio::pads::Hit { sound, gain: 0.5, group: (k % 4) as u8, at: 0 }));
        pull(0.02, "a key of the sampler");
    }
    pull(1.0, "the sampler rings out");
    assert_eq!((l.pads.heard(), l.pads.sounding()), (48, 0));
    assert!(calls > 3000, "{calls}");
}

/// Recordings of sound fields that begin and end all the time, turned by keys, decoded for stereo and 5.1, and binaural while that is heard: what plays
/// neither allocates nor frees (aud-ambisonics).
#[test]
fn sound_fields_are_allocation_free() {
    let mut r = Rig::new(2);
    let a = r.media(16, noise(9, 0.05, 48000 * 4 * 16));
    r.p.media_mut(a).unwrap().info.audio[0].layout = "ambisonic 3".into();
    let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
    for i in 0..6 {
        let t = i as f64 * 0.6;
        for track in 0..2 {
            let c = r.clip(track, a, t, 0.5, 0.0);
            r.edit(c, |c| c.audio.set_keys(schemas::clip_audio(), "field_yaw", vec![key(0.0, 0.0), key(0.5, 170.0)]).unwrap());
        }
    }
    r.track_mut(1).feed.format = ChannelFormat::Surround51;
    pn_audio::sound_field::set_monitor(true, false, [30.0, 0.0, 0.0]);
    let (p, s) = r.snap();
    let o = RenderOpts::default();
    let mut m = Mixer::new(SR);
    let mut out = vec![0.0f32; 1024];
    m.set_project(&p, &s, &o);
    m.prefetch(&p, 48000, &r.assets, &o);
    m.render(&p, &s, 0, &mut out, &r.assets, &o);
    let mut heard: f32 = 0.0;
    for k in 1..340i64 {
        m.prefetch(&p, 24000, &r.assets, &o);
        let (_, n) = counted(|| m.render(&p, &s, k * 512, &mut out, &r.assets, &o).end);
        assert_eq!(n, 0, "block {k} allocated or freed {n} times");
        heard = heard.max(peak(&out));
    }
    pn_audio::sound_field::set_monitor(false, false, [0.0; 3]);
    assert!(heard > 0.0);
}

/// Clips that are put into the sound field and begin and end all the time, moved by keys (direction, height, spread), on stereo and 5.1, binaural while that
/// is heard, switched while they play: what plays neither allocates nor frees (aud-ambisonics).
#[test]
fn placed_clips_are_allocation_free() {
    let mut r = Rig::new(2);
    let (a, b) = (r.mono(noise(9, 0.05, 48000 * 4)), r.media(2, noise(8, 0.05, 48000 * 4 * 2)));
    let key = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
    for i in 0..6 {
        let t = i as f64 * 0.6;
        for track in 0..2 {
            let c = r.clip(track, if i % 2 == 0 { a } else { b }, t, 0.5, 0.0);
            r.clip_audio(c, &[("field_on", 1.0)]);
            for (id, v) in [("field_azimuth", 170.0), ("field_elevation", 80.0), ("field_spread", 120.0)] {
                r.edit(c, |c| c.audio.set_keys(schemas::clip_audio(), id, vec![key(0.0, 0.0), key(0.5, v)]).unwrap());
            }
        }
    }
    r.track_mut(1).feed.format = ChannelFormat::Surround51;
    let (p, s) = r.snap();
    let o = RenderOpts::default();
    let mut m = Mixer::new(SR);
    let mut out = vec![0.0f32; 1024];
    m.set_project(&p, &s, &o);
    m.prefetch(&p, 48000, &r.assets, &o);
    m.render(&p, &s, 0, &mut out, &r.assets, &o);
    let mut heard: f32 = 0.0;
    for k in 1..340i64 {
        pn_audio::sound_field::set_monitor(k / 40 % 2 == 0, false, [k as f64, 0.0, 0.0]);
        m.prefetch(&p, 24000, &r.assets, &o);
        let (_, n) = counted(|| m.render(&p, &s, k * 512, &mut out, &r.assets, &o).end);
        assert_eq!(n, 0, "block {k} allocated or freed {n} times");
        heard = heard.max(peak(&out));
    }
    pn_audio::sound_field::set_monitor(false, false, [0.0; 3]);
    assert!(heard > 0.0);
}
