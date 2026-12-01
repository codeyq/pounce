//! The external key of gate and compressor: another track's sound, before its fader and its own dynamics, to the sample.
mod common;
use common::*;
use pn_audio::RenderOpts;
use pn_audio::dsp::dynamics::CompParams;

/// A constant: what happens to it is the gain itself.
const DC: f32 = 0.03;
fn db(x: f32) -> f32 {
    20.0 * x.abs().max(1e-9).log10()
}
fn left(x: &[f32]) -> Vec<f32> {
    x.chunks_exact(2).map(|f| f[0]).collect()
}
/// Key of `level` (linear) between two times, silence around it.
fn burst(level: f32, from: usize, to: usize, n: usize) -> Vec<f32> {
    (0..n).map(|i| if (from..to).contains(&i) { level } else { 0.0 }).collect()
}
/// Track 1 is heard and listens to track 2, which is heard by nobody (its fader is down).
fn rig(program: Vec<f32>, key: Vec<f32>, set: &[(&str, f32)]) -> Rig {
    let mut r = Rig::new(2);
    let secs = program.len() as f64 / SR as f64;
    let (a, b) = (r.mono(program), r.mono(key));
    r.clip(0, a, 0.0, secs, 0.0);
    r.clip(1, b, 0.0, secs, 0.0);
    r.strip(0, set);
    r.strip(1, &[("volume", -100.0)]);
    r
}
const COMP: &[(&str, f32)] =
    &[("comp_on", 1.0), ("comp_key", 2.0), ("comp_threshold", -24.0), ("comp_ratio", 4.0), ("comp_knee", 6.0), ("comp_attack", 20.0), ("comp_release", 200.0)];

