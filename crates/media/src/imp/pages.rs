//! Memory of large things that are needed for a moment, straight from the system and back to it. What the heap frees stays with the process for the next one that asks for as much:
//! after some photos a gigabyte and more of it .
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_core_foundation::{CFAllocator, CFAllocatorContext, CFData, CFIndex, CFMutableData, CFOptionFlags, CFRetained};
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
/// Data that the system writes a file into, of unknown size, without bounds: what is large of them comes straight from the system and goes back to it too. They grow where they are:
/// what is set aside for them takes no memory until it is written.
pub(super) fn growing() -> Result<CFRetained<CFMutableData>> {
    struct One(CFRetained<CFAllocator>);
    // SAFETY: an allocator is asked from any thread; this one has nothing of its own.
    unsafe impl Send for One {}
    // SAFETY: see above.
    unsafe impl Sync for One {}
    static ALL: std::sync::OnceLock<Option<One>> = std::sync::OnceLock::new();
    let a = ALL.get_or_init(|| {
        let mut c = CFAllocatorContext { version: 0, info: std::ptr::null_mut(), retain: None, release: None, copyDescription: None, allocate: Some(take), reallocate: Some(grow), deallocate: Some(give), preferredSize: None };
        // SAFETY: the context is copied; its functions keep to what Core Foundation asks of them (see there).
        unsafe { CFAllocator::new(None, &mut c) }.map(One)
    });
    CFMutableData::new(a.as_ref().map(|a| &*a.0), 0).context("out of memory")
}
/// Before each block: how many bytes the system mapped for it (0: it is one of the heap), and how many of it are used.
const HEAD: usize = 16;
/// From this size on a block is mapped, with so much behind it to grow into.
const LARGE: usize = 1 << 20;
const AHEAD: usize = 1 << 30;
/// Before a mapped block, whose head is at the end of it.
const FIRST: usize = 16384;
#[cfg(test)]
thread_local! {
    /// Mapped blocks of this thread.
    static MAPPED: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}
/// A block of so many bytes, or null.
unsafe extern "C-unwind" fn take(n: CFIndex, _: CFOptionFlags, _: *mut c_void) -> *mut c_void {
    let Ok(n) = usize::try_from(n) else { return std::ptr::null_mut() };
    if n == 0 || n > isize::MAX as usize / 4 {
        return std::ptr::null_mut();
    }
    // SAFETY: new memory, of at least the bytes before the block and those of it; its head lies in the former and is aligned (both begin at a multiple of 16).
    unsafe {
        let (at, mapped) = if n < LARGE {
            let p = libc::malloc(n + HEAD) as *mut u8;
            if p.is_null() {
                return std::ptr::null_mut();
            }
            (p.add(HEAD), 0)
        } else {
            let len = FIRST + n.max(AHEAD);
            let p = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_ANON | libc::MAP_PRIVATE, -1, 0);
            if p == libc::MAP_FAILED {
                return std::ptr::null_mut();
            }
            #[cfg(test)]
            MAPPED.set(MAPPED.get() + 1);
            ((p as *mut u8).add(FIRST), len)
        };
        *(at.sub(HEAD) as *mut [usize; 2]) = [mapped, n];
        at.cast()
    }
}
/// The same block with room for so many bytes, or another one with what is in it, or null and the block is as it was.
unsafe extern "C-unwind" fn grow(p: *mut c_void, n: CFIndex, f: CFOptionFlags, i: *mut c_void) -> *mut c_void {
    if p.is_null() || n <= 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: a block of `take` (Core Foundation gives back what it was given), which has its head before it, and as many bytes as that says.
    unsafe {
        let head = p.cast::<u8>().sub(HEAD) as *mut [usize; 2];
        let [mapped, used] = *head;
        if mapped > 0 && n as usize <= mapped - FIRST {
            (*head)[1] = n as usize;
            return p;
        }
        let new = take(n, f, i);
        if !new.is_null() {
            std::ptr::copy_nonoverlapping(p.cast::<u8>(), new.cast::<u8>(), used.min(n as usize));
            give(p, i)
        }
        new
    }
}
unsafe extern "C-unwind" fn give(p: *mut c_void, _: *mut c_void) {
    if p.is_null() {
        return;
    }
    // SAFETY: a block of `take` that nobody has any more; its head says where it came from.
    unsafe {
        let at = p.cast::<u8>();
        match *(at.sub(HEAD) as *const [usize; 2]) {
            [0, _] => libc::free(at.sub(HEAD).cast()),
            [mapped, _] => {
                #[cfg(test)]
                MAPPED.set(MAPPED.get() - 1);
                libc::munmap(at.sub(FIRST).cast(), mapped);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Data that grow from nothing to more than is set aside for them hold what was put into them; they are of the heap while they are small, stay where they are when they are large,
    /// and their memory is the system's again when they go.
    #[test]
    fn data_that_grow() {
        let d = growing().unwrap();
        let piece: Vec<u8> = (0..=255u8).cycle().take(300_001).collect();
        let mut places = std::collections::BTreeSet::new();
        for _ in 0..40 {
            // SAFETY: as many bytes as there are.
            unsafe { CFMutableData::append_bytes(Some(&d), piece.as_ptr(), piece.len() as CFIndex) };
            if d.len() > 4 << 20 {
                places.insert(d.byte_ptr() as usize);
            }
        }
        assert_eq!((d.len(), places.len()), (40 * piece.len(), 1), "it moves");
        // SAFETY: nobody changes them now.
        let b = unsafe { d.as_bytes_unchecked() };
        assert!(b.chunks(piece.len()).all(|c| c == piece));
        assert_eq!(MAPPED.get(), 1);
        drop(d);
        assert_eq!(MAPPED.get(), 0, "its memory is kept");
        // more than is set aside: another block, with what was in the first one
        // SAFETY: blocks of these three functions, each used as long as it is there.
        unsafe {
            let i = std::ptr::null_mut();
            let a = take(100, 0, i).cast::<u8>();
            (0..100).for_each(|k| *a.add(k) = k as u8);
            let b = grow(a.cast(), LARGE as CFIndex, 0, i).cast::<u8>();
            assert!(b != a && (0..100).all(|k| *b.add(k) == k as u8));
            assert_eq!(grow(b.cast(), AHEAD as CFIndex, 0, i).cast(), b);
            assert_eq!(grow(b.cast(), 200, 0, i).cast(), b);
            let c = grow(b.cast(), AHEAD as CFIndex + 1, 0, i).cast::<u8>();
            assert!(c != b && (0..100).all(|k| *c.add(k) == k as u8));
            give(c.cast(), i);
            assert_eq!(MAPPED.get(), 0);
            assert!(take(0, 0, i).is_null() && take(-1, 0, i).is_null() && take(CFIndex::MAX, 0, i).is_null());
            give(std::ptr::null_mut(), i)
        }
    }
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
