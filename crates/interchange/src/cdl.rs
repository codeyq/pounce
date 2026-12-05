//! Grades as ASC CDL and back: gain, lift, gamma, offset and saturation of one corrector are slope, offset, power and saturation.
use pn_base::*;
use pn_model::edit::compound::flat;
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
/// The first corrector on the way to the output.
fn corrector(g: &Grade) -> Option<&Node> {
    let (mut on, mut todo) = (std::collections::HashSet::new(), vec![g.output]);
    while let Some(n) = todo.pop().and_then(|i| g.node(i)) {
        if on.insert(n.id) {
            todo.extend(n.inputs.iter().copied().filter(|i| *i != 0))
        }
        todo.retain(|i| !on.contains(i))
    }
    g.nodes.iter().find(|n| n.kind == NodeType::Corrector && n.enabled && on.contains(&n.id))
}
/// What a grade is as a CDL: all of it, or where that is more its first corrector. Compound nodes and layers are what they do.
pub fn of(g: &Grade) -> Cdl {
    let g = &*flat(g);
    whole(g, None).unwrap_or_else(|| corrector(g).map_or(Cdl::default(), of_node))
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
/// Nodes that lead from the picture to the output one behind the other. None: the graph is more than that.
fn chain(g: &Grade) -> Option<Vec<&Node>> {
    let (mut out, mut at) = (vec![], g.output);
    while at != 0 {
        let n = g.node(at)?;
        if out.len() >= g.nodes.len() {
            return None;
        }
        out.push(n);
        // (what is switched off lets through what comes in)
        at = match n.inputs[..] {
            [] => 0,
            [i] => i,
            _ => return None,
        };
    }
    out.reverse();
    Some(out)
}
/// What one corrector does as a CDL, if nothing of it is more. `grey`: the code of mid grey that contrast turns about where no pivot is set.
fn node(n: &Node, grey: Option<f64>) -> Option<Cdl> {
    let plain = n.kind == NodeType::Corrector
        && n.key_in == 0
        && n.params.iter().all(|v| (CARRIED.contains(&&*v.id) || matches!(&*v.id, "contrast" | "pivot") || n.params.is_default(&v.id)) && v.keys.is_none() && !n.params.is_off(&v.id))
        && n.curves == Curves::default()
        && n.windows.is_empty()
        && n.lut.is_empty()
        && n.fx.is_empty()
        && n.warp.is_empty()
        && n.strokes.is_empty()
        && n.shapes.is_empty();
    if !plain {
        return None;
    }
    // the offset wheel and contrast work behind the power
    let straight = n.params.is_default("gamma");
    let k = n.params.value(schemas::node(), "contrast", Time::ZERO)[0] as f64;
    if !straight && (!n.params.is_default("offset") || k != 1.0) {
        return None;
    }
    let mut c = of_node(n);
    if k != 1.0 {
        let set = n.params.value(schemas::node(), "pivot", Time::ZERO)[0] as f64;
        let pivot = if set > 0.0 { set } else { grey? };
        c.slope = c.slope.map(|s| s * k);
        c.offset = c.offset.map(|o| o * k + pivot * (1.0 - k));
    }
    Some(c)
}
/// The whole grade as one CDL (color-cdl: "when possible"): correctors one behind the other, with what a slope, an offset, a power and a saturation say of them.
/// A CDL in front of another is one where it has neither power nor saturation, or where the other has saturation alone.
pub fn whole(g: &Grade, grey: Option<f64>) -> Option<Cdl> {
    let g = &*flat(g);
    let neutral = |n: &Node| n.params.iter().all(|v| n.params.is_default(&v.id) && v.keys.is_none()) && n.curves == Curves::default() && n.lut.is_empty() && n.kind == NodeType::Corrector && n.warp.is_empty() && n.strokes.is_empty();
    if g.pipeline != ColorPipeline::default() {
        return None;
    }
    let mut c = Cdl::default();
    for n in chain(g)?.into_iter().filter(|n| n.enabled && !neutral(n)) {
        let x = node(n, grey)?;
        let linear = c.power == [1.0; 3] && c.sat == 1.0;
        let only_sat = Cdl { sat: 1.0, ..x } == Cdl::default();
        c = match (linear, only_sat) {
            (_, true) => Cdl { sat: c.sat * x.sat, ..c },
            (true, _) => Cdl { slope: std::array::from_fn(|i| c.slope[i] * x.slope[i]), offset: std::array::from_fn(|i| c.offset[i] * x.slope[i] + x.offset[i]), ..x },
            _ => return None,
        }
    }
    Some(c)
}
/// A CDL says all of it.
pub fn exact(g: &Grade) -> bool {
    whole(g, None).is_some()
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
    let t = |v: [f64; 3]| format!("({} {} {})", number(v[0]), number(v[1]), number(v[2]));
    t(c.slope) + &t(c.offset) + &t(c.power)
}
/// Six decimals, or seven where a number has them: what is read again is the same to a ten-millionth, and the noise of 32 bits is not written.
pub(crate) fn number(v: f64) -> String {
    let text = format!("{v:.7}");
    let keep = text.find('.').map_or(text.len(), |p| p + 7);
    let (head, more) = text.split_at(keep);
    format!("{head}{}", more.trim_end_matches('0'))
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
        assert_eq!((number(1.0), number(0.1), number(-0.0123456789), number(1.0 / 3.0)), ("1.000000".into(), "0.100000".into(), "-0.0123457".into(), "0.3333333".into()));
    }
    /// Nodes in a compound node and in layers are the same correction as one behind the other; a layer that lies half over what is below it is none.
    #[test]
    fn compound_nodes_and_layers_are_what_they_do() {
        let n = |id, inside, inputs: Vec<Id>, gain: f32| {
            let mut n = Node { id, inside, inputs, ..Default::default() };
            n.params.set(schemas::node(), "gain", [gain, 1.0, 1.0, 1.0], None).unwrap();
            n
        };
        let line = Grade { nodes: vec![n(1, 0, vec![0], 1.5), n(2, 0, vec![1], 1.2), n(3, 0, vec![2], 0.5)], output: 3, ..Default::default() };
        let c = |id, output, inputs| Node { id, kind: NodeType::Compound, output, inputs, ..Default::default() };
        let mut g = Grade {
            nodes: vec![n(1, 0, vec![0], 1.5), c(4, 2, vec![1]), n(2, 4, vec![0], 1.2), c(5, 3, vec![]), n(3, 5, vec![0], 0.5)],
            output: 4,
            layers: vec![5],
            ..Default::default()
        };
        assert!(exact(&g) && of(&g) == of(&line) && (of(&g).slope[0] - 0.9).abs() < 1e-6, "{:?}", of(&g));
        g.nodes[3].params.set_f(schemas::layer(), "opacity", 0.5).unwrap();
        assert!(!exact(&g) && (of(&g).slope[0] - 1.5).abs() < 1e-6, "the first corrector: {:?}", of(&g));
    }
}
