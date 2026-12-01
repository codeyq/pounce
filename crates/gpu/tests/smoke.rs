use pn_gpu::*;
#[test]
fn render_compute_readback() {
    let g = gpu();
    let lib = g.compile("t", r#"
#include <metal_stdlib>
using namespace metal;
struct V { float4 p [[position]]; float2 uv; };
vertex V vs(uint i [[vertex_id]]) { float2 u = float2((i << 1) & 2, i & 2); return V{float4(u * float2(2, -2) + float2(-1, 1), 0, 1), u}; }
fragment float4 fs(V v [[stage_in]], constant float4& c [[buffer(0)]]) { return float4(v.uv, c.b, 1); }
kernel void k(texture2d<float, access::read> a [[texture(0)]], device float4* o [[buffer(0)]], uint2 p [[thread_position_in_grid]]) { o[p.y * 4 + p.x] = a.read(p); }
"#).unwrap();
    let pso =
        g.render_pipeline(&lib, &PipelineDesc { vs: "vs", fs: "fs", color: &[fmt::RGBA16F], blend: Blend::None, constants: &[] }).unwrap();
    let k = g.compute_pipeline(&lib, "k", &[]).unwrap();
    for _ in 0..3 {
        let t = g.main.texture(4, 4, fmt::RGBA16F);
        let b = g.main.buffer(256);
        let mut c = g.main.cmd("smoke");
        c.render("r", &[Target::overwrite(&t)], |e| {
            e.pipeline(&pso);
            e.fs(0, &[[0f32, 0., 0.25, 0.]]);
            e.triangle();
        });
        c.compute("k", |e| {
            e.pipeline(&k);
            e.tex(0, &t);
            e.buf(0, &b);
            e.dispatch(4, 4);
        });
        let r = c.commit().wait().unwrap();
        assert!(r.ok);
        let v: Vec<[f32; 4]> = b.read(0, 16);
        assert_eq!(v[0], [0.125, 0.125, 0.25, 1.0]);
        assert_eq!(v[15], [0.875, 0.875, 0.25, 1.0]);
    }
    assert!(g.compile("bad", "kernel void x(").is_err());
}
#[test]
fn pixel_buffer_planes() {
    let mut p = PixelBuffer::new(64, 32, fourcc(b"x420")).unwrap();
    p.map_write(0, |d, bpr| {
        for y in 0..32 {
            for x in 0..64 {
                let v = ((x * 16) as u16) << 6;
                d[y * bpr + x * 2..][..2].copy_from_slice(&v.to_le_bytes());
            }
        }
    })
    .unwrap();
    let p = p.freeze();
    let t = p.texture(0, PixelBuffer::plane_format(p.format(), 0).unwrap()).unwrap();
    assert_eq!((t.width(), t.height()), (64, 32));
    let uv = p.texture(1, PixelBuffer::plane_format(p.format(), 1).unwrap()).unwrap();
    assert_eq!((uv.width(), uv.height()), (32, 16));
    let g = gpu();
    let lib = g.compile("pb", "#include <metal_stdlib>\nusing namespace metal; kernel void k(texture2d<float, access::read> a [[texture(0)]], device float* o [[buffer(0)]], uint2 p [[thread_position_in_grid]]) { o[p.x] = a.read(uint2(p.x, 3)).r; }").unwrap();
    let k = g.compute_pipeline(&lib, "k", &[]).unwrap();
    let b = g.main.buffer(256);
    let mut c = g.main.cmd("pb");
    c.compute("k", |e| {
        e.pipeline(&k);
        e.tex(0, &t);
        e.buf(0, &b);
        e.dispatch(64, 1);
    });
    c.commit().wait().unwrap();
    let v: Vec<f32> = b.read(0, 64);
    for x in 0..64 {
        assert!((v[x] * 65535.0 / 64.0 - (x * 16) as f32).abs() < 0.01);
    }
}
#[test]
fn lut3d_and_shared_readback() {
    let g = gpu();
    let data: Vec<[f32; 4]> = (0..27).map(|i| [(i % 3) as f32 / 2., (i / 3 % 3) as f32 / 2., (i / 9) as f32 / 2., 1.]).collect();
    let _t = g.main.texture3d([3; 3], &data);
    let t = g.main.texture_from(2, 2, fmt::RGBA8, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
    assert_eq!(t.read(), (1..=16).collect::<Vec<u8>>());
}
/// `play-color-accurate`: what a window shows is said to be Display P3 (the system brings it to the display from there), also with more light than white,
/// where the codes go on above 1.
#[test]
fn the_layer_of_a_window_is_display_p3() {
    use objc2_core_graphics::{CGColorSpace, kCGColorSpaceDisplayP3, kCGColorSpaceExtendedDisplayP3};
    let s = Surface::new();
    // SAFETY: constant names exported by CoreGraphics.
    let (p3, more) = unsafe { (kCGColorSpaceDisplayP3, kCGColorSpaceExtendedDisplayP3) };
    for (edr, name, format) in [(false, p3, fmt::BGR10A2), (true, more, fmt::RGBA16F), (false, p3, fmt::BGR10A2)] {
        s.set_edr(edr);
        let cs = s.layer().colorspace().expect("the layer has a colour space");
        assert_eq!(CGColorSpace::name(Some(&cs)).unwrap().to_string(), name.to_string(), "edr {edr}");
        assert_eq!((s.format(), s.edr(), s.layer().wantsExtendedDynamicRangeContent()), (format, edr, edr));
    }
}
/// `play-engine`: the texture of a plane is the memory of its buffer and no copy: what is written there afterwards is what the GPU reads.
#[test]
fn a_texture_of_a_picture_is_its_memory() {
    let g = gpu();
    for (format, name) in [(*b"x420", fmt::R16), (*b"420v", fmt::R8)] {
        let mut pb = PixelBuffer::new(64, 32, u32::from_be_bytes(format)).unwrap();
        let wide = if name == fmt::R16 { 2 } else { 1 };
        pb.map_write(0, |b, _| b.fill(0x10)).unwrap();
        let t = pb.texture(0, name).unwrap();
        let read = |t: &Tex| -> Vec<u8> {
            let out = g.main.buffer(64 * 32 * wide);
            let mut c = g.main.cmd("read");
            c.copy_to_buffer(t, &out);
            c.commit().wait().unwrap();
            out.read::<u8>(0, 64 * 32 * wide)
        };
        assert!(read(&t).iter().all(|b| *b == 0x10));
        pb.map_write(0, |b, _| b.fill(0xa0)).unwrap();
        assert!(read(&t).iter().all(|b| *b == 0xa0), "the texture holds what was there when it was made");
    }
}
