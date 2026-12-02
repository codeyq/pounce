//! Getting pixels out: encoder buffers, CPU images, readback.
use crate::uniforms::*;
use crate::*;
use pn_media::{Image, NewPixelBuffer, PixelBuffer};

/// Which codes a picture is written with.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Levels {
    /// Black to white in 64..940 (10 bits), nothing beyond.
    Video,
    /// The same, with what lies below black and above white where there are codes for it (4..1019).
    VideoExtended,
    Full,
}
/// Convert a display-encoded composite into the Y'CbCr planes of an encoder pixel buffer (8/10-bit 4:2:0 / 4:2:2 / 4:4:4).
pub fn to_pixel_buffer(cmd: &mut Cmd, src: &Tex, dst: &NewPixelBuffer, matrix: u16, levels: Levels, dither_seed: u32) -> Result<()> {
    let full = levels == Levels::Full;
    let f = dst.format().to_be_bytes();
    let (cw, ch, bits) = match &f {
        b"420v" | b"420f" | b"v0a8" => (2, 2, 8u32),
        b"x420" | b"xf20" => (2, 2, 10),
        b"422v" | b"422f" => (2, 1, 8),
        b"x422" | b"xf22" => (2, 1, 10),
        b"x444" | b"xf44" => (1, 1, 10),
        b"sv22" => (2, 1, 16),
        b"sv44" | b"s4as" => (1, 1, 16),
        _ => bail!("cannot encode into '{}'", fourcc_str(dst.format())),
    };
    let (y, c) = (
        dst.texture(0, PixelBuffer::plane_format(dst.format(), 0).unwrap())?,
        dst.texture(1, PixelBuffer::plane_format(dst.format(), 1).unwrap())?,
    );
    let max = ((1u64 << bits) - 1) as f64;
    let s = (1u64 << (bits - 8)) as f64;
    // values are codes, at the top of a 16-bit texel when there are more than 8 bits
    let z = if bits <= 8 { 1.0 / 255.0 } else { (1u64 << (16 - bits)) as f64 / 65535.0 };
    let m = rgb_to_yuv(matrix);
    let (yo, ys, cs) = if full { (0.0, max, max) } else { (16.0 * s, 219.0 * s, 224.0 * s) };
    let co = (1u64 << (bits - 1)) as f64;
    // another piece of the noise for every picture (R2 sequence)
    let at = |k: u32| (dither_seed.wrapping_mul(k) >> 26, dither_seed.wrapping_mul(k).rotate_left(13) >> 26);
    let ((lx, ly), (qx, qy)) = (at(3242174889), at(2447445413));
    let rows = |i: usize| {
        let r = m.row(i);
        [r[0] as f32, r[1] as f32, r[2] as f32, 0.0]
    };
    let u = YuvU {
        m: [rows(0), rows(1), rows(2)],
        // the first usable code
        off: [yo as f32, co as f32, co as f32, if levels == Levels::VideoExtended { s as f32 } else { 0.0 }],
        scale: [ys as f32, cs as f32, z as f32, max as f32],
        a: [cw, ch, if cw == 1 { 1 } else { 0 }, dither_seed],
        noise: [lx, ly, qx, qy],
    };
    let pso = encoder_kernel()?;
    cmd.compute("rgb_to_yuv", |e| {
        e.pipeline(&pso);
        e.tex(0, src);
        e.tex(1, &y);
        e.tex(2, &c);
        e.data(0, &[u]);
        e.dispatch(c.width() as usize, c.height() as usize)
    });
    Ok(())
}
fn encoder_kernel() -> Result<ComputePso> {
    static LIB: OnceLock<Lib> = OnceLock::new();
    let lib = match LIB.get() {
        Some(l) => l,
        None => {
            let src = format!("#include <metal_stdlib>\nusing namespace metal;\n{}{}", dither::msl(), include_str!("shaders/output.metal"));
            let l = gpu().compile("output", &src)?;
            LIB.get_or_init(|| l)
        }
    };
    gpu().compute_pipeline(lib, "rgb_to_yuv", &[])
}
/// Makes what `to_pixel_buffer` needs of the compiler, ahead of the first picture of a file.
pub fn warm() -> Result<()> {
    encoder_kernel().map(drop)
}
/// Blocking readback of a composite to f32 RGBA.
pub fn read_image(q: &Queue, src: &Tex, color_space: &str) -> Result<Image> {
    let (w, h) = (src.width(), src.height());
    let b = q.buffer(w as usize * h as usize * bytes_per_pixel(src.format()));
    let mut cmd = q.cmd("readback");
    cmd.copy_to_buffer(src, &b);
    cmd.commit().wait()?;
    let n = w as usize * h as usize;
    let px = match src.format() {
        Fmt::RGBA16Float => b.read::<[half::f16; 4]>(0, n).into_iter().map(|p| p.map(|x| x.to_f32())).collect(),
        Fmt::RGBA32Float => b.read::<[f32; 4]>(0, n),
        Fmt::RGBA8Unorm => b.read::<[u8; 4]>(0, n).into_iter().map(|p| p.map(|x| x as f32 / 255.0)).collect(),
        Fmt::BGRA8Unorm => b.read::<[u8; 4]>(0, n).into_iter().map(|p| [p[2], p[1], p[0], p[3]].map(|x| x as f32 / 255.0)).collect(),
        Fmt::BGR10A2Unorm => b
            .read::<u32>(0, n)
            .into_iter()
            .map(|p| {
                [(p >> 20 & 1023) as f32 / 1023.0, (p >> 10 & 1023) as f32 / 1023.0, (p & 1023) as f32 / 1023.0, (p >> 30) as f32 / 3.0]
            })
            .collect(),
        f => bail!("cannot read back {f:?}"),
    };
    Ok(Image { w, h, px, color_space: color_space.into() })
}
/// Render a plan to a CPU image synchronously (stills, MCP frames, tests).
pub fn render_image(q: &Queue, plan: &Plan, frames: &dyn Frames) -> Result<(Image, RenderInfo)> {
    render_image_in(q, plan, frames, fmt::RGBA16F)
}
/// The same in a target of this format. Half floats hold 11 bits: between 0.5 and 1 they are up to a quarter of a step of 10 bits off what was worked out,
/// and 16 steps of 16 bits; with `RGBA32F` files of 16 bits have the codes that they should.
pub fn render_image_in(q: &Queue, plan: &Plan, frames: &dyn Frames, format: Fmt) -> Result<(Image, RenderInfo)> {
    let t = q.texture(plan.opts.w, plan.opts.h, format);
    let mut cmd = q.cmd("render_image");
    let info = Renderer::global().render(&mut cmd, plan, frames, &t, q)?;
    cmd.commit().wait()?;
    Ok((read_image(q, &t, plan.opts.output.as_deref().unwrap_or(&plan.project.color.output))?, info))
}
