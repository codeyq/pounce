//! CPU mirrors of the structs in layer.metal / color.metal. Every size is asserted.
use bytemuck::{Pod, Zeroable};
use pn_color::*;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable, Debug)]
pub struct Tf {
    pub kind: u32,
    pub k: [f32; 11],
}
impl From<Transfer> for Tf {
    fn from(t: Transfer) -> Tf {
        let p = t.params();
        Tf { kind: p.kind, k: p.k }
    }
}
pub type M3 = [[f32; 4]; 3];
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable, Debug)]
pub struct DrtU {
    pub to_display: M3,
    pub rgc: [f32; 4],
    pub look: [f32; 4],
    pub luma: [f32; 4],
    pub ts: [f32; 4],
    pub clip: [f32; 4],
    pub peak: f32,
    pub scale: f32,
    pub light: u32,
    pub mode: u32,
    pub hlg_inv_gamma: f32,
    pub shoulder: f32,
    pub from: f32,
    pub clipped: f32,
    pub out_tf: Tf,
    pub power: [f32; 4],
    pub hue_of: M3,
    pub shown: M3,
}
/// `DrtU::light`: what linear light means that is converted without being rendered (`LIGHT_…` of color.metal).
pub mod light {
    /// What the encoding means by 1.
    pub const CODED: u32 = 0;
    /// 1 = 203 nits on the display.
    pub const DISPLAY: u32 = 1;
    /// HLG scene light, 1 = its reference white.
    pub const HLG: u32 = 2;
    /// As DISPLAY, with the highlights of SDR stretched to reference white (`pn_color::Expansion`; `DrtU::ts`).
    pub const EXPANDED: u32 = 3;
    /// HDR that SDR shows by BT.2408 (`DrtU::ts`: peak of the recording, its reference white, whether it is HLG).
    pub const TO_SDR: u32 = 4;
}
impl DrtU {
    pub fn new(p: &DrtParams) -> DrtU {
        let l = p.out.gamut.luma();
        DrtU {
            to_display: p.to_display.msl(),
            rgc: [p.rgc_scale[0] as f32, p.rgc_scale[1] as f32, p.rgc_scale[2] as f32, p.ch.threshold as f32],
            look: [p.ch.per_channel as f32, p.ch.white_power as f32, p.ch.toe as f32, p.green as f32],
            luma: [l[0] as f32, l[1] as f32, l[2] as f32, p.ch.blue.1 as f32],
            ts: [p.ts.g as f32, p.ts.t1 as f32, p.ts.s2 as f32, p.ts.m2 as f32],
            clip: p.ts.shoulder.map_or([0.0; 4], |s| [s.code, s.slope, s.bend, s.stops].map(|v| v as f32)),
            peak: p.peak as f32,
            scale: p.scale as f32,
            light: 0,
            mode: if p.aces.is_some() { 3 } else if p.hue.is_some() { 2 } else if p.vivid.is_some() { 4 } else { (p.drt != Drt::None) as u32 },
            hlg_inv_gamma: p.above.map_or(1.0 / hlg_gamma(p.peak), |a| a.share) as f32,
            shoulder: p.ts.k as f32,
            from: p.ts.shoulder.map_or(0.0, |s| s.from as f32),
            clipped: p.ts.shoulder.map_or(0.0, |s| s.clip as f32),
            out_tf: p.out.tf.into(),
            power: [if p.aces.is_some() { p.contrast } else { p.ts.p }, p.above.map_or(0.0, |a| a.from), p.above.map_or(0.0, |a| a.code), p.above.map_or(0.0, |a| a.slope)].map(|v| v as f32),
            hue_of: match (&p.aces, p.hue) {
                (Some(a), _) => p.out.gamut.to(a.limit).msl(),
                (_, Some(h)) => h.light.msl(),
                _ => p.vivid.map_or([[0.0; 4]; 3], |x| x.light.msl()),
            },
            shown: match (&p.aces, p.hue) {
                (Some(a), _) => a.limit.to(p.out.gamut).msl(),
                (_, Some(h)) => h.shown.msl(),
                _ => p.vivid.map_or([[0.0; 4]; 3], |x| x.shown.msl()),
            },
        }
    }
}
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable, Debug)]
pub struct LayerU {
    pub dst2src: M3,
    pub src_rect: [f32; 4],
    pub chroma: [f32; 4],
    pub yuv: M3,
    pub yuv_off: [f32; 4],
    pub src_to_node: M3,
    pub node_to_out: M3,
    pub misc: [f32; 4],
    pub crop: [f32; 4],
    pub out_size: [f32; 4],
    pub layer_size: [f32; 4],
    pub kinds: [u32; 4],
    pub flags: [u32; 4],
    pub cubic: [f32; 4],
    pub ext: [f32; 4],
    pub ext2: [u32; 4],
    pub stores: [[u32; 4]; 2],
    pub src_tf: Tf,
    pub node_tf: Tf,
    pub out_tf: Tf,
    pub drt: DrtU,
    pub lut_to_out: M3,
    pub from_display: M3,
    pub look_in: M3,
    pub look_out: M3,
    pub stay: [f32; 4],
    pub stay_soft: [f32; 4],
    pub ap_to_node: M3,
    pub strip: [u32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable, Debug, PartialEq)]
