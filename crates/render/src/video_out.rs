//! What a video output sends (hw-video-io): the picture of the viewer scaled into the frame of the output, through the LUT of that output, as codes of its colour space, in
//! Y'CbCr 4:2:2 of 10 bits (v210). Where the output has fields, its upper and its lower lines are two moments.
use crate::viewer::Viewer;
use crate::*;

/// The colour space of an output and how its codes are written.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Wire {
    pub width: u32,
    pub height: u32,
    pub space: ColorSpace,
    /// ITU-T H.273: 1, 6, 9.
    pub matrix: u16,
    /// Codes 4 to 1019 instead of 64 to 940.
    pub full: bool,
}
/// The spaces that displays at an output know: HDR by the curve of the picture on BT.2020, everything else as BT.709 of gamma 2.4 (BT.1886).
pub fn space_of(picture: ColorSpace) -> ColorSpace {
    match picture.tf {
        Transfer::Pq | Transfer::Hlg => ColorSpace { gamut: Gamut::Rec2020, tf: picture.tf },
        _ => ColorSpace { gamut: Gamut::Rec709, tf: Transfer::Gamma24 },
    }
}
/// A picture, and where it lies in the frame (x, y, width, height).
#[derive(Clone)]
pub struct Moment {
    pub tex: Tex,
    pub space: ColorSpace,
    pub rect: [f32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct VoU {
    place: [[i32; 4]; 2],
    size: [u32; 4],
    m: [[f32; 4]; 3],
    codes: [f32; 4],
    to: [[f32; 4]; 3],
    from: uniforms::Tf,
    into: uniforms::Tf,
    noise: [u32; 4],
}
fn kernel() -> Result<ComputePso> {
    static S: OnceLock<String> = OnceLock::new();
    let lib = gpu().compile("video_out", S.get_or_init(|| format!("{}\n{}{}", pn_color::MSL, dither::msl(), include_str!("shaders/video_out.metal"))))?;
    gpu().compute_pipeline(&lib, "v210", &[])
}
/// Makes frames of one output; it keeps what scaling needs from one to the next.
#[derive(Default)]
pub struct Feed {
    of: [Viewer; 2],
}
impl Feed {
    /// The frame of `lines` (the upper ones, those of the second, fourth … row: the same moment where there are no fields) into `out`, words of v210. `seed`: of the noise
    /// that stands for what lies between two codes.
    pub fn draw(&mut self, cmd: &mut Cmd, q: &Queue, lines: [&Moment; 2], lut: Option<&Tex>, wire: &Wire, seed: u32, out: &Tex) -> Result<()> {
        let two = !lines[0].tex.ptr_eq(&lines[1].tex);
        let place = |r: [f32; 4]| {
            let (x, y) = (r[0].round() as i32, r[1].round() as i32);
            let (a, b) = ((r[0] + r[2]).round() as i32, (r[1] + r[3]).round() as i32);
            [x.clamp(0, wire.width as i32), y.clamp(0, wire.height as i32), a.clamp(0, wire.width as i32), b.clamp(0, wire.height as i32)]
        };
        let at = [place(lines[0].rect), place(lines[1].rect)];
        let mut t = vec![];
        for (i, m) in lines.iter().enumerate().take(1 + two as usize) {
            let (w, h) = ((at[i][2] - at[i][0]).max(1) as u32, (at[i][3] - at[i][1]).max(1) as u32);
            t.push(self.of[i].scaled(cmd, q, &m.tex, w, h)?);
        }
        let from = lines[0].space;
        let rows = |m: &Mat3| std::array::from_fn(|i| { let r = m.row(i); [r[0] as f32, r[1] as f32, r[2] as f32, 0.0] });
        let pick = |k: u32| (seed.wrapping_mul(k) >> 26, seed.wrapping_mul(k).rotate_left(13) >> 26);
        let ((lx, ly), (cx, cy)) = (pick(3242174889), pick(2447445413));
        let beyond = lines.iter().any(|m| m.tex.beyond());
        let u = VoU {
            place: if two { at } else { [at[0]; 2] },
            size: [wire.width, wire.height, two as u32, lut.is_some() as u32 | ((from != wire.space) as u32) << 1 | (beyond as u32) << 2],
            m: rows(&uniforms::rgb_to_yuv(wire.matrix)),
            codes: if wire.full { [4.0, 1015.0, 512.0, 1015.0] } else { [64.0, 876.0, 512.0, 896.0] },
            to: rows(&from.gamut.to(wire.space.gamut)),
            from: from.tf.into(),
            into: wire.space.tf.into(),
            noise: [lx, ly, cx, cy],
        };
        let k = kernel()?;
        let none = luts::LutStore::global().dummy();
        cmd.compute("video_out", |e| {
            e.pipeline(&k);
            e.tex(0, &t[0]);
            e.tex(1, t.last().unwrap_or(&t[0]));
            e.tex(2, lut.unwrap_or(&none));
            e.tex(3, out);
            e.data(0, &[u]);
            e.dispatch(out.width().div_ceil(4) as usize, wire.height as usize)
        });
        Ok(())
    }
}
