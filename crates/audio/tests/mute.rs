//! Automated mute (aud-automation): what is heard is nothing while the parameter is on, to within the ramp of the button, on tracks, buses and the main, through both kinds
//! of send; it has no clicks and the same place when playing begins in the middle of it.
mod common;
use common::*;
use pn_audio::Mixer;
use pn_base::{Id, Time};
use pn_model::*;
use std::sync::Arc;

const S: i64 = SR as i64;
fn switch(keys: &[(f64, bool)]) -> Vec<Keyframe> {
    keys.iter().map(|(t, on)| Keyframe::new(Time::from_secs(*t), *on as u8 as f32).with(Interp::Hold)).collect()
}
/// A track of a steady tone with the mute off, on at 1 s, off at 2 s, on at 3 s, off at 3.02 s.
fn rig() -> (Rig, Id) {
    let mut r = Rig::new(2);
    let m = r.mono((0..S as usize * 5).map(|i| (i as f32 * 0.05).sin() * 0.3).collect());
    let c = r.clip(0, m, 0.0, 5.0, 0.0);
    (r, c)
}
const ON: [(f64, f64); 2] = [(1.0, 2.0), (3.0, 3.02)];
/// (silent, sounding) samples of a time, 12 ms around the edges left out.
fn inside(t: f64) -> Option<bool> {
    let edges = [1.0, 2.0, 3.0, 3.02];
    if edges.iter().any(|e| (t - e).abs() < 0.012) {
        return None;
    }
    Some(ON.iter().any(|o| t > o.0 && t < o.1))
}
fn check(x: &[f32], from: f64, what: &str) {
    let mut seen = [0usize; 2];
    for (i, w) in x.chunks(2 * 240).enumerate() {
        let t = from + (i as f64 * 240.0 + 120.0) / S as f64;
        let Some(muted) = inside(t) else { continue };
        let e = rms(w);
        if muted {
            assert_eq!(e, 0.0, "{what}: at {t:.3} s there is {e}");
        } else {
            assert!(e > 0.1, "{what}: at {t:.3} s there is {e}");
        }
        seen[muted as usize] += 1
    }
    // (the 3.0..3.02 burst is shorter than what is left out around its edges)
    assert!(seen[0] > 200 && seen[1] > 100, "{what}: {seen:?}");
}
fn click(x: &[f32]) -> f32 {
    let l: Vec<f32> = x.iter().step_by(2).copied().collect();
    roughness(&l)
}
#[test]
fn a_track_is_silent_while_its_mute_is_on() {
    let (mut r, _) = rig();
    let plain = r.render(0, S as usize * 5);
    r.track_mut(0).audio.set_keys(schemas::track_audio(), "mute", switch(&[(0.0, false), (1.0, true), (2.0, false), (3.0, true), (3.02, false)])).unwrap();
    let x = r.render(0, S as usize * 5);
    check(&x, 0.0, "track");
    // where it is not muted it is what it is
    assert!(null_db(&plain[2 * 9600..2 * 40000], &x[2 * 9600..2 * 40000]) < -100.0);
    // no clicks: no larger corners than the tone has
    assert!(click(&x[2 * 40000..2 * 60000]) < 4.0 * click(&plain), "{} and {}", click(&x[2 * 40000..2 * 60000]), click(&plain));
    // blocks of any size, and what is asked for again, are the same
    assert_eq!(r.render_blocks(0, S as usize * 5, &[512, 77, 1024]), x);
}
#[test]
fn playing_begins_in_the_middle_of_a_mute() {
    let (mut r, _) = rig();
    r.track_mut(0).audio.set_keys(schemas::track_audio(), "mute", switch(&[(0.0, false), (1.0, true), (2.0, false)])).unwrap();
    for at in [S + 1234, S + 4801, S * 3 / 2] {
        let x = r.render(at, 4800);
        assert!(x.iter().all(|v| *v == 0.0), "from {at} it is silent from the first sample");
    }
    let x = r.render(2 * S - 2400, 9600);
    assert!(rms(&x[..2 * 2000]) == 0.0 && rms(&x[2 * 4800..]) > 0.1);
}
#[test]
fn buses_and_the_main_are_muted_too() {
    for which in ["bus", "main", "group is the strip of its members"] {
        let (mut r, _) = rig();
        let sid = r.seq;
        let mut bus = 0;
        if which != "main" {
            let id = r.p.new_id();
            r.p.seq_mut(sid).unwrap().buses.push(Arc::new(Bus { id, name: "B".into(), ..Default::default() }));
            r.track_mut(0).feed.out = id;
            bus = id;
        }
        let keys = switch(&[(0.0, false), (1.0, true), (2.0, false), (3.0, true), (3.02, false)]);
        if which == "main" {
            r.p.seq_mut(sid).unwrap().master.set_keys(schemas::track_audio(), "mute", keys).unwrap();
        } else {
            let s = r.p.seq_mut(sid).unwrap();
            let b = Arc::make_mut(s.buses.iter_mut().find(|b| b.id == bus).unwrap());
            b.audio.set_keys(schemas::track_audio(), "mute", keys).unwrap();
        }
        check(&r.render(0, S as usize * 5), 0.0, which);
    }
}
/// A send in front of the fader is a way around it: the mute closes it as well, and opens it with the strip.
#[test]
fn sends_of_both_kinds_are_muted_with_the_strip() {
    for pre in [0.0f32, 1.0] {
        let (mut r, _) = rig();
        let sid = r.seq;
        let id = r.p.new_id();
        let send = r.p.new_id();
        r.p.seq_mut(sid).unwrap().buses.push(Arc::new(Bus { id, name: "B".into(), ..Default::default() }));
        let mut to = SendTo { id: send, bus: id, ..Default::default() };
        to.params.set_f(schemas::send(), "pre", pre).unwrap();
        r.track_mut(0).feed.sends.push(to);
        r.track_mut(0).feed.sends_only = true;
        r.track_mut(0).audio.set_keys(schemas::track_audio(), "mute", switch(&[(0.0, false), (1.0, true), (2.0, false), (3.0, true), (3.02, false)])).unwrap();
        check(&r.render(0, S as usize * 5), 0.0, if pre > 0.5 { "pre" } else { "post" });
    }
}
/// The button and the automation are one switch beside another: either silences; the mixer follows edits of both while it plays.
#[test]
fn the_button_and_the_automation_are_beside_each_other() {
    let (mut r, _) = rig();
    r.track_mut(0).audio.set_keys(schemas::track_audio(), "mute", switch(&[(0.0, false), (2.0, true), (3.0, false)])).unwrap();
    let (p, s) = r.snap();
    let o = Rig::opts();
    let (mut m, mut out) = (Mixer::new(SR), vec![0.0f32; S as usize * 2]);
    m.render(&p, &s, 0, &mut out, &r.assets, &o);
    assert!(rms(&out[2 * 9600..]) > 0.1);
    r.track_mut(0).muted = true;
    let (p, s) = r.snap();
    m.set_project(&p, &s, &o);
    m.render(&p, &s, S, &mut out, &r.assets, &o);
    assert!(rms(&out[2 * 9600..]) == 0.0, "the button");
    r.track_mut(0).muted = false;
    let (p, s) = r.snap();
    m.set_project(&p, &s, &o);
    m.render(&p, &s, S * 5 / 2, &mut out, &r.assets, &o);
    assert!(rms(&out[..2 * 9600]) == 0.0, "the automation, from 2 to 3 s");
}