pub struct NodeU {
    pub bal: [[f32; 4]; 4],
    pub mixer: [[f32; 4]; 4],
    pub lift: [f32; 4],
    pub inv_gamma: [f32; 4],
    pub gain: [f32; 4],
    pub offset: [f32; 4],
    pub log_sh: [f32; 4],
    pub log_mid: [f32; 4],
    pub log_hi: [f32; 4],
    pub log_range: [f32; 4],
    pub hdr_global: [f32; 4],
    pub tone: [f32; 4],
    pub hue_rot: [f32; 4],
    pub recov: [f32; 4],
    pub qual: [[f32; 4]; 7],
    pub key: [f32; 4],
    pub lut_info: [f32; 4],
    pub curve_a: [i32; 4],
    pub curve_b: [i32; 4],
    pub curve_c: [i32; 4],
    pub win: [u32; 4],
    /// (as long as `XformU`)
    pub spare: [f32; 4],
}
/// Parameters of a colour space transform node; occupies a `NodeU` slot.
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable, Debug)]
pub struct XformU {
    pub m: M3,
    pub from_display: M3,
    pub in_tf: Tf,
    pub out_tf: Tf,
    pub drt: DrtU,
    pub mode: [f32; 4],
    pub rgc: [f32; 4],
}
impl From<XformU> for NodeU {
    fn from(x: XformU) -> NodeU {
        let mut n: NodeU = Zeroable::zeroed();
        bytemuck::bytes_of_mut(&mut n)[..size_of::<XformU>()].copy_from_slice(bytemuck::bytes_of(&x));
        n
    }
}
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable, Debug)]
pub struct WinU {
    pub a: [u32; 4],
    pub c: [f32; 4],
    pub r: [f32; 4],
    pub soft: [f32; 4],
    pub b: [u32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable, Debug)]
pub struct YuvU {
    pub m: M3,
    pub off: [f32; 4],
    pub scale: [f32; 4],
    pub a: [u32; 4],
    pub noise: [u32; 4],
}
const _: () = {
    assert!(
        size_of::<Tf>() == 48
            && size_of::<DrtU>() == 320
            && size_of::<LayerU>() == 1168
            && size_of::<XformU>() == 544
            && size_of::<XformU>() <= size_of::<NodeU>()
            && size_of::<NodeU>() == 544
            && size_of::<WinU>() == 80
            && size_of::<YuvU>() == 112
    );
};

/// Y'CbCr -> R'G'B' with range expansion. Returns (matrix, offsets, sample scale) for samples read as normalized 0..1 from planes of `bits` precision
/// stored MSB-aligned in 16-bit (or 8-bit) texels.
pub fn yuv_matrix(matrix: u16, full: bool, bits: u8) -> (Mat3, [f64; 3], f64) {
    let (kr, kb) = match matrix {
        6 | 5 => (0.299, 0.114),
        9 | 10 => (0.2627, 0.0593),
        7 => (0.212, 0.087),
        _ => (0.2126, 0.0722),
    };
    let kg = 1.0 - kr - kb;
    let max = ((1u32 << bits) - 1) as f64;
    // container value -> code/max: 8-bit texel v*255 = code; 16-bit texel v*65535/2^(16-bits) = code
    let sample = if bits <= 8 { 1.0 } else { 65535.0 / ((1u32 << (16 - bits)) as f64) / max };
    let s = (1u32 << (bits - 8)) as f64;
    let (yo, yr, co, cr) = if full {
        (0.0, 1.0, ((1u32 << (bits - 1)) as f64) / max, 1.0)
    } else {
        (16.0 * s / max, 219.0 * s / max, 128.0 * s / max, 224.0 * s / max)
    };
    let m = Mat3([
        1.0 / yr,
        0.0,
        2.0 * (1.0 - kr) / cr,
        1.0 / yr,
        -2.0 * kb * (1.0 - kb) / kg / cr,
        -2.0 * kr * (1.0 - kr) / kg / cr,
        1.0 / yr,
        2.0 * (1.0 - kb) / cr,
        0.0,
    ]);
    (m, [yo, co, co], sample)
}
/// R'G'B' -> Y'CbCr for the encoder. Returns matrix rows (y, cb, cr), y scale/offset, c scale/offset in code/max units.
pub fn rgb_to_yuv(matrix: u16) -> Mat3 {
    let (kr, kb) = match matrix {
        6 | 5 => (0.299, 0.114),
        9 | 10 => (0.2627, 0.0593),
        7 => (0.212, 0.087),
        _ => (0.2126, 0.0722),
    };
    let kg = 1.0 - kr - kb;
    Mat3([kr, kg, kb, -kr / (2.0 * (1.0 - kb)), -kg / (2.0 * (1.0 - kb)), 0.5, 0.5, -kg / (2.0 * (1.0 - kr)), -kb / (2.0 * (1.0 - kr))])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn yuv_round_trip() {
        for m in [1u16, 6, 9] {
            for full in [false, true] {
                for bits in [8u8, 10, 12, 16] {
                    let (inv, off, _) = yuv_matrix(m, full, bits);
                    let f = rgb_to_yuv(m);
                    let max = ((1u32 << bits) - 1) as f64;
                    let s = (1u32 << (bits - 8)) as f64;
                    for rgb in [[1.0, 1.0, 1.0], [0.0; 3], [1.0, 0.0, 0.0], [0.2, 0.7, 0.4]] {
                        let y = f.apply(rgb);
                        let code = if full {
                            [y[0], y[1] + off[1], y[2] + off[2]]
                        } else {
                            [(16.0 + 219.0 * y[0]) * s / max, (128.0 + 224.0 * y[1]) * s / max, (128.0 + 224.0 * y[2]) * s / max]
                        };
                        let r = inv.apply([code[0] - off[0], code[1] - off[1], code[2] - off[2]]);
                        for c in 0..3 {
                            assert!((r[c] - rgb[c]).abs() < 1e-9, "{m} {full} {bits} {r:?} {rgb:?}")
                        }
                    }
                }
            }
        }
    }
}
