//! Content light level of what is written (CTA-861.3): the brightest component of any pixel and the brightest frame average, for the HDR10
//! metadata of a render.
use pn_base::Result;
use pn_gpu::{Buf, Cmd, ComputePso, Queue, Tex, gpu};
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Light {
    /// Brightest of R, G and B of any pixel, nits.
    pub max_cll: f32,
    /// Highest average of the brightest components of a frame, nits.
    pub max_fall: f32,
}
impl Light {
    pub fn join(&mut self, o: Light) {
        self.max_cll = self.max_cll.max(o.max_cll);
        self.max_fall = self.max_fall.max(o.max_fall);
    }
}
const SOURCE: &str = r#"
#include <metal_stdlib>
using namespace metal;
static float nits(float v) {
    float p = pow(saturate(v), 1.0 / 78.84375);
    return 10000.0 * pow(max(p - 0.8359375, 0.0) / (18.8515625 - 18.6875 * p), 1.0 / 0.1593017578125);
}
// one thread per block of 8 x 8 pixels; nits in sixteenths, the sum in 64 bits
kernel void light(texture2d<float, access::read> t [[texture(0)]], device atomic_uint *out [[buffer(0)]], uint2 at [[thread_position_in_grid]]) {
    uint2 size = uint2(t.get_width(), t.get_height()), a = at * 8, b = min(a + 8, size);
    float top = 0, sum = 0;
    for (uint y = a.y; y < b.y; y++) {
        for (uint x = a.x; x < b.x; x++) {
            float3 c = t.read(uint2(x, y)).rgb;
            float n = nits(max3(c.r, c.g, c.b));
            top = max(top, n);
            sum += n;
        }
    }
    uint add = uint(sum * 16.0 + 0.5);
    uint old = atomic_fetch_add_explicit(&out[0], add, memory_order_relaxed);
    if (old + add < old) atomic_fetch_add_explicit(&out[1], 1, memory_order_relaxed);
    atomic_fetch_max_explicit(&out[2], uint(top * 16.0 + 0.5), memory_order_relaxed);
}
"#;
/// Measures pictures in PQ code values as they go to the encoder.
pub struct Meter(ComputePso);
/// What one command buffer will have measured.
pub struct Reading(Buf, f64);
impl Meter {
    pub fn new() -> Result<Meter> {
        let g = gpu();
        Ok(Meter(g.compute_pipeline(&g.compile("light", SOURCE)?, "light", &[])?))
    }
    pub fn record(&self, cmd: &mut Cmd, q: &Queue, tex: &Tex) -> Reading {
        let b = q.buffer(12);
        b.write(0, &[0u32; 3]);
        let (w, h) = (tex.width() as usize, tex.height() as usize);
        cmd.compute("light", |e| {
            e.pipeline(&self.0);
            e.tex(0, tex);
            e.buf(0, &b);
            e.dispatch(w.div_ceil(8), h.div_ceil(8));
        });
        Reading(b, (w * h).max(1) as f64)
    }
}
impl Reading {
    /// Once the command buffer is done.
    pub fn read(&self) -> Light {
        let v = self.0.read::<u32>(0, 3);
        Light { max_cll: v[2] as f32 / 16.0, max_fall: (((v[1] as u64) << 32 | v[0] as u64) as f64 / 16.0 / self.1) as f32 }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_gpu::fmt;
    #[test]
    fn brightest_pixel_and_frame_average() {
        // a quarter of the picture at 1000 nits in one channel, the rest at 100; odd size, so that blocks are cut
        let (w, h) = (4098u32, 2166u32);
        let (hi, lo) = (0.751_827_1f32, 0.508_078_4f32);
        let mut px = vec![[0f32; 4]; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                px[(y * w + x) as usize] = if x < w / 2 && y < h / 2 { [lo, 0.1, hi, 1.0] } else { [lo, lo, lo, 1.0] };
            }
        }
        let g = gpu();
        let q = &g.background;
        let tex = q.texture_from(w, h, fmt::RGBA32F, bytemuck::cast_slice(&px));
        let m = Meter::new().unwrap();
        let mut cmd = q.cmd("light");
        let r = m.record(&mut cmd, q, &tex);
        cmd.commit().wait().unwrap();
        let l = r.read();
        assert!((l.max_cll - 1000.0).abs() < 2.0 && (l.max_fall - 325.0).abs() < 1.0, "{l:?}");
    }
}
