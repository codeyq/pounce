//! A part of a picture by itself. At 100 % a window shows a twentieth of a photo of 60 megapixels: while somebody drags a slider nothing else is drawn in full. What is drawn is
//! the same, pixel by pixel, as that part of the whole picture: places in it are counted as they are there, and as much is drawn around it as the effects look at.
use crate::grade::{Val, Work};
use crate::*;

/// Places where a part may begin: blurs work on a picture of half the size, of a quarter, ..., whose pixels lie as those of the whole one then.
const GRID: u32 = 64;
/// How much of the picture may be drawn for it: more is no gain.
const MOST: f64 = 0.6;

impl Plan {
    /// Size of what is drawn: of the frame, or of the part that is wanted.
    pub(crate) fn size(&self) -> (u32, u32) {
        self.opts.cut.map_or((self.opts.w, self.opts.h), |c| (c[2], c[3]))
    }
    /// Size of the frame that is drawn into a target, which may hold a part of it alone.
    pub(crate) fn frame_of(&self, t: &Tex) -> (u32, u32) {
        if self.opts.cut.is_some() && (t.width(), t.height()) == self.size() { (self.opts.w, self.opts.h) } else { (t.width(), t.height()) }
    }
    /// Where a picture of the size of the part begins in the frame, and the size of the frame: what effects that go by the middle of the frame count from.
    pub(crate) fn place_of(&self, t: &Tex) -> ([f32; 2], [f32; 2]) {
        match self.opts.cut {
            Some(c) if (t.width(), t.height()) == (c[2], c[3]) => ([c[0] as f32, c[1] as f32], [self.opts.w as f32, self.opts.h as f32]),
            _ => ([0.0; 2], [t.width() as f32, t.height() as f32]),
        }
    }
    /// Of an album: how much of the frame its photo fills, across and down. What goes by the size of a picture goes by that: a photo has one edit, whatever the shape of
    /// the album is. None also of a photo that keeps the frame as it had it in 0.4 (`Clip::by_frame`).
    pub(crate) fn photo(&self) -> Option<[f32; 2]> {
        let (fw, fh) = (self.seq.width.max(1) as f64, self.seq.height.max(1) as f64);
        let (l, v) = self.items.iter().filter(|_| self.seq.album).find_map(|i| {
            let Item::Layer(l) = i else { return None };
            Some((l, l.media.as_ref()?.info.video.first().filter(|v| v.width > 0 && v.height > 0)?))
        })?;
        let (w, h) = crate::plan::fitted(&l.clip, l.local_t, v.width as f64, v.height as f64, &self.seq);
        (!l.clip.by_frame).then_some([(w / fw) as f32, (h / fh) as f32])
    }
    /// The same picture, of which only this part is drawn.
    pub fn cut(&self, part: [u32; 4]) -> Plan {
        Plan { opts: RenderOpts { cut: Some(part), ..self.opts.clone() }, ..self.clone() }
    }
    /// The same picture from the same source frames, `k` times smaller and quickly made.
    pub fn reduced(&self, k: u32) -> Plan {
        let k = k.max(1);
        Plan { opts: RenderOpts { w: (self.opts.w / k).max(16), h: (self.opts.h / k).max(16), quality: Quality::Draft, ..self.opts.clone() }, ..self.clone() }
    }
}
/// How far around a pixel an effect looks, in pixels of a frame of 1080 lines. None: what it does depends on the whole frame.
fn around(f: &Effect, t: Time) -> Option<f32> {
    if !f.masks.is_empty() {
        return None;
    }
    match f.kind.as_str() {
        // (they count from the middle of the frame, which they are told)
        "chromatic_correction" => {
            let p = fx::P::new(schemas::video_fx(&f.kind)?, &f.params, t);
            Some(16.0 + p.f("red").abs() + p.f("blue").abs() + 3.0 * p.f("radius"))
        }
        "vignette" => Some(0.0),
        // (what it adds lies in the frame)
        "drop_shadow" | "border" | "mask" => None,
        _ => fx::domain(f, t),
    }
}
impl Renderer {
    /// What has to be drawn (left, top, width, height) so that this part of a picture is as it is in the whole one. None: only the whole picture has it, or it would take
    /// as long.
    pub fn part_of(&self, plan: &Plan, seen: [u32; 4]) -> Option<[u32; 4]> {
        let (w, h) = (plan.opts.w, plan.opts.h);
        let [x, y, sw, sh] = seen;
        if sw == 0 || sh == 0 || x.checked_add(sw)? > w || y.checked_add(sh)? > h {
            return None;
        }
        let far = self.looks_around(plan)?.ceil() as u32 + 2;
        let from = |a: u32| a.saturating_sub(far) / GRID * GRID;
        // (its end lies on a place too: or a picture of half the size would have half a pixel of something else there)
        let to = |a: u32, n: u32| a.saturating_add(far).div_ceil(GRID).saturating_mul(GRID).min(n);
        let (x0, y0) = (from(x), from(y));
        let part = [x0, y0, to(x + sw, w) - x0, to(y + sh, h) - y0];
        (part[2] as f64 * part[3] as f64 <= MOST * w as f64 * h as f64).then_some(part)
    }
    /// How many pixels around it what is seen depends on. None: on all of them.
    fn looks_around(&self, plan: &Plan) -> Option<f32> {
        let o = &plan.opts;
        let [Item::Layer(l)] = &plan.items[..] else { return None };
        let Content::Frame { blend: None, .. } = l.content else { return None };
        let still = l.near.is_empty() && l.woven.is_empty() && l.echoes.is_empty() && l.clip.stabilization.is_none() && l.clip.video.f(schemas::clip_video(), cv::MOTION_BLUR, l.local_t) <= 0.0;
        let plain = l.comps.is_empty() && l.mattes.is_empty() && l.sharp.is_none() && l.kept_node.is_none() && l.deep.is_none() && l.stages.is_none() && l.blend == 0 && l.opacity == 1.0;
        let alone = plan.ends.is_none() && !plan.seq.sphere && o.key.is_none() && o.cut.is_none() && o.roi.is_none() && !o.transparent && compose::of_timeline(plan).is_none() && sizing::output_of(&plan.seq, plan.t).is_none();
        if !(still && plain && alone) || fx::enlarge::asked(&l.clip, l.local_t).is_some() {
            return None;
        }
        let (px, k) = (o.h as f32 / 1080.0, o.h as f32 / plan.seq.height.max(1) as f32);
        let mut far = 0.0;
        for f in l.clip.fx.iter().filter(|f| f.enabled) {
            // (on an HDR output some of them work on another picture of it)
            if fx::paint::hdr_out(plan) {
                return None;
            }
            far += around(f, l.local_t)? * px
        }
        let c = self.compile(plan, l, &mut RenderInfo::default());
        for (i, v) in c.graph.iter().flat_map(|g| g.vals.iter().enumerate()) {
            let Val::Work(w, _) = v else { continue };
            // (the network goes by the noise of the whole photo: that has to be known)
            if matches!(w, Work::Denoise(s) if s.nr_net > 0.0 && !fx::nr::known(plan, l, i)) {
                return None;
            }
            far += match w {
                Work::Fx(f) => around(f, l.local_t)? * px,
                Work::Keep | Work::External(..) | Work::Size(..) => return None,
                _ => stages::looks(w, k, o.h),
            }
        }
        Some(far)
    }
}
