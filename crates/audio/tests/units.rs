//! Audio Units in the helper process: nulls, latency to the sample, state, crashes and hangs.
mod common;
use common::*;
use pn_audio::au;
use pn_audio::{Mixer, RenderOpts};
use pn_base::Time;
use pn_model::*;
use std::sync::{Arc, Mutex, Once};

/// What went wrong with plug-ins is one list of the process: who clears it is alone.
static FAULTS: Mutex<()> = Mutex::new(());
fn setup() {
    static S: Once = Once::new();
    S.call_once(|| {
        au::set_helper(env!("CARGO_BIN_EXE_pounce-au-host").into(), &[]);
        // SAFETY: set once, before the tests of this binary start any helper
        unsafe { std::env::set_var("POUNCE_AU_TEST", "1") };
        // no window of a real unit is ever opened here
        unsafe { std::env::set_var("POUNCE_AU_NO_WINDOWS", "1") };
        let home = std::env::temp_dir().join(format!("pn-au-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        unsafe { std::env::set_var("POUNCE_HOME", &home) };
    });
}
fn effect(kind: &str, set: &[(&str, f32)]) -> Effect {
    let k = au::probe(kind, false).unwrap();
    assert!(k.problem.is_empty(), "{kind}: {}", k.problem);
    let s = schemas::audio_fx(&format!("au:{kind}")).unwrap();
    let mut e = Effect::new(900, &format!("au:{kind}"));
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
fn a_neutral_plug_in_nulls_wherever_it_sits() {
    setup();
    let n = 48000;
    let x = stereo_noise(3, 0.1, n);
    for (kind, late) in [("test:gain", 0), ("test:late", 100)] {
        let mut r = rig(x.clone(), vec![effect(kind, &[])]);
        assert_eq!(max_diff(&x, &r.render(0, n)), 0.0, "{kind} on a track");
        let chain = pn_audio::fx::FxChain::new(&[effect(kind, &[])], SR as f64);
        assert_eq!(chain.latency(), (au::wire::HOP + late).next_multiple_of(64), "{kind}");
        for sizes in [&[64usize][..], &[1, 333, 1024]] {
            assert_eq!(max_diff(&x, &r.render_blocks(0, n, sizes)), 0.0, "{kind} {sizes:?}");
        }
        let fx = std::mem::take(&mut r.track_mut(0).afx);
        let c = r.p.seq(1).unwrap().audio[0].clips[0].id;
        r.edit(c, |c| c.afx = fx.clone());
        assert_eq!(max_diff(&x, &r.render(0, n)), 0.0, "{kind} on a clip");
        r.edit(c, |c| c.afx.clear());
        r.seq_mut().master_fx = fx;
        assert_eq!(max_diff(&x, &r.render(0, n)), 0.0, "{kind} on the program bus");
    }
}
#[test]
fn parameters_and_mix_are_followed_exactly() {
    setup();
    let n = 48000;
    let x = stereo_noise(4, 0.1, n);
    let r = rig(x.clone(), vec![effect("test:gain", &[("p3", -6.0)])]);
    let g = pn_audio::dsp::math::lin(-6.0);
    let want: Vec<f32> = x.iter().map(|v| v * g).collect();
    assert!(max_diff(&want, &r.render(0, n)) < 1e-7);
    let r = rig(x.clone(), vec![effect("test:gain", &[("p3", -60.0), ("mix", 50.0)])]);
    let y = r.render(0, n);
    assert!((db(rms(&y) / rms(&x)) + 6.0).abs() < 0.05, "{}", db(rms(&y) / rms(&x)));
    // automation moves in steps of a quantum, to the sample
    let mut e = effect("test:gain", &[]);
    let s = schemas::audio_fx("au:test:gain").unwrap();
    e.params.set_keys(s, "p3", vec![Keyframe::new(Time::ZERO, 0.0), Keyframe::new(Time::from_secs(0.5), -60.0).with(Interp::Hold)]).unwrap();
    let y = rig(x.clone(), vec![e]).render(0, n);
    for t in [64 * 100usize, 64 * 200, 64 * 300] {
        let want = -60.0 * (t as f64 + 32.0) / 24000.0;
        let got = db(rms(&y[2 * t..2 * t + 128]) / rms(&x[2 * t..2 * t + 128]));
        assert!((got - want).abs() < 0.35, "{t}: {got} {want}");
    }
}
#[test]
fn a_unit_of_the_system_does_what_it_does_alone() {
    setup();
    let n = 48000;
    let x = stereo_noise(5, 0.1, n);
    // a low pass at 1 kHz
    let e = effect("aufx:lpas:appl", &[("p0", 1000.0)]);
    let alone = au::fx::process_whole("aufx:lpas:appl", SR, None, &[(0, 1000.0)], &x).unwrap();
    let y = rig(x.clone(), vec![e.clone()]).render(0, n);
    let d = null_db(&alone[9600..86400], &y[9600..86400]);
    assert!(d < -100.0, "{d}");
    // and it is a low pass: tones
    let tone = |f: f64| {
        let x: Vec<f32> = sine(f, 0.2, n).into_iter().flat_map(|v| [v, v]).collect();
        let y = rig(x.clone(), vec![e.clone()]).render(0, n);
        db(rms(&y[48000..]) / rms(&x[48000..]))
    };
    assert!(tone(100.0).abs() < 0.5 && tone(8000.0) < -24.0, "{} {}", tone(100.0), tone(8000.0));
    // the mixer knows its latency: an untouched copy cancels a unit that only delays
    let k = au::probe("aufx:lmtr:appl", false).unwrap();
    assert!(k.latency > 0.0005, "the limiter looks ahead: {}", k.latency);
    let quiet: Vec<f32> = x.iter().map(|v| v * 0.01).collect();
    let y = rig(quiet.clone(), vec![effect("aufx:lmtr:appl", &[])]).render(0, n);
    let d = null_db(&quiet[9600..86400], &y[9600..86400]);
    assert!(d < -60.0, "{d}");
    // a parameter that changes the latency: what it is then counts
    let mut e = effect("aufx:lmtr:appl", &[("p0", 0.02)]);
    let late = pn_audio::fx::FxChain::new(std::slice::from_ref(&e), SR as f64).latency();
    assert_eq!(late, (au::wire::HOP + 960).next_multiple_of(64));
    e.id = 901;
    let y = rig(quiet.clone(), vec![e]).render(0, n);
    let d = null_db(&quiet[9600..86400], &y[9600..86400]);
    assert!(d < -60.0, "{d}");
}
#[test]
fn state_is_kept_and_presets_apply() {
    setup();
    let k = au::probe("aufx:rvb2:appl", false).unwrap();
    assert!(k.problem.is_empty() && !k.params.is_empty(), "{}", k.problem);
    if let Some((n, _)) = k.presets.get(2) {
        let a = au::preset_state("aufx:rvb2:appl", *n).unwrap();
        let v = au::state_values("aufx:rvb2:appl", &a).unwrap();
        assert!(v.iter().zip(&k.params).any(|(a, b)| (a.value - b.def).abs() > 1e-3), "the preset changes something");
    }
    // our own: the state is four bytes of gain
    let mut e = effect("test:gain", &[]);
    e.params.set_text("state", &pn_base::base64_encode(&(-12.0f32).to_le_bytes()));
    // the parameters of the project are sent after the state: without them the state decides
    let fx = pn_audio::fx::FxChain::new(&[e.clone()], SR as f64);
    assert!(!fx.same_shape(&[effect("test:gain", &[])]) && fx.same_shape(&[e]), "another state is another processor");
}
#[test]
fn crashes_hangs_and_nonsense_stay_outside() {
    setup();
    let _one = FAULTS.lock().unwrap_or_else(|e| e.into_inner());
    let n = 48000 * 2;
    let x = stereo_noise(6, 0.1, n);
    // looking at them says what is wrong, and remembers it
    for (id, words) in [("test:crash_at_once", "crashed"), ("test:nan", "numbers that are none")] {
        let k = au::probe(id, false).unwrap();
        assert!(k.problem.contains(words), "{id}: {}", k.problem);
        assert!(schemas::audio_fx(&format!("au:{id}")).is_none());
    }
    // one that crashes later: a render fails with words, it does not deliver half
    let bad = effect("test:crash", &[]);
    let r = rig(x.clone(), vec![bad.clone()]);
    let (p, s) = r.snap();
    let mut m = Mixer::new(SR);
    let mut out = vec![0.0f32; n * 2];
    for (k, c) in out.chunks_mut(9600).enumerate() {
        m.render(&p, &s, k as i64 * 4800, c, &r.assets, &RenderOpts::offline());
    }
    let e = m.take_fault().expect("the fault is reported");
    assert!(e.contains("crashed"), "{e}");
    // playing: the sound goes on, dry and in time, and the report names it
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
    assert!(null_db(&x[96000..], &played[96000..]) < -20.0 || rms(&played[96000..]) > 0.5 * rms(&x[96000..]));
    assert!(played.iter().all(|v| v.is_finite()) && rms(&played) > 0.7 * rms(&x), "{} {}", rms(&played), rms(&x));
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(au::fx::faults(false).iter().any(|f| f.effect == "au:test:crash" && f.problem.contains("crash")), "{:?}", au::fx::faults(false));
}
/// One error of a plug-in, one number that is none, one block as loud as nothing is: that block is the dry sound, the plug-in goes on and is named. A render
/// fails and says so. One that goes on so is off.
#[test]
fn a_block_that_is_no_sound_is_left_out() {
    setup();
    let _one = FAULTS.lock().unwrap_or_else(|e| e.into_inner());
    let n = 48000 * 3;
    let x = stereo_noise(17, 0.1, n);
    let loudest = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    for (id, words) in [("test:error_once", "-50"), ("test:nan_once", "numbers that are none"), ("test:loud_once", "no sound"), ("test:loud", "no sound")] {
        let name = format!("au:{id}");
        let once = id.ends_with("_once");
        let r = rig(x.clone(), vec![effect(id, &[])]);
        let (p, s) = r.snap();
        let mut m = Mixer::new(SR);
        let mut out = vec![0.0f32; n * 2];
        m.render(&p, &s, 0, &mut out, &r.assets, &RenderOpts::offline());
        let e = m.take_fault().unwrap_or_else(|| panic!("{id}: a render delivers it"));
        assert!(e.contains(words), "{id}: {e}");
        au::fx::faults(true);
        let y = std::thread::spawn(move || {
            au::fx::realtime_thread();
            let mut m = Mixer::new(SR);
            let o = RenderOpts::default();
            let mut out = vec![0.0f32; n * 2];
            for (k, c) in out.chunks_mut(1024).enumerate() {
                m.render(&p, &s, k as i64 * 512, c, &r.assets, &o);
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            out
        })
        .join()
        .unwrap();
        assert!(y.iter().all(|v| v.abs() <= loudest * 1.0001), "{id}: {} of {loudest}", y.iter().fold(0.0f32, |m, v| m.max(v.abs())));
        // half as loud while it works, dry where it gave nothing
        let part = |a: usize, b: usize| rms(&y[a * 2..b * 2]) / rms(&x[a * 2..b * 2]);
        let dry = y.chunks(512).zip(x.chunks(512)).skip(60).filter(|(a, b)| max_diff(a, b) == 0.0).count();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let said: Vec<String> = au::fx::faults(false).into_iter().filter(|f| f.effect == name).map(|f| f.problem).collect();
        let end = part(n - 24000, n);
        if once {
            assert!((end - 0.5).abs() < 0.01 && dry >= 2, "{id}: {end} at the end, {dry} blocks dry");
            assert!(said.len() == 1 && said[0].contains("left out"), "{id}: {said:?}");
        } else {
            assert!(said.iter().any(|s| s.contains("is off")) && !said.iter().any(|s| s.contains("crash")), "{id}: {said:?}");
        }
    }
}
#[test]
fn a_plug_in_that_hangs_does_not_hold_playback_up() {
    setup();
    let n = 48000;
    let x = stereo_noise(8, 0.1, n);
    let r = rig(x.clone(), vec![effect("test:hang", &[])]);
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
#[test]
fn voice_isolation_by_apple_when_it_is_there() {
    setup();
    let e = Effect::new(1, "voice_isolation");
    let m = pn_audio::fx::voice::method(&e.params);
    if !au::installed().iter().any(|c| c.id == pn_audio::fx::voice::APPLE) {
        assert_eq!(m, pn_audio::fx::voice::Method::Spectral);
        return;
    }
    let k = au::probe(pn_audio::fx::voice::APPLE, false).unwrap();
    // wet / dry runs from -100 to 100
    assert!(k.problem.is_empty() && k.params.iter().any(|p| p.id == 0 && (p.min, p.max) == (-100.0, 100.0)), "{:?}", k.params);
    println!("AUSoundIsolation: latency {} s, tail {} s, problem '{}', params {:?}", k.latency, k.tail, k.problem, k.params.iter().map(|p| (p.id, &p.name, p.min, p.max, p.def)).collect::<Vec<_>>());
}
#[test]
fn a_helper_ends_with_the_program_that_started_it() {
    use std::io::Read;
    let (mut mine, its) = std::os::unix::net::UnixStream::pair().unwrap();
    // the starter goes while the socket stays open on this side, as when a plug-in hangs and never reads again
    let mut c = std::process::Command::new("/bin/sh");
    c.arg("-c").arg("\"$0\" <&0 & sleep 1").arg(env!("CARGO_BIN_EXE_pounce-au-host"));
    c.stdin(std::process::Stdio::from(std::os::fd::OwnedFd::from(its))).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let mut child = c.spawn().unwrap();
    drop(c);
    mine.set_read_timeout(Some(std::time::Duration::from_millis(300))).unwrap();
    let mut b = [0u8; 4];
    assert!(mine.read(&mut b).is_err(), "it runs while its starter does");
    child.wait().unwrap();
    mine.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    assert_eq!(mine.read(&mut b).unwrap(), 0, "it is gone");
}
/// Apple's effects that are asked for here: all that the system has, but the one that opens a connection to the network.
fn apples() -> Vec<String> {
    let mut v: Vec<String> = au::installed().into_iter().map(|c| c.id).filter(|id| id.starts_with("aufx:") && id.ends_with(":appl") && id != "aufx:nsnd:appl").collect();
    v.sort();
    v
}
/// Both channels through a chain at a rate, in time with the input.
fn through(fx: &[Effect], x: &[f32], rate: u32) -> Vec<f32> {
    use pn_audio::dsp::{Block, Q};
    let mut c = pn_audio::fx::FxChain::new(fx, rate as f64);
    let late = c.latency();
    c.reset(0, Time::ZERO);
    let frames = x.len() / 2;
    let mut out = vec![];
    let mut i = 0;
    while out.len() / 2 < frames + late {
        let mut b = Block::ZERO;
        for k in 0..Q {
            for ch in 0..2 {
                b.ch[ch][k] = x.get(2 * (i + k) + ch).copied().unwrap_or(0.0);
            }
        }
        c.process(&mut b, i as i64 - late as i64, Time::ZERO);
        out.extend((0..Q).flat_map(|k| [b.ch[0][k], b.ch[1][k]]));
        i += Q;
    }
    out.drain(..late * 2);
    out.truncate(frames * 2);
    out
}
/// A new effect, as the command makes it.
fn fresh(id: &str) -> Effect {
    let mut e = effect(id, &[]);
    au::fresh(id, &mut e.params).unwrap();
    e
}
fn left_of(x: &[f32]) -> Vec<f32> {
    x.iter().step_by(2).copied().collect()
}
/// aud-au-host: every effect of the system, at three rates: a new one in a chain sounds as the unit itself does when it is opened and fed by nobody else, to
/// the last bit that matters; those whose result goes by where their frames begin (a codec, a phase vocoder) as much as they themselves do from one run to
/// the next, at the same place to the sample. Declared defaults that are not what a unit begins with are not taken for it.
#[test]
fn every_unit_of_the_system_is_itself() {
    setup();
    let all = apples();
    assert!(all.len() >= 15, "{all:?}");
    let mut otherwise = vec![];
    for id in &all {
        let k = au::probe(id, false).unwrap();
        assert!(k.problem.is_empty(), "{id}: {}", k.problem);
        otherwise.extend(k.params.iter().filter(|p| p.writable && p.value != p.def).map(|p| format!("{id} {}", p.name)));
        for rate in [44100u32, 48000, 96000] {
            let what = format!("{id} ({}) at {rate}", k.component.name);
            let n = rate as usize;
            // a saw that is struck three times a second, and a little noise
            let noise = stereo_noise(5, 0.02, n);
            let x: Vec<f32> = (0..n * 2)
                .map(|i| {
                    let t = (i / 2) as f64 / rate as f64;
                    let e = if (t * 3.0).fract() < 0.5 { 1.0 } else { 0.05 };
                    ((1..20).map(|h| (t * 140.0 * h as f64 * std::f64::consts::TAU).sin() / h as f64).sum::<f64>() * 0.06 * e) as f32 + noise[i]
                })
                .collect();
            let alone = au::fx::process_whole(id, rate, None, &[], &x).unwrap();
            let e = fresh(id);
            let y = through(std::slice::from_ref(&e), &x, rate);
            assert!(y.iter().all(|v| v.is_finite()) && y.len() == x.len(), "{what}");
            let m = rate as usize / 5 * 2;
            let (a, b) = (&alone[m..x.len() - m], &y[m..x.len() - m]);
            let d = null_db(a, b);
            match id.as_str() {
                // what a network makes of it, which is not the same twice: that it runs and gives something
                "aufx:vois:appl" => assert!(rms(b) > 1e-4 && rms(b) < 2.0 * rms(&x), "{what}: {}", rms(b)),
                "aufx:raac:appl" | "aufx:tmpt:appl" => assert!(d < -15.0, "{what}: {d:.1} dB"),
                _ => assert!(d < -100.0, "{what}: {d:.1} dB"),
            }
            // it is as late as it says: what it lets through as it is cancels
            if k.latency > 0.0 && ["aufx:lmtr:appl", "aufx:nutp:appl"].contains(&id.as_str()) {
                let quiet: Vec<f32> = x.iter().map(|v| v * 0.05).collect();
                let y = through(&[fresh(id)], &quiet, rate);
                assert!(null_db(&quiet[m..x.len() - m], &y[m..x.len() - m]) < -60.0, "{what}: not in time");
            }
        }
    }
    println!("{} parameters begin with other values than their defaults: {otherwise:?}", otherwise.len());
    assert!(otherwise.iter().any(|o| o == "aufx:dcmp:appl Compression Threshold"), "{otherwise:?}");
}
/// The parameters are the ones that their names say, at three rates: gains, frequencies, times and intervals are measured.
#[test]
fn parameters_of_units_do_what_they_are_called() {
    setup();
    for rate in [44100u32, 48000, 96000] {
        let n = rate as usize;
        let tone = |hz: f64, amp: f64| -> Vec<f32> { (0..n).flat_map(|i| [(amp * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32; 2]).collect() };
        let of = |id: &str, set: &[(&str, f32)]| -> Effect {
            let k = au::probe(id, false).unwrap();
            let mut e = fresh(id);
            for (name, v) in set {
                let p = k.params.iter().find(|p| p.name.eq_ignore_ascii_case(name)).unwrap_or_else(|| panic!("{id} has no '{name}': {:?}", k.params.iter().map(|p| &p.name).collect::<Vec<_>>()));
                let shift = if p.choices.len() > 1 && !p.toggle { p.min } else { 0.0 };
                e.params.set_f(schemas::audio_fx(&format!("au:{id}")).unwrap(), &format!("p{}", p.id), v - shift).unwrap();
            }
            e
        };
        let gain = |e: &Effect, hz: f64| {
            let x = tone(hz, 0.1);
            let y = through(std::slice::from_ref(e), &x, rate);
            db(rms(&y[n / 2..n + n / 2]) / rms(&x[n / 2..n + n / 2]))
        };
        let near = |what: &str, got: f64, want: f64, by: f64| assert!((got - want).abs() <= by, "{what} at {rate}: {got:.2}, not {want}");
        let e = of("aufx:pmeq:appl", &[("center frequency", 1000.0), ("gain", 9.0)]);
        near("parametric, at its centre", gain(&e, 1000.0), 9.0, 0.2);
        near("parametric, far below", gain(&e, 60.0), 0.0, 0.3);
        let e = of("aufx:lshf:appl", &[("cutoff frequency", 200.0), ("gain", -12.0)]);
        near("low shelf, below", gain(&e, 30.0), -12.0, 0.8);
        near("low shelf, above", gain(&e, 4000.0), 0.0, 0.2);
        let e = of("aufx:hshf:appl", &[("cutoff frequency", 10000.0), ("gain", -12.0)]);
        near("high shelf, below", gain(&e, 300.0), 0.0, 0.2);
        near("high shelf, above", gain(&e, 19000.0), -12.0, 1.5);
        let e = of("aufx:lpas:appl", &[("cutoff frequency", 1000.0), ("resonance", 0.0)]);
        near("low pass, below", gain(&e, 100.0), 0.0, 0.3);
        assert!(gain(&e, 8000.0) < -24.0);
        let e = of("aufx:hpas:appl", &[("cutoff frequency", 1000.0), ("resonance", 0.0)]);
        near("high pass, above", gain(&e, 8000.0), 0.0, 0.3);
        assert!(gain(&e, 100.0) < -24.0);
        let e = of("aufx:bpas:appl", &[("center frequency", 2000.0), ("bandwidth", 600.0)]);
        let middle = gain(&e, 2000.0);
        assert!(middle.abs() < 3.0 && gain(&e, 1300.0) < middle - 2.0 && gain(&e, 3100.0) < middle - 2.0 && gain(&e, 200.0) < -18.0, "{middle}");
        let e = of("aufx:dcmp:appl", &[("master gain", 6.0), ("compression threshold", 20.0)]);
        near("dynamics, gain", gain(&e, 1000.0), 6.0, 0.3);
        // 20 dB below the threshold and 10 above it: the part above is compressed
        let e = of("aufx:dcmp:appl", &[("compression threshold", -30.0), ("headroom", 5.0)]);
        assert!(gain(&e, 1000.0) < -2.0, "{}", gain(&e, 1000.0));
        let e = of("aufx:lmtr:appl", &[("pre-gain", 20.0)]);
        let y = through(std::slice::from_ref(&e), &tone(500.0, 0.5), rate);
        let p = y[n..].iter().fold(0f32, |a, v| a.max(v.abs()));
        assert!(p > 0.75 && p <= 1.01, "the limiter at {rate}: {p}");
        let e = of("aufx:nutp:appl", &[("pitch scale", 1200.0)]);
        let y = through(&[e], &tone(440.0, 0.1), rate);
        let (f, _) = dominant_at(&left_of(&y)[n / 4..n / 4 + n / 2], rate);
        near("pitch", 1200.0 * (f / 440.0).log2(), 1200.0, 8.0);
        // an impulse: a delay of a quarter of a second, and of a number of frames
        let mut x = vec![0f32; 2 * n];
        (x[0], x[1]) = (0.5, 0.5);
        let most = |y: &[f32], from: usize| (from..n).max_by(|a, b| y[2 * a].abs().total_cmp(&y[2 * b].abs())).unwrap();
        let y = through(&[of("aufx:dely:appl", &[("dry/wet mix", 100.0), ("delay time", 0.25), ("feedback", 0.0)])], &x, rate);
        near("delay", most(&y, 0) as f64 / rate as f64, 0.25, 0.0005);
        let y = through(&[of("aufx:sdly:appl", &[("in to out delay", 1234.0)])], &x, rate);
        near("sample delay", most(&y, 0) as f64, 1234.0, 0.0);
        // nothing of it
        for (id, name) in [("aufx:rvb2:appl", "dry/wet mix"), ("aufx:dely:appl", "dry/wet mix"), ("aufx:mrev:appl", "dry/wet mix")] {
            let x = stereo_noise(9, 0.1, n);
            let y = through(&[of(id, &[(name, 0.0)])], &x, rate);
            assert!(null_db(&x[n / 2..n + n / 2], &y[n / 2..n + n / 2]) < -60.0, "{id} at {rate}");
        }
    }
}
/// The strongest frequency of a piece, as the tests of 48 kHz find it.
fn dominant_at(x: &[f32], rate: u32) -> (f64, f64) {
    let (f, a) = dominant(x);
    (f * rate as f64 / SR as f64, a)
}
/// Keyframes of a parameter of a system unit are heard where they are: a gain from -12 to +12 dB over a second.
#[test]
fn automation_of_a_unit_is_heard() {
    setup();
    let n = 48000 * 2;
    let x: Vec<f32> = (0..n).flat_map(|i| [(0.05 * (std::f64::consts::TAU * 1000.0 * i as f64 / 48000.0).sin()) as f32; 2]).collect();
    let mut e = effect("aufx:pmeq:appl", &[("p0", 1000.0)]);
    let s = schemas::audio_fx("au:aufx:pmeq:appl").unwrap();
    e.params.set_keys(s, "p2", vec![Keyframe::new(Time::from_secs(0.5), -12.0), Keyframe::new(Time::from_secs(1.5), 12.0)]).unwrap();
    let y = rig(x.clone(), vec![e]).render(0, n);
    for ms in (100..1950).step_by(50) {
        let a = ms * 48;
        let want = (-12.0 + 24.0 * (ms as f64 / 1000.0 + 0.01 - 0.5)).clamp(-12.0, 12.0);
        let got = db(rms(&y[2 * a..2 * (a + 960)]) / rms(&x[2 * a..2 * (a + 960)]));
        assert!((got - want).abs() < 0.6, "{ms} ms: {got:.2}, not {want:.2}");
    }
}
/// Factory presets of every unit that has some: the effect in a chain sounds as the unit does with the preset's state, and as none of the others of it.
#[test]
fn presets_of_units_are_heard() {
    setup();
    let n = 48000;
    // noise, then nothing
    let mut x = stereo_noise(11, 0.1, n);
    x[n / 2..].fill(0.0);
    let mut heard = 0;
    for id in apples().iter().filter(|id| !["aufx:vois:appl", "aufx:raac:appl", "aufx:rogr:appl", "aufx:tmpt:appl"].contains(&id.as_str())) {
        let k = au::probe(id, false).unwrap();
        let mut all: Vec<Vec<f32>> = vec![];
        for (number, name) in k.presets.iter().take(4) {
            let state = au::preset_state(id, *number).unwrap();
            let st = pn_base::base64_decode(&state).unwrap();
            let values = au::state_values(id, &state).unwrap();
            // (this reverb keeps its decay until its parameters are given, and is at half a per cent in its own presets: heard whole)
            let reverb = id == "aufx:rvb2:appl";
            let given: Vec<(u32, f32)> = if reverb { values.iter().filter(|v| v.writable).map(|v| (v.id, if v.id == 0 { 100.0 } else { v.value })).collect() } else { vec![] };
            let alone = au::fx::process_whole(id, SR, Some(&st), &given, &x).unwrap();
            let mut e = effect(id, &[]);
            let s = schemas::audio_fx(&format!("au:{id}")).unwrap();
            for v in &values {
                let pid = format!("p{}", v.id);
                if let Some(d) = s.def(&pid) {
                    e.params.set_f(s, &pid, if d.choices.len() > 1 && d.ty == ParamType::Choice { v.value - v.min } else { v.value }).unwrap()
                }
            }
            if reverb {
                e.params.set_f(s, "p0", 100.0).unwrap()
            }
            e.params.set_text("state", &state);
            let y = through(&[e], &x, SR);
            let mid = n / 4..2 * n - n / 4;
            let d = null_db(&alone[mid.clone()], &y[mid.clone()]);
            assert!(d < -100.0, "{id} '{name}': {d:.1} dB");
            for o in &all {
                let other = null_db(&o[mid.clone()], &y[mid.clone()]);
                assert!(other > -40.0, "{id}: '{name}' is another one: {other:.1}");
            }
            all.push(y);
            heard += 1
        }
    }
    assert!(heard >= 12, "{heard}");
}
/// A plug-in in the mixer as it plays, with its window open: what happens there comes back, sound goes on as it was.
fn playing(kind: &str, n: usize, secs: f64, mut with: impl FnMut(usize, &mut Rig) -> bool + Send + 'static) -> (Vec<f32>, Vec<f32>) {
    let x = stereo_noise(6, 0.1, n);
    let mut e = effect(kind, &[]);
    e.id = number(kind);
    let mut r = rig(x.clone(), vec![e]);
    let blocks = (secs * SR as f64 / 512.0) as usize;
    let y = std::thread::spawn(move || {
        au::fx::realtime_thread();
        let mut m = Mixer::new(SR);
        let o = RenderOpts::default();
        let mut out = vec![0.0f32; blocks * 1024];
        let (mut p, mut s) = r.snap();
        for (k, c) in out.chunks_mut(1024).enumerate() {
            m.render(&p, &s, k as i64 * 512, c, &r.assets, &o);
            std::thread::sleep(std::time::Duration::from_millis(3));
            if with(k, &mut r) {
                (p, s) = r.snap();
            }
            // (what has faded out is let go between the blocks, as the player does)
            m.prefetch(&p, 4096, &r.assets, &o);
        }
        out
    })
    .join()
    .unwrap();
    (x, y)
}
/// Every test has an effect of its own: they run side by side.
fn number(kind: &str) -> pn_base::Id {
    5000 + kind.bytes().fold(0, |n, b| n * 7 % 997 + b as pn_base::Id)
}
/// What a window has said of one effect.
fn said(all: &mut Vec<au::control::Say>, of: &str) -> usize {
    all.extend(au::control::take().into_iter().filter(|s| s.kind == format!("au:{of}")).map(|s| s.say));
    all.len()
}
static WINDOWS: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[test]
fn what_is_turned_in_a_window_comes_back_and_is_heard_at_once() {
    setup();
    let _g = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    use au::control::Say;
    au::control::take();
    let all = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let keep = all.clone();
    let asked = std::sync::atomic::AtomicU32::new(0);
    let (x, y) = playing("test:gain", 48000 * 4, 3.0, move |k, _| {
        // (the helper opens beside the sound)
        if asked.load(std::sync::atomic::Ordering::Relaxed) == 0 && k > 20 && au::control::ready(number("test:gain")) {
            au::control::show(number("test:gain")).unwrap();
            asked.store(1, std::sync::atomic::Ordering::Relaxed);
        }
        said(&mut keep.lock().unwrap(), "test:gain");
        if k == 230 {
            let _ = au::control::hide(number("test:gain"));
        }
        false
    });
    let v = all.lock().unwrap().clone();
    // it is there, two moves with their beginnings and ends, and it closes with nothing that is not a parameter
    let mut want = vec![Say::Shown(true)];
    for first in [-1.0f32, -7.0] {
        want.push(Say::Begin(3));
        want.extend((0..6).map(|i| Say::Value(3, first - i as f32)));
        want.push(Say::End(3));
    }
    want.push(Say::Closed(None));
    assert_eq!(v, want);
    // the same instance: what the hand has set is heard, before anybody else has set it
    let g = 20.0 * (rms(&y[2 * 130_000..2 * 140_000]) / rms(&x[2 * 130_000..2 * 140_000])).log10();
    assert!((g + 12.0).abs() < 0.2, "{g} dB");
}
#[test]
fn what_the_project_says_is_told_to_the_window() {
    setup();
    let _g = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    au::control::take();
    let of = number("test:gain");
    let mut step = 0;
    let (x, y) = playing("test:gain", 48000 * 4, 3.0, move |k, _| {
        match step {
            0 if k > 20 && au::control::ready(of) => {
                au::control::show(of).unwrap();
                step = 1;
            }
            // (when the hand has gone)
            1 if k > 150 => {
                au::control::set(of, 3, -20.0).unwrap();
                // what is none of its parameters, and what is no number, changes nothing
                au::control::set(of, 77, 5.0).unwrap();
                au::control::set(of, 3, f32::NAN).unwrap();
                step = 2;
            }
            _ => {}
        }
        false
    });
    let g = 20.0 * (rms(&y[2 * 130_000..2 * 140_000]) / rms(&x[2 * 130_000..2 * 140_000])).log10();
    assert!((g + 20.0).abs() < 0.2, "{g} dB");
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
    playing("test:secret", 48000 * 3, 2.0, move |k, _| {
        if !asked && k > 20 && au::control::ready(number("test:secret")) {
            au::control::show(number("test:secret")).unwrap();
            asked = true;
        }
        said(&mut keep.lock().unwrap(), "test:secret");
        if k == 150 {
            assert!(au::control::shown(number("test:secret")));
            au::control::hide(number("test:secret")).unwrap();
        }
        false
    });
    let mut v = all.lock().unwrap().clone();
    for _ in 0..200 {
        if said(&mut v, "test:secret") >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(v, [Say::Shown(true), Say::Closed(Some((-20.0f32).to_le_bytes().to_vec()))]);
}
#[test]
fn a_window_that_crashes_or_hangs_ends_no_sound() {
    setup();
    let _g = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    use au::control::Say;
    for (kind, crash) in [("test:window_crash", true), ("test:window_hang", false)] {
        au::control::take();
        let all = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let keep = all.clone();
        let mut asked = false;
        let (x, y) = playing(kind, 48000 * 3, 2.5, move |k, _| {
            if !asked && k > 20 && au::control::ready(number(kind)) {
                au::control::show(number(kind)).unwrap();
                asked = true;
            }
            said(&mut keep.lock().unwrap(), kind);
            false
        });
        let v = all.lock().unwrap().clone();
        assert!(v.first() == Some(&Say::Shown(true)) && (!crash || v.contains(&Say::Gone)), "{kind}: {v:?}");
        // (a window that hangs: the sound of the plug-in goes on; one that crashes takes the plug-in along: it is dry until it is open again)
        let tail = 2 * 90_000..2 * 110_000;
        assert!(y.iter().all(|s| s.is_finite()) && rms(&y[tail.clone()]) > 0.7 * rms(&x[tail]), "{kind}");
        let t = std::time::Instant::now();
        let _ = au::control::hide(number(kind));
        assert!(t.elapsed().as_secs_f64() < 0.1, "nobody waits for a window that hangs");
    }
}
#[test]
fn a_window_goes_with_its_effect() {
    setup();
    let _g = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    use au::control::Say;
    au::control::take();
    let all = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let keep = all.clone();
    let mut asked = false;
    playing("test:closes", 48000 * 3, 2.5, move |k, r| {
        if !asked && k > 20 && au::control::ready(number("test:closes")) {
            au::control::show(number("test:closes")).unwrap();
            asked = true;
        }
        said(&mut keep.lock().unwrap(), "test:closes");
        // it is closed by hand, opened again, and then its effect is deleted
        if k == 140 {
            let _ = au::control::show(number("test:closes"));
        }
        if k == 155 {
            r.track_mut(0).afx.clear();
            return true;
        }
        false
    });
    let mut v = all.lock().unwrap().clone();
    for _ in 0..200 {
        if v.last() == Some(&Say::Gone) {
            break;
        }
        said(&mut v, "test:closes");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(v.contains(&Say::Closed(None)) && v.iter().filter(|s| **s == Say::Shown(true)).count() == 2 && v.last() == Some(&Say::Gone), "{v:?}");
    assert!(!au::control::ready(number("test:closes")) && au::control::show(number("test:closes")).is_err());
}
#[test]
fn renders_have_no_windows_and_a_plug_in_without_one_says_so() {
    setup();
    let _g = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    use au::control::Say;
    au::control::take();
    let n = 48000;
    let x = stereo_noise(3, 0.1, n);
    let r = rig(x.clone(), vec![Effect { id: 4999, ..effect("test:gain", &[]) }]);
    assert_eq!(max_diff(&x, &r.render(0, n)), 0.0);
    assert!(!au::control::ready(4999), "a render is nobody's instance");
    let all = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let keep = all.clone();
    let mut asked = false;
    playing("test:late", 48000 * 2, 1.5, move |k, _| {
        if !asked && k > 20 && au::control::ready(number("test:late")) {
            au::control::show(number("test:late")).unwrap();
            asked = true;
        }
        said(&mut keep.lock().unwrap(), "test:late");
        false
    });
    assert_eq!(*all.lock().unwrap(), [Say::Shown(false)]);
}
/// A window that is asked for while its unit is still being opened (the helper runs, the plug-in is not in it yet): the unit is not ready, which is said, and
/// nobody is told that it has no window. It comes when it is asked for again.
#[test]
fn a_unit_that_is_being_opened_is_not_told_to_have_no_window() {
    setup();
    let _g = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    use au::control::{self, Say};
    control::take();
    let of = number("test:slow");
    let all = std::sync::Arc::new(std::sync::Mutex::new((vec![], vec![])));
    let keep = all.clone();
    playing("test:slow", 48000 * 4, 2.0, move |k, _| {
        let mut g = keep.lock().unwrap();
        let (v, why) = &mut *g;
        let until = |limit: std::time::Instant, is: &mut dyn FnMut() -> bool| {
            while !is() && std::time::Instant::now() < limit {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        if k == 2 {
            // from the first moment on that there is somebody to ask
            let limit = std::time::Instant::now() + std::time::Duration::from_secs(60);
            until(limit, &mut || match control::show(of) {
                Ok(()) => true,
                Err(e) => {
                    if control::opening(of) {
                        assert!(!control::ready(of));
                        why.push(e.to_string())
                    }
                    false
                }
            });
            until(limit, &mut || said(v, "test:slow") > 0);
        }
        said(v, "test:slow");
        false
    });
    let (v, why) = all.lock().unwrap().clone();
    assert!(v.first() == Some(&Say::Shown(true)) && !v.contains(&Say::Shown(false)), "{v:?}");
    assert!(!why.is_empty() && why.iter().all(|w| w.contains("still being opened")), "{why:?}");
}
