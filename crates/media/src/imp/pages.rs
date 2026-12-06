//! Memory of large things that are needed for a moment, straight from the system and back to it. What the heap frees stays with the process for the next one that asks for as much:
//! after some photos a gigabyte and more of it .
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_core_foundation::{CFData, CFRetained};
use objc2_foundation::NSData;
use pn_base::*;
use std::ffi::c_void;
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;

pub struct Pages {
    at: NonNull<u8>,
    len: usize,
}
// SAFETY: memory of one owner.
unsafe impl Send for Pages {}
// SAFETY: see above; it is written through &mut alone.
unsafe impl Sync for Pages {}
impl Pages {
    /// Zeros.
    pub fn new(len: usize) -> Result<Pages> {
        ensure!(len > 0, "no memory for it");
        // SAFETY: new memory anywhere, of this process alone.
        let p = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_ANON | libc::MAP_PRIVATE, -1, 0) };
        ensure!(p != libc::MAP_FAILED, "no memory for {} MB", len >> 20);
        Ok(Pages { at: NonNull::new(p.cast()).context("no memory for it")?, len })
    }
    /// The same for the system, which lets go of it when nobody has it any more.
    pub fn data(self) -> Retained<NSData> {
        let (at, len) = (self.at, self.len);
        let own = std::sync::Mutex::new(Some(self));
        let free = block2::RcBlock::new(move |_: *mut c_void, _: usize| drop(own.lock().map(|mut o| o.take())));
        let free: &block2::DynBlock<dyn Fn(*mut c_void, usize) + 'static> = &free;
        // SAFETY: the memory is there until the data object calls the block, once, when it goes.
        unsafe { objc2::msg_send![NSData::alloc(), initWithBytesNoCopy: at.as_ptr().cast::<c_void>(), length: len, deallocator: free] }
    }
}
impl Pages {
    /// The same as Core Foundation has it.
    pub(super) fn cf(self) -> Result<CFRetained<CFData>> {
        let d = NonNull::new(Retained::into_raw(self.data())).context("no memory for it")?;
        // SAFETY: NSData is CFData ("toll-free bridging"), and the one reference to it goes over.
        Ok(unsafe { CFRetained::from_raw(d.cast()) })
    }
    /// As so many of these.
    pub fn of<T: bytemuck::Pod>(&mut self) -> &mut [T] {
        bytemuck::cast_slice_mut(self)
    }
}
impl Deref for Pages {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: `len` bytes that were zeros or written.
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }
}
impl DerefMut for Pages {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: see above; exclusively.
        unsafe { std::slice::from_raw_parts_mut(self.at.as_ptr(), self.len) }
    }
}
impl Drop for Pages {
    fn drop(&mut self) {
        // SAFETY: what `new` was given, and nobody has it any more.
        unsafe { libc::munmap(self.at.as_ptr().cast(), self.len) };
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// It is written and read, also by the system, which has it as long as it needs it.
    #[test]
    fn the_system_reads_it() {
        let mut p = Pages::new(3 << 20).unwrap();
        assert!(p.len() == 3 << 20 && p.iter().all(|b| *b == 0));
        p.iter_mut().enumerate().for_each(|(i, b)| *b = i as u8);
        let d = p.data();
        let again = d.clone();
        drop(d);
        // SAFETY: nobody changes it.
        let b = unsafe { again.as_bytes_unchecked() };
        assert!(b.len() == 3 << 20 && b.iter().enumerate().all(|(i, b)| *b == i as u8));
        drop(again);
        let mut p = Pages::new(12).unwrap();
        p.of::<[u16; 3]>()[1] = [1, 2, 3];
        let d = p.cf().unwrap();
        assert_eq!((d.length(), d.to_vec()), (12, vec![0, 0, 0, 0, 0, 0, 1, 0, 2, 0, 3, 0]));
        assert!(Pages::new(0).is_err());
    }
}
