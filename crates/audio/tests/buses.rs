//! Buses, sends and groups: routing nulls, latency compensation to the sample, solo, seeking, edits while playing.
mod common;
use common::*;
use pn_audio::{Mixer, RenderOpts};
use pn_base::{Id, Time};
use pn_model::*;
use std::sync::Arc;

fn bus(r: &mut Rig, name: &str) -> Id {
    let id = r.p.new_id();
    r.seq_mut().buses.push(Arc::new(Bus { id, name: name.into(), ..Default::default() }));
    id
}
fn edit_bus(r: &mut Rig, id: Id, f: impl FnOnce(&mut Bus)) {
    f(r.seq_mut().bus_mut(id).unwrap())
}
/// What a bus ducks under: the track at that place.
fn ducks(r: &mut Rig, id: Id, track: usize) {
    let of = r.seq_mut().audio[track].id;
    edit_bus(r, id, |b| pn_model::duck::set_source(&mut b.audio, Some(of)))
}
fn send(r: &mut Rig, track: usize, to: Id, level: f32, pre: bool) -> Id {
    let id = r.p.new_id();
    let mut s = SendTo { id, bus: to, ..Default::default() };
    s.params.set_f(schemas::send(), "level", level).unwrap();
    s.params.set_f(schemas::send(), "pre", pre as u8 as f32).unwrap();
    r.track_mut(track).feed.sends.push(s);
    id
}
fn fx(r: &mut Rig, kind: &str, set: &[(&str, f32)]) -> Effect {
    let mut e = Effect::new(r.p.new_id(), kind);
    for (k, v) in set {
        e.params.set_f(schemas::audio_fx(kind).unwrap(), k, *v).unwrap();
    }
    e
}
fn rig(tracks: usize, frames: usize) -> (Rig, Vec<f32>) {
    let mut r = Rig::new(tracks);
    let x = stereo_noise(7, 0.1, frames);
    for t in 0..tracks {
        let m = r.media(2, x.clone());
        r.clip(t, m, 0.0, frames as f64 / SR as f64, 0.0);
    }
    (r, x)
}

#[test]
fn a_neutral_submix_is_bit_exact_however_deep() {
    let n = 48000;
    let (mut r, _) = rig(3, n);
    let flat = r.render(0, n);
    let (a, b, c) = (bus(&mut r, "a"), bus(&mut r, "b"), bus(&mut r, "c"));
    // 0 → a → b → c → main, 1 → c, 2 → main
    edit_bus(&mut r, a, |x| x.feed.out = b);
    edit_bus(&mut r, b, |x| x.feed.out = c);
    r.track_mut(0).feed.out = a;
    r.track_mut(1).feed.out = c;
    let deep = r.render(0, n);
    // the same numbers are added in another order: that is all the difference there may be
    assert!(max_diff(&flat, &deep) < 1e-7, "{}", max_diff(&flat, &deep));
    for sizes in [&[64usize][..], &[1, 7, 333, 1024, 4801], &[512]] {
        assert_eq!(max_diff(&deep, &r.render_blocks(0, n, sizes)), 0.0, "{sizes:?}");
    }
    assert_eq!(max_diff(&deep, &r.render_opts(0, n, &RenderOpts { parallel: true, ..Rig::opts() })), 0.0);
    // sends only: the track is heard once, through the send
    r.track_mut(2).feed.sends_only = true;
    let silent = r.render(0, n);
    send(&mut r, 2, c, 0.0, false);
    assert!(max_diff(&flat, &r.render(0, n)) < 1e-7 && max_diff(&flat, &silent) > 0.05);
}

#[test]
fn every_way_is_equally_long_to_the_sample() {
    // an effect that is late but does nothing (noise reduction of 0 dB, 2048 frames) on a bus and on a bus behind it
    let n = 48000;
    let (mut r, _) = rig(3, n);
    let (a, b) = (bus(&mut r, "late"), bus(&mut r, "later"));
    let lr = r.p.seq(r.seq).unwrap().audio[0].id;
    assert_eq!(lr, 10);
    let flat = r.render(0, n);
    for id in [a, b] {
        let e = fx(&mut r, "noise_reduction", &[("reduction", 0.0)]);
        edit_bus(&mut r, id, |x| x.afx.push(e));
    }
    let late = pn_audio::fx::FxChain::new(&r.p.seq(r.seq).unwrap().bus(a).unwrap().afx, SR as f64).latency();
    assert!(late >= 1024);
    edit_bus(&mut r, a, |x| x.feed.out = b);
    r.track_mut(0).feed.out = a;
    r.track_mut(1).feed.out = b;
    let y = r.render(0, n);
    assert!(null_db(&flat, &y) < -110.0, "{}", null_db(&flat, &y));
    // in parallel: the direct sound and the late way cancel when one is turned around
    r.track_mut(1).feed.sends_only = true;
    r.track_mut(1).feed.out = 0;
    r.track_mut(2).clips.clear();
    r.track_mut(0).clips.clear();
    send(&mut r, 1, a, 0.0, false);
    r.track_mut(1).feed.sends_only = false;
    edit_bus(&mut r, a, |x| x.audio.set_f(schemas::track_audio(), "phase", 1.0).unwrap());
    let y = r.render(0, n);
    let one = rms(&flat) / 3.0;
    assert!(db(rms(&y) / one) < -100.0, "{}", db(rms(&y) / one));
}

