//! Window presentation: a CAMetalLayer swapchain. Main thread only.
use crate::*;
use objc2_core_foundation::CGSize;
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceDisplayP3, kCGColorSpaceExtendedDisplayP3};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};

/// A CAMetalLayer configured for Pounce: BGR10A2 + Display P3, or RGBA16Float + extended Display P3 when EDR is on.
pub struct Surface {
    layer: Retained<CAMetalLayer>,
    edr: std::cell::Cell<bool>,
}
/// One swapchain image. Dropping it without presenting returns it to the layer.
pub struct Drawable {
    d: Retained<ProtocolObject<dyn CAMetalDrawable>>,
    tex: Tex,
}
impl Drawable {
    pub fn tex(&self) -> &Tex {
        &self.tex
    }
    /// `f` is told when it came to the screen (host time, s; 0: it never did), on a thread of the system. Before it is presented.
    pub fn on_presented(&self, f: impl Fn(f64) + Send + 'static) {
        let block = block2::RcBlock::new(move |d: std::ptr::NonNull<ProtocolObject<dyn objc2_metal::MTLDrawable>>| {
            // SAFETY: the drawable that is told of lives while this is called.
            f(unsafe { d.as_ref() }.presentedTime())
        });
        // SAFETY: a block of the type that is asked for; the drawable keeps a copy of it.
        unsafe { self.d.addPresentedHandler(block2::RcBlock::as_ptr(&block)) }
    }
}
impl Default for Surface {
    fn default() -> Self {
        Self::new()
    }
}
impl Surface {
    pub fn new() -> Surface {
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&gpu().device));
        layer.setFramebufferOnly(true);
        layer.setOpaque(true);
        layer.setMaximumDrawableCount(3);
        layer.setAllowsNextDrawableTimeout(true);
        let s = Surface { layer, edr: std::cell::Cell::new(true) };
        s.set_edr(false);
        s
    }
    /// The layer to host in a view.
    pub fn layer(&self) -> &CAMetalLayer {
        &self.layer
    }
    pub fn format(&self) -> Fmt {
        self.layer.pixelFormat()
    }
    pub fn edr(&self) -> bool {
        self.edr.get()
    }
    pub fn set_edr(&self, on: bool) {
        if self.edr.replace(on) == on {
            return;
        }
        // SAFETY: constant CFString names exported by CoreGraphics.
        let name = unsafe { if on { kCGColorSpaceExtendedDisplayP3 } else { kCGColorSpaceDisplayP3 } };
        let cs = CGColorSpace::with_name(Some(name));
        self.layer.setWantsExtendedDynamicRangeContent(on);
        self.layer.setPixelFormat(if on { fmt::RGBA16F } else { fmt::BGR10A2 });
        self.layer.setColorspace(cs.as_deref());
    }
    /// Size in device pixels. Returns true when it changed.
    pub fn set_size(&self, w: u32, h: u32) -> bool {
        let s = CGSize { width: w.max(1) as f64, height: h.max(1) as f64 };
        let old = self.layer.drawableSize();
        if old.width == s.width && old.height == s.height {
            return false;
        }
        self.layer.setDrawableSize(s);
        true
    }
    pub fn size(&self) -> (u32, u32) {
        let s = self.layer.drawableSize();
        (s.width as u32, s.height as u32)
    }
    pub fn set_buffers(&self, n: usize) {
        if self.layer.maximumDrawableCount() != n.clamp(2, 3) {
            self.layer.setMaximumDrawableCount(n.clamp(2, 3))
        }
    }
    /// Present inside the current CATransaction (live resize).
    pub fn set_transactional(&self, on: bool) {
        if self.layer.presentsWithTransaction() != on {
            self.layer.setPresentsWithTransaction(on)
        }
    }
    /// Next swapchain image; None when the layer has no free drawable (after the system timeout) or has zero size.
    pub fn next(&self) -> Option<Drawable> {
        let d = self.layer.nextDrawable()?;
        let tex = Tex::external(d.texture(), true, None, None);
        Some(Drawable { d, tex })
    }
}
impl Cmd {
    /// Show the drawable at the next vsync after this command buffer is scheduled.
    pub fn present(&mut self, d: &Drawable) {
        self.raw().presentDrawable(ProtocolObject::from_ref(&*d.d))
    }
    /// Commit, wait until the GPU has scheduled the work and present inside the current CATransaction (`Surface::set_transactional`).
    pub fn commit_present_sync(mut self, d: Drawable) -> Fence {
        let cb = self.raw_retained();
        let f = self.commit();
        if f.is_running() {
            cb.waitUntilScheduled();
            d.d.present();
        }
        f
    }
}
