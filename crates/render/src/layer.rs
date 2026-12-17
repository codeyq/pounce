//! One layer of the compositing pass: geometry, source binding, colour stages and the draw call.
use crate::compose::Renderer;
use crate::jit::Code;
use crate::stages::Staged;
use crate::*;

/// Source kinds of the layer shader (`FC_KIND`).
pub(crate) mod kind {
    pub const YUV: u32 = 0;
    pub const YUVA: u32 = 1;
    pub const RGBA: u32 = 2;
    /// What is already in the target.
    pub const DST: u32 = 4;
    /// Node images of a multi-pass grade.
    pub const NODE: u32 = 5;
    /// Processed copy of the target.
    pub const SNAP: u32 = 6;
    /// The same that was moved: with how much of every point it covers.
    pub const MOVED: u32 = 7;
}
/// Switches of the layer shader (`FC_BITS`).
pub(crate) mod bit {
    /// Source space -> node space.
    pub const CONVERT: u32 = 1;
    pub const LOOK: u32 = 2;
    pub const NODES: u32 = 4;
    /// The layer covers the frame exactly.
    pub const IDENTITY: u32 = 8;
    /// LUT output space -> output space.
    pub const LUT_OUT: u32 = 32;
    /// Mix with a second frame.
    pub const SECOND: u32 = 64;
    /// Transform motion blur.
    pub const MOTION: u32 = 128;
    pub const DISTORT: u32 = 256;
    /// Coverage is stored with the node image.
    pub const COVER: u32 = 512;
    /// The node graph provides alpha.
    pub const ALPHA: u32 = 1024;
    /// Stabilised: sampled through `Setup::steady`.
    pub const STEADY: u32 = 2048;
    /// Stabilised by turns that were recorded, through a lens or by columns.
    pub const TURNED: u32 = 524288;
    /// Display light goes into a scene-referred output.
    pub const INVERSE: u32 = 4096;
    /// The look is applied to an HDR output.
    pub const LOOK_HDR: u32 = 8192;
    /// The target holds half floats.
    pub const HALF: u32 = 16384;
    /// A crop that stays in the frame (`LayerU::stay`).
    pub const STAYS: u32 = 32768;
    /// The light of the source is compressed into AP1.
    pub const COMPRESS: u32 = 131072;
    /// The rendering is ACES 2.0.
    pub const ACES: u32 = 65536;
    /// The rendering is a view of an OpenColorIO configuration.
    pub const OCIO: u32 = 262144;
    /// The rendering keeps the hue of colourful light.
    pub const VIVID: u32 = 1048576;
    /// And blue goes to white later (`DrtParams::late_blue`).
    pub const LATE_BLUE: u32 = 2097152;
}
/// Sampling patterns of the layer shader besides n×n boxes (`FC_TAPS`).
pub(crate) mod taps {
    pub const NEAREST: u32 = 0;
    pub const BICUBIC: u32 = 100;
    pub const LANCZOS: u32 = 101;
    /// + samples per quarter of an axis.
    pub const REDUCED: u32 = 110;
    /// + brightness as light.
    pub const LIGHT: u32 = 10;
    pub const ADAPTIVE: u32 = 200;
}
/// First of the blend modes that cut what is below (stencil alpha, stencil luma).
pub(crate) const STENCIL: u32 = 23;
const ALPHA_OPAQUE: u32 = 0;
const ALPHA_STRAIGHT: u32 = 1;
const ALPHA_PREMULTIPLIED: u32 = 2;

