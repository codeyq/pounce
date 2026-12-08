//! How far renderings turn colours: over the whole circle of hues, at several saturations and exposures, degrees of OKLab against the hue of the light, and the chroma.
//! cargo run -p pn-color --release --example hues [-- rec709|display-p3|pq|hlg]
use pn_color::*;

/// OKLab (B. Ottosson 2020): lightness, chroma, hue in degrees.
fn lch(g: Gamut, v: [f64; 3]) -> [f64; 3] {
    let m1 = Mat3([0.8189330101, 0.3618667424, -0.1288597137, 0.0329845436, 0.9293118715, 0.0361456387, 0.0482003018, 0.2643662691, 0.6338517070]);
    let m2 = Mat3([0.2104542553, 0.7936177850, -0.0040720468, 1.9779984951, -2.4285922050, 0.4505937099, 0.0259040371, 0.7827717662, -0.8086757660]);
    let o = m2.apply(m1.apply(g.to_xyz().apply(v)).map(f64::cbrt));
    [o[0], o[1].hypot(o[2]), o[2].atan2(o[1]).to_degrees()]
}
fn main() {
    let out = std::env::args().nth(1).unwrap_or("rec709".into());
    let peak = if is_hdr(space(&out)) { 1000.0 } else { 100.0 };
    for s in [1.0, 0.9, 0.7, 0.4] {
        println!("saturation {s} of the sRGB code; light of the brightest channel 1/16 to 16");
        for (n, d) in [("pounce", Drt::Pounce), ("pounce2", Drt::Pounce2), ("hue", Drt::Hue), ("aces2", Drt::Aces2)] {
            let p = DrtParams::new(d, Gamut::Rec709, space(&out), peak);
            println!(" {n}");
            for h in (0..360).step_by(15) {
                let f = |n: f64| {
                    let k = (n + h as f64 / 60.0) % 6.0;
                    Transfer::Srgb.decode(1.0 - s * k.min(4.0 - k).clamp(0.0, 1.0))
                };
                let c = [f(5.0), f(3.0), f(1.0)];
                let l = lch(Gamut::Rec709, c);
                print!("  {h:>3} {:>7.1} |", l[2]);
                for ev in -4..=4 {
                    let o = lch(p.out.gamut, p.render(c.map(|x| x * (ev as f64).exp2())));
                    print!(" {:>6.1} {:.3}", (o[2] - l[2] + 180.0).rem_euclid(360.0) - 180.0, o[1]);
                }
                println!();
            }
        }
    }
}