#[test]
fn the_static_curve_is_the_one_of_the_key() {
    let n = SR as usize * 2;
    for level in [-40.0f32, -27.0, -24.0, -21.0, -12.0, -6.0, -1.0] {
        let k = 10f32.powf(level / 20.0);
        let r = rig(vec![DC; n], vec![k; n], COMP);
        let y = left(&r.render(0, n - 4800));
        let got = db(DC) - db(*y.last().unwrap());
        let want = CompParams { threshold: -24.0, ratio: 4.0, knee: 6.0, attack: 20.0, release: 200.0, makeup: 0.0, mix: 1.0 }.reduction(level);
        assert!((got - want).abs() <= (0.05 * want).max(0.02), "{level}: {got} and {want}");
        // the key itself is not heard
        assert!(y.iter().all(|x| x.abs() <= DC * 1.001));
    }
}
#[test]
fn attack_and_release_are_those_that_were_set() {
    let n = SR as usize * 3;
    let (on, off) = (48000, 96000);
    for attack in [5.0f32, 20.0, 80.0] {
        let mut set = COMP.to_vec();
        set.push(("comp_attack", attack));
        let r = rig(vec![DC; n], burst(0.5, on, off, n), &set);
        let gr: Vec<f32> = left(&r.render(0, n - 4800)).iter().map(|x| db(DC) - db(*x)).collect();
        assert!(gr[40000..on].iter().all(|g| g.abs() < 0.01), "nothing before the key: {}", gr[on - 1]);
        let full = gr[off - 10];
        let at = (on..off).find(|i| gr[*i] >= full * (1.0 - (-1f32).exp())).unwrap();
        let ms = (at - on) as f32 / 48.0;
        assert!((ms - attack).abs() <= 0.05 * attack + 0.05, "attack {attack}: {ms} ms");
        // it goes back after the key is over, not before: in the release time, half to twice of it (it depends on the programme)
        assert!(gr[off - 1] > 0.98 * full);
        let back = (off..gr.len()).find(|i| gr[*i] <= full * (-1f32).exp()).unwrap();
        let ms = (back - off) as f32 / 48.0;
        assert!((100.0..=400.0 * 1.05 + attack).contains(&ms), "release: {ms} ms");
        assert!(*gr.last().unwrap() < 0.2 * full, "{}", gr.last().unwrap());
    }
}
#[test]
fn the_gate_opens_with_the_key() {
    let n = SR as usize * 2;
    let (on, off) = (30000, 60000);
    let set = [("gate_on", 1.0), ("gate_key", 2.0), ("gate_threshold", -30.0), ("gate_range", 60.0), ("gate_attack", 5.0), ("gate_hold", 50.0), ("gate_release", 100.0)];
    let r = rig(vec![DC; n], burst(0.5, on, off, n), &set);
    let y = left(&r.render(0, n - 4800));
    let g: Vec<f32> = y.iter().map(|x| db(*x) - db(DC)).collect();
    assert!(g[on - 100] < -55.0, "closed before it: {}", g[on - 100]);
    // attack: the time for 90 % of the range
    let at = (on..off).find(|i| g[*i] >= -6.0).unwrap();
    assert!(((at - on) as f32 / 48.0 - 5.0).abs() < 0.3, "{} ms", (at - on) as f32 / 48.0);
    assert!(g[off - 1] > -0.1);
    // (the detector holds for some milliseconds) 50 ms hold, 100 ms for 90 % of the way
    let shut = (off..y.len()).find(|i| g[*i] <= -54.0).unwrap();
    let ms = (shut - off) as f32 / 48.0;
    assert!((150.0..260.0).contains(&ms), "{ms}");
}
/// A key that is the sound itself is the compressor without a key, bit for bit.
#[test]
fn a_copy_as_key_changes_nothing() {
    let n = SR as usize * 2;
    let x = music(3, n);
    let make = |keyed: bool| {
        let mut r = Rig::new(2);
        let (a, b) = (r.media(2, x.clone()), r.media(2, x.clone()));
        r.clip(0, a, 0.0, 2.0, 0.0);
        r.clip(1, b, 0.0, 2.0, 0.0);
        r.strip(0, &[("gate_on", 1.0), ("gate_threshold", -30.0), ("comp_on", 1.0), ("comp_threshold", -30.0), ("gate_key", if keyed { 2.0 } else { 0.0 })]);
        r.strip(1, &[("volume", -100.0)]);
        // (the compressor hears what the gate leaves: only the gate is comparable)
        r.strip(0, &[("comp_on", 0.0)]);
        left(&r.render(0, n - 4800))
    };
    assert!(make(true) == make(false));
    let comp = |keyed: bool| {
        let mut r = Rig::new(2);
        let (a, b) = (r.media(2, x.clone()), r.media(2, x.clone()));
        r.clip(0, a, 0.0, 2.0, 0.0);
        r.clip(1, b, 0.0, 2.0, 0.0);
        r.strip(0, &[("comp_on", 1.0), ("comp_threshold", -30.0), ("comp_makeup", 3.0), ("comp_mix", 70.0), ("comp_key", if keyed { 2.0 } else { 0.0 })]);
        r.strip(1, &[("volume", -100.0)]);
        left(&r.render(0, n - 4800))
    };
    assert!(comp(true) == comp(false));
}
/// Two tracks may listen to each other; the order of tracks, the sizes of blocks and the threads make no difference.
#[test]
fn it_does_not_depend_on_how_it_is_rendered() {
    let n = SR as usize * 2;
    let sources = [music(1, n), music(2, n), stereo_noise(5, 0.1, n)];
    // (order of tracks, key of the first and the second as places)
    let make = |order: [usize; 3]| {
        let mut r = Rig::new(3);
        let ids: Vec<_> = sources.iter().map(|x| r.media(2, x.clone())).collect();
        let place = |k: usize| order.iter().position(|o| *o == k).unwrap();
        for (i, k) in order.iter().enumerate() {
            r.clip(i, ids[*k], 0.0, 2.0, 0.0);
        }
        r.strip(place(0), &[("comp_on", 1.0), ("comp_threshold", -35.0), ("comp_key", place(1) as f32 + 1.0)]);
        r.strip(place(1), &[("comp_on", 1.0), ("comp_threshold", -35.0), ("comp_key", place(0) as f32 + 1.0), ("gate_on", 1.0), ("gate_threshold", -20.0), ("gate_key", place(2) as f32 + 1.0)]);
        r
    };
    let r = make([0, 1, 2]);
    let a = r.render(0, 90000);
    assert!(a.iter().any(|x| x.abs() > 0.01));
    assert!(a == r.render_blocks(0, 90000, &[64, 1000, 7, 4096]), "sizes of blocks");
    assert!(a == r.render_opts(0, 90000, &RenderOpts { parallel: true, ..Rig::opts() }), "threads");
    assert!(a == r.render_opts(0, 90000, &RenderOpts { parallel: false, ..Rig::opts() }), "one thread");
    for order in [[1, 0, 2], [2, 1, 0]] {
        let b = make(order).render(0, 90000);
        let worst = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-5, "{order:?}: {worst}");
    }
    // in the middle of it
    let tail = r.render(48000, 20000);
    let worst = tail.iter().zip(&a[96000..]).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
    assert!(worst < 2e-3, "{worst}");
}
/// A muted key is silent, and so is one that is not there any more (nothing else stands in for it); one that is soloed away is not; no key and its
/// own track are its own sound.
#[test]
fn which_keys_count() {
    let n = SR as usize;
    let set = |k: f32| [("comp_on", 1.0), ("comp_threshold", -40.0), ("comp_ratio", 10.0), ("comp_attack", 1.0), ("comp_key", k)];
    let gr = |r: &Rig| db(DC) - db(*left(&r.render(0, n - 4800)).last().unwrap());
    let loud = || vec![0.5; n];
    let r = rig(vec![DC; n], loud(), &set(2.0));
    let full = gr(&r);
    assert!(full > 20.0, "{full}");
    let mut r = rig(vec![DC; n], loud(), &set(2.0));
    r.track_mut(1).muted = true;
    assert!(gr(&r).abs() < 0.01, "muted: {}", gr(&r));
    let mut r = rig(vec![DC; n], loud(), &set(2.0));
    r.track_mut(0).solo = true;
    assert!((gr(&r) - full).abs() < 0.01, "soloed away: {}", gr(&r));
    let own = gr(&rig(vec![DC; n], loud(), &set(0.0)));
    assert!(own > 5.0, "{own}");
    let r = rig(vec![DC; n], loud(), &set(1.0));
    assert!((gr(&r) - own).abs() < 1e-3, "{} {own}", gr(&r));
    let r = rig(vec![DC; n], loud(), &set(900.0));
    assert!(gr(&r).abs() < 0.01, "gone: {}", gr(&r));
    // the same for a gate: without its key it stays shut
    for (k, open) in [(2.0, true), (900.0, false)] {
        let r = rig(vec![DC; n], loud(), &[("gate_on", 1.0), ("gate_threshold", -30.0), ("gate_range", 60.0), ("gate_key", k)]);
        assert!((gr(&r) < 0.1) == open && (gr(&r) > 55.0) != open, "{k}: {}", gr(&r));
    }
    // its fader, its limiter and its own dynamics do not matter: the key lies before them
    let mut r = rig(vec![DC; n], loud(), &set(2.0));
    r.strip(1, &[("volume", -100.0), ("comp_on", 1.0), ("comp_threshold", -50.0), ("comp_ratio", 20.0), ("lim_on", 1.0), ("lim_ceiling", -20.0)]);
    assert!((gr(&r) - full).abs() < 0.01, "{}", gr(&r));
}

