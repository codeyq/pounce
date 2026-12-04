//! A file that is replaced while it is measured: nothing is kept under the name of the recording that was there.
#![allow(dead_code)]
mod common;
use common::Reel;
use pn_base::*;
use pn_media::{FrameRef, Priority, VideoSource};
use pn_model::{Outline, Stabilize, VideoStream};
use pn_vision::frames::{Ctl, View};
use pn_vision::{mask, stabilize};
use std::path::PathBuf;
use std::sync::Arc;

/// Pictures of a file that is another one by the time they were all looked at.
struct Gone(Arc<dyn VideoSource>, bool);
impl VideoSource for Gone {
    fn info(&self) -> &VideoStream {
        self.0.info()
    }
    fn frame_count(&self) -> i64 {
        self.0.frame_count()
    }
    fn frame_at(&self, t: Time) -> i64 {
        self.0.frame_at(t)
    }
    fn frame_pts(&self, i: i64) -> Time {
        self.0.frame_pts(i)
    }
    fn try_get(&self, i: i64) -> Option<FrameRef> {
        self.0.try_get(i)
    }
    fn get(&self, i: i64) -> Result<FrameRef> {
        self.0.get(i)
    }
    fn request(&self, i: i64, prio: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>) {
        self.0.request(i, prio, done)
    }
    fn hint(&self, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.0.hint(stream, next, dir, ahead, step)
    }
    fn is_hardware(&self) -> bool {
        self.0.is_hardware()
    }
    fn unchanged(&self) -> Result<()> {
        if self.1 { Err(anyhow!("it was exchanged")) } else { Ok(()) }
    }
}
fn reel(gone: bool) -> Arc<dyn VideoSource> {
    let src = Reel::luma8(320, 180, 30, |i, x, y| (((x as i64 + i * 3) * 7 % 97 + (y as i64 * 13) % 61) as u8).wrapping_add(40)).shared();
    Arc::new(Gone(src, gone))
}
fn home() {
    set_cache_dir(Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vision/replaced")));
}
#[test]
fn a_stabilisation_is_not_kept() {
    home();
    let s = Stabilize { first: 0, last: 29, ..Default::default() };
    for (media, gone) in [(0x51u64, false), (0x52, true)] {
        let f = stabilize::file(media, 0, &s);
        let _ = std::fs::remove_file(&f);
        let r = stabilize::make(&reel(gone), std::path::Path::new(""), media, 0, &s, &Ctl::NONE);
        assert_eq!((r.is_err(), f.is_file()), (gone, !gone));
        assert_eq!(stabilize::find(media, 0, &s).is_err(), gone, "nor in memory");
    }
}
#[test]
fn a_mask_is_not_kept() {
    home();
    let o = Outline { first: 0, last: 11, size: 256, ..Default::default() };
    for (media, gone) in [(0x53u64, false), (0x54, true)] {
        let f = mask::file(media, 0, &o);
        let _ = std::fs::remove_file(&f);
        // (nobody is in these pictures: the piece says so, and is kept)
        let r = mask::make_piece(&reel(gone), media, 0, View::Display(pn_color::space("rec709")), &o, &Ctl::NONE);
        assert_eq!((r.is_err(), f.is_file()), (gone, !gone), "{:?}", r.err());
    }
}
