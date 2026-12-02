//! Pictures that only passes draw into are kept compressed by the GPU: there is more memory behind them than behind those that kernels may write, for what it
//! keeps of how they are compressed, and a kernel that tries to write one is refused.
use pn_gpu::*;

#[test]
fn what_is_only_drawn_is_compressed() {
    let q = &gpu().main;
    for f in [fmt::RGBA16F, fmt::BGR10A2, fmt::RGBA8, fmt::R16F, fmt::RGBA32F, fmt::R32F] {
        let (a, b) = (q.drawn(3840, 2160, f), q.texture(3840, 2160, f));
        println!("{f:?}: {} against {}", a.allocated(), b.allocated());
        assert!(!a.writable() && b.writable());
        if [fmt::RGBA16F, fmt::BGR10A2, fmt::RGBA8].contains(&f) {
            assert!(a.allocated() > b.allocated(), "{f:?}: {} {}", a.allocated(), b.allocated());
        }
    }
    // each comes back from its own place in the pool
    drop(q.drawn(640, 360, fmt::RGBA16F));
    assert!(q.texture(640, 360, fmt::RGBA16F).writable());
    drop(q.texture(640, 360, fmt::RGBA16F));
    assert!(!q.drawn(640, 360, fmt::RGBA16F).writable());
}
#[test]
fn no_kernel_writes_it() {
    let g = gpu();
    let src = "#include <metal_stdlib>\nusing namespace metal;\nkernel void fill(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 p [[thread_position_in_grid]]) { o.write(t.read(p) + 1, p); }";
    let k = g.compute_pipeline(&g.compile("drawn", src).unwrap(), "fill", &[]).unwrap();
    let q = &g.main;
    let run = |from: &Tex, to: &Tex| {
        let mut cmd = q.cmd("drawn");
        cmd.render("clear", &[Target::clear(from, [0.25, 0.5, 0.75, 1.0])], |_| {});
        cmd.compute("fill", |e| {
            e.pipeline(&k);
            e.tex(0, to);
            e.tex(4, from);
            e.dispatch(64, 64)
        });
        let b = q.buffer(64 * 64 * 8);
        cmd.copy_to_buffer(to, &b);
        cmd.commit().wait().map(|_| b.read::<half::f16>(0, 4))
    };
    let (drawn, plain) = (q.drawn(64, 64, fmt::RGBA16F), q.texture(64, 64, fmt::RGBA16F));
    let v = run(&drawn, &plain).unwrap();
    assert_eq!(v.iter().map(|x| x.to_f32()).collect::<Vec<_>>(), [1.25, 1.5, 1.75, 2.0]);
    let e = run(&plain, &drawn).unwrap_err().to_string();
    assert!(e.contains("cannot be written by a kernel"), "{e}");
}
