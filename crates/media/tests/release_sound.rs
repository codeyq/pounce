//! Letting go of sound that is being prepared, so that its card can be ejected: what only waits for its turn is let go of at once, and what has its
//! turn stops. Nothing depends on how busy the Mac is: the turns are held (`inject`).
#![cfg(debug_assertions)]
use pn_base::*;
use pn_media::inject::{Turn, hold_sound, standing};
use pn_media::{AudioAsset, Fault, MediaError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

/// The turns are those of the process: one test at a time.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn card(name: &str) -> (Dir, PathBuf) {
    let d = std::env::temp_dir().join(format!("pn-release-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    let f = d.join("a.wav");
    let data = vec![0u8; 96000 * 5];
    let mut w = b"RIFF".to_vec();
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1, 0, 1, 0]);
    w.extend(48000u32.to_le_bytes());
    w.extend(96000u32.to_le_bytes());
    w.extend([2, 0, 16, 0]);
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    std::fs::write(&f, w).unwrap();
    (Dir(d), f)
}
fn handles(f: &Path) -> usize {
    let o = std::process::Command::new("/usr/sbin/lsof").args(["-a", "-p", &std::process::id().to_string(), "--"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).lines().skip(1).count()
}
/// The limit only ends a test that hangs.
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(120), "{what} did not happen");
        std::thread::sleep(Duration::from_millis(2));
    }
}
/// Asked again until it is there: what was let go of is tried again some seconds later.
fn whole(a: &Arc<dyn AudioAsset>) {
    until("the sound is whole", || a.wait_ready(a.frames()).is_ok());
}
#[test]
fn what_waits_for_its_turn_is_let_go_of_at_once() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let _home = Home::new();
    let (d, f) = card("queue");
    let held = hold_sound(Turn::Queue);
    let a = pn_media::open_audio(&f, 0, 48000).unwrap();
    assert_eq!(handles(&f), 1, "it waits with its file open");
    let left = pn_media::release(&d.0);
    assert!(left.is_empty(), "nobody reads {left:?}: it only waits for its turn");
    assert_eq!(handles(&f), 0, "the file is closed");
    // whoever waits for it is told, and does not wait for a turn that does not come
    assert_eq!(MediaError::of(&a.wait_ready(a.frames()).unwrap_err()), Some(Fault::Cancelled));
    // with its turn it goes on
    drop(held);
    whole(&a);
    assert_eq!(a.ready(), a.frames());
}
/// The request to stop is not forgotten by a sound that is about to begin.
#[test]
fn what_has_just_got_its_turn_stops() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let _home = Home::new();
    let (d, f) = card("start");
    let held = hold_sound(Turn::Start);
    let a = pn_media::open_audio(&f, 0, 48000).unwrap();
    until("its turn", || standing() == 1);
    // somebody waits for it
    let waits = AtomicBool::new(false);
    std::thread::scope(|s| {
        let h = s.spawn(|| {
            a.wait_until(a.frames(), &|| {
                waits.store(true, SeqCst);
                false
            })
        });
        until("somebody waits", || waits.load(SeqCst));
        assert_eq!(pn_media::release(&d.0), [f.clone()], "it has begun, and is told to stop");
        drop(held);
        let e = h.join().unwrap().expect_err("it stops instead of reading the whole file");
        assert_eq!(MediaError::of(&e), Some(Fault::Cancelled), "{e:#}");
    });
    until("it is let go of", || pn_media::release(&d.0).is_empty());
    assert_eq!(handles(&f), 0);
    whole(&a);
}