/// Where a layer's pixels come from once prepared.
pub(crate) enum Src {
    Yuv(FrameRef),
    /// `of`: what it is a part of, x, y, width and height in its texels (what lies outside is clear; only where a picture fills the frame as it is).
    Rgba { tex: Tex, premul: bool, opaque: bool, of: Option<[i32; 4]> },
    Dst,
}
pub(crate) struct Prepared {
    pub src: Src,
    /// Display size of the source.
    pub sw: f64,
    pub sh: f64,
    /// Frame to mix with and its weight.
    pub second: Option<(FrameRef, f32)>,
    /// A picture made between two source frames: their indices and how far it is from the first.
    pub between: Option<(i64, i64, f32)>,
    /// What is drawn instead when the source does not lie pixel on pixel.
    pub linear: Option<crate::resample::Linear>,
    /// How it is sampled where it does not lie pixel on pixel.
    pub reading: Option<crate::resample::Reading>,
    /// What it is stabilised with, as soon as it was asked for.
    pub steady: OnceLock<Option<pn_vision::stabilize::Look>>,
}
impl Prepared {
    pub fn rgba(tex: Tex, premul: bool, opaque: bool, sw: f64, sh: f64) -> Prepared {
        Prepared {
            src: Src::Rgba { tex, premul, opaque, of: None },
            sw,
            sh,
            second: None,
            between: None,
            linear: None,
            reading: None,
            steady: OnceLock::new(),
        }
    }
    pub fn frame(f: FrameRef, sw: f64, sh: f64) -> Prepared {
        Prepared { src: Src::Yuv(f), sw, sh, second: None, between: None, linear: None, reading: None, steady: OnceLock::new() }
    }
    /// The target itself, at the size of the sequence.
    pub fn dst(plan: &Plan) -> Prepared {
        let (sw, sh) = (plan.seq.width as f64, plan.seq.height as f64);
        Prepared { src: Src::Dst, sw, sh, second: None, between: None, linear: None, reading: None, steady: OnceLock::new() }
    }
    /// A picture of the whole frame.
    pub fn picture(plan: &Plan, tex: Tex) -> Prepared {
        if let Some(c) = plan.opts.cut.filter(|c| (tex.width(), tex.height()) == (c[2], c[3])) {
            return Prepared::part(plan, tex, [c[0], c[1]]);
        }
        Prepared::rgba(tex, true, false, plan.seq.width as f64, plan.seq.height as f64)
    }
    /// A part of a picture of the whole frame, which begins at this pixel; around it there is nothing.
    pub fn part(plan: &Plan, tex: Tex, at: [u32; 2]) -> Prepared {
        let of = Some([-(at[0] as i32), -(at[1] as i32), plan.opts.w as i32, plan.opts.h as i32]);
        let (sw, sh) = (plan.seq.width as f64, plan.seq.height as f64);
        Prepared { src: Src::Rgba { tex: tex.clone(), premul: true, opaque: false, of }, ..Prepared::rgba(tex, true, false, sw, sh) }
    }
    /// Stored pixels per display pixel (below 1: proxies, pictures rendered at preview size).
    fn density(&self) -> f64 {
        let (w, h) = match &self.src {
            Src::Yuv(f) => (f.crop[2] as f64, f.crop[3] as f64),
            Src::Rgba { tex, of, .. } => of.map_or((tex.width() as f64, tex.height() as f64), |r| (r[2] as f64, r[3] as f64)),
            Src::Dst => return 1.0,
        };
        (w * h / (self.sw * self.sh).max(1.0)).sqrt()
    }
}
/// A layer's part of the compositing pass, independent of its node program.
#[derive(Clone)]
pub(crate) struct Setup {
    pub u: LayerU,
    pub kind: u32,
    pub taps: u32,
    pub out_kind: u32,
    pub bits: u32,
    /// Planes of the frame, then (from slot 3) planes of the frame it is mixed with.
    pub tex: Vec<Tex>,
    pub cam: Option<Tex>,
    pub look: Option<Tex>,
    /// What a rendering by ACES 2.0 reads.
    pub aces: Option<Arc<pn_color::aces2::Aces2>>,
    pub ocio: Option<Arc<crate::ocio::Program>>,
    pub scissor: [u32; 4],
    /// Homographies of transform motion blur.
    pub path: Vec<M3>,
    /// Homographies of a stabilised source.
    pub steady: Vec<M3>,
    /// Weights of a reduction.
    pub reduce: Arc<[[f32; 2]]>,
    /// False: drawn with the last stabilisation, while the one it should have is being made.
    pub settled: bool,
    /// The source is not opaque everywhere.
    pub alpha: bool,
    pub warnings: Vec<String>,
}
impl Setup {
    pub fn new(ow: u32, oh: u32) -> Setup {
        let mut u: LayerU = bytemuck::Zeroable::zeroed();
        u.out_size = [ow as f32, oh as f32, 1.0 / ow as f32, 1.0 / oh as f32];
        u.crop = [0.0, 0.0, 1.0, 1.0];
        u.cubic = [-0.5, 0.0, 0.0, 0.0];
        u.yuv = Mat3::ID.msl();
        Setup {
            u,
            kind: kind::DST,
            taps: 1,
            out_kind: 0,
            bits: 0,
            tex: vec![],
            cam: None,
            look: None,
            aces: None,
            ocio: None,
            scissor: [0, 0, ow, oh],
            path: vec![],
            steady: vec![],
            reduce: Arc::new([]),
            settled: true,
            alpha: false,
            warnings: vec![],
        }
    }
    /// A layer that covers nothing of the frame.
    pub fn nowhere(ow: u32, oh: u32) -> Setup {
        Setup { kind: kind::RGBA, tex: vec![fx::dummy2()], ..Setup::new(ow, oh) }
    }
    /// Drawn into a picture of this part of the frame. None: it does not lie in it.
    fn within(mut self, [x, y, w, h]: [u32; 4]) -> Option<Setup> {
        let s = self.scissor;
        let (x0, y0, x1, y1) = (s[0].max(x), s[1].max(y), (s[0] + s[2]).min(x + w), (s[1] + s[3]).min(y + h));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        self.scissor = [x0 - x, y0 - y, x1 - x0, y1 - y0];
        (self.u.stay_soft[2], self.u.stay_soft[3]) = (x as f32, y as f32);
        Some(self)
    }
    /// Stops before the output stage: the picture stays in node space.
    pub fn unshown(&mut self) {
        self.out_kind = 0;
        self.bits &= !(bit::LOOK | bit::LUT_OUT | bit::INVERSE | bit::ACES | bit::VIVID | bit::LATE_BLUE);
        (self.cam, self.look, self.aces, self.ocio) = (None, None, None, None)
    }
    /// Transform, crop, distortion, motion blur, sampling. False: nothing visible.
    pub fn place(&mut self, plan: &Plan, l: &Layer, p: &Prepared) -> bool {
        let (s, lt, u) = (schemas::clip_video(), l.local_t, &mut self.u);
        let (ow, oh) = (self.scissor[2], self.scissor[3]);
        let geo = geometry(&l.clip, lt, p.sw, p.sh, &plan.seq, ow, oh);
        if geo.size.0 < 1e-3 || geo.size.1 < 1e-3 {
            return false;
        }
        let mut bounds = geo.bounds;
        u.dst2src = geo.inv.msl();
        u.layer_size = [geo.size.0 as f32, geo.size.1 as f32, (geo.size.0 / geo.size.1) as f32, l.pipeline.look_mix];
        let crop = l.clip.video.get(s, cv::CROP, lt);
        let stays = l.clip.video.b(s, cv::CROP_STAYS, lt);
        if crop != [0.0; 4] {
            // crop pixels are timeline pixels of the layer before its transform
            let mut fit = Clip::default();
            let _ = fit.video.set_f(s, "fit", plan.seq.scaling_of(&l.clip, lt) as f32);
            let fit = geometry(&fit, Time::ZERO, p.sw, p.sh, &plan.seq, plan.seq.width, plan.seq.height);
            let (w, h) = (fit.size.0 as f32, fit.size.1 as f32);
            if stays {
                // where the cropped picture lies before its transform, in pixels of the output
                let (fw, fh) = (plan.seq.width.max(1) as f32, plan.seq.height.max(1) as f32);
                let (kx, ky, x, y) = (ow as f32 / fw, oh as f32 / fh, (fw - w) * 0.5, (fh - h) * 0.5);
                u.stay = [(x + crop[0]) * kx, (y + crop[2]) * ky, (x + w - crop[1]) * kx, (y + h - crop[3]) * ky];
                self.bits |= bit::STAYS
            } else {
                u.crop = [crop[0] / w, crop[2] / h, 1.0 - crop[1] / w, 1.0 - crop[3] / h];
            }
        }
        let soft = l.clip.video.f(s, cv::CROP_SOFT, lt) * ow as f32 / plan.seq.width.max(1) as f32;
        if self.bits & bit::STAYS != 0 { u.stay_soft[0] = soft } else { u.misc[2] = soft }
        if geo.identity && crop == [0.0; 4] && soft <= 0.0 {
            self.bits |= bit::IDENTITY
        }
        // positive = barrel; pincushion pulls the corners of the picture outside its rectangle (`pn_vision::lens::Model`; `layer_point` of layer.metal)
        let lens = pn_vision::lens::Model::of_clip(&l.clip, lt);
        if !lens.is_none() {
            self.bits = (self.bits | bit::DISTORT) & !bit::IDENTITY;
            // (the second term: the bits of a float, in a place that nothing else of a layer uses)
            (u.ext[1], u.strip[2]) = (lens.k1 as f32, (lens.k2 as f32).to_bits());
            if lens.k1 < 0.0 || lens.k2 < 0.0 {
                bounds = [0.0, 0.0, ow as f64, oh as f64]
            }
        }
        if !matches!(p.src, Src::Dst) {
            self.path = motion_path(plan, l, p, ow, oh, &mut bounds);
        }
        if !self.path.is_empty() {
            self.bits = (self.bits | bit::MOTION) & !bit::IDENTITY;
            u.ext2[0] = self.path.len() as u32 - 1;
            self.alpha = true
        }
        match crate::steady::of(plan, l, p) {
            Some(Ok(s)) => {
                self.settled &= s.settled;
                if !s.measured {
                    let why =
                        "stabilisation: a frame was not measured (a transition reaches further than that): stabilize op=analyze again";
                    self.warnings.push(why.into())
                }
                self.warnings.extend(s.why);
                if !s.rows.is_empty() {
                    self.bits = (self.bits | bit::STEADY | if s.turned { bit::TURNED } else { 0 }) & !bit::IDENTITY;
                    u.flags[0] = s.per_frame;
                    u.stay_soft[1] = s.sized.unwrap_or(0.0) as f32;
                    self.steady = s.rows
                }
            }
            Some(Err(e)) => self.warnings.push(format!("{e:#}")),
            None => {}
        }
        let pad = u.misc[2] as f64 + 2.0;
        let (x0, y0) = ((bounds[0] - pad).max(0.0) as u32, (bounds[1] - pad).max(0.0) as u32);
        let (x1, y1) = ((bounds[2] + pad).clamp(0.0, ow as f64) as u32, (bounds[3] + pad).clamp(0.0, oh as f64) as u32);
        if x1 <= x0 || y1 <= y0 {
            return false;
        }
        self.scissor = [x0, y0, x1 - x0, y1 - y0];
        if let Src::Rgba { tex, of: Some([x, y, ..]), .. } = &p.src {
            // no more than the part that there is
            let cut = |from: u32, to: u32, at: i32, n: u32| (from.max(-at as u32), to.min((n as i32 - at) as u32));
            let ((x0, x1), (y0, y1)) = (cut(x0, x1, *x, tex.width()), cut(y0, y1, *y, tex.height()));
            if x1 <= x0 || y1 <= y0 {
                return false;
            }
            self.scissor = [x0, y0, x1 - x0, y1 - y0]
        }
        match &p.reading {
            Some(r) => {
                self.taps = r.taps;
                u.cubic = [r.cubic[0], r.cubic[1], 0.0, 0.0];
                self.reduce = r.table.clone()
            }
            None => self.taps = sampling(plan, l, &geo, p),
        }
        true
    }
    /// Planes, matrices and alpha of the source.
    fn bind(&mut self, l: &Layer, p: &Prepared) {
        let u = &mut self.u;
        if !matches!(p.src, Src::Dst) {
            let s = Planes::of(l, &p.src);
            let (tw, th) = (s.tex[0].width() as f32, s.tex[0].height() as f32);
            let [x, y, w, h] = s.rect.map(|v| v as f32);
            self.kind = s.kind;
            (u.yuv, u.yuv_off, u.flags[2]) = (s.yuv, s.yuv_off, s.alpha);
            u.src_rect = [x / tw, y / th, w / tw, h / th];
            u.chroma = [u.src_rect[0] + s.chroma[0], u.src_rect[1] + s.chroma[1], u.src_rect[2], u.src_rect[3]];
            u.flags[1] = orientation_of(l, p);
            (u.ext[2], u.ext[3]) = (w, h);
            self.tex = s.tex;
        }
        if let Some((g, mix)) = &p.second {
            self.tex.resize(3, fx::dummy2());
            self.tex.extend(g.planes.iter().cloned());
            self.bits |= bit::SECOND;
            u.ext[0] = *mix
        }
        if let Some(x) = &p.linear {
            let (tw, th) = (x.tex.width() as f32, x.tex.height() as f32);
            self.kind = kind::RGBA;
            self.tex = vec![x.tex.clone()];
            if let Some(t) = &x.second {
                self.tex.resize(3, fx::dummy2());
                self.tex.push(t.clone())
            }
            u.src_rect = x.rect;
            u.flags[2] = if x.opaque { ALPHA_OPAQUE } else { ALPHA_PREMULTIPLIED };
            (u.ext[2], u.ext[3]) = (tw, th)
        }
        if u.flags[1] & 1 == 1 {
            u.ext.swap(2, 3)
        }
        self.alpha |= u.flags[2] != ALPHA_OPAQUE;
    }
    /// Source space -> node space -> output space.
    fn color(&mut self, plan: &Plan, l: &Layer, p: &Prepared) {
        let (st, u) = (plan.stages(l), &mut self.u);
        let exposure = l.media.as_ref().map_or(0.0, |m| m.exposure);
        u.misc[0] = 2f32.powf(exposure);
        u.misc[3] = l.pipeline.lut_mix;
        u.src_tf = l.src_space.tf.into();
        u.node_tf = st.node.tf.into();
        u.src_to_node = Mat3::ID.msl();
        if p.linear.is_some() {
            u.src_tf = Transfer::Linear.into();
            if !st.convert {
                u.node_tf = encoding(plan, l).tf.into()
            }
        }
        if st.convert || p.linear.is_some() || (exposure != 0.0 && l.stages.is_none() && !matches!(p.src, Src::Dst)) {
            self.bits |= bit::CONVERT;
        }
        if st.convert {
            u.src_to_node = l.src_space.gamut.to(st.node.gamut).msl()
        }
        if plan.compresses(l) {
            self.bits |= bit::CONVERT | bit::COMPRESS;
            u.src_to_node = l.src_space.gamut.to(Gamut::Ap1).msl();
            u.ap_to_node = Gamut::Ap1.to(if st.convert { st.node.gamut } else { l.src_space.gamut }).msl()
        }
        u.node_to_out = st.node.gamut.to(Gamut::Rec709).msl(); // reference of hue/sat/lum keys
        u.drt = plan.converted(l, st.node.gamut);
        if let Some(a) = plan.above(l) {
            // (light of a photograph that is not rendered: what its file has above white, or a person lifted there)
            (u.drt.power[1], u.drt.hlg_inv_gamma) = (1.0, a)
        }
        let mut aces = None;
        let mut rendering = || {
            let p = plan.rendering_of(l, st.node.gamut);
            aces = p.aces.clone();
            DrtU::new(&p)
        };
        // display light on its way into a scene-referred output
        let mut shown = None;
        self.out_kind = match st.out {
            OutStage::None => 0,
            OutStage::Convert => {
                shown = Some(l.src_space);
                3
            }
            OutStage::Drt => {
                match plan.ocio(st.node.gamut) {
                    Some(Ok(p)) => {
                        u.drt = p.uniform();
                        self.bits |= bit::OCIO;
                        self.ocio = Some(p)
                    }
                    other => {
                        if let Some(Err(e)) = other {
                            self.warnings.push(format!("OpenColorIO: {e}"))
                        }
                        u.drt = rendering()
                    }
                }
                1
            }
            OutStage::Lut { out } => match luts::LutStore::global().texture(&luts::for_light(&l.pipeline.lut, l.media.as_deref())) {
                Ok(t) => {
                    self.cam = Some(t);
                    u.out_tf = out.tf.into();
                    let k = plan.white_gain(out);
                    u.lut_to_out = out.gamut.to(plan.out.gamut).mul(&Mat3::diag(k, k, k)).msl();
                    if plan.rendered(l.src_space) {
                        u.drt = rendering()
                    }
                    if out != plan.out {
                        self.bits |= bit::LUT_OUT;
                        shown = Some(out)
                    }
                    2
                }
                Err(e) => {
                    self.warnings.push(format!("LUT {}: {e:#}", l.pipeline.lut));
                    shown = Some(l.src_space);
                    3
                }
            },
        };
        if let Some((from, (p, k))) = shown.and_then(|s| Some((s, plan.inverse(s)?))) {
            let m = |g: Gamut| g.to(from.gamut).mul(&Mat3::diag(k, k, k)).msl();
            self.bits |= bit::INVERSE;
            let mut d = DrtU { to_display: m(st.node.gamut), out_tf: plan.out.tf.into(), mode: 0, light: light::DISPLAY, ..DrtU::new(&p) };
            if self.out_kind == 2 && plan.inverse(l.src_space).is_none() {
                // the managed picture that a partial LUT is mixed with is scene light already
                (d.to_display, d.light) = (st.node.gamut.to(plan.out.gamut).msl(), light::CODED)
            }
            u.drt = d;
            u.lut_to_out = m(from.gamut);
            u.from_display = p.to_display.inverse().msl();
            aces = p.aces.clone()
        }
        if aces.is_some() {
            self.bits |= bit::ACES;
            self.aces = aces
        }
        if u.drt.mode == 4 {
            self.bits |= if plan.late_blue(l) { bit::VIVID | bit::LATE_BLUE } else { bit::VIVID }
        }
        let keyed = plan.opts.key.is_some_and(|k| k.0 == l.clip.id);
        if !l.pipeline.look.is_empty() && !plan.opts.raw && !keyed && l.media.is_some() {
            match luts::LutStore::global().texture(&l.pipeline.look) {
                _ if plan.scene_out() => {
                    self.warnings.push(format!("look {}: looks are made for displays, not for this output", l.pipeline.look))
                }
                Ok(t) => {
                    self.look = Some(t);
                    self.bits |= bit::LOOK;
                    if is_hdr(plan.out) {
                        let white = plan.white_gain(space("rec709"));
                        let hdr = |k: f64, m: Mat3| m.mul(&Mat3::diag(k, k, k)).msl();
                        self.bits |= bit::LOOK_HDR;
                        u.look_in = hdr(1.0 / white, plan.out.gamut.to(Gamut::Rec709));
                        u.look_out = hdr(white, Gamut::Rec709.to(plan.out.gamut));
                    }
                }
                Err(e) => self.warnings.push(format!("look {}: {e:#}", l.pipeline.look)),
            }
        }
    }
    pub fn constants(&self, blend: u32) -> [(u32, Const); 7] {
        [
            (0, Const::Uint(self.kind)),
            (1, Const::Uint(self.taps)),
            (2, Const::Uint(self.out_kind)),
            (3, Const::Uint(blend)),
            (4, Const::Uint(self.u.src_tf.kind)),
            (5, Const::Uint(self.u.node_tf.kind)),
            (6, Const::Uint(self.bits)),
        ]
    }
}
/// Reading of sources that were not resampled: pixel on pixel, or a draft.
fn sampling(plan: &Plan, l: &Layer, geo: &Geometry, p: &Prepared) -> u32 {
    if l.clip.video.i(schemas::clip_video(), cv::FILTER, l.local_t) == 4 {
        return taps::NEAREST;
    }
    // source pixels per output pixel
    let rate = (p.sw / geo.size.0.max(1e-6)).max(p.sh / geo.size.1.max(1e-6)) * p.density();
    if plan.opts.quality == Quality::Draft && rate > 3.0 { 2 } else { 1 }
}
/// Transform motion blur spreads the layer.
pub(crate) fn moves(plan: &Plan, l: &Layer, p: &Prepared, ow: u32, oh: u32) -> bool {
    !motion_path(plan, l, p, ow, oh, &mut [0.0; 4]).is_empty()
}
/// Frames with alpha whose colour is not weighted by it.
pub(crate) fn straight(f: &pn_media::VideoFrame) -> bool {
    match f.layout {
        Layout::BiPlanarAlpha { .. } => !f.color.premultiplied,
        Layout::Rgba => true,
        _ => false,
    }
}
/// How the source is turned (`orient` in layer.metal): quarter turns, + 4 mirrored.
pub(crate) fn orientation_of(l: &Layer, p: &Prepared) -> u32 {
    let Src::Yuv(_) = p.src else { return 0 };
    let video = l.media.as_ref().and_then(|m| m.info.video.get(l.clip.stream as usize).or(m.info.video.first()));
    let code = |rotation: u16, mirrored: bool| ((rotation as u32 / 90) % 4) | ((mirrored as u32) << 2);
    let Some(v) = video else { return 0 };
    let own = code(v.rotation, v.mirrored);
    let Some((f, t)) = l.stand_in.as_deref().and_then(|f| Some((f, pn_media::turned(f)?))) else { return own };
    // how the item's own file lies: without the turns of a person
    let turn = l.media.as_ref().map_or(0, |m| m.decode.turn);
    let (w, h) = if turn % 180 == 90 { (v.height, v.width) } else { (v.width, v.height) };
    if stored_alike(f, &t, (v.rotation + 360 - turn) % 360, w, h) { own } else { code(t.rotation + turn, t.mirrored) }
}
/// Whether the pictures of a file that stands in for another (which is turned by so much, to this size) lie in it as in that one, although it does not
/// say that they are to be turned. What is made here, and what most programs make, is upright; the small files that cameras write beside theirs are the
/// same pictures as those.
fn stored_alike(file: &str, by: &pn_media::Turned, rotation: u16, w: u32, h: u32) -> bool {
    if by.rotation != 0 || by.mirrored {
        return false;
    }
    if file.rsplit('.').next().is_some_and(|e| e.eq_ignore_ascii_case("lrf") || e.eq_ignore_ascii_case("lrv")) {
        return true;
    }
    // sideways, by its shape
    let shape = |w: u32, h: u32| (w.max(1) as f64 / h.max(1) as f64).ln();
    let (own, upright) = (shape(by.width, by.height), shape(w, h));
    rotation % 180 == 90 && (own + upright).abs() < (own - upright).abs()
}
/// What the pixels of a layer's source are encoded in.
pub(crate) fn encoding(plan: &Plan, l: &Layer) -> ColorSpace {
    let st = plan.stages(l);
    match l.content {
        Content::Nested(_) => plan.out,
        Content::Title if !st.convert && st.out == OutStage::None => plan.out,
        _ => l.src_space,
    }
}
/// How a source is stored.
pub(crate) struct Planes {
    pub kind: u32,
    pub tex: Vec<Tex>,
    /// The picture within the planes: x, y, width, height in luma texels.
    pub rect: [i32; 4],
    pub yuv: M3,
    pub yuv_off: [f32; 4],
    /// Offset of the chroma planes (texture coordinates).
    pub chroma: [f32; 4],
    pub alpha: u32,
}
impl Planes {
    pub fn of(l: &Layer, src: &Src) -> Planes {
        let mut s = Planes {
            kind: kind::RGBA,
            tex: vec![],
            rect: [0; 4],
            yuv: Mat3::ID.msl(),
            yuv_off: [0.0; 4],
            chroma: [0.0; 4],
            alpha: ALPHA_OPAQUE,
        };
        match src {
            Src::Yuv(f) => {
                s.tex = f.planes.clone();
                s.rect = f.crop.map(|v| v.round() as i32);
                let full = l.media.as_ref().and_then(|m| m.full_range()).unwrap_or(f.color.full_range);
                match f.layout {
                    Layout::BiPlanar { chroma_w, chroma_h, bits } | Layout::BiPlanarAlpha { chroma_w, chroma_h, bits } => {
                        let alpha = matches!(f.layout, Layout::BiPlanarAlpha { .. });
                        s.kind = if alpha { kind::YUVA } else { kind::YUV };
                        // codes that the decoder laid out as video range at the top of 16 bits and that are read as full range, because somebody
                        // said so, are codes of the stream's own depth (a decoder of full range lays its largest code at the largest of 16 bits)
                        let bits = match l.media.as_ref().and_then(|m| m.info.video.first()) {
                            Some(v) if full && !f.color.full_range && bits == 16 && (9..16).contains(&v.bit_depth) => v.bit_depth,
                            _ => bits,
                        };
                        let (m, off, scale) = yuv_matrix(f.color.matrix, full, bits);
                        s.yuv = m.msl();
                        s.yuv_off = [off[0] as f32, off[1] as f32, off[2] as f32, scale as f32];
                        if chroma_w == 2 && f.color.siting != 1 {
                            s.chroma[0] = 0.25 / s.tex[1].width() as f32
                        }
                        if chroma_h == 2 && f.color.siting == 2 {
                            s.chroma[1] = 0.25 / s.tex[1].height() as f32
                        }
                        s.alpha = match (alpha, f.color.premultiplied) {
                            (false, _) => ALPHA_OPAQUE,
                            (true, false) => ALPHA_STRAIGHT,
                            (true, true) => ALPHA_PREMULTIPLIED,
                        };
                    }
                    Layout::Rgba => s.alpha = ALPHA_STRAIGHT,
                    Layout::Bayer { .. } => {}
                }
                // what was chosen about a channel that is there
                if s.alpha != ALPHA_OPAQUE {
                    s.alpha = match l.media.as_ref().map(|m| m.decode.alpha) {
                        None | Some(AlphaMode::Auto) => s.alpha,
                        Some(AlphaMode::Ignore) => ALPHA_OPAQUE,
                        Some(AlphaMode::Straight) => ALPHA_STRAIGHT,
                        Some(AlphaMode::Premultiplied) => ALPHA_PREMULTIPLIED,
                    };
                    if s.alpha == ALPHA_OPAQUE && s.kind == kind::YUVA {
                        s.kind = kind::YUV
                    }
                }
            }
            Src::Rgba { tex, premul, opaque, of } => {
                s.tex = vec![tex.clone()];
                s.rect = of.unwrap_or([0, 0, tex.width() as i32, tex.height() as i32]);
                s.alpha = match (opaque, premul) {
                    (true, _) => ALPHA_OPAQUE,
                    (false, true) => ALPHA_PREMULTIPLIED,
                    (false, false) => ALPHA_STRAIGHT,
                };
            }
            Src::Dst => {}
        }
        s
    }
}
/// Output-to-layer homographies over the shutter interval of an animated transform (n + 1 for n segments); widens `bounds`. Empty: no motion.
/// The picture of a layer that fills the frame is not where it was.
pub(crate) fn elsewhere(plan: &Plan, l: &Layer, w: u32, h: u32) -> bool {
    let (sw, sh) = (plan.seq.width as f64, plan.seq.height as f64);
    let at = Prepared::dst(plan);
    !geometry(&l.clip, l.local_t, sw, sh, &plan.seq, w, h).identity
        || !pn_vision::lens::Model::of_clip(&l.clip, l.local_t).is_none()
        // (around, in a picture of everything)
        || l.clip.video.i(schemas::clip_video(), cv::SPHERE, l.local_t) != 0
        || !motion_path(plan, l, &at, w, h, &mut [0.0, 0.0, w as f64, h as f64]).is_empty()
}
fn motion_path(plan: &Plan, l: &Layer, p: &Prepared, ow: u32, oh: u32, bounds: &mut [f64; 4]) -> Vec<M3> {
    let amount = l.clip.video.f(schemas::clip_video(), cv::MOTION_BLUR, l.local_t);
    if amount <= 0.0 || !["position", "zoom", "rotation", "anchor", "pitch", "yaw"].iter().any(|k| l.clip.video.animated(k)) {
        return vec![];
    }
    let shutter = plan.seq.rate.frame_dur().mul_f64(amount as f64);
    let at = |x: f64| geometry(&l.clip, l.local_t + shutter.mul_f64(x - 0.5), p.sw, p.sh, &plan.seq, ow, oh);
    let corners = |g: &Geometry| {
        let m = g.inv.inverse();
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(u, v)| {
            let h = m.apply([u, v, 1.0]);
            let w = if h[2].abs() < 1e-3 { 1e-3 } else { h[2] };
            [h[0] / w, h[1] / w]
        })
    };
    let probe: Vec<[[f64; 2]; 4]> = (0..=4).map(|i| corners(&at(i as f64 / 4.0))).collect();
    let dist = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let travel = (0..4).map(|c| probe.windows(2).map(|w| dist(w[0][c], w[1][c])).sum::<f64>()).fold(0.0, f64::max);
    if travel < 0.25 {
        return vec![];
    }
    let cap = match plan.opts.quality {
        Quality::Draft => 12.0,
        Quality::Normal => 32.0,
        Quality::High => 64.0,
    };
    let n = (travel / 1.25).ceil().clamp(4.0, cap) as usize;
    let mut path = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let g = at(i as f64 / n as f64);
        *bounds = [bounds[0].min(g.bounds[0]), bounds[1].min(g.bounds[1]), bounds[2].max(g.bounds[2]), bounds[3].max(g.bounds[3])];
        path.push(g.inv.msl());
    }
    path
}
pub(crate) fn pipeline(lib: &Lib, constants: &[(u32, Const)], f: Fmt) -> Result<RenderPso> {
    gpu().render_pipeline(lib, &PipelineDesc { vs: "full_vs", fs: "layer_fs", color: &[f], blend: Blend::None, constants })
}
/// Identity of a pipeline apart from its shader library.
pub(crate) fn variant(function: &str, constants: &[(u32, Const)], more: u64) -> u64 {
    let bits = |c: Const| match c {
        Const::Bool(b) => b as u32,
        Const::Int(i) => i as u32,
        Const::Uint(u) => u,
        Const::Float(f) => f.to_bits(),
    };
    constants.iter().fold(hash64(function.as_bytes(), more), |h, (i, c)| hash64(&[*i, bits(*c)].map(u32::to_le_bytes).concat(), h))
}
impl Renderer {
    /// Pipelines of ordinary layers: whole-frame video of common cameras at full size and usual reductions.
    pub(crate) fn warm(&self) -> Result<()> {
        self.ext_lib()?;
        self.warm_mattes()?;
        self.warm_for(Project::for_new())
    }
    /// The same as films of before are rendered.
    pub(crate) fn warm_older(&self) -> Result<()> {
        self.warm_for(Project::default())
    }
    fn warm_for(&self, p: Project) -> Result<()> {
        let s = Arc::new(Sequence::default());
        let plan = Plan::build(&Arc::new(p), &s, Time::ZERO, &RenderOpts::new(s.width, s.height));
        let p = Prepared::dst(&plan);
        for id in ["rec709", "nlog", "slog3-sgamut3cine", "dlogm", "dlog2", "applelog"] {
            let l = Layer { content: Content::Offline, src_space: space(id), ..Layer::flat(&plan) };
            for (kind, taps, p) in
                [(kind::YUV, 1, &p), (kind::YUV, 2, &p), (kind::YUV, taps::REDUCED + taps::LIGHT + 1, &p), (kind::YUV, taps::BICUBIC, &p)]
            {
                let mut set = Setup::new(s.width, s.height);
                (set.kind, set.taps, set.bits) = (kind, taps, bit::IDENTITY | bit::HALF);
                set.color(&plan, &l, p);
                pipeline(self.lib(), &set.constants(0), fmt::RGBA16F)?;
                set.bits |= bit::NODES;
                pipeline(self.lib(), &set.constants(0), fmt::RGBA16F)?;
                // the same without its output stage, as effects and transitions see it
                for nodes in [0, bit::NODES] {
                    let mut set = Setup::new(s.width, s.height);
                    (set.kind, set.taps, set.bits) = (kind, taps, bit::IDENTITY | bit::HALF | nodes);
                    set.color(&plan, &l, p);
                    set.unshown();
                    pipeline(self.lib(), &set.constants(0), fmt::RGBA16F)?;
                }
            }
            // and its output stage on the picture that is left of it
            let target = gpu().main.texture(4, 4, fmt::RGBA16F);
            let pic = Prepared::picture(&plan, target.clone());
            if let Some(set) = self.setup(&plan, &Layer::unshown(&plan, &l), &pic, s.width, s.height) {
                self.drawable(&plan, set, Program::none(), 1.0, 0, target.format(), &mut RenderInfo::default())?;
            }
        }
        Ok(())
    }
    /// Everything of a layer's draw except its node program. None: nothing visible.
    pub(crate) fn setup(&self, plan: &Plan, l: &Layer, p: &Prepared, ow: u32, oh: u32) -> Option<Setup> {
        let mut s = Setup::new(ow, oh);
        if !s.place(plan, l, p) {
            return None;
        }
        s.bind(l, p);
        s.color(plan, l, p);
        match plan.opts.cut.filter(|_| (ow, oh) == (plan.opts.w, plan.opts.h)) {
            Some(c) => s.within(c),
            None => Some(s),
        }
    }
    pub(crate) fn drawable(
        &self,
        plan: &Plan,
        mut set: Setup,
        program: Program,
        opacity: f32,
        blend: u32,
        format: Fmt,
        info: &mut RenderInfo,
    ) -> Result<LayerDraw> {
        let (ops, sig, imgs, ext) = match &program {
            Program::Fused(c) => (c.ops.clone(), c.sig, vec![], c.ext()),
            Program::Staged(s) => (s.stage.ops.clone(), s.stage.sig(), s.imgs.clone(), true),
        };
        set.u.misc[1] = opacity;
        if !ops.is_empty() {
            set.bits |= bit::NODES;
            set.u.flags[3] = ops.len() as u32
        }
        if let Program::Staged(s) = &program {
            (set.kind, set.tex) = (kind::NODE, vec![]);
            set.bits &= !(bit::CONVERT | bit::SECOND);
            (set.u.ext2[2], set.u.strip[1]) = (s.alpha_slot, s.alpha_alone as u32);
            if set.bits & bit::MOTION != 0 {
                set.bits = (set.bits & !bit::MOTION) | bit::COVER
            }
        }
        if program.compiled().alpha && !ops.is_empty() {
            set.bits |= bit::ALPHA
        }
        if format == fmt::RGBA16F {
            set.bits |= bit::HALF
        }
        set.u.kinds = [set.kind, set.taps, blend, set.out_kind];
        let constants = set.constants(blend);
        let variant = variant("layer", &constants, format.0 as u64);
        let shapes = program.compiled().shapes(&ops);
        let code = Code { sig, ops: &ops, shapes: &shapes, stores: &[], ext };
        if sig != 0 && plan.opts.exact {
            self.way(crate::jit::Way { variant, constants: constants.to_vec(), format })
        }
        let pso = self.pipeline_of(code, variant, plan.opts.exact, info, move |lib| pipeline(lib, &constants, format))?;
        info.warnings.append(&mut set.warnings);
        info.complete &= set.settled;
        Ok(LayerDraw { pso, set, program, ops, imgs, ext })
    }
}
/// The node program of a draw.
pub(crate) enum Program {
    Fused(grade::Compiled),
    Staged(Staged),
}
impl Program {
    pub fn none() -> Program {
        Program::Fused(grade::Compiled::default())
    }
    fn compiled(&self) -> &grade::Compiled {
        match self {
            Program::Fused(c) => c,
            Program::Staged(s) => &s.comp,
        }
    }
}
/// A layer ready to be drawn into the compositing pass.
pub(crate) struct LayerDraw {
    pso: RenderPso,
    set: Setup,
    program: Program,
    ops: Vec<[u32; 4]>,
    imgs: Vec<Tex>,
    ext: bool,
}
impl LayerDraw {
    pub fn encode(&self, e: &mut RenderEnc) {
        self.encode_as(e, self.set.u, self.set.scissor)
    }
    /// The same into a picture of some rows of the target alone, from this one on, and of so many: bit for bit what they are in the whole one. (The first is an even one: how
    /// fast a value changes from pixel to pixel is worked out in squares of two by two.)
    pub fn encode_rows(&self, e: &mut RenderEnc, first: u32, n: u32) {
        debug_assert!(first % 2 == 0);
        let ([x, y, w, h], mut u) = (self.set.scissor, self.set.u);
        let (top, end) = (y.max(first), (y + h).min(first + n));
        if top < end {
            u.stay_soft[3] += first as f32;
            u.strip[0] = first;
            self.encode_as(e, u, [x, top - first, w, end - top])
        }
    }
    fn encode_as(&self, e: &mut RenderEnc, u: LayerU, scissor: [u32; 4]) {
        let (s, comp) = (&self.set, self.program.compiled());
        e.pipeline(&self.pso);
        e.scissor(scissor[0], scissor[1], scissor[2], scissor[3]);
        e.fs(0, &[u]);
        bind_program(comp, &self.ops, s, |i, d| e.fs(i, d));
        bind_textures(s, comp, &self.imgs, self.ext, |i, t| e.tex(i, t));
        e.triangle();
    }
}
/// Buffers 1..=9 of the layer shader.
pub(crate) fn bind_program(comp: &grade::Compiled, ops: &[[u32; 4]], s: &Setup, mut f: impl FnMut(usize, &[u8])) {
    fn bytes<T: bytemuck::Pod>(v: &[T]) -> std::borrow::Cow<'_, [u8]> {
        if v.is_empty() { bytemuck::bytes_of(&T::zeroed()).to_vec().into() } else { bytemuck::cast_slice(v).into() }
    }
    f(1, &bytes(&comp.nodes));
    f(2, &bytes(&comp.wins));
    f(3, &bytes(&comp.pts));
    f(4, &bytes(&comp.curves));
    f(5, &bytes(ops));
    f(6, &bytes(&s.path));
    f(7, &bytes(&s.steady));
    f(8, &bytes(&s.reduce));
    f(9, &bytes(match &s.ocio {
        Some(p) => p.rows(),
        None => s.aces.as_ref().map_or(&[][..], |a| a.rows()),
    }));
}
/// Textures of the layer shader; unused slots get dummies.
pub(crate) fn bind_textures(s: &Setup, comp: &grade::Compiled, imgs: &[Tex], ext: bool, mut f: impl FnMut(usize, &Tex)) {
    let (d2, d3) = (fx::dummy2(), luts::LutStore::global().dummy());
    for i in 0..3 {
        f(i, s.tex.get(i).unwrap_or(&d2));
        f(5 + i, s.tex.get(3 + i).unwrap_or(&d2));
    }
    f(3, s.cam.as_ref().unwrap_or(&d3));
    f(4, s.look.as_ref().unwrap_or(&d3));
    for i in 0..grade::MAX_LUTS {
        f(8 + i, comp.luts.get(i).unwrap_or(&d3))
    }
    if ext {
        for i in 0..grade::MAX_IMGS {
            f(16 + i, imgs.get(i).unwrap_or(&d2))
        }
        for i in 0..mattes::MAX {
            f(mattes::SLOT + i, comp.mattes.get(i).unwrap_or(&d2))
        }
    }
}
