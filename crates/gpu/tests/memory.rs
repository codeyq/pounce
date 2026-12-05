//! GPU memory is bounded, given back, and running out of it is an error instead of a crash  A-4, A-23, A-24, question 4).
use pn_gpu::*;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard};

/// The pools are shared by the whole process, and what is allocated is told of the whole process.
fn alone() -> MutexGuard<'static, ()> {
    static M: Mutex<()> = Mutex::new(());
    M.lock().unwrap_or_else(|e| e.into_inner())
}
/// What is allocated when nothing is on its way back any more: what others have let go of is given back on a thread of its own.
fn at_rest() -> u64 {
    while gpu().trim(0.0) {
        std::thread::sleep(std::time::Duration::from_millis(200))
    }
    let (t0, mut last, mut since) = (std::time::Instant::now(), gpu().allocated(), std::time::Instant::now());
    while since.elapsed().as_secs_f32() < 1.0 && t0.elapsed().as_secs_f32() < 60.0 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let now = gpu().allocated();
        if now != last {
            (last, since) = (now, std::time::Instant::now())
        }
    }
    last
}
/// Waits until no more than this is allocated; what is.
fn down_to(most: u64) -> u64 {
    let t0 = std::time::Instant::now();
    while gpu().allocated() > most && t0.elapsed().as_secs_f32() < 60.0 {
        std::thread::sleep(std::time::Duration::from_millis(20))
    }
    gpu().allocated()
}
/// Sizes of a live resize.
fn resize(n: u32) {
    for i in 0..n {
        drop(gpu().background.texture(1000 + i, 800, fmt::RGBA16F))
    }
}
#[test]
fn idle_resources_are_freed_without_being_asked() {
    let _a = alone();
    let q = &gpu().background;
    let start = at_rest();
    resize(40);
    assert!(q.pool_bytes() > 200 << 20, "{}", q.pool_bytes());
    // used again in time: kept
    let before = q.pool_bytes();
    let t = q.texture(1000, 800, fmt::RGBA16F);
    assert!(q.pool_bytes() < before);
    drop(t);
    let t0 = std::time::Instant::now();
    while q.pool_bytes() > 0 && t0.elapsed().as_secs_f32() < IDLE + 60.0 {
        std::thread::sleep(std::time::Duration::from_millis(100))
    }
    assert_eq!(q.pool_bytes(), 0);
    assert!(t0.elapsed().as_secs_f32() > IDLE - 0.5, "freed while it was still in use: {:?}", t0.elapsed());
    // (they are out of the pool before they are given back)
    let left = down_to(start + (32 << 20));
    assert!(left <= start + (32 << 20), "{} MB left", (left - start) >> 20);
}
#[test]
fn the_pool_has_a_cap_and_keeps_what_was_used_last() {
    let _a = alone();
    let q = &gpu().background;
    gpu().trim(0.0);
    q.set_pool_cap(64 << 20);
    resize(60);
    assert!(q.pool_bytes() <= 64 << 20 && q.pool_bytes() > 32 << 20, "{}", q.pool_bytes());
    // the last size is still there: taking it out leaves less behind
    let (n, t) = (q.pool_bytes(), q.texture(1059, 800, fmt::RGBA16F));
    assert!(q.pool_bytes() < n);
    drop(t);
    q.set_pool_cap(0);
    assert_eq!(q.pool_bytes(), 0);
    q.set_pool_cap(gpu().recommended_memory() / 8);
}
/// A picture that goes through twenty steps, each into a new texture: a thrifty command holds only so much of them, and makes the same picture.
#[test]
fn a_thrifty_command_holds_what_it_needs() {
    let _a = alone();
    let q = &gpu().background;
    const SIDE: u32 = 2048;
    let each = SIDE as u64 * SIDE as u64 * 8;
    let px: Vec<[half::f16; 4]> = (0..SIDE * SIDE).map(|i| [i % 251, i % 13, i % 7, 1].map(|v| half::f16::from_f32(v as f32))).collect();
    let go = |most: u64| {
        let start = at_rest();
        let mut cmd = q.cmd("steps");
        cmd.thrifty(most);
        let mut now = q.texture_from(SIDE, SIDE, fmt::RGBA16F, bytemuck::cast_slice(&px));
        let mut peak = 0;
        for _ in 0..20 {
            cmd.room();
            let next = q.texture(SIDE, SIDE, fmt::RGBA16F);
            cmd.copy(&now, &next);
            now = next;
            peak = peak.max(gpu().allocated().saturating_sub(start))
        }
        let b = q.buffer(SIDE as usize * SIDE as usize * 8);
        cmd.copy_to_buffer(&now, &b);
        cmd.commit().wait().unwrap();
        assert!(b.read::<[half::f16; 4]>(0, px.len()) == px, "the picture is another one");
        peak / each
    };
    let (all, few) = (go(0), go(3 * each));
    println!("{all} textures are held, and {few}");
    assert!(all >= 20 && few <= 8, "{all} {few}");
}
#[test]
fn running_out_of_memory_fails_the_commands_not_the_process() {
    let _a = alone();
    let q = &gpu().background;
    let lib = gpu().compile("fill", "#include <metal_stdlib>\nusing namespace metal; kernel void k(texture2d<float, access::write> t [[texture(0)]], device uint* o [[buffer(0)]], constant uint& v [[buffer(1)]], uint2 p [[thread_position_in_grid]]) { t.write(float4(1), p); o[0] = v; }").unwrap();
    let k = gpu().compute_pipeline(&lib, "k", &[]).unwrap();
    let run = |t: &Tex, b: &Buf| {
        let called = Arc::new(AtomicU32::new(0));
        let mut cmd = q.cmd("t");
        let c = called.clone();
        cmd.on_done(move |t| c.store(if t.ok { 1 } else { 2 }, Release));
        cmd.render("clear", &[Target::clear(t, [0.0; 4])], |_| ());
        cmd.compute("fill", |e| {
            e.pipeline(&k);
            e.tex(0, t);
            e.buf(0, b);
            e.data(1, &[7u32]);
            e.dispatch(t.width() as usize, t.height() as usize);
        });
        cmd.copy_to_buffer(t, &q.buffer(t.width() as usize * t.height() as usize * 8));
        let f = cmd.commit();
        let r = f.wait();
        assert!(f.is_done());
        while called.load(Acquire) == 0 {
            std::thread::yield_now()
        }
        (r, called.load(Acquire))
    };
    // a picture no GPU can hold
    let big = q.texture(MAX_SIDE + 1, 2, fmt::RGBA16F);
    assert_eq!((big.width(), big.height()), (MAX_SIDE + 1, 2));
    let (r, done) = run(&big, &q.buffer(64));
    let e = format!("{:#}", r.unwrap_err());
    assert!(e.contains("16385x2") && e.contains("16384") && done == 2, "{e}");
    // a buffer no GPU can hold
    let huge = q.buffer(1 << 45);
    huge.write(0, &[1u32]);
    assert!(huge.failure().is_some() && huge.read::<u32>(0, 1) == [0]);
    assert!(run(&q.texture(8, 8, fmt::RGBA16F), &huge).0.is_err());
    // no memory left
    gpu().trim(0.0);
    q.refuse_allocations(true);
    let (t, b) = (q.texture(64, 64, fmt::RGBA16F), q.buffer(1 << 20));
    let s = q.texture_from(2, 2, fmt::RGBA8, &[9; 16]);
    let l = q.texture3d([2; 3], &[[1.0; 4]; 8]);
    q.refuse_allocations(false);
    assert!(t.failure().unwrap().contains("64x64") && b.failure().is_some() && l.failure().is_some() && s.read() == [0; 16]);
    let (r, done) = run(&t, &b);
    assert!(format!("{:#}", r.unwrap_err()).contains("out of GPU memory") && done == 2);
    // and afterwards everything works; failed resources do not come back from the pool
    drop((t, b));
    let (t, b) = (q.texture(64, 64, fmt::RGBA16F), q.buffer(1 << 20));
    let (r, done) = run(&t, &b);
    assert!(r.unwrap().ok && done == 1 && b.read::<u32>(0, 1) == [7]);
}
#[test]
fn panics_inside_encoders_and_callbacks_are_survived() {
    let _a = alone();
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| ()));
    let q = &gpu().background;
    let t = q.texture(8, 8, fmt::RGBA16F);
    let panics = |f: &dyn Fn(&mut Cmd)| {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut cmd = q.cmd("x");
            f(&mut cmd);
        }));
        assert!(r.is_err());
    };
    panics(&|c| c.compute("c", |_| panic!("an unwrap in an effect")));
    panics(&|c| c.render("r", &[Target::clear(&t, [0.0; 4])], |_| panic!("an unwrap in a layer")));
    panics(&|c| c.compute("c", |e| e.dispatch(1, 1)));
    panics(&|c| c.render("r", &[Target::clear(&t, [0.0; 4])], |e| e.triangle()));
    let hit = Arc::new(AtomicU32::new(0));
    let mut cmd = q.cmd("done");
    let h = hit.clone();
    cmd.on_done(|_| panic!("an unwrap in a callback"));
    cmd.on_done(move |_| h.store(1, Release));
    cmd.commit().wait().unwrap();
    while hit.load(Acquire) == 0 {
        std::thread::yield_now()
    }
    std::panic::set_hook(quiet);
    // the queue still works
    let mut cmd = q.cmd("ok");
    cmd.render("r", &[Target::clear(&t, [1.0; 4])], |_| ());
    assert!(cmd.commit().wait().unwrap().ok);
}
#[test]
fn every_callback_is_called_exactly_once() {
    let _a = alone();
    let q = &gpu().background;
    let waiting = |f: &dyn Fn(Cmd)| {
        let (calls, ok) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(9)));
        let mut cmd = q.cmd("x");
        let (c, o) = (calls.clone(), ok.clone());
        cmd.on_done(move |t| {
            o.store(t.ok as u32, Release);
            c.fetch_add(1, AcqRel);
        });
        f(cmd);
        let t0 = std::time::Instant::now();
        while calls.load(Acquire) == 0 {
            assert!(t0.elapsed().as_secs() < 20, "nobody was told");
            std::thread::yield_now()
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(calls.load(Acquire), 1);
        ok.load(Acquire) == 1
    };
    assert!(waiting(&|c| drop(c.commit())));
    assert!(!waiting(&drop), "dropped before commit");
    assert!(!waiting(&|c| {
        let r: std::result::Result<(), ()> = (|c: Cmd| {
            let _c = c;
            Err(())
        })(c);
        assert!(r.is_err())
    }));
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| ()));
    assert!(!waiting(&|c| {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let mut c = c;
            c.compute("y", |_| panic!("while recording"))
        }));
        assert!(r.is_err())
    }));
    std::panic::set_hook(hook);
    // failed before commit
    let big = q.texture(MAX_SIDE + 1, 1, fmt::R8);
    assert!(!waiting(&|mut c| {
        c.render("r", &[Target::clear(&big, [0.0; 4])], |_| ());
        assert!(c.commit().wait().is_err())
    }));
    // callbacks may take locks that whoever drops the commands holds
    let lock = Arc::new(Mutex::new(0));
    let held = lock.lock().unwrap();
    let mut cmd = q.cmd("x");
    let l = lock.clone();
    cmd.on_done(move |_| *l.lock().unwrap() += 1);
    drop(cmd);
    drop(held);
    while *lock.lock().unwrap() == 0 {
        std::thread::yield_now()
    }
}
#[test]
fn uploads_stay_inside_the_texture() {
    let _a = alone();
    let t = gpu().background.texture_from(8, 8, fmt::RGBA8, &[7; 256]);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| ()));
    for (x, y, w, h) in [(u32::MAX - 3, 0, 4, 1), (0, u32::MAX - 3, 1, 4), (5, 0, 4, 1), (0, 8, 1, 1), (u32::MAX, u32::MAX, 1, 1)] {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.upload(x, y, w, h, &[1; 64])));
        assert!(r.is_err(), "{x} {y} {w} {h}");
    }
    std::panic::set_hook(hook);
    t.upload(4, 4, 4, 4, &[9; 64]);
    let v = t.read();
    assert!(v[..4 * 32].iter().all(|b| *b == 7) && v[7 * 32 + 16..].iter().all(|b| *b == 9));
}
#[test]
fn finished_pictures_are_read_only() {
    let _a = alone();
    let mut p = PixelBuffer::new(16, 16, fourcc(b"BGRA")).unwrap();
    p.map_write(0, |d, _| d.fill(3)).unwrap();
    assert!(p.map_write(5, |_, _| ()).is_err());
    // a panic while the picture is mapped leaves it usable
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| ()));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.map_write(0, |_, _| panic!()))).is_err());
    std::panic::set_hook(hook);
    let target = p.texture(0, fmt::BGRA8).unwrap();
    let q = &gpu().background;
    let mut cmd = q.cmd("w");
    cmd.render("w", &[Target::clear(&target, [1.0; 4])], |_| ());
    cmd.commit().wait().unwrap();
    let p = p.freeze();
    assert_eq!(p.map_read(0, |d, _| d[0]).unwrap(), 255);
    let mut cmd = q.cmd("w");
    cmd.render("w", &[Target::clear(&p.texture(0, fmt::BGRA8).unwrap(), [0.0; 4])], |_| ());
    assert!(format!("{:#}", cmd.commit().wait().unwrap_err()).contains("finished picture"));
    assert_eq!(p.map_read(0, |d, _| d[0]).unwrap(), 255);
}
#[test]
fn buffers_are_copied_whole_from_every_thread() {
    let _a = alone();
    let b = gpu().background.buffer(1 << 20);
    b.fill_zero();
    let stop = AtomicU64::new(0);
    std::thread::scope(|s| {
        for k in 1..3u8 {
            let (b, stop) = (b.clone(), &stop);
            s.spawn(move || {
                while stop.load(Relaxed) < 60 {
                    b.write(0, &vec![k; 1 << 20])
                }
            });
        }
        for _ in 0..60 {
            let v = b.read::<u8>(0, 1 << 20);
            assert!(v.iter().all(|x| *x == v[0]), "torn read");
            stop.fetch_add(1, Relaxed);
        }
    });
}
#[test]
fn surfaces_of_released_pictures_are_not_held() {
    let _a = alone();
    // the pictures of a decoder burst
    let burst = || {
        let v: Vec<Tex> =
            (0..24).map(|_| PixelBuffer::new(1920, 1080, fourcc(b"x420")).unwrap().freeze().texture(0, fmt::R16).unwrap()).collect();
        let n = gpu().allocated();
        drop(v);
        n
    };
    let start = at_rest();
    let full = autorelease(burst);
    assert!(full > start + (80 << 20), "{} MB", full.saturating_sub(start) >> 20);
    let t0 = std::time::Instant::now();
    let left = down_to(start + (8 << 20)).saturating_sub(start);
    assert!(left <= 8 << 20, "{} MB of decoder surfaces are still held after {:?}", left >> 20, t0.elapsed());
}
/// "The GPU has finished" is checked, not hoped for: freezing waits for the commands that write a picture, and later ones are refused.
#[test]
fn pictures_are_finished_when_they_are_frozen() {
    let _a = alone();
    let q = &gpu().background;
    for round in 0..6 {
        let p = PixelBuffer::new(2048, 2048, fourcc(b"BGRA")).unwrap();
        let t = p.texture(0, fmt::BGRA8).unwrap();
        // long work, and nobody waits for it
        let mut cmd = q.cmd("slow");
        for k in 0..60 {
            cmd.render("fill", &[Target::clear(&t, [k as f64 / 60.0; 4])], |_| ());
        }
        cmd.render("last", &[Target::clear(&t, [1.0; 4])], |_| ());
        let fence = cmd.commit();
        let p = p.freeze();
        assert!(fence.is_done(), "round {round}: frozen while the GPU writes");
        assert_eq!(p.map_read(0, |d, _| (d[0], d[d.len() - 1])).unwrap(), (255, 255));
        // a handle from before
        let mut cmd = q.cmd("late");
        cmd.render("late", &[Target::clear(&t, [0.0; 4])], |_| ());
        assert!(format!("{:#}", cmd.commit().wait().unwrap_err()).contains("finished"));
        assert_eq!(p.map_read(0, |d, _| d[0]).unwrap(), 255);
    }
    // commands that were given up do not count
    let p = PixelBuffer::new(64, 64, fourcc(b"BGRA")).unwrap();
    let t = p.texture(0, fmt::BGRA8).unwrap();
    let mut cmd = q.cmd("dropped");
    cmd.render("x", &[Target::clear(&t, [0.0; 4])], |_| ());
    drop(cmd);
    p.freeze();
    // nor does finishing from a completion callback wait for itself
    let p = PixelBuffer::new(64, 64, fourcc(b"BGRA")).unwrap();
    let t = p.texture(0, fmt::BGRA8).unwrap();
    let mut cmd = q.cmd("callback");
    cmd.render("x", &[Target::clear(&t, [1.0; 4])], |_| ());
    let (tx, rx) = std::sync::mpsc::channel();
    cmd.on_done(move |_| tx.send(p.freeze()).unwrap());
    cmd.commit();
    let p = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("a callback that finishes its picture");
    assert_eq!(p.map_read(0, |d, _| d[0]).unwrap(), 255);
}
/// Kernels, copies and mipmaps may not write a finished picture either; reading it is what it is for.
#[test]
fn finished_pictures_are_not_written_by_any_command() {
    let _a = alone();
    const SRC: &str = "#include <metal_stdlib>
using namespace metal;
kernel void put(texture2d<float, access::read> a [[texture(0)]], texture2d<float, access::write> b [[texture(1)]], uint2 p [[thread_position_in_grid]]) {
    b.write(float4(0.0) + a.read(uint2(0)) * 0.0, p);
}
kernel void any(array<texture2d<float, access::write>, 4> b [[texture(2)]], uint2 p [[thread_position_in_grid]]) {
    b[p.x & 3].write(float4(0.0), p);
}";
    let g = gpu();
    let lib = g.compile("finished", SRC).unwrap();
    let (put, any) = (g.compute_pipeline(&lib, "put", &[]).unwrap(), g.compute_pipeline(&lib, "any", &[]).unwrap());
    let picture = || {
        let mut p = PixelBuffer::new(16, 16, fourcc(b"BGRA")).unwrap();
        p.map_write(0, |d, _| d.fill(255)).unwrap();
        p.freeze()
    };
    let p = picture();
    let t = p.texture(0, fmt::BGRA8).unwrap();
    let free = g.background.texture(16, 16, fmt::BGRA8);
    let run = |f: &dyn Fn(&mut Cmd)| {
        let mut c = g.background.cmd("finished");
        f(&mut c);
        c.commit().wait()
    };
    // read from it: fine
    run(&|c| {
        c.compute("read", |e| {
            e.pipeline(&put);
            e.tex(0, &t);
            e.tex(1, &free);
            e.dispatch(16, 16)
        })
    })
    .unwrap();
    // written, whatever the order of pipeline and texture, and as a member of an array
    for first in [true, false] {
        let e = run(&|c| {
            c.compute("write", |e| {
                if first {
                    e.pipeline(&put)
                }
                e.tex(0, &free);
                e.tex(1, &t);
                if !first {
                    e.pipeline(&put)
                }
                e.dispatch(16, 16)
            })
        });
        assert!(format!("{:#}", e.unwrap_err()).contains("finished"), "pipeline first: {first}");
    }
    let e = run(&|c| {
        c.compute("array", |e| {
            e.pipeline(&any);
            for i in 2..6 {
                e.tex(i, if i == 4 { &t } else { &free })
            }
            e.dispatch_groups(1, 1, 16, 16)
        })
    });
    assert!(format!("{:#}", e.unwrap_err()).contains("finished"));
    let e = run(&|c| c.copy(&free, &t));
    assert!(format!("{:#}", e.unwrap_err()).contains("finished"));
    // replaced by another texture before the dispatch: fine
    run(&|c| {
        c.compute("replaced", |e| {
            e.pipeline(&put);
            e.tex(0, &free);
            e.tex(1, &t);
            e.tex(1, &free);
            e.dispatch(16, 16)
        })
    })
    .unwrap();
    assert_eq!(p.map_read(0, |d, _| (d[0], d[15 * 4])).unwrap(), (255, 255));
}
