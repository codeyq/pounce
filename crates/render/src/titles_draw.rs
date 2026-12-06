//! Title drawing: animated glyph instances → coverage → soft layers → composite.
use super::anim::{self, Anim, Phase};
use super::glyphs::{GlyphI, Moment, Scene};
use super::layout::TextLayout;
use super::raster::{Raster, caches};
use super::words::Words;
use super::{NOTHING, Placed, Request, Roll, Style, masks, ramp, still_masks, union};
use crate::*;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct TitleU {
    view: [f32; 4],
    fill: [f32; 4],
    stroke: [f32; 4],
    shadow: [f32; 4],
    box_c: [f32; 4],
    line_c: [f32; 4],
    box_r: [f32; 4],
    box_m: [f32; 4],
    line_r: [f32; 4],
    line_m: [f32; 4],
    sh: [f32; 4],
    on: [f32; 4],
    misc: [f32; 4],
    hi: [f32; 4],
    hi_r: [f32; 4],
    hi_m: [f32; 4],
    stroke2: [f32; 4],
    stroke3: [f32; 4],
    box_s: [f32; 4],
    inner: [f32; 4],
    inner_p: [f32; 4],
    glow: [f32; 4],
    glow_p: [f32; 4],
    bevel: [f32; 4],
    bevel_p: [f32; 4],
    shine: [f32; 4],
    flags: [f32; 4],
    /// Where the first pixel of what is drawn into lies in the frame.
    at: [f32; 4],
}
/// A title that was drawn: the whole frame, or the part of it that begins at `at`; around that there is nothing.
#[derive(Clone)]
pub(super) struct Drawn {
    pub tex: Tex,
    pub at: Option<[u32; 2]>,
}
impl Drawn {
    fn bytes(&self) -> u64 {
        self.tex.width() as u64 * self.tex.height() as u64 * 8
    }
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct FillU {
    k: [f32; 4],
    fill: [f32; 4],
    stroke: [f32; 4],
    kind: [f32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct EmojiU {
    m: M3,
    src: Tf,
    dst: Tf,
    k: [f32; 4],
    hlg: [f32; 4],
}
fn lib() -> Result<Lib> {
    gpu().compile("titles", concat_src())
}
fn concat_src() -> &'static str {
    static S: OnceLock<String> = OnceLock::new();
    S.get_or_init(|| format!("{}\n{}", pn_color::MSL, include_str!("shaders/titles.metal")))
}
fn pso(vs: &str, fs: &str, f: Fmt, blend: Blend) -> Result<RenderPso> {
    gpu().render_pipeline(&lib()?, &PipelineDesc { vs, fs, color: &[f], blend, constants: &[] })
}
fn rich_pso() -> Result<RenderPso> {
    gpu().render_pipeline(
        &lib()?,
        &PipelineDesc { vs: "title_glyph_vs", fs: "title_rich_fs", color: &[fmt::RGBA16F; 3], blend: Blend::None, constants: &[] },
    )
}
/// Reduction, blur.
fn soft_psos() -> Result<[ComputePso; 2]> {
    let l = lib()?;
    Ok([gpu().compute_pipeline(&l, "title_down", &[])?, gpu().compute_pipeline(&l, "title_blur", &[])?])
}
fn blank() -> Tex {
    static T: pn_gpu::Kept<Tex> = pn_gpu::Kept::new();
    T.get_or_init(|| gpu().main.texture_from(1, 1, fmt::RGBA8, &[0; 4])).clone()
}
const COV: Fmt = Fmt::RG16Float;
/// Compile every pipeline (otherwise compiled on first use, ~200 ms the very first time on a machine).
pub fn warm() -> Result<()> {
    pso("title_glyph_vs", "title_cov_fs", COV, Blend::None)?;
    rich_pso()?;
    soft_psos()?;
    pso("title_full_vs", "title_comp_fs", fmt::RGBA16F, Blend::None)?;
    pso("title_glyph_vs", "title_emoji_fs", fmt::RGBA16F, Blend::Premul)?;
    pso("title_glyph_vs", "title_under_fs", fmt::RGBA16F, Blend::None)?;
    Ok(())
}

/// Texels per pixel that the area filter of `title_sample` covers; smaller pictures of a glyph are taken from its reductions.
pub(super) const TEXELS: f32 = 6.0;
/// Share of its size below which a title needs reductions: masks have up to 2√2 texels per pixel (`raster_of`).
pub(super) const DETAIL: f32 = 0.47;

/// Draw a title into a premultiplied RGBA16F texture of the requested size. Titles at rest come from a cache.
pub fn render_title(q: &Queue, r: &Request) -> Result<Tex> {
    render_words(q, r, &[], r.t)
}
/// The same with the words of a caption that are said at local time `now`.
pub fn render_words(q: &Queue, r: &Request, words: &[pn_model::CaptionWord], now: Time) -> Result<Tex> {
    render_framed(q, r, words, now, 0.0)
}
/// The same at a frame rate (seconds per frame), which rolls in whole pixels need.
pub fn render_framed(q: &Queue, r: &Request, words: &[pn_model::CaptionWord], now: Time, frame: f64) -> Result<Tex> {
    drawn(q, r, words, now, frame, false).map(|t| t.0.tex)
}
/// What a frame of the timeline draws of a title that lies in it as it is: the part that it is in, and where that begins (None: the whole frame).
pub fn render_part(q: &Queue, r: &Request) -> Result<(Tex, Option<[u32; 2]>)> {
    drawn(q, r, &[], r.t, 0.0, true).map(|t| (t.0.tex, t.0.at))
}
/// With the commands that draw it: whoever draws with it is right only if they were (`Cmd::after`). `part`: no more of the frame than there is something in.
pub(super) fn drawn(
    q: &Queue,
    r: &Request,
    words: &[pn_model::CaptionWord],
    now: Time,
    frame: f64,
    part: bool,
) -> Result<(Drawn, Option<Fence>)> {
    let (st, lay) = Style::laid_out(r.params, r.t, r.w, r.h, true);
    if lay.lines.is_empty() {
        return Ok((Drawn { tex: blank(), at: None }, None));
    }
    let phase = anim::phase(r.tau, r.dur, st.a_in, st.d_in as f64, st.a_out, st.d_out as f64);
    let (li, lo) = anim::lengths(r.dur, st.a_in, st.d_in as f64, st.a_out, st.d_out as f64);
    let now_ = Moment { phase, tau: r.tau, dur: r.dur, stands: [r.tau - li, r.dur - lo - r.tau] };
    let roll = (st.roll != 0 && r.dur > 0.0).then_some(Roll { tau: r.tau, dur: r.dur, frame });
    let said = Words::new(&st, &lay, words, now);
    let quiet = phase == Phase::Hold && roll.is_none() && st.hold == anim::Hold::None && !(st.letters && r.params.any_animated());
    let rest = (quiet && said.as_ref().is_none_or(|s| s.still().is_some())).then(|| {
        let e = &r.enc;
        let [g, f] = super::ramp::space_key(e.space);
        let ids = [g, f, e.paper, e.peak, r.w as f32, r.h as f32];
        let style = hash64(&st.spec.key().to_le_bytes(), hash64(&st.zoom.to_bits().to_le_bytes(), st.key));
        let key = said.as_ref().and_then(Words::still).map_or(style, |s| hash64(&s.to_le_bytes(), style));
        hash64(&(q as *const Queue as usize + part as usize).to_le_bytes(), hash64(bytemuck::cast_slice(&ids), key))
    });
    if let Some(k) = rest {
        let mut c = caches().lock();
        // not one that went wrong
        match c.still.get(k).map(|(t, f)| (t, f.as_ref().map_or(Some(true), Fence::verdict), f)) {
            Some((t, Some(true), f)) => {
                if f.is_some() {
                    let bytes = t.bytes();
                    c.still.put(k, (t.clone(), None), bytes)
                }
                return Ok((t, None));
            }
            Some((t, None, f)) => return Ok((t, f)),
            _ => {}
        }
    }
    let (t, f) = draw(q, r, &st, &lay, now_, roll, said.as_ref(), part)?;
    if let Some(k) = rest {
        let mut c = caches().lock();
        match c.once.get(k) {
            Some(()) => c.still.put(k, (t.clone(), Some(f.clone())), t.bytes()),
            None => c.once.put(k, (), 1),
        }
    }
    Ok((t, Some(f)))
}
/// Soft layers of one title. One encoder for all of them: a pass of its own for every step cost more than the steps (0.02 ms of the thread each).
struct Soft<'a, 'c> {
    q: &'a Queue,
    e: &'a mut ComputeEnc<'c>,
    psos: [ComputePso; 2],
    /// What was reduced already: channel, by how much.
    done: Vec<(u32, u32, Tex)>,
}
impl Soft<'_, '_> {
    /// A channel of the coverage, blurred: the picture, and how many pixels of the frame one of its is wide.
    fn soften(&mut self, cov: &Tex, channel: u32, sigma: f32) -> (Tex, f32) {
        let f = fmt::R16F;
        let d = if sigma > 0.0 { 2f32.powf((sigma * 0.5).max(1.0).log2().floor()).min(64.0) } else { 1.0 };
        let want = d as u32;
        // from the smallest that another layer made of this channel
        let from = self.done.iter().filter(|x| x.0 == channel && want % x.1 == 0).max_by_key(|x| x.1).cloned();
        let (mut src, mut left, mut ch) = match &from {
            Some((_, by, t)) => (t.clone(), want / by, 0),
            None => (cov.clone(), want, channel),
        };
        if from.is_none() || left > 1 {
            // reduce by at most 4 per step
            self.e.pipeline(&self.psos[0]);
            loop {
                let step = left.min(4);
                left /= step;
                let t = self.q.texture(src.width() / step, src.height() / step, f);
                self.e.tex(0, &src);
                self.e.tex(1, &t);
                self.e.data(0, &[[step as f32, ch as f32, 0.0, 0.0]]);
                self.e.dispatch(t.width() as usize, t.height() as usize);
                (src, ch) = (t, 0);
                self.done.push((channel, want / left, src.clone()));
                if left <= 1 {
                    break;
                }
            }
        }
        let sd = sigma / d;
        if sd <= 0.2 {
            return (src, d);
        }
        let (w, h) = (src.width(), src.height());
        self.e.pipeline(&self.psos[1]);
        for dir in [[1.0, 0.0f32], [0.0, 1.0]] {
            let t = self.q.texture(w, h, f);
            self.e.tex(0, &src);
            self.e.tex(1, &t);
            self.e.data(0, &[[dir[0], dir[1], sd, (3.0 * sd).ceil()]]);
            self.e.dispatch(w as usize, h as usize);
            src = t;
        }
        (src, d)
    }
}
fn centred(b: [f32; 4]) -> [f32; 4] {
    [(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5, (b[2] - b[0]) * 0.5, (b[3] - b[1]) * 0.5]
}
#[allow(clippy::too_many_arguments)]
fn draw(
    q: &Queue,
    r: &Request,
    st: &Style,
    lay: &TextLayout,
    now: Moment,
    roll: Option<Roll>,
    words: Option<&Words>,
    part: bool,
) -> Result<(Drawn, Fence)> {
    let (w, h, ph) = (r.w, r.h, now.phase);
    let mut pl = Placed::new(st, lay, w, h, roll);
    let enc = &r.enc;
    let a_now = match ph {
        Phase::Hold => Anim::None,
        Phase::In(_) => st.a_in,
        Phase::Out(_) => st.a_out,
    };
    let whole = a_now.whole(st.tune.unit);
    let fade = if whole { anim::box_xf(Anim::Fade, ph).alpha } else { 1.0 };
    let shadow = st.shadow.filter(|s| s.2[3] > 0.0 && s.3 > 0.0);
    let sigma = shadow.map(|s| s.1 * 0.5 * pl.k).unwrap_or(0.0);
    let off = shadow.map(|s| [s.0[0] * pl.k, s.0[1] * pl.k]).unwrap_or([0.0; 2]);
    let reach = (3.0 * sigma).ceil() + 1.0;
    let halo = st.glow.map_or(0.0, |g| 0.5 * g.radius * pl.k);
    let halo_reach = if halo > 0.0 { (3.0 * halo).ceil() + 1.0 } else { 0.0 };
    // what is soft inside of the letters is made from the coverage around them too
    let inside = [st.inner.filter(|i| i.color[3] > 0.0).map(|i| i.blur), st.bevel.map(|b| b.size)];
    let inside = inside.into_iter().flatten().map(|v| (1.5 * v * pl.k).ceil() + 1.0).fold(0.0, f32::max);
    let margin = if shadow.is_some() { reach + off[0].abs().max(off[1].abs()) } else { 1.0 }.max(halo_reach).max(inside);
    // letters on a path: no box, no accent line, no lines under them
    let path = if lay.vertical { None } else { super::path::Along::of(r.params, r.t, w, h, st.anchor[0]) };
    if path.is_some() {
        (pl.boxr, pl.line) = (None, None)
    }
    let deco = if whole { anim::DECOR_REST } else { anim::box_xf(a_now, ph) };
    let moment = Moment { phase: anim::text_progress(a_now, st.boxed.is_some(), ph), ..now };
    let scene = Scene { st, lay, pl: &pl, params: r.params, t: r.t, now: moment, words, enc, w, h, margin, path: path.as_ref(), deco };
    // letters that stand have masks of their own; those that move need the others
    let stands = st.stands && path.is_none() && words.is_none_or(|w| w.mode != super::words::Mode::Pop);
    let still = stands.then(|| still_masks(st, lay, &pl));
    let moving = !stands
        || lay.faces.iter().any(|f| f.is_color())
        || (a_now != Anim::None
            && !whole
            && !matches!(a_now, Anim::CharFade | Anim::RandomFade | Anim::Typewriter | Anim::TypewriterCursor));
    let ras = moving.then(|| masks(st, lay, w, h));
    let mut dr = scene.instances(ras.as_deref(), still.as_deref());
    if path.is_some() {
        dr.rules.clear();
        dr.under.clear()
    }
    let text = dr.bounds[0] < dr.bounds[2];

    // ---- background box and accent line
    let em = lay.lines[0].size * pl.kk;
    let mut u: TitleU = bytemuck::Zeroable::zeroed();
    u.fill = enc.swatch(st.color);
    u.stroke = enc.swatch(st.strokes[0].1);
    u.stroke2 = enc.swatch(st.strokes[1].1);
    u.stroke3 = enc.swatch(st.strokes[2].1);
    u.misc = [fade, text as u32 as f32, 0.0, !dr.under.is_empty() as u32 as f32];
    u.bevel_p[3] = enc.swatch([1.0; 4])[0];
    let mut area = NOTHING;
    let shift = |b: [f32; 4]| {
        let (cx, cy) = ((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5);
        let f = |x: f32, y: f32| [cx + (x - cx) * deco.scale + deco.dx * em, cy + (y - cy) * deco.scale + deco.dy * em];
        let (p, s) = (f(b[0], b[1]), f(b[2], b[3]));
        [p[0], p[1], s[0], s[1]]
    };
    if let (Some(b), Some((c, _, rad))) = (pl.boxr, st.boxed) {
        let mut b = shift(b);
        let bw = b[2] - b[0];
        (b[0], b[2]) = if lay.lines[0].rtl {
            (b[2] - bw * deco.range[1], b[2] - bw * deco.range[0])
        } else {
            (b[0] + bw * deco.range[0], b[0] + bw * deco.range[1])
        };
        if b[2] > b[0] && deco.alpha > 0.0 {
            u.on[0] = 1.0;
            u.box_c = enc.swatch(c);
            u.box_r = centred(b);
            u.box_m = [(rad * pl.k).min(u.box_r[2]).min(u.box_r[3]), deco.alpha, pl.upright as u32 as f32, 0.0];
            if let Some((w, c)) = st.box_stroke {
                u.box_m[3] = w * pl.k;
                u.box_s = enc.swatch(c);
            }
            area = union(area, b);
        }
    }
    if let (Some(l), Some((c, _))) = (pl.line, st.line) {
        let (grow, alpha) = if whole { (1.0, 1.0) } else { anim::line_xf(a_now, ph) };
        let inside = pl.boxr.is_some() && pl.upright && !lay.vertical;
        let mut l = if pl.boxr.is_some() { shift(l) } else { l };
        if !inside {
            if pl.upright {
                // grows from the bottom up, along columns from their top down
                if lay.vertical { l[3] = lerp(l[1], l[3], grow) } else { l[1] = lerp(l[3], l[1], grow) }
            } else {
                let cx = (l[0] + l[2]) * 0.5;
                (l[0], l[2]) = (lerp(cx, l[0], grow), lerp(cx, l[2], grow));
            }
        }
        if l[2] > l[0] && l[3] > l[1] && alpha > 0.0 && (!inside || u.on[0] > 0.0) {
            u.on[1] = 1.0;
            u.line_c = enc.swatch(c);
            u.line_r = centred(l);
            let r = if inside { 0.0 } else { (0.25 * (l[2] - l[0]).min(l[3] - l[1])).min(2.0 * pl.k) };
            u.line_m = [r, alpha, 0.0, 0.0];
            area = union(area, l);
        }
        if !inside {
            u.box_m[2] = 0.0
        }
    }
    if let Some(k) = words {
        u.hi = enc.swatch(k.color);
        if let Some((b, rad)) = k.field(lay, &pl) {
            u.hi_r = centred(b);
            u.hi_m = [rad.min(u.hi_r[2]).min(u.hi_r[3]), 1.0, 0.0, 0.0];
            area = union(area, b);
        }
    }

    // ---- glyph coverage
    let mut cmd = q.cmd("title");
    let [mut cov, mut sh, mut hi, mut paint, mut spaint, mut inner, mut glow, mut glow2, mut bevel, mut under] =
        std::array::from_fn(|_| blank());
    let runs = &st.spec.runs;
    let strokes = st.strokes.iter().take_while(|s| s.0 > 0.0).count();
    let rich = strokes > 1 || st.fill.kind > 0 || st.fill.stroke || runs.colored() || runs.strokes_colored();
    let fields = dr.under.iter().fold(NOTHING, |a, i| union(a, i.bounds()));
    if text || !dr.under.is_empty() {
        let b = union(dr.bounds, fields);
        let b = [b[0].max(-margin), b[1].max(-margin), b[2].min(w as f32 + margin), b[3].min(h as f32 + margin)];
        let grow = if shadow.is_some() { reach } else { 1.0 }.max(halo_reach).max(inside);
        let (x0, y0) = ((b[0] - grow).floor(), (b[1] - grow).floor());
        let round = 64u32;
        let cw = ((b[2] + grow - x0).ceil().max(1.0) as u32).next_multiple_of(round);
        let ch = ((b[3] + grow - y0).ceil().max(1.0) as u32).next_multiple_of(round);
        let view = [[x0, y0, 1.0 / cw as f32, 1.0 / ch as f32]];
        u.view = [x0, y0, cw as f32, ch as f32];
        area = union(area, b);
        let masks_of = parts(&dr.masks, &dr.still);
        let solid = blank();
        let each = |e: &mut RenderEnc, list: &[(bool, usize, Vec<GlyphI>)], color: bool| {
            for (exact, page, list) in list {
                let r: Option<&Raster> = if *exact { still.as_deref() } else { ras.as_deref() };
                let Some(r) = r else { continue };
                e.tex(0, if color { &r.colors[*page] } else { &r.masks[*page] });
                e.vs(0, list);
                e.draw(Prim::Strip, 4, list.len());
            }
        };
        if text {
            cov = q.texture(cw, ch, if rich { fmt::RGBA16F } else { COV });
            if rich {
                (paint, spaint) = (q.texture(cw, ch, fmt::RGBA16F), q.texture(cw, ch, fmt::RGBA16F));
                let p = rich_pso()?;
                let ramp = ramp::texture(&st.fill, enc);
                let (s, c) = st.fill.angle.to_radians().sin_cos();
                let span = st.fill.range[1] - st.fill.range[0];
                let span = if span.abs() < 1e-3 { 1e-3 } else { span };
                let f = FillU {
                    k: [c, s, st.fill.range[0], 1.0 / span],
                    fill: u.fill,
                    stroke: u.stroke,
                    kind: [st.fill.kind as f32, st.fill.stroke as u32 as f32, 0.0, 0.0],
                };
                let none = [0.0, 0.0, 0.0, -1.0];
                cmd.render(
                    "title.rich",
                    &[Target::clear(&cov, [0.0; 4]), Target::clear(&paint, none), Target::clear(&spaint, none)],
                    |e| {
                        e.pipeline(&p);
                        e.vs(1, &view);
                        e.fs(0, &[f]);
                        e.tex(1, &ramp);
                        each(e, &masks_of, false);
                        if !dr.rules.is_empty() {
                            e.tex(0, &solid);
                            e.vs(0, &dr.rules);
                            e.draw(Prim::Strip, 4, dr.rules.len());
                        }
                    },
                );
                u.misc[2] = 1.0;
            } else {
                let p_cov = pso("title_glyph_vs", "title_cov_fs", COV, Blend::None)?;
                cmd.render("title.coverage", &[Target::clear(&cov, [0.0; 4])], |e| {
                    e.pipeline(&p_cov);
                    e.vs(1, &view);
                    each(e, &masks_of, false);
                    if !dr.rules.is_empty() {
                        e.tex(0, &solid);
                        e.vs(0, &dr.rules);
                        e.draw(Prim::Strip, 4, dr.rules.len());
                    }
                });
            }
            let lit = parts(&dr.lit, &dr.still_lit);
            if !lit.is_empty() {
                hi = q.texture(cw, ch, COV);
                u.hi_m[2] = 1.0;
                let p_cov = pso("title_glyph_vs", "title_cov_fs", COV, Blend::None)?;
                cmd.render("title.lit", &[Target::clear(&hi, [0.0; 4])], |e| {
                    e.pipeline(&p_cov);
                    e.vs(1, &view);
                    each(e, &lit, false);
                });
            }
            // the letters with their strokes are the last channel
            let outermost = if rich { [0, 1, 2, 3][strokes] } else { 1 };
            let layers = shadow.is_some() || st.glow.is_some() || st.inner.is_some() || st.bevel.is_some();
            if layers {
                let psos = soft_psos()?;
                cmd.compute("title.soft", |e| {
                    let mut soft = Soft { q, e, psos, done: vec![] };
                    // the smallest first: larger ones are made from what it was reduced to
                    let narrow = st.glow.map(|_| soft.soften(&cov, outermost, halo * 0.28));
                    if let Some((_, _, c, k)) = shadow {
                        u.on[2] = k;
                        u.shadow = enc.swatch(c);
                        let (t, d) = soft.soften(&cov, outermost, sigma);
                        sh = t;
                        u.sh = [off[0], off[1], 1.0 / d, (sigma > 0.0) as u32 as f32];
                        area = union(area, [b[0] + off[0] - reach, b[1] + off[1] - reach, b[2] + off[0] + reach, b[3] + off[1] + reach]);
                    }
                    if let (Some(g), Some((n, dn))) = (st.glow, narrow) {
                        let (a, da) = soft.soften(&cov, outermost, halo);
                        (glow, glow2) = (a, n);
                        u.glow = enc.swatch(g.color);
                        u.glow_p = [1.0 / da, 1.0, 1.0 / dn, 1.0];
                        (u.flags[1], u.flags[2]) = (1.0, g.strength);
                        area = union(area, [b[0] - halo_reach, b[1] - halo_reach, b[2] + halo_reach, b[3] + halo_reach]);
                    }
                    if let Some(i) = st.inner.filter(|i| i.color[3] > 0.0) {
                        let s = i.blur * 0.5 * pl.k;
                        let (t, d) = soft.soften(&cov, 0, s);
                        inner = t;
                        u.inner = enc.swatch(i.color);
                        u.inner_p = [i.offset[0] * pl.k, i.offset[1] * pl.k, 1.0 / d, (s > 0.0) as u32 as f32];
                        u.flags[0] = 1.0;
                    }
                    if let Some(v) = st.bevel {
                        let s = (v.size * 0.5 * pl.k).max(0.5);
                        let (t, d) = soft.soften(&cov, 0, s);
                        bevel = t;
                        let (y, x) = v.angle.to_radians().sin_cos();
                        u.bevel = [x, y, v.strength, v.size * pl.k];
                        (u.bevel_p[0], u.bevel_p[1], u.bevel_p[2]) = (1.0 / d, 1.0, 1.0);
                    }
                });
            }
            if let Some((at, k, back)) = anim::shimmer(st.hold, now.stands, st.hold_period, st.hold_amount) {
                u.shine = [pl.ox + pl.tw * at, pl.oy + pl.th * 0.5, (0.5 * em).max(1.0), 0.75 * k];
                u.flags[3] = 1.0 + back;
            }
            u.on[3] = strokes as f32;
        }
        if !dr.under.is_empty() {
            under = q.texture(cw, ch, fmt::RGBA16F);
            let p = pso("title_glyph_vs", "title_under_fs", fmt::RGBA16F, Blend::None)?;
            cmd.render("title.under", &[Target::clear(&under, [0.0; 4])], |e| {
                e.pipeline(&p);
                e.vs(1, &view);
                e.vs(0, &dr.under);
                e.draw(Prim::Strip, 4, dr.under.len());
            });
        }
    }

    // ---- composite
    let (sx0, sy0) = (area[0].floor().clamp(0.0, w as f32) as u32, area[1].floor().clamp(0.0, h as f32) as u32);
    let (sx1, sy1) = (area[2].ceil().clamp(0.0, w as f32) as u32, area[3].ceil().clamp(0.0, h as f32) as u32);
    // clearing and storing a frame of nothing costs more than the letters (an 8K one is 265 MB); the same sizes again and again for what moves
    let (ox, oy, tw, th) = match part {
        true => (sx0, sy0, sx1.saturating_sub(sx0).max(1).next_multiple_of(64), sy1.saturating_sub(sy0).max(1).next_multiple_of(64)),
        false => (0, 0, w, h),
    };
    let out = q.drawn(tw, th, fmt::RGBA16F);
    u.at = [ox as f32, oy as f32, 0.0, 0.0];
    let p_comp = pso("title_full_vs", "title_comp_fs", out.format(), Blend::None)?;
    let colors = parts(&dr.colors, &dr.still_colors);
    let p_emoji = if colors.is_empty() { None } else { Some(pso("title_glyph_vs", "title_emoji_fs", out.format(), Blend::Premul)?) };
    cmd.render("title.composite", &[Target::clear(&out, [0.0; 4])], |e| {
        if area[0] >= area[2] || sx1 <= sx0 || sy1 <= sy0 {
            return;
        }
        e.pipeline(&p_comp);
        e.scissor(sx0 - ox, sy0 - oy, sx1 - sx0, sy1 - sy0);
        e.fs(0, &[u]);
        for (i, t) in [&cov, &sh, &hi, &paint, &spaint, &inner, &glow, &glow2, &bevel, &under].into_iter().enumerate() {
            e.tex(i, t);
        }
        e.triangle();
        if let Some(p) = &p_emoji {
            let em = EmojiU {
                m: Gamut::Rec709.to(enc.space.gamut).msl(),
                src: Transfer::Srgb.into(),
                dst: enc.space.tf.into(),
                k: [enc.pixel_scale(), fade * if st.color[3] > 0.0 { st.color[3] } else { 1.0 }, enc.expands.map_or(0.0, |x| x.sdr as f32), enc.expands.map_or(0.0, |x| x.hdr as f32)],
                hlg: enc.hlg(),
            };
            e.pipeline(p);
            e.scissor(0, 0, tw, th);
            e.vs(1, &[[ox as f32, oy as f32, 1.0 / tw as f32, 1.0 / th as f32]]);
            e.fs(0, &[em]);
            for (exact, page, list) in &colors {
                let r: Option<&Raster> = if *exact { still.as_deref() } else { ras.as_deref() };
                if let Some(r) = r {
                    e.tex(0, &r.colors[*page]);
                    e.vs(0, list);
                    e.draw(Prim::Strip, 4, list.len());
                }
            }
        }
    });
    for r in [ras, still].into_iter().flatten() {
        cmd.keep(r);
    }
    cmd.on_done(|g| perf::stat("titles.gpu").add(g.gpu_ms as f32));
    let f = cmd.commit();
    Ok((Drawn { tex: out, at: part.then_some([ox, oy]) }, f))
}
/// Instances by page of the two kinds of masks: (exact, page, instances).
fn parts(moving: &[Vec<GlyphI>], still: &[Vec<GlyphI>]) -> Vec<(bool, usize, Vec<GlyphI>)> {
    let of = |exact: bool, v: &[Vec<GlyphI>]| {
        v.iter().enumerate().filter(|(_, l)| !l.is_empty()).map(|(i, l)| (exact, i, l.clone())).collect::<Vec<_>>()
    };
    let mut a = of(false, moving);
    a.extend(of(true, still));
    a
}
