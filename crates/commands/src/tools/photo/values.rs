//! The colour mixer by one number each: of eight colours their hue, saturation and luminance. What is set is the colour slice of the node: there is one truth, and
//! whoever opens the Color page sees it.
use super::*;

/// Its colours, and the vector of the node that each is.
pub const COLOURS: [(&str, &str); 8] = [("red", "slice_red"), ("orange", "slice_skin"), ("yellow", "slice_yellow"), ("green", "slice_green"), ("aqua", "slice_cyan"), ("blue", "slice_blue"), ("purple", "slice_purple"), ("magenta", "slice_magenta")];
/// What of a colour is changed: the end of the name, the place in the vector, and which way (what is denser is darker).
const OF: [(&str, usize, f32); 3] = [("hue", 2, 1.0), ("saturation", 1, 1.0), ("luminance", 0, -1.0)];

/// What a node keeps as a factor about 1 and everybody speaks of as how much more or less of it there is, 0 = as it is (`pn_model::spoken`, G-52a).
pub const FACTORS: [&str; 2] = ["contrast", "saturation"];
/// How a value of a node is spoken. (The Photo page said it so in 0.4.x too: what runs of then speaks it.)
fn spoken(k: &str) -> pn_model::spoken::Spoken {
    pn_model::spoken::table("node", k)
}
/// A number of a macro, recipe or script of 0.4.x that lies between 0 and 2 and is not whole was a factor then (`photo op=edit` took it so): it is.
fn of_04(k: &str, v: f64) -> f64 {
    if pn_model::spoken::of_04() && FACTORS.contains(&k) && v > 0.0 && v < 2.0 && v.fract() != 0.0 { spoken(k).show(v) } else { v }
}
fn number(k: &str, x: &Value) -> Result<f64> {
    if x.is_null() {
        return Ok(0.0);
    }
    x.as_f64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())).with_context(|| format!("{k}: {x} is no number"))
}
/// So much more than there is, of each photo (or its set) by itself: {add: 5}. None: `x` is what it becomes.
pub(super) fn more(k: &str, x: &Value) -> Result<Option<f64>> {
    let Some(o) = x.as_object().filter(|o| o.contains_key("add")) else { return Ok(None) };
    let v = o["add"].as_f64().filter(|v| o.len() == 1 && v.is_finite());
    Ok(Some(v.with_context(|| format!("{k}: {x} is no value; {{\"add\": 5}} is 5 more than each photo has"))?))
}
/// What `x` makes of a photo that has `now`: never beyond what a photo can have.
pub(super) fn from(k: &str, x: &Value, now: f64, (low, high): (f64, f64)) -> Result<Value> {
    Ok(more(k, x)?.map_or_else(|| x.clone(), |m| json!(round((now + m).clamp(low, high), 6))))
}
/// A number that is asked for, or how much more of it.
#[derive(Clone, Copy, Debug)]
pub(super) struct By {
    v: f64,
    more: bool,
}
impl By {
    pub const ZERO: By = By::to(0.0);
    /// That number, whatever it was.
    pub const fn to(v: f64) -> By {
        By { v, more: false }
    }
    pub fn of(k: &str, x: Option<&Value>) -> Result<Option<By>> {
        let Some(x) = x.filter(|x| !x.is_null()) else { return Ok(None) };
        let more = more(k, x)?;
        let v = more.or_else(|| x.as_f64()).or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()));
        Ok(Some(By { v: v.with_context(|| format!("{k}: {x} is no number"))?, more: more.is_some() }))
    }
    /// The number that was said. None: it says how much more.
    pub fn said(self) -> Option<f64> {
        (!self.more).then_some(self.v)
    }
    /// How much more was asked for.
    pub fn added(self) -> Option<f64> {
        self.more.then_some(self.v)
    }
    /// What it makes of one that has `now`, as far as `most` to both sides.
    pub fn from(self, now: f64, most: f64) -> f64 {
        if self.more { (now + self.v).clamp(-most, most) } else { self.v }
    }
}
/// From where to where a value of a photo goes.
fn range(k: &str) -> Option<(f32, f32)> {
    Some(match schemas::node().def(k) {
        _ if effects::is(k) => effects::range(k),
        Some(d) if !spoken(k).same() => (spoken(k).show32(d.min), spoken(k).show32(d.max)),
        _ if is(k) => (-100.0, 100.0),
        Some(d) if d.choices.is_empty() && d.max > d.min => (d.min, d.max),
        _ => return None,
    })
}
/// What is asked for lies where a photo can have it: nothing is stored that nobody said.
pub(super) fn within(k: &str, x: &Value) -> Result<()> {
    let Some((low, high)) = range(k) else { return Ok(()) };
    let one = |v: f64| {
        ensure!((low..=high).contains(&(v as f32)), "{k} {v} is outside of {low}..{high}");
        Ok(())
    };
    match x {
        Value::Array(a) => a.iter().filter_map(Value::as_f64).try_for_each(one),
        x => x.as_f64().or_else(|| x.as_str()?.trim().parse().ok()).map_or(Ok(()), one),
    }
}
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
/// How far a step of the balance moves where shadows end and highlights begin, and where those are with none.
pub const BALANCE_STEP: f32 = -ZONES.1 / 100.0;
pub fn zones(balance: f32) -> [f32; 2] {
    ZONES.0.map(|z| z + balance * BALANCE_STEP)
}
fn of(k: &str) -> Option<(&'static str, usize, f32)> {
    let (c, what) = k.split_once('_')?;
    let param = COLOURS.iter().find(|x| x.0 == c)?.1;
    OF.iter().find(|o| o.0 == what).map(|o| (param, o.1, o.2))
}
/// The vector of the node that keeps a colour of the mixer, and the place in it.
pub fn place(k: &str) -> Option<(&'static str, usize)> {
    of(k).map(|x| (x.0, x.1))
}
pub fn is(k: &str) -> bool {
    k == BALANCE || of(k).is_some()
}
/// A value of a look by one number, as it is now. None: it is none.
pub fn now(n: &Node, k: &str) -> Option<f64> {
    let s = schemas::node();
    let get = |id: &str| s.find(id).map(|i| n.params.get(s, i, Time::ZERO));
    if k == BALANCE {
        return Some(balance(get("log_low_range")?[0], get("log_high_range")?[0]) as f64);
    }
    if let Some((param, place, way)) = of(k) {
        return Some((get(param)?[place] * way) as f64 + 0.0);
    }
    let v = get(s.def(k).filter(|d| d.ty.comps() == 1 && d.choices.is_empty())?.id)?[0] as f64;
    Some(spoken(k).show(v))
}
/// One value of a look, whoever keeps it.
pub(super) fn set(n: &mut Node, k: &str, x: &Value) -> Result<()> {
    let s = schemas::node();
    if let Some(m) = more(k, x)? {
        let (low, high) = range(k).unwrap_or((f32::MIN, f32::MAX));
        let v = round((now(n, k).with_context(|| format!("{k} is no single number: there is nothing to add to"))? + m).clamp(low as f64, high as f64), 6);
        // (what the node keeps of the number that is spoken)
        return if spoken(k).same() { set(n, k, &json!(v)) } else { n.params.set_json(s, k, &json!(spoken(k).keep(v)), None) };
    }
    if k == BALANCE {
        let v = number(k, x)? as f32;
        ensure!((-100.0..=100.0).contains(&v), "{k} {v} is outside of -100..100");
        return ["log_low_range", "log_high_range"].iter().zip(ZONES.0).try_for_each(|(id, z)| if v == 0.0 { n.params.reset(id); Ok(()) } else { n.params.set_f(s, id, z + v * BALANCE_STEP) });
    }
    // one meaning for a number: the one that is spoken
    if !spoken(k).same() && !x.is_null() {
        return n.params.set_json(s, k, &json!(spoken(k).keep(of_04(k, number(k, x)?))), None);
    }
    let Some((param, place, way)) = of(k) else { return n.params.set_json(s, k, x, None) };
    let v = number(k, x)?;
    ensure!((-100.0..=100.0).contains(&v), "{k} {v} is outside of -100..100");
    let mut w = n.params.get(s, s.find(param).with_context(|| format!("no parameter {param}"))?, Time::ZERO);
    w[place] = v as f32 * way;
    n.params.set(s, param, w, None)
}
