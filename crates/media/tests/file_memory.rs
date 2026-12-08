//! The memory of a picture file that is made. A process of its own, one test: what is measured is the process.
use pn_media::{ImageFormat, Rows};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::Duration;

fn now() -> u64 {
    pn_base::sys::process_use(std::process::id() as i32).map_or(0, |u| u.memory)
}
/// The most memory that there was while something ran, and what is left of it when it is over, above what there was before, in GB.
fn most(f: impl FnOnce()) -> (f64, f64) {
    let (was, end, top) = (now(), Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
    let (e, t) = (end.clone(), top.clone());
    let w = std::thread::spawn(move || while !e.load(SeqCst) { t.fetch_max(now(), SeqCst); std::thread::sleep(Duration::from_millis(1)) });
    pn_gpu::autorelease(f);
    end.store(true, SeqCst);
    w.join().unwrap();
    let gb = |v: u64| v.saturating_sub(was) as f64 / 1e9;
    (gb(top.load(SeqCst)), gb(now()))
}
/// A file of 16 bits is as large as its pixels: it is there once while it is made, beside them, and alone when it is. (40 megapixels: 240 MB of each.) And what is gone is the system's
/// again: ten of them take no more than one.
#[test]
fn a_tiff_is_there_once() {
    let (w, h) = (8000u32, 5000u32);
    let mut x = 7u64;
    let px: Vec<[f32; 4]> = (0..w).map(|_| std::array::from_fn(|c| {
        x = x.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(1442695040888963407);
        if c == 3 { 1.0 } else { (x >> 40) as f32 / (1u64 << 24) as f32 }
    })).collect();
    let pixels = w as f64 * h as f64 * 6.0 / 1e9;
    let one = || {
        let mut r = Rows::new(w, h, ImageFormat::Tiff16).unwrap().unwrap();
        (0..h as usize).for_each(|y| r.put(y, &px));
        let b = r.encode("srgb", ImageFormat::Tiff16, 1.0, None, None).unwrap();
        assert!(b.len() as f64 > pixels * 1e9, "{} bytes", b.len())
    };
    // (what is there once for all of them)
    one();
    for n in [1, 10] {
        let (gb, left) = most(|| (0..n).for_each(|_| one()));
        println!("{n} of {pixels:.2} GB: {gb:.2} GB, {left:.2} left");
        assert!(gb > pixels && gb < pixels * 2.3, "{n} of them: {gb:.2} GB, the pixels of one are {pixels:.2}");
        assert!(left < pixels * 0.3, "{n} of them: {left:.2} GB are left")
    }
}
