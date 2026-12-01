//! Prints how every camera goes to white: display code and its slope per stop for neutrals, chroma of a warm highlight (OKLab).
use pn_color::*;
fn main() {
    let stops: Vec<f64> = (0..=13).map(|i| i as f64 * 0.5).collect();
    let row = |name: &str, p: &DrtParams, clip: f64| {
        let code = |x: f64| p.apply([x; 3])[1];
        let purity = |a: f64| {
            let z = Gamut::Rec709.to_xyz().apply(p.render([a, a * 0.78, a * 0.5]));
            let m1 = Mat3([
                0.8189330101,
                0.3618667424,
                -0.1288597137,
                0.0329845436,
                0.9293118715,
                0.0361456387,
                0.0482003018,
                0.2643662691,
                0.6338517070,
            ]);
            let m2 = Mat3([
                0.2104542553,
                0.7936177850,
                -0.0040720468,
                1.9779984951,
                -2.4285922050,
                0.4505937099,
                0.0259040371,
                0.7827717662,
                -0.8086757660,
            ]);
            let o = m2.apply(m1.apply(z).map(f64::cbrt));
            o[1].hypot(o[2])
        };
        let line = |what: &str, f: &dyn Fn(f64) -> f64| {
            let v: Vec<String> =
                stops.iter().map(|s| 0.18 * s.exp2()).map(|x| if x < clip { format!("{:6.3}", f(x)) } else { "     -".into() }).collect();
            println!("{name:20} {what:8} {}", v.join(" "));
        };
        line("code", &code);
        line("per stop", &|x| (code(x * 1.01) - code(x / 1.01)) / (2.0 * 1.01f64.log2()));
        line("chroma", &purity);
    };
    println!("{:29} {}", "stops above grey", stops.iter().map(|s| format!("{s:6.1}")).collect::<Vec<_>>().join(" "));
    let p = DrtParams::new(Drt::Pounce, Gamut::Rec709, space("rec709"), 100.0);
    row("plain curve", &p, 1e9);
    for d in SPACES {
        if let Some(c) = d.space.tf.sensor_clip() {
            row(&format!("{} {c:.1}", d.id), &p.clone().clip(Some(c)), c)
        }
    }
}