/// aud-busses: forty routings by chance (tracks and buses to the main output, to buses or nowhere, sends before and after the fader, with a level, a place and
/// a switch, faders, mutes, groups): what comes out is the sum over every way from a source to the output of the product of the gains on it.
#[test]
fn every_routing_is_the_sum_of_its_ways() {
    let n = 9600;
    let mut seed = 77u64;
    let mut dice = move |k: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % k
    };
    let mut sounding = 0;
    for round in 0..40 {
        const T: usize = 4;
        const B: usize = 5;
        let mut r = Rig::new(T);
        let src: Vec<Vec<f32>> = (0..T).map(|t| stereo_noise(100 + t as u64, 0.1, n)).collect();
        for (t, x) in src.iter().enumerate() {
            let m = r.media(2, x.clone());
            r.clip(t, m, 0.0, n as f64 / SR as f64, 0.0);
        }
        let ids: Vec<Id> = (0..B).map(|k| bus(&mut r, &format!("b{k}"))).collect();
        let gid = r.p.new_id();
        let (gdb, gmute) = (-(dice(60) as f32) / 10.0, dice(8) == 0);
        let mut g = Vca { id: gid, muted: gmute, ..Default::default() };
        g.params.set_f(schemas::vca(), "volume", gdb).unwrap();
        r.seq_mut().vcas.push(g);
        let lin = |db: f32| 10f64.powf(db as f64 / 20.0);
        // node 0..T tracks, T..T+B buses, the output behind them: gains [left, right] of every connection
        let out = T + B;
        let mut ways: Vec<(usize, usize, [f64; 2])> = vec![];
        for node in 0..T + B {
            let db = dice(24) as f32 - 18.0;
            let muted = dice(9) == 0;
            let grouped = dice(4) == 0;
            let open = !muted && !(grouped && gmute);
            let fader = if open { lin(db) * if grouped { lin(gdb) } else { 1.0 } } else { 0.0 };
            // (a bus feeds only those behind it)
            let later: Vec<usize> = (node.max(T - 1) + 1..T + B).collect();
            let to = if later.is_empty() || dice(3) == 0 { out } else { later[dice(later.len())] };
            let nowhere = dice(6) == 0;
            if !nowhere {
                ways.push((node, to, [fader; 2]));
            }
            let mut sends = vec![];
            for _ in 0..dice(3) {
                let Some(d) = (!later.is_empty()).then(|| later[dice(later.len())]) else { break };
                if sends.iter().any(|s: &SendTo| s.bus == ids[d - T]) {
                    continue;
                }
                let (level, pre, on, pan) = (dice(20) as f32 - 16.0, dice(2) == 0, dice(5) > 0, [-100.0f32, -50.0, 0.0, 30.0, 100.0][dice(5)]);
                let mut s = SendTo { id: r.p.new_id(), bus: ids[d - T], ..Default::default() };
                for (k, v) in [("level", level), ("pre", pre as u8 as f32), ("on", on as u8 as f32), ("pan", pan)] {
                    s.params.set_f(schemas::send(), k, v).unwrap();
                }
                sends.push(s);
                if on && open {
                    // (equal power, nothing in the middle)
                    let a = (pan as f64 + 100.0) / 200.0 * std::f64::consts::FRAC_PI_2;
                    let g = lin(level) * if pre { 1.0 } else { fader };
                    ways.push((node, d, [g * a.cos() * 2f64.sqrt(), g * a.sin() * 2f64.sqrt()]));
                }
            }
            let feed = |f: &mut Feed| {
                f.out = if to == out { 0 } else { ids[to - T] };
                f.sends_only = nowhere;
                f.sends = sends.clone();
                f.vca = if grouped { gid } else { 0 };
            };
            if node < T {
                let t = r.track_mut(node);
                feed(&mut t.feed);
                t.muted = muted;
                r.strip(node, &[("volume", db)]);
            } else {
                edit_bus(&mut r, ids[node - T], |b| {
                    feed(&mut b.feed);
                    b.muted = muted;
                    b.audio.set_f(schemas::track_audio(), "volume", db).unwrap();
                });
            }
        }
        // what of every source arrives at every node, in the order in which they feed each other
        let mut want = vec![0.0f32; 2 * n];
        for t in 0..T {
            let mut at = vec![[0.0f64; 2]; T + B + 1];
            at[t] = [1.0; 2];
            for node in 0..T + B {
                for (_, d, g) in ways.iter().filter(|w| w.0 == node) {
                    for c in 0..2 {
                        at[*d][c] += at[node][c] * g[c];
                    }
                }
            }
            sounding += (at[out] != [0.0; 2]) as usize;
            for (w, x) in want.chunks_exact_mut(2).zip(src[t].chunks_exact(2)) {
                for c in 0..2 {
                    w[c] += (x[c] as f64 * at[out][c]) as f32;
                }
            }
        }
        let is = r.render(0, n);
        let d: Vec<f32> = is.iter().zip(&want).map(|(a, b)| a - b).collect();
        let (miss, whole) = (db(rms(&d).max(1e-12)), db(rms(&want).max(1e-12)));
        assert!(miss < -90.0, "round {round}: apart by {miss:.1} dB of {whole:.1}\n{ways:?}");
    }
    assert!(sounding > 80, "{sounding} of 160 sources are heard");
}
/// A circle of buses, made by hand where nothing can make one (edits are refused, files are repaired): whoever walks the routing comes to an end with it, and
/// within a deadline, so that this test comes to one too.
#[test]
fn a_circle_never_hangs() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut r, _) = rig(2, 9600);
        let ids: Vec<Id> = (0..3).map(|k| bus(&mut r, &format!("c{k}"))).collect();
        r.track_mut(0).feed.out = ids[0];
        edit_bus(&mut r, ids[0], |b| b.feed.out = ids[1]);
        edit_bus(&mut r, ids[1], |b| b.feed.out = ids[2]);
        edit_bus(&mut r, ids[2], |b| {
            b.feed.out = ids[0];
            b.feed.sends.push(SendTo { id: 900, bus: ids[2], ..Default::default() })
        });
        let y = r.render(0, 9600);
        let s = r.p.seq(r.seq).unwrap().clone();
        let heard = Heard::of(&s);
        let circles = [(0, 1), (1, 2), (2, 0), (0, 0)].map(|(a, b)| mixing::closes_circle(&s, ids[a], ids[b]));
        let mut p = r.p.clone();
        let wrong = validate::validate(&p).iter().any(|e| e.contains("a bus feeds itself"));
        // a project that is opened has none
        let said = load::settle(&mut p, false).unwrap();
        assert!(!said.is_empty());
        let after = validate::validate(&p).iter().any(|e| e.contains("a bus feeds itself"));
        let _ = tx.send((y.iter().all(|v| v.is_finite()), heard.sounds(10), circles, wrong, after));
    });
    let (finite, _, circles, wrong, after) = rx.recv_timeout(std::time::Duration::from_secs(30)).expect("it hangs, or fails");
    assert!(finite && circles == [true; 4] && wrong && !after, "{circles:?} {wrong} {after}");
}
#[test]
fn sends_have_level_pan_and_place() {
    let n = 24000;
    let (mut r, x) = rig(1, n);
    let a = bus(&mut r, "a");
    r.track_mut(0).feed.sends_only = true;
    r.strip(0, &[("volume", -6.0)]);
    let s = send(&mut r, 0, a, -12.0, false);
    let gain = |r: &Rig| db(rms(&r.render(4800, 12000)) / rms(&x[9600..33600]));
    assert!((gain(&r) + 18.0).abs() < 0.01, "post fader: {}", gain(&r));
    let set = |r: &mut Rig, k: &str, v: f32| r.track_mut(0).feed.sends[0].params.set_f(schemas::send(), k, v).unwrap();
    set(&mut r, "pre", 1.0);
    assert!((gain(&r) + 12.0).abs() < 0.01, "pre fader: {}", gain(&r));
    set(&mut r, "pan", -100.0);
    let y = r.render(4800, 12000);
    assert!(peak(&right(&y)) == 0.0 && (db(rms(&left(&y)) / rms(&left(&x[9600..33600]))) + 12.0 - 3.0103).abs() < 0.01);
    set(&mut r, "on", 0.0);
    assert_eq!(peak(&r.render(4800, 12000)), 0.0);
    // a level that is animated is followed to the sample
    set(&mut r, "on", 1.0);
    set(&mut r, "pan", 0.0);
    r.track_mut(0).feed.sends[0].params.set_keys(schemas::send(), "level", vec![Keyframe::new(Time::ZERO, -40.0), Keyframe::new(Time::from_secs(0.5), 0.0)]).unwrap();
    let y = r.render(0, n);
    for t in [2400usize, 9600, 20000] {
        let want = 10f64.powf((-40.0 + 80.0 * t as f64 / SR as f64) / 20.0);
        let got = rms(&y[2 * t - 64..2 * t + 64]) / rms(&x[2 * t - 64..2 * t + 64]);
        assert!(db(got / want).abs() < 0.1, "{t}: {}", db(got / want));
    }
    let _ = s;
}

