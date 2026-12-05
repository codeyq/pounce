//! Animated pictures: GIF, APNG, WebP and HEIC sequences.
use super::*;

/// Largest animation, in pixels of all its pictures: they are written one by one, but programs that show them hold all.
pub const MOST: f64 = 4e9;
impl ExportSettings {
    /// Frames of an animation in a second.
    pub fn animation_rate(&self, seq: &Sequence) -> FrameRate {
        self.rate.unwrap_or(seq.rate)
    }
}
/// Straight sRGB, 8 bits. `alpha`: else the picture lies on black.
pub(super) fn bytes(img: &Image, alpha: bool) -> Vec<u8> {
    let w = img.w as usize;
    let mut out = Vec::with_capacity(img.px.len() * 4);
    for (i, p) in img.px.iter().enumerate() {
        let a = if alpha { p[3].clamp(0.0, 1.0) } else { 1.0 };
        for c in 0..3 {
            // what is composited is premultiplied
            let v = if alpha && a > 0.0 { p[c] / a } else { p[c] };
            out.push(pn_color::dither::quantize(v, 255., i % w, i / w, c) as u8)
        }
        out.push((a * 255.0 + 0.5) as u8)
    }
    out
}
/// What an animation is written with.
fn coding(s: &ExportSettings, (w, h): (u32, u32), rate: FrameRate) -> AnimationSettings {
    AnimationSettings {
        format: match s.animation {
            AnimationFormat::Gif => AnimationKind::Gif,
            AnimationFormat::Apng => AnimationKind::Apng,
            AnimationFormat::Webp => AnimationKind::Webp,
            AnimationFormat::Heics => AnimationKind::Heics,
        },
        width: w,
        height: h,
        rate,
        plays: s.loops,
        alpha: s.alpha != Alpha::None,
        colors: s.colors,
        dither: s.dither as u8,
        quality: s.quality,
        replace: false,
        only: None,
    }
}
/// Its pictures: how many, and the one of a number.
struct Pictures<'a> {
    p: &'a ProjectRef,
    seq: &'a SequenceRef,
    s: &'a ExportSettings,
    range: (i64, i64),
    rate: FrameRate,
    o: RenderOpts,
    total: i64,
}
impl<'a> Pictures<'a> {
    fn of(p: &'a ProjectRef, seq: &'a SequenceRef, range: (i64, i64), s: &'a ExportSettings) -> Pictures<'a> {
        // these files are sRGB, whatever the project is graded for
        let o = RenderOpts { output: Some("srgb".into()), peak_nits: None, transparent: s.alpha != Alpha::None, ..Exporter::opts(p, seq, s) };
        let rate = s.animation_rate(seq);
        let t0 = seq.rate.from_frame(range.0);
        let total = if rate == seq.rate { range.1 - range.0 } else { rate.to_frame(seq.rate.from_frame(range.1) - t0 - Time(1)) + 1 };
        Pictures { p, seq, s, range, rate, o, total }
    }
    fn at(&self, n: i64) -> Time {
        let q = self.seq.rate;
        if self.rate == q { q.from_frame(self.range.0 + n) } else { q.snap_down(q.from_frame(self.range.0) + self.rate.from_frame(n)) }
    }
}
/// How many places of an animation are looked at.
const PLACES: i64 = 6;
/// What an animation comes to: pictures at even distances are made and coded in memory, each with the one behind it, because what stays is not written
/// again. Bytes of the file, and how many places were looked at; None: the hardware would have to code it, or a picture is not there.
pub fn measured(e: &crate::Engine, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, cancelled: &dyn Fn() -> bool) -> Result<Option<(u64, i64)>> {
    if s.animation == AnimationFormat::Heics {
        return Ok(None);
    }
    let all = Pictures::of(p, seq, range, s);
    let frame = Framing::new(p, seq, s, all.o.w, all.o.h).whole(range)?;
    let set = coding(s, (all.o.w, all.o.h), all.rate);
    let frames = e.frames.reader(Priority::Background);
    let picture = |n: i64| -> Result<Option<Vec<u8>>> {
        autorelease(|| {
            let t = all.at(n);
            let (fp, fs) = frame.at(t);
            let plan = Plan::build(&fp, &fs, t, &all.o);
            let got = frames.collect_until(&plan, Some(cancelled));
            ensure!(!cancelled(), "cancelled");
            let (img, info) = render_image(&gpu().background, &plan, &frames.lookup(&got))?;
            Ok(info.complete.then(|| bytes(&img, set.alpha)))
        })
    };
    let places = PLACES.min(all.total);
    let (mut first, mut more, mut pairs) = (0u64, 0u64, 0u64);
    for k in 0..places {
        let n = (2 * k + 1) * all.total / (2 * places);
        let Some(a) = picture(n)? else { return Ok(None) };
        let Some(one) = pn_media::animation_size(&set, &[&a])? else { return Ok(None) };
        first += one;
        if n + 1 < all.total {
            let Some(b) = picture(n + 1)? else { return Ok(None) };
            more += pn_media::animation_size(&set, &[&a, &b])?.unwrap_or(one).saturating_sub(one);
            pairs += 1;
        }
    }
    let each = if pairs > 0 { more as f64 / pairs as f64 } else { 0.0 };
    Ok(Some((first / places.max(1) as u64 + (each * (all.total - 1) as f64) as u64, places)))
}
impl Exporter {
    pub(super) fn animation(
        &self,
        p: &ProjectRef,
        seq: &SequenceRef,
        range: (i64, i64),
        s: &ExportSettings,
        path: &std::path::Path,
        ctl: &Ctl,
        rep: &Report,
        taken: Taken,
    ) -> Result<(u64, PathBuf)> {
        let alpha = s.alpha != Alpha::None;
        let all = Pictures::of(p, seq, range, s);
        let (o, rate, total) = (&all.o, all.rate, all.total);
        rep.total(total);
        let set = AnimationSettings {
            replace: matches!(taken, Taken::Only(_)),
            only: if let Taken::Only(was) = taken { Some(was) } else { None },
            ..coding(s, (o.w, o.h), rate)
        };
        let frame = Framing::new(p, seq, s, o.w, o.h).whole(range)?;
        let mut w = Animation::create(path, &set)?;
        let frames = self.frames.reader(Priority::Background);
        let step = (seq.rate.fps() / rate.fps() - 1e-6).ceil().max(1.0) as i64;
        for n in 0..total {
            ctl.check()?;
            autorelease(|| -> Result<()> {
                let t = all.at(n);
                let (fp, fs) = frame.at(t);
                let plan = Plan::build(&fp, &fs, t, o);
                frames.hint(&plan, 1, 6, seq.rate);
                let set = frames.collect_until(&plan, Some(&|| ctl.cancelled()));
                let lookup = frames.lookup(&set);
                let (img, info) = render_image(&gpu().background, &plan, &lookup)?;
                rep.warn(&info.warnings);
                super::all_drawn(&info, seq.rate.to_frame(t))?;
                whole(p, &set, info.complete, seq.rate.to_frame(t), step, s.damaged, rep)?;
                w.add(&bytes(&img, alpha))
            })?;
            rep.frames(n + 1);
        }
        w.finish()
    }
}
