//! Printer points: the colour balance in the steps of a film printer. One point is 0.025 of density (a twelfth of a stop) of red, green or blue
//! light, or of all three; what is stepped is the offset of the wheels, in the codes of the node space.
use pn_base::*;
use pn_color::ColorSpace;
use pn_model::*;
use serde_json::{Map, Value, json};

/// Density of one point: log10 of the light.
pub const POINT: f64 = 0.025;
/// Offset that is one point: what it is worth in codes of the space around mid grey.
pub fn step(sp: ColorSpace) -> f64 {
    const H: f64 = 0.01;
    let code = |stops: f64| sp.tf.encode(0.18 * stops.exp2());
    (code(H) - code(-H)) / (2.0 * H) * POINT / std::f64::consts::LOG10_2
}
/// The space that a node of a graph works in.
pub fn space_of(p: &ProjectRef, seq: &SequenceRef, owner: Id, node: Id, t: Time) -> ColorSpace {
    crate::part::part(p, seq, owner, t, node, true, |g| g.clone()).map_or_else(|| pn_color::space(&p.color.working), |q| q.space)
}
/// `values` of param_set with {"offset": {"points": n | [r, g, b, all]}} as a change of the offset in codes; None when it names no points.
pub(crate) fn values(p: &ProjectRef, seq: &SequenceRef, t: &crate::tools::params::Target, vals: &Map<String, Value>, at: Option<Time>) -> Result<Option<Map<String, Value>>> {
    let Some(o) = vals.get("offset").and_then(Value::as_object).filter(|o| o.contains_key("points")) else { return Ok(None) };
    let crate::tools::params::Target::Node(owner, node) = t else { bail!("offset: points are steps of the offset wheel of a grade node (node:<clip>/<node>)") };
    ensure!(o.len() == 1, "offset: points stand alone: {{\"offset\": {{\"points\": [1, 0, 0, 0]}}}}");
    let n: Vec<f64> = match &o["points"] {
        // all of them alike is the master
        Value::Number(n) => vec![0.0, 0.0, 0.0, n.as_f64().unwrap_or(0.0)],
        Value::Array(a) => a.iter().map(|x| x.as_f64().with_context(|| format!("offset: points are numbers, not {x}"))).collect::<Result<_>>()?,
        x => bail!("offset: points are a number (all light), or [red, green, blue, all], not {x}"),
    };
    ensure!((1..=4).contains(&n.len()) && n.iter().all(|x| x.is_finite() && x.abs() <= 1000.0), "offset: points are up to four numbers (red, green, blue, all), not {}", json!(n));
    let clip = seq.clip(*owner);
    let t = at.or_else(|| clip.map(|c| c.start + c.dur / 2)).unwrap_or(seq.duration() / 2);
    let t = clip.filter(|c| !c.contains(t)).map_or(t, |c| c.start + c.dur / 2);
    let k = step(space_of(p, seq, *owner, *node, t));
    let mut out = vals.clone();
    out.insert("offset".into(), json!({"add": n.iter().map(|x| x * k).collect::<Vec<_>>()}));
    Ok(Some(out))
}
