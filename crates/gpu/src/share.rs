//! Memory that this process and a helper process see at once (a POSIX shared memory object whose name is gone as soon as it is made): pictures
//! go to a plug-in and come back without being copied. The helper gets it as a file descriptor over its socket, so no other program can open
//! it; in both processes the GPU sees it as a buffer and as a linear texture.
use crate::*;
use std::ffi::c_void;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

pub struct Shared {
    /// Option only to let it go before the memory is unmapped.
    buf: Option<Retained<ProtocolObject<dyn MTLBuffer>>>,
    ptr: NonNull<c_void>,
    len: usize,
    fd: OwnedFd,
}
// SAFETY: the memory is owned by this value for its life; MTLBuffer is thread-safe; CPU access goes through `copy_in`/`copy_out`, whose callers order
// it against GPU work (as for `Buf`).
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Drop for Shared {
    fn drop(&mut self) {
        self.buf = None;
        // SAFETY: mapped by `map` with this length; the buffer that pointed into it is gone and no texture outlives this value (they keep it).
        unsafe { libc::munmap(self.ptr.as_ptr(), self.len) };
    }
}
fn page() -> usize {
    // SAFETY: sysconf has no preconditions.
    (unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).max(4096) as usize
}
impl Shared {
    /// New memory of at least `len` bytes, zeroed.
    pub fn new(len: usize) -> Result<Arc<Shared>> {
        static N: AtomicU64 = AtomicU64::new(0);
        let len = len.max(1).div_ceil(page()) * page();
        // (names of shared memory are at most 31 bytes)
        let name = std::ffi::CString::new(format!("/pn{}.{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))?;
        // SAFETY: a valid C string; the descriptor is owned at once.
        let raw = unsafe { libc::shm_open(name.as_ptr(), libc::O_RDWR | libc::O_CREAT | libc::O_EXCL, 0o600 as libc::c_uint) };
        ensure!(raw >= 0, "shared memory: {}", std::io::Error::last_os_error());
        // SAFETY: a descriptor that nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        // SAFETY: the name that was just made; from now on only the descriptor reaches it.
        unsafe { libc::shm_unlink(name.as_ptr()) };
        // SAFETY: a valid descriptor.
        ensure!(unsafe { libc::ftruncate(fd.as_raw_fd(), len as libc::off_t) } == 0, "shared memory of {len} bytes: {}", std::io::Error::last_os_error());
        Self::map(fd, len)
    }
    /// What another process made, by its descriptor.
    pub fn open(fd: OwnedFd, len: usize) -> Result<Arc<Shared>> {
        // SAFETY: stat is plain data; fstat fills it for a valid descriptor.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        ensure!(unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } == 0, "shared memory: {}", std::io::Error::last_os_error());
        ensure!(len > 0 && len % page() == 0 && st.st_size as usize >= len, "shared memory of {} bytes is no memory of {len}", st.st_size);
        Self::map(fd, len)
    }
    fn map(fd: OwnedFd, len: usize) -> Result<Arc<Shared>> {
        // SAFETY: a new mapping of a whole object of at least `len` bytes; unmapped in Drop.
        let p = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd.as_raw_fd(), 0) };
        ensure!(p != libc::MAP_FAILED, "shared memory of {len} bytes cannot be mapped: {}", std::io::Error::last_os_error());
        let ptr = NonNull::new(p).context("mmap")?;
        // SAFETY: page aligned memory of `len` bytes (a multiple of pages) that outlives the buffer (Drop lets it go first); no deallocator.
        let buf = unsafe { gpu().device.newBufferWithBytesNoCopy_length_options_deallocator(ptr, len, MTLResourceOptions::StorageModeShared, None) };
        let Some(buf) = buf else {
            // SAFETY: the mapping just made.
            unsafe { libc::munmap(p, len) };
            bail!("Metal does not take shared memory of {len} bytes")
        };
        Ok(Arc::new(Shared { buf: Some(buf), ptr, len, fd }))
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
    /// Bytes from one row to the next of a linear texture of this width (as Metal wants them aligned).
    pub fn row_bytes(w: u32, f: Fmt) -> usize {
        let a = gpu().device.minimumLinearTextureAlignmentForPixelFormat(f).max(1);
        (w as usize * bytes_per_pixel(f)).div_ceil(a) * a
    }
    /// A texture over the memory from `offset` on: kernels read and write it.
    pub fn texture(self: &Arc<Self>, offset: usize, w: u32, h: u32, f: Fmt) -> Result<Tex> {
        let row = Self::row_bytes(w, f);
        ensure!(w > 0 && h > 0 && offset % page() == 0 && offset + row * h as usize <= self.len, "a picture of {w}x{h} does not fit into shared memory of {} bytes", self.len);
        // SAFETY: plain descriptor construction with positive size.
        let td = unsafe { MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(f, w as usize, h as usize, false) };
        td.setUsage(MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite);
        td.setStorageMode(MTLStorageMode::Shared);
        let b = self.buf.as_ref().context("gone")?;
        // (offset and rows lie inside the buffer, checked above; rows are aligned as the device asks)
        let t = b.newTextureWithDescriptor_offset_bytesPerRow(&td, offset, row).context("a texture over shared memory")?;
        Ok(Tex::external(t, true, None, Some(Box::new(self.clone()))))
    }
    /// The `id<MTLBuffer>` over it, for code of others that asks for one. Valid while this value lives.
    pub fn metal(&self) -> *mut c_void {
        self.buf.as_ref().map_or(std::ptr::null_mut(), |b| Retained::as_ptr(b) as *mut c_void)
    }
    /// Its first byte, for code of others that works on the CPU. Valid while this value lives.
    pub fn contents(&self) -> *mut u8 {
        self.ptr.as_ptr() as *mut u8
    }
    /// A copy of some bytes (the GPU must be done with them).
    pub fn copy_out(&self, offset: usize, n: usize) -> Vec<u8> {
        assert!(offset.checked_add(n).is_some_and(|e| e <= self.len), "out of range");
        // SAFETY: in range; plain bytes.
        unsafe { std::slice::from_raw_parts(self.contents().add(offset), n) }.to_vec()
    }
    /// Writes bytes (the GPU must not be using them).
    pub fn copy_in(&self, offset: usize, b: &[u8]) {
        assert!(offset.checked_add(b.len()).is_some_and(|e| e <= self.len), "out of range");
        // SAFETY: in range; the memory is not borrowed elsewhere as a slice.
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), self.contents().add(offset), b.len()) }
    }
}
impl Queue {
    /// The `id<MTLCommandQueue>`, for code of others that asks for one. Valid while this lives, also when another one has taken its place.
    pub fn metal(&self) -> *mut c_void {
        Retained::as_ptr(&self.raw()) as *mut c_void
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_one_side_writes_the_other_reads() {
        let a = Shared::new(100_000).unwrap();
        assert!(a.len() >= 100_000 && a.len() % page() == 0);
        // the other side opens it by its descriptor (here a copy of it)
        let b = Shared::open(a.fd().try_clone_to_owned().unwrap(), a.len()).unwrap();
        a.copy_in(16, &[1, 2, 3, 4]);
        assert_eq!(b.copy_out(16, 4), vec![1, 2, 3, 4]);
        // a kernel writes into it through a texture, the CPU of the other side reads it
        let t = a.texture(0, 64, 8, Fmt::RGBA32Float).unwrap();
        let px: Vec<f32> = (0..64 * 8 * 4).map(|i| i as f32).collect();
        t.upload(0, 0, 64, 8, bytemuck::cast_slice(&px));
        let row = Shared::row_bytes(64, Fmt::RGBA32Float);
        let back: Vec<f32> = bytemuck::cast_slice::<u8, f32>(&b.copy_out(row * 3, 64 * 16)).to_vec();
        assert_eq!(back[..4], [768.0, 769.0, 770.0, 771.0]);
        assert!(Shared::open(a.fd().try_clone_to_owned().unwrap(), a.len() + page()).is_err());
    }
}
