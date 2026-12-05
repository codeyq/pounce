//! VST3 plug-ins in their helper process: scan, look, nulls, latency to the sample, presets, automation, notes, crashes and hangs, windows.
//! The plug-ins are those that tools/qa/vst3_plugins.py builds into target/scratch/vst3/plugins (ADelay and mda of the SDK, and Pounce's
//! own of tools/qa/vst3); nothing is installed, and no folder of the system is looked at.
mod common;
use common::*;
use pn_audio::{Mixer, RenderOpts, au, vst3};
use pn_base::Time;
use pn_model::*;
use std::path::PathBuf;
use std::sync::Once;

fn plugins() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vst3/plugins")
}
const LATE: &str = "vst3:50A0C001111122223333444400000001";
const HAND: &str = "vst3:50A0C001111122223333444400000002";
const SECRET: &str = "vst3:50A0C001111122223333444400000003";
const CRASH: &str = "vst3:50A0C001111122223333444400000004";
const HANG: &str = "vst3:50A0C001111122223333444400000005";
const NOTES: &str = "vst3:50A0C001111122223333444400000006";
const NAN: &str = "vst3:50A0C001111122223333444400000007";

fn setup() {
    static S: Once = Once::new();
    S.call_once(|| {
        assert!(plugins().join("PounceTests.vst3").is_dir(), "the test plug-ins are not built: python3 -I tools/qa/vst3_plugins.py");
        vst3::set_helper(env!("CARGO_BIN_EXE_pounce-vst3-host").into(), &[]);
        let home = std::env::temp_dir().join(format!("pn-vst3-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        // SAFETY: set once, before the tests of this binary start any helper
        unsafe {
            std::env::set_var("POUNCE_HOME", &home);
            std::env::set_var("POUNCE_VST3_PATH", plugins());
            std::env::set_var("POUNCE_VST3_PRESETS", home.join("presets"));
            std::env::set_var("POUNCE_AU_NO_WINDOWS", "1");
        }
        vst3::scan(false).unwrap();
    });
}
fn by_name(name: &str) -> vst3::Class {
    vst3::installed().into_iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name} is not found: {:?}", vst3::installed()))
}
/// The id of a parameter of a plug-in, by its name.
fn param(kind: &str, name: &str) -> u32 {
    let k = au::probe(kind, false).unwrap();
    k.params.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("{name}: {:?}", k.params)).id
}
fn effect(kind: &str, set: &[(&str, f32)]) -> Effect {
    let k = au::probe(kind, false).unwrap();
    assert!(k.problem.is_empty(), "{kind}: {}", k.problem);
    let s = schemas::audio_fx(kind).unwrap();
    let mut e = Effect::new(900, kind);
    for (id, v) in set {
        e.params.set_f(s, id, *v).unwrap();
    }
    e
}
fn rig(x: Vec<f32>, fx: Vec<Effect>) -> Rig {
    let mut r = Rig::new(1);
    let n = x.len() / 2;
    let m = r.media(2, x);
    r.clip(0, m, 0.0, n as f64 / SR as f64, 0.0);
    r.track_mut(0).afx = fx;
    r
}