/// A bus listens to a track like a track does: the curve of the key, from its first sample on, whatever is late on the way, and also to a track
/// that only a solo silences.
#[test]
fn a_bus_listens_too() {
    use pn_model::{Bus, Effect, schemas};
    use std::sync::Arc;
    let n = SR as usize * 2;
    let on = 48000;
    let make = |late: usize, attack: f32, gate: bool| {
        let mut r = rig(vec![DC; n], burst(0.5, on, n, n), &[]);
        let id = r.p.new_id();
        let mut b = Bus { id, ..Default::default() };
        let sc = schemas::track_audio();
        let set: &[(&str, f32)] = if gate { &[("gate_on", 1.0), ("gate_threshold", -30.0), ("gate_range", 60.0), ("gate_attack", 5.0)] } else { &[("comp_on", 1.0), ("comp_threshold", -24.0), ("comp_ratio", 4.0), ("comp_knee", 0.0)] };
        for (k, v) in set {
            b.audio.set_f(sc, k, *v).unwrap();
        }
        b.audio.set_f(sc, "comp_attack", attack).unwrap();
        for _ in 0..late {
            let mut e = Effect::new(r.p.new_id(), "noise_reduction");
            e.params.set_f(schemas::audio_fx("noise_reduction").unwrap(), "reduction", 0.0).unwrap();
            b.afx.push(e);
        }
        let of = r.seq_mut().audio[1].id;
        pn_model::duck::set_named(&mut b.audio, if gate { "gate_key" } else { "comp_key" }, Some(of));
        r.seq_mut().buses.push(Arc::new(b));
        r.track_mut(0).feed.out = id;
        r
    };
    let gr = |r: &Rig| -> Vec<f32> { left(&r.render(0, n - 4800)).iter().map(|x| db(DC) - db(*x)).collect() };
    for late in [0, 1, 2] {
        // (what the strip does: one step of the gain per quantum is never earlier than the key)
        let r = make(late, 20.0, false);
        let g = gr(&r);
        let want = CompParams { threshold: -24.0, ratio: 4.0, knee: 0.0, attack: 20.0, release: 200.0, makeup: 0.0, mix: 1.0 }.reduction(db(0.5));
        assert!((g[n - 5000] - want).abs() < 0.05, "{late}: {} and {want}", g[n - 5000]);
        assert!(g[4800..on].iter().all(|x| x.abs() < 0.01), "{late}: before the key");
        let first = (on..n).find(|i| g[*i] > 0.02).unwrap();
        assert!(first - on < 64, "{late}: it begins {} samples after the key", first - on);
        let at = (on..n).find(|i| g[*i] >= want * (1.0 - (-1f32).exp())).unwrap();
        assert!(((at - on) as f32 / 48.0 - 20.0).abs() < 1.1, "{late}: {} ms", (at - on) as f32 / 48.0);
    }
    let g = gr(&make(1, 20.0, true));
    assert!(g[on - 100] > 55.0 && g[on + 4800] < 0.1, "{} {}", g[on - 100], g[on + 4800]);
    // muted is silent, soloed away is not, and the sizes of blocks make no difference
    let mut r = make(1, 20.0, false);
    let full = gr(&r);
    r.track_mut(0).solo = true;
    assert!((gr(&r)[n - 5000] - full[n - 5000]).abs() < 0.01, "soloed away");
    let a = r.render(0, 90000);
    assert!(a == r.render_blocks(0, 90000, &[64, 1000, 7, 4096]));
    r.track_mut(1).muted = true;
    assert!(gr(&r)[n - 5000].abs() < 0.01, "muted");
    // what a render reads: the key as well
    r.track_mut(1).muted = false;
    let (p, s) = r.snap();
    assert_eq!(pn_audio::offline::reads(&p, &s, SR, (0, n as i64)).len(), 2);
}
