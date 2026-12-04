//! dav1d as the rest of the program sees it: a decoder that samples go into and pictures come out of.
use pn_dav1d::*;
use std::ffi::c_void;
use std::sync::Arc;

/// A decoder. One thread at a time uses it.
pub struct Decoder {
    d: *mut c_void,
    threads: u32,
}
// SAFETY: dav1d is used by any thread, by one at a time, which `&mut self` makes sure of.
unsafe impl Send for Decoder {}
struct Owned(*mut c_void);
// SAFETY: a picture is finished when it is given out, and nobody writes to it any more; dav1d counts the references to its memory atomically, and takes it back
// from whichever thread lets go of it last.
unsafe impl Send for Owned {}
// SAFETY: as above; a shared reference only reads.
unsafe impl Sync for Owned {}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: of `pn_dav1d_get`, let go of once.
        unsafe { pn_dav1d_unref(self.0) }
    }
}
/// A decoded picture, whose samples lie in the decoder's memory as long as it is kept.
#[derive(Clone)]
pub struct Picture {
    _owned: Arc<Owned>,
    about: PnPicture,
}
// SAFETY: the pointers of `about` are into the memory that `_owned` keeps, which is only read.
unsafe impl Send for Picture {}
// SAFETY: as above.
unsafe impl Sync for Picture {}
impl Picture {
    pub fn about(&self) -> &PnPicture {
        &self.about
    }
    /// How many samples of luma, or of luma's lines, one of colours stands for.
    pub fn steps(&self) -> (usize, usize) {
        match self.about.layout {
            2 => (2, 1),
            3 => (1, 1),
            _ => (2, 2),
        }
    }
    /// The first `n` bytes of a line of a plane. Whoever asks for more than there are has none.
    pub fn line(&self, plane: usize, y: usize, n: usize) -> &[u8] {
        let a = &self.about;
        let (sx, sy) = if plane == 0 { (1, 1) } else { self.steps() };
        let deep = if a.bits > 8 { 2 } else { 1 };
        let (w, h) = ((a.width as usize).div_ceil(sx) * deep, (a.height as usize).div_ceil(sy));
        let (p, stride) = (a.plane[plane], a.stride[(plane > 0) as usize]);
        if p.is_null() || n > w || w > stride || y >= h || plane > 0 && a.layout == 0 {
            return &[];
        }
        // SAFETY: dav1d's planes have `h` lines of `stride` bytes, `w` of which are samples; the picture is kept by `_owned` and only read.
        unsafe { std::slice::from_raw_parts(p.add(y * stride), n) }
    }
}
/// What a sample said.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Taken,
    /// Pictures are to be taken first, then `push` goes on.
    Full,
    Wrong,
}
impl Decoder {
    /// `limit`: pixels that a picture has at most.
    pub fn new(threads: u32, limit: u32) -> Option<Decoder> {
        // SAFETY: plain numbers; null when there is no memory.
        let d = unsafe { pn_dav1d_open(threads, limit) };
        (!d.is_null()).then_some(Decoder { d, threads })
    }
    /// Pictures that are under way at a time.
    pub fn delay(&self) -> u32 {
        pn_dav1d_delay(self.threads)
    }
    fn said(r: i32) -> Said {
        match r {
            0 => Said::Taken,
            1 => Said::Full,
            _ => Said::Wrong,
        }
    }
    pub fn send(&mut self, data: &[u8], tag: i64) -> Said {
        // SAFETY: valid for its length, which is copied.
        Self::said(unsafe { pn_dav1d_send(self.d, data.as_ptr(), data.len(), tag) })
    }
    pub fn push(&mut self) -> Said {
        // SAFETY: valid decoder.
        Self::said(unsafe { pn_dav1d_push(self.d) })
    }
    /// None: none is there (asked again, with nothing sent between, those under way come). Err: one was lost.
    pub fn picture(&mut self) -> Result<Option<Picture>, ()> {
        let mut p: *mut c_void = std::ptr::null_mut();
        // SAFETY: valid decoder and out pointer.
        match unsafe { pn_dav1d_get(self.d, &mut p) } {
            0 => {}
            1 => return Ok(None),
            _ => return Err(()),
        }
        let _owned = Arc::new(Owned(p));
        let mut about = PnPicture { plane: [std::ptr::null(); 3], stride: [0; 2], tag: 0, width: 0, height: 0, bits: 0, layout: 0, matrix: 0, full: 0, siting: 0 };
        // SAFETY: a picture that is held, and a structure of the form that `shim.c` has.
        unsafe { pn_dav1d_describe(p, &mut about) };
        Ok(Some(Picture { _owned, about }))
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: opened once, closed once; pictures that are still held keep their memory.
        unsafe { pn_dav1d_close(self.d) }
    }
}
