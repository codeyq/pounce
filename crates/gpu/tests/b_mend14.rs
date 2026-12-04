//! A command that is handed over in parts : how long it takes is what all of it takes, and when a part goes wrong, all of it has.
use pn_gpu::*;

const SRC: &str = "#include <metal_stdlib>\nusing namespace metal;\nkernel void busy(texture2d<float, access::write> o [[texture(0)]], uint2 p [[thread_position_in_grid]]) { float4 v = float4(float2(p), 0.3f, 0.7f); for (int i = 0; i < 3000; i++) { v = fract(v * v.wzyx + 0.013f); } o.write(v, p); }";
fn run(parts: bool, n: usize, label: &str) -> (pn_base::Result<GpuTiming>, u64) {
    let g = gpu();
    let k = g.compute_pipeline(&g.compile("b14", SRC).unwrap(), "busy", &[]).unwrap();
    let q = &g.background;
    let before = count::work();
    let mut cmd = q.cmd(label);
    for _ in 0..n {
        let t = q.texture(512, 512, fmt::RGBA16F);
        cmd.compute("busy", |e| {
            e.pipeline(&k);
            e.tex(0, &t);
            e.dispatch(512, 512)
        });
        cmd.did(1.0, if parts { 0.5 } else { 1e9 });
    }
    let r = cmd.commit().wait();
    (r, (count::work() - before).buffers)
}
#[test]
fn the_time_of_a_command_is_that_of_all_its_parts() {
    run(false, 1, "b14 warm").0.unwrap();
    let mut seen = vec![];
    for _ in 0..6 {
        let (whole, one) = run(false, 8, "b14 whole");
        let (parts, many) = run(true, 8, "b14 parts");
        assert!(one == 1 && many >= 9, "{one} {many}");
        seen.push(parts.unwrap().gpu_ms / whole.unwrap().gpu_ms);
    }
    println!("{seen:.2?}");
    // (the last part alone is nothing, or an eighth)
    assert!(seen.iter().any(|x| (0.6..2.0).contains(x)), "{seen:.2?}");
}
#[test]
fn a_part_that_goes_wrong_is_told() {
    assert!(run(true, 3, "b14 wrong").0.is_ok());
    pn_base::fault::arm("gpu.b14 wrong.part", 1);
    let (r, _) = run(true, 3, "b14 wrong");
    assert!(r.is_err() && pn_base::fault::left("gpu.b14 wrong.part") == 0, "a part went wrong and the whole is told to be right: {r:?}");
    assert!(run(true, 3, "b14 wrong").0.is_ok(), "the next one is right");
}
