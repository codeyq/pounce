//! key-auto: values that are set at a time get keyframes by themselves, and a move that was recorded while it played becomes keyframes.
use super::params::{Target, key_time, resolve, with_axis};
use super::*;
use std::sync::atomic::Ordering::Relaxed;

impl App {
    /// A value that is set at a time sets a key there, also where there was none. Of this session, not of a project.
    pub fn auto_key(&self) -> bool {
        self.auto_key.load(Relaxed)
    }
}
/// What takes keys by itself: pictures, titles, effects, nodes, windows. (Strips have modes of their own: `audio_automation`.)
pub(super) fn by_itself(app: &App, t: &Target) -> bool {
    app.auto_key() && keyed(t)
}
fn keyed(t: &Target) -> bool {
    matches!(t, Target::Clip(_) | Target::Node(..) | Target::Fx(_) | Target::Title(_) | Target::Generator(_) | Target::Window(_) | Target::CompNode(..))
}
pub(super) fn auto(app: &App, a: &Args) -> Result<Out> {
    if let Some(on) = a.bool("on") {
        app.auto_key.store(on, Relaxed);
    }
    Ok(json!({"auto": app.auto_key()}).into())
}
/// A move over the keyframes of a parameter.
pub(super) fn record(app: &App, a: &Args) -> Result<Out> {
    let seq = super::params::seq_for(app, a)?;
    let t = resolve(app, &seq, a.need("target")?)?;
    let param = a.need("param")?.to_string();
    let tol = a.f64("tolerance").map(|t| t as f32);
    ensure!(tol.is_none_or(|t| t > 0.0 && t.is_finite()), "tolerance: more than 0, in the unit of the parameter");
    ensure!(keyed(&t), "record is of pictures, titles, effects, nodes and windows; moves of a strip are written by audio_automation");
    let points: Vec<(Time, &Value)> = a
        .get("points")
        .and_then(|p| p.as_array())
        .context("points is required: [[time, value], ...], as it was seen while it played")?
        .iter()
        .map(|p| {
            let (t, v) = p.as_array().filter(|p| p.len() == 2).and_then(|p| Some((p[0].as_f64().filter(|t| t.is_finite())?, &p[1]))).with_context(|| format!("points: [seconds of the timeline, value], not {p}"))?;
            Ok((Time::from_secs(t), v))
        })
        .collect::<Result<_>>()?;
    ensure!(!points.is_empty(), "points is empty");
    // what lies outside of its clip was not seen
    let p0 = app.project();
    let inside: Vec<(Time, &Value)> = points.iter().filter(|(at, _)| super::params::owner(&seq, &t).is_none_or(|c| c.contains(*at))).filter_map(|(at, v)| Some((key_time(&p0, &seq, &t, Some(*at))?, *v))).collect();
    ensure!(!inside.is_empty(), "none of the points lies in what {} shows", a.need("target")?);
    let (wrote, info) = app.mutate(a, "Record keyframes", |p| {
        crate::applies::check(p, &seq, &t, &param)?;
        let r = with_axis(p, seq.id, &t, &param, |ps, s| {
            let Some(i) = s.find(&param).filter(|_| !crate::applies::of_other_half(&seq, &t, s, &param)) else { return Ok(None) };
            let d = &s.defs[i];
            // (a value is read as param_set reads it, on what is there at its time)
            let seen: Vec<(Time, [f32; 4])> = inside
                .iter()
                .map(|(k, v)| {
                    let mut x = ps.clone();
                    value::set(&mut x, s, &param, &value::kept_of(s, &param, v), Some(*k), Some(&seq))?;
                    Ok((*k, x.value(s, &param, *k)))
                })
                .collect::<Result<_>>()?;
            // (an axis that nothing was said of has not moved)
            let said: Vec<Value> = inside.iter().map(|x| value::vector(s, d, x.1)).collect::<Result<_>>()?;
            let which = std::array::from_fn(|c| said.iter().any(|v| v.as_array().is_none_or(|a| a.get(c).is_some_and(|x| !x.is_null()))));
            // (a tolerance in the number that is spoken)
            let tol = tol.map(|x| pn_model::spoken::of(s.id, &param).step(x as f64) as _);
            Ok(Some(pn_model::recorded::write(ps, s, &param, &seen, tol.unwrap_or_else(|| pn_model::recorded::tolerance(d)), which)?))
        })?;
        r.into_iter().flatten().next().with_context(|| super::params::unknown(&seq, &t, &param))
    })?;
    Ok(with(info, json!({"points": inside.len(), "keys": wrote})).into())
}
