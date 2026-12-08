//! What oranges become: by every rendering, and where a recording in one log of DJI is read as another.
//! cargo run -p pn-color --example oranges
use pn_color::chart::Chart;
use pn_color::*;

/// Hue (degrees, above 180 below zero) and saturation of display codes, as a colour picker tells them.
fn hsv(v: [f64; 3]) -> (f64, f64) {
    let (a, b) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
    let d = (a - b).max(1e-9);
    let h = if a == v[0] { (v[1] - v[2]) / d } else if a == v[1] { (v[2] - v[0]) / d + 2.0 } else { (v[0] - v[1]) / d + 4.0 };
    (if h > 3.0 { h * 60.0 - 360.0 } else { h * 60.0 }, d / a.max(1e-9))
}
fn main() {
    let chart = Chart::named("colorchecker").unwrap().light(Gamut::Rec709, (0.3127, 0.329));
    let srgb = |r: f64, g: f64, b: f64| [r, g, b].map(|c| Transfer::Srgb.decode(c / 255.0));
    let colours = [("chart, orange", chart[6]), ("chart, moderate red", chart[8]), ("sRGB 235 95 25", srgb(235., 95., 25.)), ("sRGB 255 80 0", srgb(255., 80., 0.))];
    let show = |what: &str, f: &dyn Fn([f64; 3]) -> [f64; 3], c: [f64; 3]| {
        print!("  {what:<30}");
        for ev in [-1.0, 0.0, 1.0, 2.0f64] {
            let v = f(c.map(|l| l * ev.exp2()));
            let (h, s) = hsv(v);
            print!(" | {ev:+.0} {:.2} {:.2} {:.2} hue {h:>5.1} sat {s:.2}", v[0], v[1], v[2]);
        }
        println!();
    };
    for (name, c) in colours {
        println!("{name}: light {:.3} {:.3} {:.3}, hue in sRGB {:.1}", c[0], c[1], c[2], hsv(c.map(|l| Transfer::Srgb.encode(l.max(0.0)))).0);
        for (n, d) in [("pounce2", Drt::Pounce2), ("pounce", Drt::Pounce), ("hue", Drt::Hue), ("filmic", Drt::Filmic), ("aces2", Drt::Aces2)] {
            let p = DrtParams::new(d, Gamut::Rec709, space("rec709"), 100.0);
            show(n, &|l| p.apply(l), c);
        }
        for (x, y) in [("dlog2", "dlog2"), ("slog3-sgamut3cine", "slog3-sgamut3cine"), ("nlog", "nlog"), ("applelog", "applelog"), ("dlog-dgamut", "dlog2"), ("dlogm", "dlog2"), ("dlog2", "dlog-dgamut"), ("dlog-dgamut", "dlogm")] {
            let (from, to) = (space(x), space(y));
            let p = DrtParams::new(Drt::Pounce, to.gamut, space("rec709"), 100.0).clip(to.tf.sensor_clip());
            show(&format!("{x} as {y}"), &|l| p.apply(Gamut::Rec709.to(from.gamut).apply(l).map(|v| to.tf.decode(from.tf.encode(v)))), c);
        }
    }
}
