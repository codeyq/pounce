//! aud-fx-chain: an effect that is bypassed is not there. Every effect of every kind, on a clip, a track, a bus and the main output, switched off:
//! bit for bit the mix without it, also beside others that stay on, and with the latency that it would have. Its order and place are what they were
//! when it is switched on again.
mod common;
use common::*;
use pn_audio::Mixer;
use pn_model::*;
use std::sync::Arc;

const N: usize = 48000;
#[derive(Copy, Clone, Debug, PartialEq)]
enum At {
    Clip,
    Track,
    Bus,
    Main,
}
/// Music on a track that goes through a bus, with these effects there.
fn rig(at: At, chain: &[Effect]) -> Rig {
    let mut r = Rig::new(2);
    let (a, b) = (r.media(2, music(3, N * 2)), r.media(2, stereo_noise(5, 0.05, N * 2)));
    let c = r.clip(0, a, 0.0, 2.0, 0.0);
    r.clip(1, b, 0.0, 2.0, 0.0);
    r.seq_mut().buses.push(Arc::new(Bus { id: 60, ..Default::default() }));
    r.track_mut(0).feed.out = 60;
    let chain = chain.to_vec();
    match at {
        At::Clip => r.edit(c, |c| c.afx = chain),
        At::Track => r.track_mut(0).afx = chain,
        At::Bus => r.seq_mut().bus_mut(60).unwrap().afx = chain,
        At::Main => r.seq_mut().master_fx = chain,
    }
    r
}
fn effect(id: u64, kind: &str) -> Effect {
    let mut e = Effect::new(id as pn_base::Id, kind);
    let s = schemas::audio_fx(kind).unwrap();
    // something that is heard, where there is a gain
    for (k, v) in [("output", 4.0), ("gain", 4.0), ("mix", 100.0)] {
        if s.find(k).is_some() {
            let _ = e.params.set_f(s, k, v);
        }
    }
    e
}
#[test]
fn what_is_bypassed_is_a_null() {
    for at in [At::Clip, At::Track, At::Bus, At::Main] {
        let dry = rig(at, &[]).render(0, N);
        let comp = || {
            let mut e = effect(900, "compressor");
            e.params.set_f(schemas::audio_fx("compressor").unwrap(), "threshold", -40.0).unwrap();
            e
        };
        let pressed = rig(at, &[comp()]).render(0, N);
        assert!(max_diff(&dry, &pressed) > 0.01, "{at:?}");
        let mut heard = 0;
        for s in schemas::AUDIO_FX {
            let mut e = effect(500, s.id);
            let on = rig(at, &[e.clone()]).render(0, N);
            heard += (max_diff(&dry, &on) > 1e-4) as usize;
            e.enabled = false;
            let off = rig(at, &[e.clone()]).render(0, N);
            assert!(dry == off, "{at:?} {}: bypassed it differs by {}", s.id, max_diff(&dry, &off));
            // beside one that stays on, on both sides of it
            for chain in [[e.clone(), comp()], [comp(), e.clone()]] {
                let x = rig(at, &chain).render(0, N);
                assert!(x == pressed, "{at:?} {}: beside another effect it differs by {}", s.id, max_diff(&x, &pressed));
            }
        }
        assert!(heard * 2 > schemas::AUDIO_FX.len(), "{at:?}: {heard} of {} effects are heard at all", schemas::AUDIO_FX.len());
    }
}
/// Switched off and on while it plays: before and after it is the null and the effect, to the sample, and in between nothing jumps.
#[test]
fn it_is_switched_without_a_click() {
    for at in [At::Clip, At::Track, At::Bus, At::Main] {
        for kind in ["eq", "compressor", "noise_reduction", "delay"] {
            let mut r = rig(at, &[effect(500, kind)]);
            let wet = r.render(0, N);
            let set = |r: &mut Rig, on: bool| {
                let s = r.seq_mut();
                match at {
                    At::Clip => Arc::make_mut(&mut Arc::make_mut(&mut s.audio[0]).clips[0]).afx[0].enabled = on,
                    At::Track => Arc::make_mut(&mut s.audio[0]).afx[0].enabled = on,
                    At::Bus => s.bus_mut(60).unwrap().afx[0].enabled = on,
                    At::Main => s.master_fx[0].enabled = on,
                }
            };
            let mut off = rig(at, &[effect(500, kind)]);
            set(&mut off, false);
            let dry = off.render(0, N);
            let mut m = Mixer::new(SR);
            let mut out = vec![];
            for k in 0..(N / 512) {
                if k == 30 {
                    set(&mut r, false)
                }
                if k == 60 {
                    set(&mut r, true)
                }
                let (p, s) = r.snap();
                let mut b = vec![0f32; 1024];
                m.render(&p, &s, k as i64 * 512, &mut b, &r.assets, &Rig::opts());
                out.extend(b);
            }
            let part = |x: &[f32], a: usize, b: usize| x[a * 1024..b * 1024].to_vec();
            assert!(max_diff(&part(&out, 2, 30), &part(&wet, 2, 30)) < 1e-6, "{at:?} {kind}: before");
            // (200 ms: what it remembers fades out)
            assert!(max_diff(&part(&out, 52, 60), &part(&dry, 52, 60)) < 2e-3, "{at:?} {kind}: switched off: {}", max_diff(&part(&out, 52, 60), &part(&dry, 52, 60)));
            let jump = |x: &[f32]| x.windows(3).step_by(2).map(|w| (w[2] - w[0]).abs()).fold(0.0, f32::max);
            assert!(jump(&out) < 1.5 * jump(&wet).max(jump(&dry)), "{at:?} {kind}: a click of {}", jump(&out));
        }
    }
}
/// The effects of a chain are heard in their order: what is louder before a limiter is held by it, what is louder behind it is not.
#[test]
fn the_order_is_heard() {
    for at in [At::Clip, At::Track, At::Bus, At::Main] {
        let gain = || {
            let mut e = Effect::new(700, "compressor");
            let s = schemas::audio_fx("compressor").unwrap();
            for (k, v) in [("ratio", 1.0), ("makeup", 18.0)] {
                e.params.set_f(s, k, v).unwrap();
            }
            e
        };
        let limit = || {
            let mut e = Effect::new(701, "limiter");
            e.params.set_f(schemas::audio_fx("limiter").unwrap(), "ceiling", -24.0).unwrap();
            e
        };
        let top = |chain: &[Effect]| rig(at, chain).render(0, N).iter().fold(0f32, |m, v| m.max(v.abs()));
        let (held, free) = (top(&[gain(), limit()]), top(&[limit(), gain()]));
        assert!(held < 0.25 && free > 2.0 * held, "{at:?}: {held} with the limiter behind, {free} with it before");
    }
}
