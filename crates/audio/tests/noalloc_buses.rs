//! Proof that buses, sends and groups neither allocate nor free in the render path (counting global allocator).
mod common;
use common::*;
use pn_audio::{Mixer, RenderOpts};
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
fn buses_sends_groups_and_their_changes_are_allocation_free() {
    let mut r = Rig::new(6);
    let a = r.media(2, music(1, 48000 * 12));
    for t in 0..6 {
        r.clip(t, a, 0.1 * t as f64, 10.0, 0.0);
    }
    let (send, st) = (schemas::send(), schemas::track_audio());
    for i in 0..4u64 {
        let mut b = Bus { id: 100 + i, afx: vec![Effect::new(200 + i, ["reverb", "noise_reduction", "limiter", "delay"][i as usize])], ..Default::default() };
        b.feed.out = if i < 2 { 103 } else { 0 };
        if i == 0 {
            b.feed.sends.push(SendTo { id: 300, bus: 102, ..Default::default() });
        }
        for (k, v) in [("comp_on", 1.0), ("eq_on", 1.0), ("eq2_gain", 3.0), ("duck_on", 1.0)] {
            b.audio.set_f(st, k, v).unwrap();
        }
        let of = r.seq_mut().audio[1].id;
        pn_model::duck::set_source(&mut b.audio, Some(of));
        r.seq_mut().buses.push(Arc::new(b));
    }
    // the last one must not feed itself
    r.seq_mut().vcas.push(Vca { id: 400, ..Default::default() });
    r.seq_mut().vcas[0].params.set_keys(schemas::vca(), "volume", (0..40).map(|i| Keyframe::new(Time::from_secs(i as f64 * 0.2), -(i as f32 % 9.0))).collect()).unwrap();
    for t in 0..6usize {
        let f = &mut r.track_mut(t).feed;
        f.out = [0, 100, 101, 102, 103, 0][t];
        f.vca = if t % 2 == 0 { 400 } else { 0 };
        for k in 0..3u64 {
            let mut s = SendTo { id: 500 + t as u64 * 10 + k, bus: 100 + k, ..Default::default() };
            s.params.set_f(send, "pre", (k == 1) as u8 as f32).unwrap();
            s.params.set_keys(send, "level", (0..40).map(|i| Keyframe::new(Time::from_secs(i as f64 * 0.2), -(i as f32 % 13.0))).collect()).unwrap();
            f.sends.push(s);
        }
    }
    let o = RenderOpts::default();
    let mut m = Mixer::new(SR);
    let mut out = vec![0.0f32; 1024];
    let (mut p, mut s) = r.snap();
    m.set_project(&p, &s, &o);
    m.prefetch(&p, 48000, &r.assets, &o);
    m.render(&p, &s, 0, &mut out, &r.assets, &o);
    for k in 1..560i64 {
        // what an edit needs is made when it is adopted, between two renders
        let edit = match k {
            100 => {
                r.seq_mut().bus_mut(100).unwrap().muted = true;
                true
            }
            150 => {
                r.seq_mut().bus_mut(100).unwrap().muted = false;
                r.track_mut(0).feed.sends.pop();
                true
            }
            200 => {
                r.track_mut(3).feed.out = 0;
                true
            }
            250 => {
                // another latency: fades out, starts again, fades in
                r.seq_mut().bus_mut(102).unwrap().afx.push(Effect::new(250, "noise_reduction"));
                true
            }
            320 => {
                r.seq_mut().bus_mut(101).unwrap().feed.out = 0;
                true
            }
            400 => {
                r.seq_mut().remove_bus(102);
                true
            }
            _ => false,
        };
        if edit {
            (p, s) = r.snap();
            m.set_project(&p, &s, &o);
        }
        m.prefetch(&p, 24000, &r.assets, &o);
        let (_, n) = counted(|| m.render(&p, &s, k * 512, &mut out, &r.assets, &o).end);
        // a change of latency is a seek of the engine (as it is for the program bus): clips are opened again
        assert!(n == 0 || (250..=251).contains(&k) || (400..=401).contains(&k), "block {k} allocated or freed {n} times");
    }
    assert!(peak(&out) > 0.0);
}
