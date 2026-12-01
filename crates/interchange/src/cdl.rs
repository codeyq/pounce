//! Grades as ASC CDL and back: gain, lift, gamma, offset and saturation of one corrector are slope, offset, power and saturation.
use pn_base::*;
use pn_model::*;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Cdl {
    pub slope: [f64; 3],
    pub offset: [f64; 3],
    pub power: [f64; 3],
    pub sat: f64,
}
impl Default for Cdl {
    fn default() -> Self {
        Cdl { slope: [1.0; 3], offset: [0.0; 3], power: [1.0; 3], sat: 1.0 }
    }
}
/// The values of a corrector that a CDL says.
pub const CARRIED: [&str; 5] = ["lift", "gamma", "gain", "offset", "saturation"];
fn corrector(g: &Grade) -> Option<&Node> {
    g.nodes.iter().find(|n| n.kind == NodeType::Corrector && n.enabled)
}
/// What a grade is as a CDL; its first corrector counts.
pub fn of(g: &Grade) -> Cdl {
    corrector(g).map_or(Cdl::default(), of_node)
}
/// The same of one corrector.
pub fn of_node(n: &Node) -> Cdl {
    let s = schemas::node();
    let v = |i: &str| n.params.value(s, i, Time::ZERO).map(f64::from);
    let (li, ga, gn, of) = (v("lift"), v("gamma"), v("gain"), v("offset"));
    // out = ((x + L(1-x)) * G)^(1/g) + O  ~  slope = G(1-L), offset = G L, power = 1/g (the offset wheel is folded in before power)
    Cdl {
        slope: std::array::from_fn(|i| gn[i] * gn[3] * (1.0 - li[i] - li[3])),
        offset: std::array::from_fn(|i| gn[i] * gn[3] * (li[i] + li[3]) + of[i] + of[3]),
        power: std::array::from_fn(|i| 1.0 / (ga[i] * ga[3]).max(1e-6)),
        sat: n.params.float(s, "saturation", Time::ZERO) as f64,
    }
}
/// A CDL says all of it: one corrector with nothing but these values, not animated, the offset wheel only without gamma.
pub fn exact(g: &Grade) -> bool {
    let plain = |n: &Node| {
        n.params.iter().all(|v| CARRIED.contains(&&*v.id) && v.keys.is_none() && !n.params.is_off(&v.id))
            && n.curves == Curves::default()
            && n.windows.is_empty()
            && n.lut.is_empty()
            && n.fx.is_empty()
    };
    let neutral = |n: &Node| n.params.is_empty() && n.curves == Curves::default() && n.lut.is_empty() && n.kind == NodeType::Corrector;
    let mut used = g.nodes.iter().filter(|n| n.enabled && !neutral(n));
    let Some(n) = used.next() else { return g.pipeline == ColorPipeline::default() };
    let folded = n.params.is_default("offset") || n.params.is_default("gamma");
    used.next().is_none() && n.kind == NodeType::Corrector && plain(n) && folded && g.pipeline == ColorPipeline::default() && n.inputs == [0]
}
/// The values of the wheels that are a CDL, offset apart, which is none then. A wheel may not hold all of it: whoever sets them says so.
pub fn wheels(c: &Cdl) -> [(&'static str, [f32; 4]); 4] {
    // exact inverse of `of`: G(1-L) = slope, G L = offset
    let (mut gain, mut lift) = ([1f32; 4], [0f32; 4]);
    for i in 0..3 {
        let g = c.slope[i] + c.offset[i];
        gain[i] = g as f32;
        lift[i] = if g.abs() > 1e-6 { (c.offset[i] / g) as f32 } else { 0.0 };
    }
    let p = c.power.map(|p| (1.0 / p.max(1e-6)) as f32);
    [("gain", gain), ("lift", lift), ("gamma", [p[0], p[1], p[2], 1.0]), ("saturation", [c.sat as f32, 0.0, 0.0, 0.0])]
}
/// Puts a CDL into a corrector.
pub fn put(n: &mut Node, c: &Cdl) -> Result<()> {
    let s = schemas::node();
    for (id, v) in wheels(c) {
        n.params.set(s, id, v, None)?
    }
    n.params.reset("offset");
    Ok(())
}
/// A grade of one corrector (ids are given by whoever takes it).
pub fn grade(c: &Cdl) -> Result<Grade> {
    let mut n = Node { id: 1, ..Default::default() };
    put(&mut n, c)?;
    Ok(Grade { nodes: vec![n], output: 1, ..Default::default() })
}
// ------------------------------------------------------------------ comments of edit lists
/// "(1.0 1.0 1.0)(0.0 0.0 0.0)(1.0 1.0 1.0)"
pub(crate) fn sop(c: &Cdl) -> String {
    let t = |v: [f64; 3]| format!("({:.6} {:.6} {:.6})", v[0], v[1], v[2]);
    t(c.slope) + &t(c.offset) + &t(c.power)
}
pub(crate) fn parse_sop(s: &str, c: &mut Cdl) -> bool {
    let v: Vec<f64> = s.replace(['(', ')', ','], " ").split_whitespace().filter_map(|x| x.parse().ok()).filter(|x: &f64| x.is_finite() && x.abs() < 1e4).collect();
    let [a, b, d, e, f, g, h, i, j] = v[..] else { return false };
    (c.slope, c.offset, c.power) = ([a, b, d], [e, f, g], [h, i, j]);
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        let c = Cdl { slope: [1.1, 0.95, 1.0], offset: [-0.02, 0.0, 0.013], power: [1.0, 1.1, 0.9], sat: 0.8 };
        let g = grade(&c).unwrap();
        assert!(exact(&g));
        let d = of(&g);
        for (x, y) in [(c.slope, d.slope), (c.offset, d.offset), (c.power, d.power)] {
            for i in 0..3 {
                assert!((x[i] - y[i]).abs() < 1e-6, "{x:?} {y:?}");
            }
        }
        assert!((c.sat - d.sat).abs() < 1e-6);
        let mut e = Cdl::default();
        assert!(parse_sop(&sop(&c), &mut e) && e.slope == c.slope && e.offset == c.offset && e.power == c.power);
        assert!(!parse_sop("(1 1 1)(0 0)", &mut e) && !parse_sop("(1 1 1)(0 0 0)(1 1 nan)", &mut e));
        // more than a CDL can say
        let mut g = grade(&c).unwrap();
        g.nodes[0].params.set_f(schemas::node(), "exposure", 1.0).unwrap();
        assert!(!exact(&g));
        assert!(exact(&Grade::default()) && of(&Grade::default()) == Cdl::default());
    }
}
