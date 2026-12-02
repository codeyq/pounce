//! Kernels that run beside each other (`Cmd::overlap`) wait for what they read and for those that read what they write over, and for nothing else.
use pn_gpu::*;

const N: u32 = 256;
const SOURCE: &str = "#include <metal_stdlib>
using namespace metal;
// slow on purpose, so that a kernel that does not wait is seen
kernel void next(texture2d<float, access::write> o [[texture(0)]], texture2d<float, access::read> t [[texture(4)]], uint2 p [[thread_position_in_grid]]) {
    float v = t.read(p).r, x = v; for (int i = 0; i < 400; i++) x = fract(x * 1.7f + 0.3f);
    o.write(float4(v + 1 + (x > 2 ? 1 : 0)), p);
}
kernel void both(texture2d<float, access::write> o [[texture(0)]], texture2d<float, access::read> a [[texture(4)]], texture2d<float, access::read> b [[texture(5)]], uint2 p [[thread_position_in_grid]]) { o.write(a.read(p) * 100 + b.read(p), p); }
kernel void into_buffer(texture2d<float, access::read> t [[texture(4)]], device float* o [[buffer(3)]], uint2 p [[thread_position_in_grid]]) { o[p.y * 256 + p.x] = t.read(p).r; }
kernel void double_it(device float* o [[buffer(3)]], uint i [[thread_position_in_grid]]) { float x = o[i]; for (int k = 0; k < 400; k++) x = fract(x * 1.7f + 0.3f); o[i] = o[i] * 2 + (x > 2 ? 1 : 0); }";
fn run(cmd: &mut Cmd, pso: &ComputePso, out: &Tex, ins: &[&Tex]) {
    cmd.compute("next", |e| {
        e.pipeline(pso);
        e.tex(0, out);
        for (i, t) in ins.iter().enumerate() {
            e.tex(4 + i, t)
        }
        e.dispatch(N as usize, N as usize)
    })
}
#[test]
fn what_depends_waits_and_nothing_else() {
    let g = gpu();
    let lib = g.compile("overlap", SOURCE).unwrap();
    let k = |n: &str| g.compute_pipeline(&lib, n, &[]).unwrap();
    let (next, both, into, double) = (k("next"), k("both"), k("into_buffer"), k("double_it"));
    let q = &g.main;
    for round in 0..20 {
        let tex = || q.texture(N, N, fmt::R32F);
        let zero = q.texture_from(N, N, fmt::R32F, &[0u8; (N * N * 4) as usize]);
        let (buf, out) = (q.buffer((N * N * 4) as usize), q.buffer((N * N * 4) as usize));
        let mut cmd = q.cmd("overlap");
        cmd.overlap(true);
        let before = count::work();
        // two chains side by side
        let (mut a, mut b) = (zero.clone(), zero.clone());
        for _ in 0..10 {
            let (x, y) = (tex(), tex());
            run(&mut cmd, &next, &x, &[&a]);
            run(&mut cmd, &next, &y, &[&b]);
            (a, b) = (x, y)
        }
        let w = count::work() - before;
        assert_eq!((w.kernels, w.turns, w.encoders), (20, 10, 1));
        // read by one, then written over by another that does not read it
        let c = tex();
        run(&mut cmd, &both, &c, &[&a, &b]);
        run(&mut cmd, &next, &a, &[&zero]);
        let d = tex();
        run(&mut cmd, &both, &d, &[&c, &a]);
        // through a buffer and back
        cmd.compute("into", |e| {
            e.pipeline(&into);
            e.tex(4, &d);
            e.buf(3, &buf);
            e.dispatch(N as usize, N as usize)
        });
        for _ in 0..2 {
            cmd.compute("double", |e| {
                e.pipeline(&double);
                e.buf(3, &buf);
                e.dispatch((N * N) as usize, 1)
            })
        }
        let w = count::work() - before;
        assert_eq!((w.kernels, w.turns, w.encoders), (26, 16, 1));
        cmd.overlap(false);
        let before = count::work();
        let e = tex();
        run(&mut cmd, &next, &e, &[&d]);
        let (f, h) = (tex(), tex());
        run(&mut cmd, &next, &f, &[&zero]);
        run(&mut cmd, &next, &h, &[&zero]);
        let w = count::work() - before;
        assert_eq!((w.kernels, w.turns, w.encoders), (3, 3, 1), "one after the other again");
        cmd.copy_to_buffer(&e, &out);
        cmd.commit().wait().unwrap();
        // 10 and 10 make 1010; with the 1 that was written over the first
        let v: Vec<f32> = buf.read(0, (N * N) as usize);
        assert!(v.iter().all(|x| *x == (1010.0 * 100.0 + 1.0) * 4.0), "round {round}: {}", v[0]);
        let v: Vec<f32> = out.read(0, (N * N) as usize);
        assert!(v.iter().all(|x| *x == 1010.0 * 100.0 + 2.0), "round {round}: {}", v[0]);
    }
}
