//! Visual check of the display rendering transform: hue sweeps × exposure, grey ramp, skin and sky patches.
//! cargo run -p pn-color --release --example drt_chart -- out.ppm
use pn_color::*;
use std::io::Write;

fn hsv(h: f64, s: f64, v: f64) -> [f64; 3] {
    let f = |n: f64| {
        let k = (n + h * 6.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}
fn main() {
    let out = std::env::args().nth(1).unwrap_or("drt.ppm".into());
    let names = [("pounce", Drt::Pounce), ("filmic", Drt::Filmic), ("aces", Drt::Aces)];
    let (w, h_panel) = (1200usize, 420usize);
    let gamuts = [Gamut::Rec709, Gamut::Rec2020];
    let h = h_panel * names.len();
    let mut px = vec![0u8; w * gamuts.len() * h * 3];
    let total_w = w * gamuts.len();
    for (gi, g) in gamuts.iter().enumerate() {
        for (di, (_, d)) in names.iter().enumerate() {
            let p = DrtParams::new(*d, Gamut::DavinciWide, space("rec709"), 100.0);
            let to = g.to(Gamut::DavinciWide);
            for y in 0..h_panel {
                for x in 0..w {
                    let (u, v) = (x as f64 / w as f64, y as f64 / h_panel as f64);
                    let lin = if v < 0.12 {
                        // neutral ramp, 16 stops
                        [0.18 * 2f64.powf(-8.0 + 16.0 * u); 3]
                    } else {
                        // hue across, exposure down: -5 .. +7 stops at full saturation
                        let e = -5.0 + 12.0 * (1.0 - (v - 0.12) / 0.88);
                        hsv(u, 1.0, 0.18 * 2f64.powf(e))
                    };
                    let o = p.apply(to.apply(lin));
                    let i = ((di * h_panel + y) * total_w + gi * w + x) * 3;
                    for c in 0..3 {
                        // Rec.709 gamma 2.4 code shown as is
                        px[i + c] = (o[c].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    }
                }
            }
        }
    }
    let mut f = std::fs::File::create(&out).unwrap();
    write!(f, "P6\n{} {}\n255\n", total_w, h).unwrap();
    f.write_all(&px).unwrap();
}
