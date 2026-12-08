//! Getting pixels out: encoder buffers, CPU images, readback.
use crate::uniforms::*;
use crate::*;
use pn_media::{Image, NewPixelBuffer, PixelBuffer};

/// Which codes a picture is written with.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Levels {
    /// Black to white in 64..940 (10 bits), nothing beyond, unless the picture has a legal range that reaches farther (`Tex::beyond`).
    Video,
    /// The same, with what lies below black and above white where there are codes for it (4..1019).
    VideoExtended,
    Full,
}
/// Convert a display-encoded composite into the Y'CbCr planes of an encoder pixel buffer (8/10-bit 4:2:0 / 4:2:2 / 4:4:4).
pub fn to_pixel_buffer(cmd: &mut Cmd, src: &Tex, dst: &NewPixelBuffer, matrix: u16, levels: Levels, dither_seed: u32) -> Result<()> {
    let full = levels == Levels::Full;
    let extended = levels == Levels::VideoExtended || levels == Levels::Video && src.beyond();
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
        off: [yo as f32, co as f32, co as f32, if extended { s as f32 } else { 0.0 }],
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
    read_part(q, src, color_space, [0, 0, src.width(), src.height()])
}
/// Bytes that are held of the way to a photo beside what its next step needs (`Cmd::thrifty`).
const HELD: u64 = 256 << 20;
/// What is read at a time: a photo of 60 megapixels would be there three times otherwise, as a texture, on its way, and as it was read.
const ON_ITS_WAY: usize = 64 << 20;
/// The same of a part of it (left, top, width, height).
pub fn read_part(q: &Queue, src: &Tex, color_space: &str, part: [u32; 4]) -> Result<Image> {
    let [_, _, w, h] = part;
    let mut px = vec![[0f32; 4]; w as usize * h as usize];
    rows(q, src, part, &mut |from, n, b| taken(b, src.format(), &mut px[from * w as usize..(from + n) * w as usize]))?;
    Ok(Image { w, h, px, color_space: color_space.into() })
}
/// The same for who needs some rows at a time: `take` gets the number of the first one, and their pixels.
pub fn read_rows(q: &Queue, src: &Tex, part: [u32; 4], take: &mut dyn FnMut(usize, &[[f32; 4]])) -> Result<()> {
    let mut px = vec![];
    rows(q, src, part, &mut |from, n, b| {
        px.resize(n * part[2] as usize, [0f32; 4]);
        taken(b, src.format(), &mut px)?;
        take(from, &px);
        Ok(())
    })
}
/// Rows of a texture on their way out: which is the first, how many, and where they are.
fn rows(q: &Queue, src: &Tex, [x, y, w, h]: [u32; 4], take: &mut dyn FnMut(usize, usize, &Buf) -> Result<()>) -> Result<()> {
    let row = w as usize * bytes_per_pixel(src.format());
    let rows = (ON_ITS_WAY / row.max(1)).clamp(1, h.max(1) as usize);
    let parts = (h as usize).div_ceil(rows);
    let n = |k: usize| rows.min(h as usize - k * rows);
    // (one is on its way while another one is taken over)
    let bufs: Vec<Buf> = (0..parts.min(2)).map(|_| q.buffer(rows * row)).collect();
    let copy = |k: usize| {
        let mut cmd = q.cmd("readback");
        cmd.copy_part_to_buffer(src, [x, y + (k * rows) as u32, w, n(k) as u32], &bufs[k % 2]);
        cmd.commit()
    };
    let mut next = (parts > 0).then(|| copy(0));
    for k in 0..parts {
        let now = next.take();
        next = (k + 1 < parts).then(|| copy(k + 1));
        now.map_or(Ok(Default::default()), |f| f.wait())?;
        take(k * rows, n(k), &bufs[k % 2])?
    }
    Ok(())
}
/// Pixels of a buffer as floats.
fn taken(b: &Buf, f: Fmt, out: &mut [[f32; 4]]) -> Result<()> {
    fn each<T: bytemuck::Pod + Sync>(b: &Buf, out: &mut [[f32; 4]], of: impl Fn(&T) -> [f32; 4] + Sync) {
        let n = out.len();
        b.view::<T, _>(0, n, |v| {
            let threads = if n < 1 << 20 { 1 } else { std::thread::available_parallelism().map_or(4, |n| n.get()).min(6) };
            let each = n.div_ceil(threads).max(1);
            let one = |(v, o): (&[T], &mut [[f32; 4]])| v.iter().zip(o).for_each(|(v, o)| *o = of(v));
            if threads == 1 {
                return one((v, out));
            }
            std::thread::scope(|s| v.chunks(each).zip(out.chunks_mut(each)).for_each(|x| drop(s.spawn(|| one(x)))))
        })
    }
    match f {
        Fmt::RGBA16Float => each::<[half::f16; 4]>(b, out, |p| p.map(|x| x.to_f32())),
        Fmt::RGBA32Float => each::<[f32; 4]>(b, out, |p| *p),
        Fmt::RGBA8Unorm => each::<[u8; 4]>(b, out, |p| p.map(|x| x as f32 / 255.0)),
        Fmt::BGRA8Unorm => each::<[u8; 4]>(b, out, |p| [p[2], p[1], p[0], p[3]].map(|x| x as f32 / 255.0)),
        Fmt::BGR10A2Unorm => each::<u32>(b, out, |p| [(p >> 20 & 1023) as f32 / 1023.0, (p >> 10 & 1023) as f32 / 1023.0, (p & 1023) as f32 / 1023.0, (p >> 30) as f32 / 3.0]),
        f => bail!("cannot read back {f:?}"),
    }
    Ok(())
}
/// Pixels from which on a picture that `render_rows` draws is large.
pub const LARGE: u64 = 8_000_000;
/// Bytes of the strips that `render_rows` draws, and of each of the two that are on their way out.
const STRIP: usize = 16 << 20;
/// Draws a picture for a file some rows at a time, where that can be (`Renderer::before_last`), and gives them away as `read_rows` does: bit for bit those of the whole
/// picture, which is never there. In 32 bits a channel that is a gigabyte of 60 megapixels. None: it has to be drawn whole.
pub fn render_rows(q: &Queue, plan: &Plan, frames: &dyn Frames, format: Fmt, part: [u32; 4], take: &mut dyn FnMut(usize, &[[f32; 4]])) -> Result<Option<RenderInfo>> {
    if format != fmt::RGBA32F {
        return Ok(None);
    }
    // (a large one that looks around itself works in pictures that are several times as large: one after the other, as the GPU does no two at a time)
    static ONE: Mutex<()> = Mutex::new(());
    let _one = (plan.opts.w as u64 * plan.opts.h as u64 > LARGE && Renderer::global().works_in_pictures(plan)).then(|| ONE.lock());
    let mut cmd = q.cmd("render_image");
    cmd.thrifty(HELD);
    let Some((last, info)) = Renderer::global().before_last(&mut cmd, plan, frames, format, q)? else { return Ok(None) };
    cmd.commit().wait()?;
    // (what it went through on its way)
    q.shrink_pool(HELD);
    let ([x, y, w, h], (across, _)) = (part, plan.size());
    // (strips begin at even rows, and are no higher than the picture)
    let first = y & !1;
    let rows = y + h - first;
    let n = (STRIP as u32 / (across.max(1) * 16) & !1).clamp(2, rows.next_multiple_of(2).max(2));
    let strips = rows.div_ceil(n);
    let tex = q.drawn(across, n, format);
    let bufs: Vec<Buf> = (0..strips.min(2)).map(|_| q.buffer(n as usize * w as usize * 16)).collect();
    // the rows of the frame that the strip k has of the part
    let of = |k: u32| ((first + k * n).max(y), (first + (k + 1) * n).min(y + h));
    let draw = |k: u32| {
        let (from, to) = of(k);
        let mut cmd = q.cmd("render_image");
        last.draw(&mut cmd, first + k * n, &tex);
        cmd.copy_part_to_buffer(&tex, [x, from - (first + k * n), w, to - from], &bufs[k as usize % 2]);
        cmd.commit()
    };
    let mut next = (strips > 0).then(|| draw(0));
    for k in 0..strips {
        let now = next.take();
        // (the next one is drawn while this one is taken over)
        next = (k + 1 < strips).then(|| draw(k + 1));
        now.map_or(Ok(Default::default()), |f| f.wait())?;
        let (from, to) = of(k);
        bufs[k as usize % 2].view::<[f32; 4], _>(0, (to - from) as usize * w as usize, |px| take((from - y) as usize, px))
    }
    // (what the last pass was made of is idle now, and may be as large as the photo)
    drop((last, tex, bufs));
    q.shrink_pool(HELD);
    Ok(Some(info))
}
/// Render a plan to a CPU image synchronously (stills, MCP frames, tests).
pub fn render_image(q: &Queue, plan: &Plan, frames: &dyn Frames) -> Result<(Image, RenderInfo)> {
    render_image_in(q, plan, frames, fmt::RGBA16F)
}
/// The same in a target of this format. Half floats hold 11 bits: between 0.5 and 1 they are up to a quarter of a step of 10 bits off what was worked out,
/// and 16 steps of 16 bits; with `RGBA32F` files of 16 bits have the codes that they should.
pub fn render_image_in(q: &Queue, plan: &Plan, frames: &dyn Frames, format: Fmt) -> Result<(Image, RenderInfo)> {
    let (w, h) = plan.size();
    render_part_in(q, plan, frames, format, [0, 0, w, h])
}
/// The same, and only a part of it is read (left, top, width, height).
pub fn render_part_in(q: &Queue, plan: &Plan, frames: &dyn Frames, format: Fmt, part: [u32; 4]) -> Result<(Image, RenderInfo)> {
    let (t, info) = render_texture(q, plan, frames, format, false)?;
    Ok((read_part(q, &t, space_of(plan), part)?, info))
}
/// The colour space that a picture of this plan is in.
pub fn space_of(plan: &Plan) -> &str {
    plan.opts.output.as_deref().unwrap_or(&plan.project.color.output)
}
/// Draws a plan and waits for it: for who reads it (`read_part`) when the frames that it is made of are gone. `thrifty`: it is large, and made for a file.
pub fn render_texture(q: &Queue, plan: &Plan, frames: &dyn Frames, format: Fmt, thrifty: bool) -> Result<(Tex, RenderInfo)> {
    let (w, h) = plan.size();
    let t = q.texture(w, h, format);
    let mut cmd = q.cmd("render_image");
    if thrifty {
        cmd.thrifty(HELD)
    }
    let info = Renderer::global().render(&mut cmd, plan, frames, &t, q)?;
    cmd.commit().wait()?;
    if thrifty {
        // (what it went through on its way)
        q.shrink_pool(HELD)
    }
    Ok((t, info))
}
