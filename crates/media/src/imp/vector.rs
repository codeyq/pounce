//! Vector graphics (SVG, PDF, AI files that hold a PDF): drawn by the system at the size that is wanted, with transparency.
use super::cf::url;
use crate::*;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::*;
use objc2_core_graphics::*;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

const KINDS: &[&str] = &["svg", "pdf", "ai"];
/// Pixels of the long side when nothing was chosen: sharp on a 4K timeline.
const SIDE: f64 = 4096.0;
const MOST: f64 = 16384.0;
pub fn is_vector(p: &Path) -> bool {
    KINDS.contains(&file_ext(&p.to_string_lossy()).as_str())
}
enum Doc {
    Svg(Retained<AnyObject>),
    Pdf(CFRetained<CGPDFDocument>, usize),
}
pub struct Vector {
    doc: Doc,
    /// Its own size: points of a page, units of a drawing.
    pub w: f64,
    pub h: f64,
    pub pages: usize,
}
impl Vector {
    /// `part`: the page, 1 = the first.
    pub fn open(path: &Path, part: u16) -> Result<Vector> {
        ensure!(path.is_file(), "cannot open {}", path.display());
        let sound = |w: f64, h: f64| w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && w < 1e6 && h < 1e6;
        if file_ext(&path.to_string_lossy()) == "svg" {
            return autoreleasepool(|_| {
                let u = url(path)?;
                // SAFETY: CFURL is NSURL; the initialiser returns nil for what it cannot read.
                let image: Option<Retained<AnyObject>> = unsafe {
                    let a: objc2::rc::Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
                    msg_send![a, initWithContentsOfURL: &*(CFRetained::as_ptr(&u).as_ptr() as *const AnyObject)]
                };
                let image = image.with_context(|| format!("{} is not a readable drawing", path.display()))?;
                // SAFETY: getter of NSImage.
                let size: CGSize = unsafe { msg_send![&image, size] };
                ensure!(sound(size.width, size.height), "{} has no size", path.display());
                Ok(Vector { doc: Doc::Svg(image), w: size.width, h: size.height, pages: 1 })
            });
        }
        let u = url(path)?;
        let doc = CGPDFDocument::with_url(Some(&u)).with_context(|| format!("{} holds no PDF that can be read", path.display()))?;
        let pages = CGPDFDocument::number_of_pages(Some(&doc));
        let n = part.max(1) as usize;
        ensure!(n <= pages, "{} has {pages} pages, not {n}", path.display());
        let page = CGPDFDocument::page(Some(&doc), n).with_context(|| format!("page {n} of {} cannot be read", path.display()))?;
        let b = CGPDFPage::box_rect(Some(&page), CGPDFBox::CropBox);
        let turned = CGPDFPage::rotation_angle(Some(&page)).rem_euclid(180) == 90;
        let (w, h) = if turned { (b.size.height, b.size.width) } else { (b.size.width, b.size.height) };
        ensure!(sound(w, h), "page {n} of {} has no size", path.display());
        Ok(Vector { doc: Doc::Pdf(doc, n), w, h, pages })
    }
    /// Size of the picture: `long_side` pixels, 0 = automatic.
    pub fn size(&self, long_side: u16) -> (u32, u32) {
        let long = self.w.max(self.h);
        let want = if long_side > 0 { long_side as f64 } else { long.clamp(SIDE, MOST) };
        let k = want / long;
        (((self.w * k).round() as u32).max(1), ((self.h * k).round() as u32).max(1))
    }
    pub fn space(&self) -> &'static str {
        match self.doc {
            Doc::Svg(_) => "srgb",
            // pages have colours beyond sRGB
            Doc::Pdf(..) => "display-p3",
        }
    }
    /// Straight 16-bit RGBA rows of w × 8 bytes.
    pub fn draw(&self, w: u32, h: u32) -> Result<Vec<u16>> {
        self.draw_part([w, h], [0, 0, w, h])
    }
    /// The part x, y, w, h of it, drawn `all` pixels large.
    fn draw_part(&self, all: [u32; 2], [x, y, w, h]: [u32; 4]) -> Result<Vec<u16>> {
        ensure!(w as f64 <= MOST && h as f64 <= MOST, "{w} x {h} is larger than {MOST} pixels a side");
        // (the system counts from below)
        let (left, below) = (x as f64, all[1] as f64 - (y + h) as f64);
        let (wu, hu) = (w as usize, h as usize);
        let mut px = vec![0u16; wu * hu * 4];
        // SAFETY: constant names.
        let name: &CFString = unsafe { if self.space() == "srgb" { kCGColorSpaceSRGB } else { kCGColorSpaceDisplayP3 } };
        let cs = CGColorSpace::with_name(Some(name)).context("no colour space")?;
        let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order16Little.0;
        // SAFETY: px holds exactly w*h pixels of 8 bytes and outlives the context, which is ours.
        let ctx = unsafe { super::image::CGBitmapContextCreate(px.as_mut_ptr().cast(), wu, hu, 16, wu * 8, Some(&cs), info).map(|c| CFRetained::from_raw(c)) };
        let ctx = ctx.context("cannot create a drawing context")?;
        autoreleasepool(|_| -> Result<()> {
            let (kx, ky) = (all[0] as f64 / self.w, all[1] as f64 / self.h);
            match &self.doc {
                Doc::Svg(image) => {
                    let to = CGRect { origin: CGPoint { x: -left, y: -below }, size: CGSize { width: all[0] as f64, height: all[1] as f64 } };
                    let from = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: 0.0, height: 0.0 } };
                    let none: Option<&AnyObject> = None;
                    // SAFETY: the current graphics context is one of this thread; it is put back before the bitmap goes away.
                    unsafe {
                        // 3 = never: it is drawn anew at every size, not kept as a bitmap of it
                        let _: () = msg_send![image, setCacheMode: 3usize];
                        let g = class!(NSGraphicsContext);
                        let _: () = msg_send![g, saveGraphicsState];
                        let c: Option<Retained<AnyObject>> =
                            msg_send![g, graphicsContextWithCGContext: &*ctx, flipped: false];
                        let _: () = msg_send![g, setCurrentContext: c.as_deref()];
                        // 1 = copy
                        let _: () = msg_send![image, drawInRect: to, fromRect: from, operation: 1usize, fraction: 1.0f64, respectFlipped: false, hints: none];
                        let _: () = msg_send![g, restoreGraphicsState];
                    }
                }
                Doc::Pdf(doc, n) => {
                    let page = CGPDFDocument::page(Some(doc), *n).context("the page cannot be read")?;
                    let c = Some(&*ctx);
                    CGContext::translate_ctm(c, -left, -below);
                    CGContext::scale_ctm(c, kx, ky);
                    let all = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: self.w, height: self.h } };
                    let m = CGPDFPage::drawing_transform(Some(&page), CGPDFBox::CropBox, all, 0, true);
                    CGContext::concat_ctm(c, m);
                    CGContext::clip_to_rect(c, CGPDFPage::box_rect(Some(&page), CGPDFBox::CropBox));
                    CGContext::draw_pdf_page(c, Some(&page));
                }
            }
            Ok(())
        })?;
        drop(ctx);
        for p in px.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            if a > 0 && a < 65535 {
                (0..3).for_each(|c| p[c] = ((p[c] as u32 * 65535 + a / 2) / a).min(65535) as u16)
            }
        }
        Ok(px)
    }
    /// For the GPU, and the rectangle of the whole in pixels of what was drawn.
    pub fn buffer(&self, long_side: u16, view: &View) -> Result<(PixelBuffer, [f32; 4])> {
        let (all, part) = match view.long {
            0 => {
                let (w, h) = self.size(long_side);
                ([w, h], [0, 0, w, h])
            }
            _ => view.pixels(self.w, self.h),
        };
        let [x, y, w, h] = part;
        let px = self.draw_part(all, part)?;
        let mut pb = PixelBuffer::new(w, h, pn_gpu::fourcc(b"l64r"))?;
        pb.map_write(0, |d, row| {
            for (o, r) in d.chunks_mut(row).zip(px.chunks_exact(w as usize * 4)) {
                for (o, v) in o.as_chunks_mut::<2>().0.iter_mut().zip(r) {
                    *o = v.to_le_bytes()
                }
            }
        })?;
        Ok((pb.freeze(), [-(x as f32), -(y as f32), all[0] as f32, all[1] as f32]))
    }
    pub fn image(&self, long_side: u16) -> Result<Image> {
        let (w, h) = self.size(long_side);
        let px = self.draw(w, h)?.as_chunks::<4>().0.iter().map(|p| p.map(|v| v as f32 / 65535.0)).collect();
        Ok(Image { w, h, px, color_space: self.space().into() })
    }
}
