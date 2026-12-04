//! Pictures of clips with more pixels than were recorded (clip-upscale): without a model by what is here, or by the model of the system (`ml`).
use super::*;
use crate::layer::{Prepared, Src};
use pn_model::schemas::cv;

pub(super) static M: Module = Module::new("fx.enlarge", &[include_str!("enlarge.metal")]);

/// What is asked of a clip's picture.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Ask {
    /// 2, 3, 4.
    pub k: u32,
    pub system: bool,
    /// 0 to 1.
    pub sharp: f32,
    pub noise: f32,
}
/// None: the clip is shown with the pixels that it has.
pub(crate) fn asked(clip: &Clip, t: Time) -> Option<Ask> {
    let s = schemas::clip_video();
    let k = clip.video.i(s, cv::UPSCALE, t);
    (k > 0).then(|| Ask {
        k: k as u32 + 1,
        system: clip.video.i(s, cv::UPSCALE_BY, t) == 1,
        sharp: clip.video.f(s, cv::UPSCALE_SHARP, t) / 100.0,
        noise: clip.video.f(s, cv::UPSCALE_NOISE, t) / 100.0,
    })
}
/// Nothing wider or higher is made.
pub(crate) const MOST: u32 = 8192;

/// Strength of the noise reduction before it: none is taken where none is asked for.
pub(crate) fn cleaned(c: &mut Ctx, t: &Tex, a: &Ask) -> Result<Tex> {
    if a.noise <= 0.0 {
        return Ok(t.clone());
    }
    nr::spatial(c, t, &nr::Spatial { luma: a.noise, chroma: a.noise, radius: 1, mode: 1, blend: 1.0, alpha: false })
}
/// The picture enlarged. `t`: straight code values.
pub(crate) fn own(c: &mut Ctx, t: &Tex, a: &Ask) -> Result<Tex> {
    let t = &cleaned(c, t, a)?;
    let k = a.k as f32;
    let (w, h) = (t.width() * a.k, t.height() * a.k);
    let slopes = slopes(c, t)?;
    let x = c.pass(&M, "en_up").ins(&[t, &slopes]).u(&[[k, 1.0, 0.0, 0.0]]).at(w, h, fmt::RGBA16F)?;
    let x = faithful(c, x, t, a)?;
    crisp(c, x, a)
}
fn slopes(c: &mut Ctx, t: &Tex) -> Result<Tex> {
    let s = c.pass(&M, "en_slopes").ins(&[t]).at(t.width(), t.height(), fmt::RGBA16F)?;
    blur::gaussian(c, &s, 1.1, 1.1)
}
/// What a model made of the small picture `t`, where it is better at it: along edges. The rest is as `own` makes it.
pub(crate) fn with_model(c: &mut Ctx, made: &Tex, t: &Tex, a: &Ask) -> Result<Tex> {
    let k = a.k as f32;
    let s = slopes(c, t)?;
    let x = c.pass(&M, "en_up").ins(&[t, &s]).u(&[[k, 1.0, 0.0, 0.0]]).like(made)?;
    let x = c.pass(&M, "en_edges").ins(&[&x, made, &s]).u(&[[k, 0.0, 0.0, 0.0]]).like(made)?;
    let x = faithful(c, x, t, a)?;
    crisp(c, x, a)
}
/// Put right until it is the small picture when it is averaged down to it: what was recorded stays what it was, whoever enlarged it.
pub(crate) fn faithful(c: &mut Ctx, mut x: Tex, t: &Tex, a: &Ask) -> Result<Tex> {
    let k = a.k as f32;
    // (half of the way is what the picture had; noise that is left is not brought out)
    let gain = (a.sharp * 2.0).min(1.0);
    if gain > 0.0 {
        let noise = nr::level(c, t)?;
        for _ in 0..2 {
            let d = c.pass(&M, "en_miss").ins(&[&x, t, &noise]).u(&[[k, 0.0, 0.0, 0.02 * a.noise]]).like(t)?;
            x = c.pass(&M, "en_back").ins(&[&x, &d, t]).u(&[[k, 0.0, gain, 0.0]]).like(&x)?
        }
    }
    Ok(x)
}
/// Above half more than the picture had.
pub(crate) fn crisp(c: &mut Ctx, x: Tex, a: &Ask) -> Result<Tex> {
    let more = (a.sharp * 2.0 - 1.0).max(0.0);
    if more <= 0.0 {
        return Ok(x);
    }
    let low = blur::gaussian(c, &x, a.k as f32 * 0.7, a.k as f32 * 0.7)?;
    c.pass(&M, "en_crisp").ins(&[&x, &low]).u(&[[(a.k as f32 * 0.5).round(), 0.0, more * 1.2, 0.0]]).like(&x)
}
/// The same, opaque, in a texture of ours.
pub(crate) fn copied(c: &mut Ctx, t: &Tex) -> Result<Tex> {
    c.pass(&M, "en_cut").ins(&[t]).u(&[[0.0; 4]]).at(t.width(), t.height(), fmt::RGBA16F)
}
impl Renderer {
    /// The picture of a clip with more pixels than it has. What is too large for it is said and left as it is.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn larger(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: Prepared, need: usize, a: &Ask, info: &mut RenderInfo) -> Result<Prepared> {
        let (sw, sh) = (p.sw, p.sh);
        let (w, h, of) = match &p.src {
            Src::Yuv(f) => {
                let k = ((f.crop[2] as f64 * f.crop[3] as f64) / (sw * sh).max(1.0)).sqrt().min(1.0);
                (((sw * k).round() as u32).max(1), ((sh * k).round() as u32).max(1), Some(f.index))
            }
            Src::Rgba { tex, .. } => (tex.width(), tex.height(), None),
            Src::Dst => return Ok(p),
        };
        if w * a.k > MOST || h * a.k > MOST {
            info.warn("upscale", format!("{w} x {h} times {} is larger than {MOST} pixels: the picture is shown as it is", a.k));
            return Ok(p);
        }
        let at = p.between.or(of.map(|i| (i, i, 0.0))).map(|(x, y, m)| match &p.second {
            Some((g, mix)) => (x, g.index, *mix),
            None => (x, y, m),
        });
        let mut ctx = Ctx::new(cmd, env, l.local_t, l.src_space);
        // straight code values, upright
        let mut pics = vec![];
        let mut flat = true;
        match &p.src {
            Src::Yuv(f) => {
                for x in std::iter::once(f).chain(p.second.iter().map(|s| &s.0)) {
                    let t = ctx.tex(w, h, fmt::RGBA16F);
                    ml::still(self, ctx.cmd, env, l, x, &t)?;
                    pics.push(t);
                }
                // (as it was decoded: what a sensor saw is developed into another kind of picture)
                flat = env.frames.frame(&env.plan.needs[need]).is_some_and(|f| ml::opaque(&f))
            }
            Src::Rgba { tex, opaque, .. } => {
                flat = *opaque;
                pics.push(tex.clone())
            }
            Src::Dst => {}
        }
        // (of two that are mixed neither: they are made the same way)
        let mixed = p.between.is_some() || p.second.is_some() || of.is_none();
        let mut made = vec![];
        for t in &pics {
            let by_system = match a.system && flat {
                true => match ml::enlarged(self, env, l, mixed, need, (w, h), a, info) {
                    Ok(ml::Got::Here(t)) => Some(t),
                    Ok(ml::Got::Soon) => None,
                    Ok(ml::Got::None(why)) => {
                        info.warn("upscale", format!("the system's model: {why}; enlarged without it"));
                        None
                    }
                    Err(e) => {
                        info.warn("upscale", format!("the system's model: {e:#}; enlarged without it"));
                        None
                    }
                },
                false => {
                    if a.system {
                        info.warn("upscale", "the system's model: it has no transparency; enlarged without it".into())
                    }
                    None
                }
            };
            made.push(match by_system {
                Some(t) => t,
                None => own(&mut ctx, t, a)?,
            })
        }
        // two frames in equal parts of light
        let tex = match (made.len(), &p.second) {
            (2, Some((_, mix))) => ctx.pass(&M, "en_mix").ins(&[&made[0], &made[1]]).u(&[[0.0, 0.0, *mix, 0.0]]).like(&made[0])?,
            _ => made.swap_remove(0),
        };
        Ok(Prepared { between: at, ..Prepared::rgba(tex, false, flat, sw, sh) })
    }
}