#[test]
fn solo_mute_and_groups() {
    let n = 24000;
    let mut r = Rig::new(3);
    for t in 0..3 {
        let m = r.mono(sine([400.0, 1000.0, 2500.0][t], 0.1, n * 2));
        r.clip(t, m, 0.0, 1.0, 0.0);
    }
    let (sub, rev) = (bus(&mut r, "sub"), bus(&mut r, "rev"));
    r.track_mut(0).feed.out = sub;
    r.track_mut(1).feed.out = sub;
    for t in 0..3 {
        send(&mut r, t, rev, -20.0, false);
    }
    // level of each tone in the mix, dB below one direct track
    let tones = |r: &Rig| {
        let y = left(&r.render(4800, 16384));
        [400.0, 1000.0, 2500.0].map(|f| {
            let (mut a, mut b) = (0.0f64, 0.0f64);
            for (i, v) in y.iter().enumerate() {
                let w = 2.0 * std::f64::consts::PI * f * i as f64 / SR as f64;
                let h = pn_audio::dsp::math::hann(i, y.len());
                a += *v as f64 * w.cos() * h;
                b += *v as f64 * w.sin() * h;
            }
            db((a * a + b * b).sqrt() * 4.0 / y.len() as f64 / 0.1)
        })
    };
    let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| if y < -70.0 { *x < -70.0 } else { (x - y).abs() < 0.1 });
    let (full, dry) = (20.0 * 1.1f64.log10(), 0.0);
    assert!(near(tones(&r), [full; 3]), "{:?}", tones(&r));
    r.track_mut(0).solo = true;
    assert!(near(tones(&r), [full, -120.0, -120.0]), "{:?}", tones(&r));
    r.track_mut(0).solo = false;
    edit_bus(&mut r, rev, |b| b.solo = true);
    assert!(near(tones(&r), [-20.0, -20.0, -20.0]), "{:?}", tones(&r));
    edit_bus(&mut r, rev, |b| (b.solo, b.muted) = (false, true));
    assert!(near(tones(&r), [dry; 3]), "{:?}", tones(&r));
    edit_bus(&mut r, rev, |b| b.muted = false);
    edit_bus(&mut r, sub, |b| b.solo = true);
    assert!(near(tones(&r), [dry, dry, -120.0]), "{:?}", tones(&r));
    edit_bus(&mut r, sub, |b| (b.solo, b.muted) = (false, true));
    assert!(near(tones(&r), [-20.0, -20.0, full]), "{:?}", tones(&r));
    edit_bus(&mut r, sub, |b| b.muted = false);
    // a group fader is the sum of the decibels; post-fader sends follow it
    let g = r.p.new_id();
    let mut v = Vca { id: g, ..Default::default() };
    v.params.set_f(schemas::vca(), "volume", -6.0).unwrap();
    r.seq_mut().vcas.push(v);
    r.track_mut(0).feed.vca = g;
    r.track_mut(2).feed.vca = g;
    r.strip(0, &[("volume", -3.0)]);
    assert!(near(tones(&r), [full - 9.0, full, full - 6.0]), "{:?}", tones(&r));
    r.seq_mut().vcas[0].muted = true;
    assert!(near(tones(&r), [-120.0, full, -120.0]), "{:?}", tones(&r));
}

