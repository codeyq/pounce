//! The colour mixer by one number each: of eight colours their hue, saturation and luminance. What is set is the colour slice of the node: there is one truth, and
//! whoever opens the Color page sees it.
use super::*;

/// Its colours, and the vector of the node that each is.
pub const COLOURS: [(&str, &str); 8] = [("red", "slice_red"), ("orange", "slice_skin"), ("yellow", "slice_yellow"), ("green", "slice_green"), ("aqua", "slice_cyan"), ("blue", "slice_blue"), ("purple", "slice_purple"), ("magenta", "slice_magenta")];
/// What of a colour is changed: the end of the name, the place in the vector, and which way (what is denser is darker).
const OF: [(&str, usize, f32); 3] = [("hue", 2, 1.0), ("saturation", 1, 1.0), ("luminance", 0, -1.0)];

/// Names that are set here, for who did not find one.
pub fn all() -> impl Iterator<Item = String> {
    std::iter::once(BALANCE.to_string()).chain(COLOURS.iter().flat_map(|c| OF.iter().map(move |o| format!("{}_{}", c.0, o.0))))
}
/// Of the colour grading: which tones are shadows and which are highlights. -100: more of them are shadows.
const BALANCE: &str = "grading_balance";
/// Where shadows end and highlights begin, by itself, and how far both go.
const ZONES: ([f32; 2], f32) = ([0.333, 0.55], 0.2);
/// The balance of these limits.
pub fn balance(low: f32, high: f32) -> f32 {
    let x = ((ZONES.0[0] - low) + (ZONES.0[1] - high)) * 0.5 / ZONES.1 * 100.0;
    (x * 10.0).round() / 10.0 + 0.0
}
fn of(k: &str) -> Option<(&'static str, usize, f32)> {
    let (c, what) = k.split_once('_')?;
    let param = COLOURS.iter().find(|x| x.0 == c)?.1;
    OF.iter().find(|o| o.0 == what).map(|o| (param, o.1, o.2))
}
pub fn is(k: &str) -> bool {
    k == BALANCE || of(k).is_some()
}
/// One value of a look, whoever keeps it.
pub(super) fn set(n: &mut Node, k: &str, x: &Value) -> Result<()> {
    let s = schemas::node();
    if k == BALANCE {
        let v = if x.is_null() { 0.0 } else { x.as_f64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())).with_context(|| format!("{k}: {x} is no number"))? } as f32;
        ensure!((-100.0..=100.0).contains(&v), "{k} {v} is outside of -100..100");
        return ["log_low_range", "log_high_range"].iter().zip(ZONES.0).try_for_each(|(id, z)| if v == 0.0 { n.params.reset(id); Ok(()) } else { n.params.set_f(s, id, z - v / 100.0 * ZONES.1) });
    }
    let Some((param, place, way)) = of(k) else { return n.params.set_json(s, k, x, None) };
    let v = if x.is_null() { 0.0 } else { x.as_f64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())).with_context(|| format!("{k}: {x} is no number"))? };
    ensure!((-100.0..=100.0).contains(&v), "{k} {v} is outside of -100..100");
    let mut w = n.params.get(s, s.find(param).with_context(|| format!("no parameter {param}"))?, Time::ZERO);
    w[place] = v as f32 * way;
    n.params.set(s, param, w, None)
}
