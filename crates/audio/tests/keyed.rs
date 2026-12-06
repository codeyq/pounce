//! Plug-ins with a second input hear another track: to the sample, whatever stands before and behind them, offline and while it plays; and a plug-in whose
//! latency changes while it plays. The units are those of the test helper and the VST3 plug-in of tools/qa/vst3/keyed.cpp (tools/qa/vst3_plugins.py builds it).
mod common;
use common::*;
use pn_audio::{Mixer, RenderOpts, au, vst3};
use pn_base::Id;
use pn_model::*;
use std::path::PathBuf;
use std::sync::Once;

fn setup() {
    static S: Once = Once::new();
    S.call_once(|| {
        let plugins = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vst3/keyed/plugins");
        assert!(plugins.join("Squeeze.vst3").is_dir(), "the test plug-ins are not built: python3 -I tools/qa/vst3_plugins.py");
        au::set_helper(env!("CARGO_BIN_EXE_pounce-au-host").into(), &[]);
        vst3::set_helper(env!("CARGO_BIN_EXE_pounce-vst3-host").into(), &[]);
        let home = std::env::temp_dir().join(format!("pn-keyed-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        // SAFETY: set once, before the tests of this binary start any helper
        unsafe {
            std::env::set_var("POUNCE_AU_TEST", "1");
            std::env::set_var("POUNCE_AU_NO_WINDOWS", "1");
            std::env::set_var("POUNCE_HOME", &home);
            std::env::set_var("POUNCE_VST3_PATH", &plugins);
        }
        vst3::scan(false).unwrap();
    });
}
fn squeeze() -> String {
    vst3::installed().into_iter().find(|c| c.name == "Squeeze").expect("Squeeze").effect()
}
/// The compressor of both families: the sound is as much quieter as its second input is loud, at once.
fn compressors() -> [String; 2] {
    ["au:test:keyed".into(), squeeze()]
}
fn effect(kind: &str, id: Id, key: Option<Id>) -> Effect {
    let mut e = Effect::new(id, kind);
    if pn_model::plugins::hosted(kind) {
        let k = au::probe(kind, false).unwrap();
        assert!(k.problem.is_empty(), "{kind}: {}", k.problem);
        assert!(key.is_none() || k.keyed && schemas::audio_fx(kind).unwrap().def("sidechain").is_some(), "{kind} has no second input: {k:?}");
    }
    duck::set_named(&mut e.params, duck::FX_KEY, key);
    e
}
const N: usize = 48000;
/// What is loud now and then, another one on each channel.
fn bursts(seed: u64, n: usize) -> Vec<f32> {
    let mut x = stereo_noise(seed, 0.3, n);
    for (i, v) in x.iter_mut().enumerate() {
        *v = if i / 2 / 3001 % 3 == 1 { v.clamp(-0.9, 0.9) } else { 0.0 };
    }
    x
}
fn squeezed(x: &[f32], key: &[f32]) -> Vec<f32> {
    x.iter().zip(key).map(|(x, k)| x * (1.0 - k.abs()).max(0.0)).collect()
}
/// A track per sound, in this order; only the first of `heard` sounds in the mix.
fn tracks(x: &[&[f32]], heard: usize) -> Rig {
    let mut r = Rig::new(x.len());
    for (i, x) in x.iter().enumerate() {
        let m = r.media(2, x.to_vec());
        r.clip(i, m, 0.0, x.len() as f64 / 2.0 / SR as f64, 0.0);
        if i != heard {
            r.strip(i, &[("volume", -100.0)]);
        }
    }
    r
}
fn id(track: usize) -> Id {
    10 + track as Id
}

#[test]
fn a_compressor_is_keyed_by_another_track_to_the_sample() {
    setup();
    let (x, k) = (stereo_noise(1, 0.1, N), bursts(2, N));
    let want = squeezed(&x, &k);
    for kind in compressors() {
        // before the track that it listens to, and behind it
        for (a, b) in [(0, 1), (1, 0)] {
            let mut both: Vec<&[f32]> = vec![&[]; 2];
            (both[a], both[b]) = (&x, &k);
            let mut r = tracks(&both, a);
            r.track_mut(a).afx = vec![effect(&kind, 900, Some(id(b)))];
            assert_eq!(max_diff(&want, &r.render(0, N)), 0.0, "{kind} {a}");
            for sizes in [&[64usize][..], &[1, 333, 1024]] {
                assert_eq!(max_diff(&want, &r.render_blocks(0, N, sizes)), 0.0, "{kind} {sizes:?}");
            }
            assert_eq!(max_diff(&want[20_002..40_002], &r.render(10_001, 10_000)), 0.0, "{kind}: from the middle");
            // with latency behind it, in front of it and on the track that it listens to
            let late = || effect("au:test:late", 901, None);
            for (n, (before, after, there)) in [(false, true, false), (true, false, false), (false, false, true), (true, true, true)].into_iter().enumerate() {
                let one = effect(&kind, 900, Some(id(b)));
                r.track_mut(a).afx = before.then(late).into_iter().chain([one]).chain(after.then(late)).collect();
                r.track_mut(b).afx = there.then(late).into_iter().collect();
                assert_eq!(max_diff(&want, &r.render_blocks(0, N, &[777])), 0.0, "{kind} {a} with latency {n}");
            }
        }
        // what it hears is behind the effects of that track, in front of its fader: another compressor there is heard
        let third = bursts(3, N);
        let mut r = tracks(&[&x, &k, &third], 0);
        r.track_mut(0).afx = vec![effect(&kind, 900, Some(id(1)))];
        r.track_mut(1).afx = vec![effect(&kind, 901, Some(id(2)))];
        assert_eq!(max_diff(&squeezed(&x, &squeezed(&k, &third)), &r.render(0, N)), 0.0, "{kind}: over two");
    }
}
#[test]
fn nobody_there_is_silence_and_no_key_is_the_sound_itself() {
    setup();
    let (x, k) = (stereo_noise(1, 0.1, N), bursts(2, N));
    let [au, vst] = compressors();
    for kind in [&au, &vst] {
        let mut r = tracks(&[&x, &k], 0);
        r.track_mut(0).afx = vec![effect(kind, 900, Some(id(1)))];
        // soloed away it is heard by the effect, muted it is not
        r.track_mut(0).solo = true;
        assert_eq!(max_diff(&squeezed(&x, &k), &r.render(0, N)), 0.0, "{kind}: soloed away");
        r.track_mut(0).solo = false;
        r.track_mut(1).muted = true;
        assert_eq!(max_diff(&x, &r.render(0, N)), 0.0, "{kind}: muted");
        // a track that is not there
        r.track_mut(1).muted = false;
        r.track_mut(0).afx = vec![effect(kind, 900, Some(77))];
        assert_eq!(max_diff(&x, &r.render(0, N)), 0.0, "{kind}: gone");
        // in a circle nobody hears anybody (no command makes one)
        r.track_mut(0).afx = vec![effect(kind, 900, Some(id(1)))];
        r.track_mut(1).afx = vec![effect(kind, 901, Some(id(0)))];
        assert_eq!(max_diff(&x, &r.render(0, N)), 0.0, "{kind}: in a circle");
    }
    // without a key its second input is off: this one listens to itself then
    let mut r = tracks(&[&x, &k], 0);
    r.track_mut(0).afx = vec![effect(&vst, 900, None)];
    assert_eq!(max_diff(&squeezed(&x, &x), &r.render(0, N)), 0.0);
}
#[test]
fn a_plug_in_of_a_bus_listens_to_a_track() {
    setup();
    let (x, k) = (stereo_noise(1, 0.1, N), bursts(2, N));
    for kind in compressors() {
        let mut r = tracks(&[&x, &k], 0);
        // the music goes through a bus and another one, with latency on the way
        let bus = |id: Id, out: Id, afx: Vec<Effect>| std::sync::Arc::new(Bus { id, name: format!("B{id}"), afx, feed: Feed { out, ..Default::default() }, ..Default::default() });
        let s = r.seq_mut();
        s.buses = vec![bus(70, 71, vec![effect(&kind, 900, Some(id(1))), effect("au:test:late", 901, None)]), bus(71, 0, vec![effect("au:test:late", 902, None)])];
        r.track_mut(0).feed.out = 70;
        assert_eq!(max_diff(&squeezed(&x, &k), &r.render(0, N)), 0.0, "{kind}");
        assert_eq!(max_diff(&squeezed(&x, &k)[9_602..], &r.render_blocks(4_801, N - 4_801, &[500, 64])), 0.0, "{kind} from the middle");
    }
}
/// As the player makes it: on a thread that waits for no plug-in, with prefetching between the blocks. `with` changes the project before a block.
fn playing(mut r: Rig, secs: f64, mut with: impl FnMut(usize, &mut Rig) -> bool + Send + 'static) -> Vec<f32> {
    let blocks = (secs * SR as f64 / 512.0) as usize;
    std::thread::spawn(move || {
        au::fx::realtime_thread();
        let mut m = Mixer::new(SR);
        let o = RenderOpts::default();
        let mut out = vec![0.0f32; blocks * 1024];
        let (mut p, mut s) = r.snap();
        for (k, c) in out.chunks_mut(1024).enumerate() {
            if with(k, &mut r) {
                (p, s) = r.snap();
            }
            m.render(&p, &s, k as i64 * 512, c, &r.assets, &o);
            std::thread::sleep(std::time::Duration::from_millis(3));
            m.prefetch(&p, 4096, &r.assets, &o);
        }
        out
    })
    .join()
    .unwrap()
}
#[test]
fn a_key_is_chosen_while_it_plays() {
    setup();
    let secs = 6.0;
    let n = (secs * SR as f64) as usize;
    let (x, k) = (stereo_noise(1, 0.1, n), bursts(2, n));
    for (i, kind) in compressors().into_iter().enumerate() {
        let mut r = tracks(&[&x, &k], 0);
        r.track_mut(0).afx = vec![effect(&kind, 910 + i as Id, None)];
        let which = kind.clone();
        let y = playing(r, secs, move |b, r| {
            let now = b == 180;
            if now {
                r.track_mut(0).afx = vec![effect(&which, 910 + i as Id, Some(id(1)))];
            }
            now
        });
        // (the plug-in opens beside what plays, and is heard when it is there)
        let end = |v: &[f32]| v[2 * n - 2 * SR as usize..2 * n - 1024].to_vec();
        assert!(max_diff(&end(&squeezed(&x, &k)), &end(&y)) < 1e-6, "{kind}: {}", max_diff(&end(&squeezed(&x, &k)), &end(&y)));
        // and nothing was heard of the change but the change
        let step = |v: &[f32]| left(v).windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(step(&y) <= 1.3 * step(&x), "{kind}: {} of {}", step(&y), step(&x));
    }
}
/// A plug-in says while it plays that it is late by more, or by less: in the next quiet moment its delay moves, and what comes then stands where it belongs.
#[test]
fn a_latency_that_changes_while_it_plays_moves_where_it_is_quiet() {
    setup();
    let n = 4 * SR as usize;
    // sound, a second of nothing, sound again
    let mut x = stereo_noise(5, 0.1, n);
    x[2 * (3 * n / 8)..2 * (5 * n / 8)].fill(0.0);
    let after = 2 * (5 * n / 8)..2 * n - 1024;
    // (while there is sound nothing is moved, although it has said so long before)
    let before = 0..2 * (3 * n / 8);
    for (kind, bus) in [("test:moves", false), ("test:moves_less", false), ("test:moves", true)] {
        let mut r = tracks(&[&x], 0);
        let e = effect(&format!("au:{kind}"), 920, None);
        if bus {
            r.seq_mut().buses = vec![std::sync::Arc::new(Bus { id: 70, name: "B".into(), afx: vec![e], ..Default::default() })];
            r.track_mut(0).feed.out = 70;
        } else {
            r.track_mut(0).afx = vec![e];
        }
        au::fx::faults(true);
        let y = r.render_blocks(0, n, &[512]);
        assert_eq!(max_diff(&x[after.clone()], &y[after.clone()]), 0.0, "{kind} {bus}: offline");
        assert_eq!(max_diff(&x[before.clone()], &y[before.clone()]), 0.0, "{kind} {bus}: while there is sound");
        let said = au::fx::faults(true);
        assert!(said.iter().any(|f| f.effect == format!("au:{kind}") && f.problem.contains("latency")), "{said:?}");
        let y = playing(r, 4.0, |_, _| false);
        assert!(max_diff(&x[after.clone()], &y[after.clone()]) < 1e-6, "{kind} {bus}: while it plays {}", max_diff(&x[after.clone()], &y[after.clone()]));
    }
}
