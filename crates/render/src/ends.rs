//! What a finished picture ends with (`cm-gamut-tools`): the white that it is shown with, and the part of the gamut of its output that its colours
//! stay in; its code values inside of a legal range (`color-broadcast-safe`, `pn_color::legal`). One draw over the picture, and none where nothing was
//! chosen. An output that is a camera's log ends here as well: at the ends of its codes.
use crate::uniforms::{M3, Tf};
use crate::*;
use bytemuck::{Pod, Zeroable};
use pn_gpu::{Blend, PipelineDesc, Target};

/// The white of `color.white`; None: that of the output.
pub fn white_of(c: &ColorSettings) -> Option<(f64, f64)> {
    match c.white.as_str() {
        "d60" => Some(D60),
        "dci" => Some(DCI),
        _ => None,
    }
}
/// The gamut of `color.gamut_limit`, where that of the output holds more.
pub fn limit_of(c: &ColorSettings, out: ColorSpace) -> Option<Gamut> {
    let g = match c.gamut_limit.as_str() {
        "p3" => Gamut::P3D65,
        "rec709" => Gamut::Rec709,
        _ => return None,
    };
    // (red of P3 lies a hair outside of BT.2020)
    let inside = g.to(out.gamut).0.iter().all(|x| *x > -2e-3);
    (inside && g != out.gamut).then_some(g)
}
/// What displays show of an output that holds more: the limit that was chosen, else P3 of BT.2020 and BT.709 of P3 (the gamuts that scopes warn of). None: all of it.
pub fn reached(c: &ColorSettings, out: ColorSpace) -> Option<Gamut> {
    limit_of(c, out).or(match out.gamut {
        Gamut::Rec2020 => Some(Gamut::P3D65),
        Gamut::P3D65 => Some(Gamut::Rec709),
        _ => None,
    })
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Ends {
    pub limit: Option<Gamut>,
    pub white: Option<(f64, f64)>,
    /// Colours near the edge make room for those beyond it. Not behind the output transform of ACES, which has brought its colours inside already: there
    /// what is left is cut.
    pub soft: bool,
    pub legal: Option<Legal>,
    /// It is a camera's log (`Transfer::signal`), whose codes end at 0 and 1: here, over the finished picture, and nowhere before. What lies over a clip (the grade of the
    /// timeline, an adjustment clip, a compound clip that is graded) has all of its light.
    pub log: LogEnd,
}
/// Where a camera's log ends.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum LogEnd {
    /// It is none, or goes on.
    #[default]
    No,
    /// At both ends of its codes.
    Both,
    /// At code 0 alone: what is written keeps what lies above 1, and the curve has no codes below 0 for anybody else (`Transfer::ends_at_zero`).
    Below,
}
/// Code values inside of a legal range (`pn_color::legal`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Legal {
    /// Of the picture: 0 black, 1 nominal peak.
    pub range: [f64; 2],
    /// Y' of the matrix that the output is written with.
    pub luma: [f64; 3],
    /// For somebody who watches (`RenderOpts::live`): what is brought inside is striped.
    pub mark: bool,
}
impl Ends {
    /// The end of `out`, which holds scene light; `beyond`: what is written holds codes beyond those of a signal.
    pub fn log(out: ColorSpace, beyond: bool) -> Option<Ends> {
        let log = match (out.tf.signal(), beyond) {
            (true, false) => LogEnd::Both,
            (true, true) if out.tf.ends_at_zero() => LogEnd::Below,
            _ => return None,
        };
        Some(Ends { limit: None, white: None, soft: false, legal: None, log })
    }
    /// Nothing but the ends of a log: a picture that lies within them is as it was, to the bit.
    pub fn only_log(&self) -> bool {
        self.log != LogEnd::No
    }
    pub fn of(c: &ColorSettings, out: ColorSpace) -> Option<Ends> {
        let legal = pn_color::legal::range(&c.broadcast_safe).map(|range| Legal { range, luma: pn_color::legal::luma(out.gamut == Gamut::Rec2020), mark: false });
        let e = Ends { limit: limit_of(c, out), white: white_of(c).filter(|w| *w != out.gamut.white()), soft: Drt::parse(&c.drt) != Drt::Aces2, legal, log: LogEnd::No };
        (e.limit.is_some() || e.white.is_some() || e.legal.is_some()).then_some(e)
    }
    /// Stripes where the legal range brought something inside, when somebody watches and asked for them.
    pub fn marked(mut self, on: bool) -> Ends {
        if let Some(l) = &mut self.legal {
            l.mark = on
        }
        self
    }
    /// Linear RGB of the output -> the same with the white that was chosen; the white itself is as bright as the display can show it.
    pub fn whitened(&self, out: Gamut) -> Mat3 {
        let Some(w) = self.white else { return Mat3::ID };
        let m = out.to_xyz().inverse().mul(&bradford(out.white(), w)).mul(&out.to_xyz());
        let top = m.apply([1.0; 3]).into_iter().fold(0.0, f64::max);
        Mat3::diag(1.0 / top, 1.0 / top, 1.0 / top).mul(&m)
    }
}
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct EndU {
    into: M3,
    back: M3,
    tf: Tf,
    luma: [f32; 4],
    rgc: [f32; 4],
    a: [f32; 4],
    legal: [f32; 4],
    k: [f32; 4],
}
/// Of the way to the edge of the gamut, where colours begin to be compressed.
const THRESHOLD: f64 = 0.9;
/// Scales that bring the corners of `out`, and a little beyond, to the edge of `limit`.
fn scales(out: Gamut, limit: Gamut) -> [f64; 3] {
    let m = out.to(limit);
    let mut far = [1.0f64; 3];
    for p in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [1., 1., 0.], [0., 1., 1.], [1., 0., 1.]] {
        let d = m.apply(p);
        let a = d[0].max(d[1]).max(d[2]);
        (0..3).for_each(|c| far[c] = far[c].max((a - d[c]) / a));
    }
    far.map(|f| pn_color::compress_scale(THRESHOLD, f * 1.02 + 0.01))
}
fn lib() -> Result<pn_gpu::Lib> {
    gpu().compile("ends", &format!("{}\n{}", pn_color::MSL, include_str!("shaders/ends.metal")))
}
/// Over the picture in `target`.
pub(crate) fn draw(cmd: &mut Cmd, plan: &Plan, target: &Tex) -> Result<()> {
    let Some(e) = &plan.ends else { return Ok(()) };
    let (out, limit) = (plan.out, e.limit.unwrap_or(plan.out.gamut));
    let white = e.whitened(out.gamut);
    let l = out.gamut.luma();
    let s = scales(out.gamut, limit);
    // light of the peak, as the encoding counts it
    let top = match out.tf {
        Transfer::Pq => plan.peak as f64 / HDR_WHITE_NITS,
        _ => 1.0,
    };
    let u = EndU {
        into: out.gamut.to(limit).mul(&white).msl(),
        back: limit.to(out.gamut).msl(),
        tf: out.tf.into(),
        luma: [l[0] as f32, l[1] as f32, l[2] as f32, (1.0 / hlg_gamma((plan.peak as f64).clamp(100.0, 10000.0))) as f32],
        rgc: [s[0] as f32, s[1] as f32, s[2] as f32, if e.soft { THRESHOLD } else { 1e9 } as f32],
        a: [e.limit.is_some() as u8 as f32, top as f32, (e.limit.is_some() || e.white.is_some()) as u8 as f32, e.log as u8 as f32], // (the order of `LogEnd`)
        legal: e.legal.map_or([0.0; 4], |l| [l.range[0] as f32, l.range[1] as f32, 1.0, l.mark as u8 as f32]),
        k: e.legal.map_or([0.0; 4], |l| [l.luma[0] as f32, l.luma[1] as f32, l.luma[2] as f32, 0.0]),
    };
    let half = [(0, Const::Bool(target.format() == fmt::RGBA16F))];
    let pso = gpu().render_pipeline(&lib()?, &PipelineDesc { vs: "end_vs", fs: "end_fs", color: &[target.format()], blend: Blend::None, constants: &half })?;
    cmd.render("ends", &[Target::keep(target)], |r| {
        r.pipeline(&pso);
        r.fs(0, &[u]);
        r.triangle()
    });
    Ok(())
}