fn busy() -> Rig {
    let mut r = Rig::new(4);
    let m = r.media(2, music(1, 48000 * 8));
    let v = r.mono(noise(5, 0.1, 48000 * 8));
    for t in 0..3 {
        r.clip(t, m, 0.2 * t as f64, 6.0, 0.5 * t as f64);
    }
    r.clip(3, v, 1.0, 1.5, 0.0);
    r.clip(3, v, 4.0, 1.0, 2.0);
    let (sub, rev, par) = (bus(&mut r, "sub"), bus(&mut r, "rev"), bus(&mut r, "par"));
    r.track_mut(0).feed.out = sub;
    r.track_mut(1).feed.out = sub;
    let e = [fx(&mut r, "reverb", &[("mix", 100.0), ("decay", 0.6)]), fx(&mut r, "de_click", &[])];
    edit_bus(&mut r, rev, |b| b.afx = e.to_vec());
    let e = [fx(&mut r, "limiter", &[("lookahead", 5.0)]), fx(&mut r, "eq", &[])];
    edit_bus(&mut r, par, |b| b.afx = e.to_vec());
    let st = schemas::track_audio();
    edit_bus(&mut r, sub, |b| {
        b.feed.sends.push(SendTo { id: 900, bus: par, ..Default::default() });
        for (k, v) in [("comp_on", 1.0), ("comp_threshold", -24.0), ("duck_on", 1.0), ("duck_threshold", -40.0), ("eq_on", 1.0), ("eq2_gain", 4.0)] {
            b.audio.set_f(st, k, v).unwrap();
        }
    });
    ducks(&mut r, sub, 3);
    for t in 0..4 {
        send(&mut r, t, rev, -12.0, t == 1);
    }
    r.master(&[("lim_on", 1.0), ("comp_on", 1.0)]);
    r
}
#[test]
fn block_sizes_and_seeks_do_not_matter() {
    let r = busy();
    let n = 48000 * 4;
    let a = r.render(0, n);
    assert!(rms(&a) > 0.02);
    for sizes in [&[512usize][..], &[64], &[1, 7, 333, 1024, 4096, 63, 65], &[4801]] {
        assert_eq!(max_diff(&a, &r.render_blocks(0, n, sizes)), 0.0, "{sizes:?}");
    }
    assert_eq!(max_diff(&a, &r.render_opts(0, n, &RenderOpts { parallel: true, ..Rig::opts() })), 0.0);
    for at in [24000usize, 48001, 96000, 130007] {
        let y = r.render_opts(at as i64, 24000, &RenderOpts { max_preroll: 4.0, ..Rig::opts() });
        let d = null_db(&a[2 * at..2 * at + 48000], &y);
        assert!(d < -50.0, "{at}: {d}");
    }
}
#[test]
fn a_bus_ducks_to_a_track_at_the_right_time() {
    let n = 48000 * 3;
    let mut r = Rig::new(2);
    let bed = r.mono(sine(300.0, 0.2, n));
    let voice = r.mono(sine(2000.0, 0.2, n));
    r.clip(0, bed, 0.0, 3.0, 0.0);
    r.clip(1, voice, 1.0, 1.0, 0.0);
    let b = bus(&mut r, "bed");
    r.track_mut(0).feed.out = b;
    r.strip(1, &[("volume", -60.0)]);
    let st = schemas::track_audio();
    let set = [("duck_on", 1.0), ("duck_source", 1.0), ("duck_amount", 12.0), ("duck_threshold", -90.0), ("duck_attack", 10.0), ("duck_release", 50.0)];
    let on_track = {
        let mut q = Rig { p: r.p.clone(), assets: TestAssets(r.assets.0.clone()), seq: r.seq };
        q.track_mut(0).feed.out = 0;
        q.strip(0, &set);
        q.render(0, n)
    };
    // the same on the bus, also when another bus is far ahead
    for late in [false, true] {
        edit_bus(&mut r, b, |x| set.iter().filter(|x| x.0 != "duck_source").for_each(|(k, v)| x.audio.set_f(st, k, *v).unwrap()));
        ducks(&mut r, b, 1);
        if late {
            let l = bus(&mut r, "late");
            let e = fx(&mut r, "noise_reduction", &[]);
            edit_bus(&mut r, l, |x| x.afx.push(e));
        }
        let y = r.render(0, n);
        assert!(null_db(&on_track, &y) < -100.0, "{late}: {}", null_db(&on_track, &y));
    }
}