#[test]
fn a_scan_finds_effects_and_instruments_and_blocks_what_fails_to_load() {
    setup();
    let all = vst3::installed();
    for name in ["Late", "Hand", "Notes", "ADelay", "mda Piano", "mda Overdrive"] {
        assert!(all.iter().any(|c| c.name == name), "{name}: {all:?}");
    }
    assert!(by_name("Notes").instrument() && by_name("mda Piano").instrument() && !by_name("ADelay").instrument());
    // controllers are no effects
    assert!(!all.iter().any(|c| c.name.ends_with("Controller")), "{all:?}");
    let blocked = vst3::blocked();
    let of = |b: &str| blocked.iter().find(|x| x.0.ends_with(b)).map(|x| x.1.clone()).unwrap_or_default();
    assert!(of("PounceCrashAtLoad.vst3").contains("crashed"), "{blocked:?}");
    assert!(of("PounceHangAtLoad.vst3").contains("does not answer"), "{blocked:?}");
    // nothing of them is offered
    assert!(!all.iter().any(|c| c.bundle.ends_with("PounceCrashAtLoad.vst3") || c.bundle.ends_with("PounceHangAtLoad.vst3")));
}
#[test]
fn an_open_source_plug_in_nulls() {
    setup();
    let adelay = by_name("ADelay").effect();
    let k = au::probe(&adelay, false).unwrap();
    assert!(k.problem.is_empty() && k.latency == 0.0, "{k:?}");
    let delay = param(&adelay, "Delay");
    let n = 48000;
    let x = stereo_noise(11, 0.1, n);
    // 0.0625 s is 3000 frames: what comes out is what went in, 3000 frames later, to the bit
    let shifted: Vec<f32> = (0..2 * n).map(|i| if i < 6000 { 0.0 } else { x[i - 6000] }).collect();
    let alone = au::fx::process_whole(&adelay, SR, None, &[(delay, 0.0625)], &x).unwrap();
    assert_eq!(max_diff(&shifted, &alone), 0.0);
    let r = rig(x.clone(), vec![effect(&adelay, &[(&format!("p{delay}"), 0.0625)])]);
    assert_eq!(max_diff(&shifted, &r.render(0, n)), 0.0, "in the mixer");
    for sizes in [&[64usize][..], &[1, 333, 1024]] {
        assert_eq!(max_diff(&shifted, &r.render_blocks(0, n, sizes)), 0.0, "{sizes:?}");
    }
}
#[test]
fn latency_is_said_and_compensated_to_the_sample() {
    setup();
    let k = au::probe(LATE, false).unwrap();
    assert_eq!((k.latency * 48000.0).round(), 77.0, "{k:?}");
    let n = 48000;
    let x = stereo_noise(12, 0.1, n);
    for late in [77.0f32, 0.0, 1000.0, 1999.0] {
        let e = effect(LATE, &[("p0", late)]);
        let r = rig(x.clone(), vec![e.clone()]);
        assert_eq!(max_diff(&x, &r.render(0, n)), 0.0, "{late} on a track");
        let chain = pn_audio::fx::FxChain::new(&[e], SR as f64);
        assert_eq!(chain.latency(), (au::wire::HOP + late as usize).next_multiple_of(64), "{late}");
        // measured: an impulse comes out where it went in
        let mut imp = vec![0.0f32; 2 * n];
        imp[2 * 10_007] = 1.0;
        imp[2 * 10_007 + 1] = -1.0;
        let y = rig(imp.clone(), vec![effect(LATE, &[("p0", late)])]).render(0, n);
        let at = y.iter().position(|v| *v != 0.0).unwrap() / 2;
        assert_eq!((at, y[2 * at], y[2 * at + 1]), (10_007, 1.0, -1.0), "{late}");
    }
}
#[test]
fn parameters_follow_their_own_curve_and_automation_moves_with_the_quantum() {
    setup();
    let n = 48000;
    let x = stereo_noise(13, 0.1, n);
    let gain = param(HAND, "Gain");
    let k = au::probe(HAND, false).unwrap();
    let g = k.params.iter().find(|p| p.id == gain).unwrap();
    assert_eq!((g.min, g.max, g.unit.as_str()), (-60.0, 12.0, "dB"));
    let mode = k.params.iter().find(|p| p.name == "Mode").unwrap();
    assert_eq!(mode.choices, ["Clean", "Invert", "Left off"]);
    assert!(!k.params.iter().any(|p| p.name == "Factory" && p.writable), "a program change is no parameter of the table");
    for db in [-12.0f32, 0.0, 6.0, -47.5] {
        let y = rig(x.clone(), vec![effect(HAND, &[("p0", db)])]).render(0, n);
        let got = 20.0 * (rms(&y) / rms(&x)).log10();
        assert!((got - db as f64).abs() < 1e-3, "{db}: {got}");
    }
    let y = rig(x.clone(), vec![effect(HAND, &[(&format!("p{}", mode.id), 1.0)])]).render(0, n);
    assert!(max_diff(&x.iter().map(|v| -v).collect::<Vec<_>>(), &y) < 1e-6, "Invert");
    // automation, to the quantum
    let mut e = effect(HAND, &[]);
    let s = schemas::audio_fx(HAND).unwrap();
    e.params
        .set_keys(s, "p0", vec![Keyframe::new(Time::ZERO, 0.0), Keyframe::new(Time::from_secs(0.5), -60.0).with(Interp::Hold)])
        .unwrap();
    let y = rig(x.clone(), vec![e]).render(0, n);
    for t in [64 * 100usize, 64 * 200, 64 * 300] {
        let want = -60.0 * (t as f64 + 32.0) / 24000.0;
        let got = db(rms(&y[2 * t..2 * t + 128]) / rms(&x[2 * t..2 * t + 128]));
        assert!((got - want).abs() < 0.35, "{t}: {got} {want}");
    }
}
#[test]
fn presets_of_its_list_and_of_files() {
    setup();
    let k = au::probe(HAND, false).unwrap();
    assert_eq!(k.presets.iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), ["Unity", "Quiet", "Loud"], "{:?}", k.presets);
    let gain = param(HAND, "Gain");
    let value = |state: &str| au::state_values(HAND, state).unwrap().into_iter().find(|p| p.id == gain).unwrap().value;
    for (n, db) in [(1, -20.0f32), (2, 6.0), (0, 0.0)] {
        let st = au::preset_state(HAND, n).unwrap();
        assert!((value(&st) - db).abs() < 1e-3, "{n}: {}", value(&st));
    }
    // a preset file where presets lie, of this plug-in; one of another plug-in beside it is not offered
    let dir = PathBuf::from(std::env::var_os("POUNCE_VST3_PRESETS").unwrap()).join("Pounce tests/Hand");
    std::fs::create_dir_all(&dir).unwrap();
    let mut comp = ((-6.0f64 + 60.0) / 72.0).sqrt().to_le_bytes().to_vec();
    comp.extend(1i32.to_le_bytes());
    comp.extend(77i32.to_le_bytes());
    std::fs::write(dir.join("Six down.vstpreset"), vst3::presets::write(&HAND[5..], &comp, None)).unwrap();
    std::fs::write(dir.join("Other.vstpreset"), vst3::presets::write(&LATE[5..], &comp, None)).unwrap();
    let k = au::probe(HAND, true).unwrap();
    assert_eq!(k.presets.iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), ["Unity", "Quiet", "Loud", "Six down"]);
    let st = au::preset_state(HAND, 3).unwrap();
    let v = au::state_values(HAND, &st).unwrap();
    assert!(
        (v.iter().find(|p| p.id == gain).unwrap().value + 6.0).abs() < 1e-3 && v.iter().find(|p| p.name == "Mode").unwrap().value == 1.0,
        "{v:?}"
    );
    assert!(au::preset_state(HAND, 4).unwrap_err().to_string().contains("no preset has the number 4"));
    // the programs of an open-source plug-in
    let piano = by_name("mda Piano").effect();
    let k = au::probe(&piano, false).unwrap();
    assert!(k.problem.is_empty() && k.presets.len() > 4, "{k:?}");
    let a = au::state_values(&piano, &au::preset_state(&piano, 0).unwrap()).unwrap();
    let b = au::state_values(&piano, &au::preset_state(&piano, 4).unwrap()).unwrap();
    assert!(a.iter().zip(&b).any(|(x, y)| x.writable && x.value != y.value), "another program has other values");
}
#[test]
fn an_instrument_plays_its_notes_to_the_sample() {
    setup();
    let k = au::probe(NOTES, false).unwrap();
    assert!(k.instrument && k.problem.is_empty(), "{k:?}");
    let n = 48000;
    let x = stereo_noise(14, 0.01, n);
    let notes = vec![
        score::Note { t: Time::from_scale(4801, 48000), dur: Time::from_scale(9600, 48000), channel: 0, note: 64, velocity: 127 },
        score::Note { t: Time::from_scale(30_000, 48000), dur: Time::from_scale(100, 48000), channel: 2, note: 127, velocity: 64 },
    ];
    let mut e = effect(NOTES, &[]);
    e.params.set_text("notes", &serde_json::to_string(&notes).unwrap());
    let y = rig(x.clone(), vec![e]).render(0, n);
    // what passes passes; what it plays is beside it, where the notes are
    let d: Vec<f32> = y.iter().zip(&x).map(|(a, b)| a - b).collect();
    let hits: Vec<(usize, f32, f32)> =
        (0..n).filter(|i| d[2 * i].abs() > 1e-6 || d[2 * i + 1].abs() > 1e-6).map(|i| (i, d[2 * i], d[2 * i + 1])).collect();
    let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
    assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), [4801, 14_401, 30_000, 30_100], "{hits:?}");
    assert!(
        near(hits[0].1, 1.0)
            && near(hits[0].2, 64.0 / 127.0)
            && near(hits[1].1, -0.25)
            && near(hits[2].1, 64.0 / 127.0)
            && near(hits[2].2, 1.0),
        "{hits:?}"
    );
    // an instrument of the SDK's samples sounds, and the same twice
    let piano = by_name("mda Piano").effect();
    let mut e = effect(&piano, &[]);
    e.params.set_text("notes", &serde_json::to_string(&notes).unwrap());
    let silence = vec![0.0f32; 2 * n];
    let a = rig(silence.clone(), vec![e.clone()]).render(0, n);
    let b = rig(silence, vec![e]).render(0, n);
    assert!(rms(&a[2 * 4801..2 * 14_000]) > 1e-3 && a[..2 * 4801].iter().all(|v| *v == 0.0), "{}", rms(&a));
    assert_eq!(max_diff(&a, &b), 0.0);
}
#[test]
fn a_plug_in_that_fails_is_isolated_and_blocked() {
    setup();
    // looking at it says what is wrong, and keeps it out
    let k = au::probe(NAN, false).unwrap();
    assert!(k.problem.contains("numbers that are none"), "{}", k.problem);
    assert!(vst3::blocked().iter().any(|b| b.0 == NAN));
    // one that crashes while it plays: the sound goes on, dry and in time, it is named and blocked
    let n = 48000 * 2;
    let x = stereo_noise(15, 0.1, n);
    let r = rig(x.clone(), vec![effect(CRASH, &[])]);
    let (p, s) = r.snap();
    au::fx::faults(true);
    let played = std::thread::spawn(move || {
        au::fx::realtime_thread();
        let mut m = Mixer::new(SR);
        let o = RenderOpts::default();
        let mut out = vec![0.0f32; n * 2];
        for (k, c) in out.chunks_mut(1024).enumerate() {
            m.render(&p, &s, k as i64 * 512, c, &r.assets, &o);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        out
    })
    .join()
    .unwrap();
    assert!(played.iter().all(|v| v.is_finite()) && rms(&played[96000..]) > 0.7 * rms(&x[96000..]), "{} {}", rms(&played), rms(&x));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(au::fx::faults(false).iter().any(|f| f.effect == CRASH && f.problem.contains("crash")), "{:?}", au::fx::faults(false));
    let k = au::known(CRASH).unwrap();
    assert!(k.problem.contains("crashed"), "{k:?}");
    assert!(vst3::blocked().iter().any(|b| b.0 == CRASH));
    // a render fails with words, it does not deliver half
    let r = rig(x.clone(), vec![Effect::new(901, CRASH)]);
    let (p, s) = r.snap();
    let mut m = Mixer::new(SR);
    let mut out = vec![0.0f32; 9600];
    m.render(&p, &s, 0, &mut out, &r.assets, &RenderOpts::offline());
    let e = m.take_fault().expect("the fault is reported");
    assert!(e.contains("crashed"), "{e}");
    // looked at again it is let in again (until it crashes again)
    assert!(au::probe(CRASH, true).unwrap().problem.is_empty());
}
#[test]
fn a_plug_in_that_hangs_does_not_hold_playback_up() {
    setup();
    let n = 48000;
    let x = stereo_noise(16, 0.1, n);
    let r = rig(x.clone(), vec![effect(HANG, &[])]);
    let (p, s) = r.snap();
    let (longest, y) = std::thread::spawn(move || {
        au::fx::realtime_thread();
        let mut m = Mixer::new(SR);
        let o = RenderOpts::default();
        let mut out = vec![0.0f32; n * 2];
        let mut longest = 0.0f64;
        for (k, c) in out.chunks_mut(1024).enumerate() {
            let t = std::time::Instant::now();
            m.render(&p, &s, k as i64 * 512, c, &r.assets, &o);
            if k > 4 {
                longest = longest.max(t.elapsed().as_secs_f64());
            }
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        (longest, out)
    })
    .join()
    .unwrap();
    assert!(longest < 0.2, "a block took {longest} s");
    assert!(rms(&y) > 0.6 * rms(&x));
}

// ------------------------------------------------------------------ windows
/// A plug-in in the mixer as it plays, with its window open (in no window: see device/vst3/view.rs).
fn playing(kind: &str, id: pn_base::Id, n: usize, secs: f64, mut with: impl FnMut(usize) + Send + 'static) -> (Vec<f32>, Vec<f32>) {
    let x = stereo_noise(6, 0.1, n);
    let mut e = effect(kind, &[]);
    e.id = id;
    let r = rig(x.clone(), vec![e]);
    let blocks = (secs * SR as f64 / 512.0) as usize;
    let y = std::thread::spawn(move || {
        au::fx::realtime_thread();
        let mut m = Mixer::new(SR);
        let o = RenderOpts::default();
        let mut out = vec![0.0f32; blocks * 1024];
        let (p, s) = r.snap();
        for (k, c) in out.chunks_mut(1024).enumerate() {
            m.render(&p, &s, k as i64 * 512, c, &r.assets, &o);
            std::thread::sleep(std::time::Duration::from_millis(3));
            with(k);
            m.prefetch(&p, 4096, &r.assets, &o);
        }
        out
    })
    .join()
    .unwrap();
    (x, y)
}
fn said(all: &mut Vec<au::control::Say>, of: &str) {
    all.extend(au::control::take().into_iter().filter(|s| s.kind == of).map(|s| s.say));
}
/// What is said until the window has closed (a helper under load may take a while; at most five seconds).
fn until_closed(all: &std::sync::Mutex<Vec<au::control::Say>>, of: &str) -> Vec<au::control::Say> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut v = all.lock().unwrap().clone();
    while !v.iter().any(|s| matches!(s, au::control::Say::Closed(_))) && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(20));
        said(&mut v, of);
    }
    v
}
static WINDOWS: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[test]
fn what_is_turned_in_its_window_comes_back_and_is_heard_at_once() {
    setup();
    let _g = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    use au::control::Say;
    au::control::take();
    let all = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let keep = all.clone();
    let mut asked = false;
    let (x, y) = playing(HAND, 7001, 48000 * 4, 3.0, move |k| {
        if !asked && k > 20 && au::control::ready(7001) {
            au::control::show(7001).unwrap();
            asked = true;
        }
        said(&mut keep.lock().unwrap(), HAND);
        if k == 230 {
            let _ = au::control::hide(7001);
        }
    });
    let mut v = until_closed(&all, HAND);
    // values as the plug-in's own curve has them (to a thousandth of a decibel)
    for s in &mut v {
        if let Say::Value(_, x) = s {
            *x = (*x * 1000.0).round() / 1000.0
        }
    }
    let mut want = vec![Say::Shown(true)];
    for first in [-1.0f32, -7.0] {
        want.push(Say::Begin(0));
        want.extend((0..6).map(|i| Say::Value(0, first - i as f32)));
        want.push(Say::End(0));
    }
    want.push(Say::Closed(None));
    assert_eq!(v, want);
    // the same instance: what the hand has set is heard, before anybody else has set it
    let g = 20.0 * (rms(&y[2 * 130_000..2 * 140_000]) / rms(&x[2 * 130_000..2 * 140_000])).log10();
    assert!((g + 12.0).abs() < 0.2, "{g} dB");
}
#[test]
fn what_is_no_parameter_comes_back_when_the_window_closes() {
    setup();
    let _g = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    use au::control::Say;
    au::control::take();
    let all = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let keep = all.clone();
    let mut asked = false;
    playing(SECRET, 7002, 48000 * 3, 2.0, move |k| {
        if !asked && k > 20 && au::control::ready(7002) {
            au::control::show(7002).unwrap();
            asked = true;
        }
        said(&mut keep.lock().unwrap(), SECRET);
        if k == 120 {
            let _ = au::control::hide(7002);
        }
    });
    let v = until_closed(&all, SECRET);
    let Some(Say::Closed(Some(state))) = v.last() else { panic!("{v:?}") };
    // the controller's part says 7
    assert!(state.ends_with(&[4, 0, 0, 0, 7, 0, 0, 0]), "{state:?}");
    assert_eq!(v[0], Say::Shown(true));
}