/// Plays blocks of 512 while `edit` changes the project.
fn play(r: &mut Rig, blocks: usize, mut edit: impl FnMut(usize, &mut Rig)) -> Vec<f32> {
    let mut m = Mixer::new(SR);
    let mut out = vec![];
    let o = RenderOpts::default();
    let mut snap = r.snap();
    for k in 0..blocks {
        edit(k, r);
        if r.p.seq(r.seq).unwrap().as_ref() != snap.1.as_ref() {
            snap = r.snap();
        }
        let mut b = vec![0.0f32; 1024];
        m.set_project(&snap.0, &snap.1, &o);
        m.prefetch(&snap.0, 48000, &r.assets, &o);
        m.render(&snap.0, &snap.1, k as i64 * 512, &mut b, &r.assets, &o);
        out.extend(b);
    }
    out
}
#[test]
fn edits_of_the_routing_do_not_click() {
    let mut r = Rig::new(2);
    for t in 0..2 {
        let m = r.mono(sine([200.0, 330.0][t], 0.2, 48000 * 10));
        r.clip(t, m, 0.0, 10.0, 0.0);
    }
    let smooth = roughness(&left(&r.render(4800, 48000)));
    let (mut a, mut b, mut s) = (0, 0, 0);
    let y = play(&mut r, 700, |k, r| match k {
        20 => a = bus(r, "a"),
        60 => r.track_mut(0).feed.out = a,
        100 => s = send(r, 1, a, -6.0, false),
        140 => r.track_mut(1).feed.sends[0].params.set_f(schemas::send(), "level", 3.0).unwrap(),
        180 => r.track_mut(1).feed.sends[0].params.set_f(schemas::send(), "pre", 1.0).unwrap(),
        220 => edit_bus(r, a, |b| b.audio.set_f(schemas::track_audio(), "volume", -9.0).unwrap()),
        260 => b = bus(r, "b"),
        300 => {
            // an effect with latency: everything moves
            let e = fx(r, "noise_reduction", &[("reduction", 0.0)]);
            edit_bus(r, b, |x| x.afx.push(e));
        }
        340 => edit_bus(r, a, |x| x.feed.out = b),
        380 => edit_bus(r, a, |x| x.muted = true),
        420 => edit_bus(r, a, |x| x.muted = false),
        460 => r.track_mut(1).feed.sends.clear(),
        500 => {
            r.seq_mut().vcas.push(Vca { id: 777, ..Default::default() });
            r.seq_mut().vcas[0].params.set_f(schemas::vca(), "volume", -12.0).unwrap();
            r.track_mut(0).feed.vca = 777;
        }
        540 => r.track_mut(0).feed.vca = 0,
        580 => {
            r.seq_mut().remove_bus(a);
        }
        620 => {
            r.seq_mut().remove_bus(b);
        }
        _ => {}
    });
    let _ = s;
    let (worst, at, block) = roughest(&left(&y));
    assert!(worst < 6.0 * smooth + 2e-3, "{worst} (smooth {smooth}) at {at}, block {block}");
    // in the end it is the plain mix again
    let tail = &y[2 * 512 * 660..];
    assert!(null_db(&r.render(512 * 660, tail.len() / 2), tail) < -60.0);
}
#[test]
fn only_values_change_in_place() {
    // a reverb on a bus goes on sounding while other things are edited
    let mut r = Rig::new(1);
    let m = r.mono(noise(3, 0.3, 4800));
    r.clip(0, m, 0.0, 0.1, 0.0);
    let a = bus(&mut r, "rev");
    let e = fx(&mut r, "reverb", &[("mix", 100.0), ("decay", 3.0)]);
    edit_bus(&mut r, a, |b| b.afx.push(e));
    r.track_mut(0).feed.out = a;
    let still = play(&mut r, 120, |_, _| {});
    let y = play(&mut r, 120, |k, r| {
        if k == 60 {
            send(r, 0, a, -90.0, false);
        }
    });
    assert!(null_db(&still[2 * 512 * 70..], &y[2 * 512 * 70..]) < -80.0, "{}", null_db(&still[2 * 512 * 70..], &y[2 * 512 * 70..]));
}
#[test]
fn track_delay_moves_sound_by_whole_samples_both_ways() {
    let n = 48000;
    let (mut r, _) = rig(1, n);
    let x = r.render(0, n);
    for (ms, frames) in [(10.0f32, 480i64), (-7.5, -360), (0.0208333, 1)] {
        r.strip(0, &[("delay", ms)]);
        let y = r.render(0, n);
        let (a, b) = (4800i64, 40000i64);
        let want: Vec<f32> = x[2 * (a - frames) as usize..2 * (b - frames) as usize].to_vec();
        assert_eq!(max_diff(&want, &y[2 * a as usize..2 * b as usize]), 0.0, "{ms}");
    }
    r.strip(0, &[("delay", 0.0), ("phase", 1.0)]);
    let y = r.render(0, n);
    let sum: Vec<f32> = x.iter().zip(&y).map(|(a, b)| a + b).collect();
    assert_eq!(peak(&sum[200..]), 0.0, "a turned polarity cancels");
}
/// aud-meters: every bus has the peak and the RMS of what leaves it, in both channels, whether it goes on into another bus or to the main output; one that
/// is muted or that nobody feeds has nothing, and what has been told is not told again.
#[test]
fn meters_tell_of_every_bus() {
    let mut r = Rig::new(2);
    let (x, y) = (r.mono(sine(1000.0, 0.5, 48000 * 4)), r.mono(sine(400.0, 0.25, 48000 * 4)));
    r.clip(0, x, 0.0, 2.0, 0.0);
    r.clip(1, y, 0.0, 4.0, 0.0);
    let ids: Vec<Id> = ["a", "b", "c", "d"].map(|n| bus(&mut r, n)).to_vec();
    let vol = |r: &mut Rig, id: Id, v: f32| edit_bus(r, id, |b| b.audio.set_f(schemas::track_audio(), "volume", v).unwrap());
    // 0 → b (-20) → a (-6, all to the left) → main, against their order; 1 → c, which is muted; d has no source
    let (a, b) = (ids[0], ids[1]);
    r.track_mut(0).feed.out = b;
    r.track_mut(1).feed.out = ids[2];
    edit_bus(&mut r, b, |x| x.feed.out = a);
    vol(&mut r, b, -20.0);
    vol(&mut r, a, -6.0);
    edit_bus(&mut r, a, |b| b.audio.set_f(schemas::track_audio(), "pan", -100.0).unwrap());
    edit_bus(&mut r, ids[2], |b| b.muted = true);
    let (p, s) = r.snap();
    let mut m = Mixer::new(SR);
    let mut at = 0;
    let mut go = |frames: usize| {
        let mut out = vec![0.0; frames * 2];
        let f = m.render(&p, &s, at, &mut out, &r.assets, &Rig::opts()).clone();
        at += frames as i64;
        (f, out)
    };
    let near = |got: f32, want_db: f64, what: &str| assert!((db(got as f64) - want_db).abs() < 0.1, "{what}: {} dB, not {want_db}", db(got as f64));
    let (f, _) = go(90_000);
    assert_eq!(f.buses.iter().map(|b| b.track).collect::<Vec<_>>(), ids, "in the order of the buses");
    // (a sine of 0.5: -6.02; its RMS is 3.01 below)
    for c in 0..2 {
        near(f.tracks[0].bus.peak[c], -6.02, "the track");
        near(f.buses[1].bus.peak[c], -26.02, "b");
        near(f.buses[1].bus.rms[c], -29.03, "b, RMS");
    }
    // (what is panned to one side is there with both channels: +3.01 by the law of equal power, which is 0 dB in the middle)
    let [l, rr] = f.buses[0].bus.peak;
    near(l, -32.04 + 3.01, "a, left");
    near(f.buses[0].bus.rms[0], -35.05 + 3.01, "a, RMS");
    assert!(rr < 1e-6 && f.buses[0].bus.rms[1] < 1e-6, "a, right: {rr}");
    near(f.master.peak[0], -32.04 + 3.01, "what goes to the main output is the last bus");
    for b in &f.buses[2..] {
        assert_eq!((b.bus.peak, b.bus.rms), ([0.0; 2], [0.0; 2]), "muted, or without a source");
    }
    // the sound of 0 ends at 96000: what comes behind it has no peak any more, and the RMS falls by 10 lg e in 300 ms
    let was = go(9_600).0.buses[1].bus.rms[0];
    let (f, out) = go(14_400);
    assert!(peak(&out) == 0.0 && f.buses[1].bus.peak == [0.0; 2], "{:?}", f.buses[1]);
    near(f.buses[1].bus.rms[0], db(was as f64) - 4.343, "b, RMS, 300 ms later");
}
#[test]
fn a_source_that_goes_nowhere_or_is_soloed_away_still_ducks() {
    let n = 48000 * 3;
    let mut r = Rig::new(2);
    let bed = r.mono(sine(300.0, 0.2, n));
    let voice = r.mono(sine(2000.0, 0.2, n));
    r.clip(0, bed, 0.0, 3.0, 0.0);
    r.clip(1, voice, 1.0, 1.0, 0.0);
    r.strip(0, &[("duck_on", 1.0), ("duck_source", 1.0), ("duck_amount", 12.0), ("duck_threshold", -40.0), ("duck_attack", 10.0), ("duck_release", 50.0)]);
    let level = |r: &Rig| {
        let y = left(&r.render(48000 + 9600, 24000));
        // the bed alone
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for (i, v) in y.iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * 300.0 * i as f64 / SR as f64;
            a += *v as f64 * w.cos();
            b += *v as f64 * w.sin();
        }
        db(2.0 * (a * a + b * b).sqrt() / y.len() as f64 / 0.2)
    };
    assert!((level(&r) + 12.0).abs() < 0.3, "{}", level(&r));
    r.track_mut(0).solo = true;
    assert!((level(&r) + 12.0).abs() < 0.3, "soloed: {}", level(&r));
    r.track_mut(0).solo = false;
    r.track_mut(1).feed.sends_only = true;
    assert!((level(&r) + 12.0).abs() < 0.3, "sends only: {}", level(&r));
    r.track_mut(1).muted = true;
    assert!(level(&r).abs() < 0.1, "muted: {}", level(&r));
}
/// The same for a bus: a track that only a solo silences is what it ducks under all the same, and its file is needed.
#[test]
fn a_bus_ducks_under_a_track_that_is_soloed_away() {
    let n = 48000 * 2;
    let mut r = Rig::new(2);
    let (bed, voice) = (r.mono(sine(300.0, 0.2, n)), r.mono(sine(2000.0, 0.2, n)));
    r.clip(0, bed, 0.0, 2.0, 0.0);
    r.clip(1, voice, 0.0, 2.0, 0.0);
    let b = bus(&mut r, "bed");
    r.track_mut(0).feed.out = b;
    let st = schemas::track_audio();
    edit_bus(&mut r, b, |x| [("duck_on", 1.0), ("duck_amount", 12.0), ("duck_threshold", -40.0), ("duck_attack", 10.0), ("duck_release", 50.0)].iter().for_each(|(k, v)| x.audio.set_f(st, k, *v).unwrap()));
    ducks(&mut r, b, 1);
    r.track_mut(0).solo = true;
    let y = r.render(48000, 24000);
    assert!((db(rms(&y) / 0.2 * std::f64::consts::SQRT_2) + 12.0).abs() < 0.3, "{}", db(rms(&y) / 0.2 * std::f64::consts::SQRT_2));
    let (p, s) = r.snap();
    let read: Vec<Id> = pn_audio::offline::reads(&p, &s, SR, (0, n as i64)).iter().map(|x| x.media).collect();
    assert!(read.contains(&voice), "{read:?}");
}
/// aud-busses: a main that is mono is a main without width: both channels are half the sum of the two, whatever was panned where, with the fader, the pan and the limiter
/// of the main behind it; buses on the way stay stereo.
#[test]
fn a_main_without_width_is_mono() {
    let mut r = Rig::new(2);
    let a = r.media(2, stereo_noise(3, 0.2, 48000 * 4));
    let b = r.mono(noise(4, 0.1, 48000 * 4));
    r.clip(0, a, 0.0, 4.0, 0.0);
    r.clip(1, b, 0.0, 4.0, 0.0);
    r.strip(1, &[("pan", 70.0)]);
    let wide = r.render(0, 48000 * 4);
    r.master(&[("width", 0.0)]);
    let one = r.render(0, 48000 * 4);
    for (w, o) in wide.chunks(2).zip(one.chunks(2)).skip(4800) {
        let half = (w[0] + w[1]) * 0.5;
        assert!((o[0] - half).abs() < 1e-5 && (o[1] - half).abs() < 1e-5, "{w:?} became {o:?}");
    }
    assert!(wide.chunks(2).any(|w| (w[0] - w[1]).abs() > 0.05), "it was not mono before");
    // half of it, and of the fader of the main
    r.master(&[("width", 0.0), ("volume", -6.0)]);
    let low = r.render(0, 48000 * 4);
    assert!((db(rms(&low[9600..])) - db(rms(&one[9600..])) + 6.0).abs() < 0.05);
    // the width between none and all is a share of the sides
    r.master(&[("width", 50.0), ("volume", 0.0)]);
    let half = r.render(0, 48000 * 4);
    for (w, h) in wide.chunks(2).zip(half.chunks(2)).skip(4800) {
        let (m, d) = ((w[0] + w[1]) * 0.5, (w[0] - w[1]) * 0.5 * 0.5);
        assert!((h[0] - (m + d)).abs() < 1e-5 && (h[1] - (m - d)).abs() < 1e-5, "{w:?} became {h:?}");
    }
}
