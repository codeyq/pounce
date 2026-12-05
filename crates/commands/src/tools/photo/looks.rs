//! A look over a photo, with an amount: one of Pounce's own or a LUT file. It is part of how a recording is shown, of which every photo has its own: those of a set get
//! the same. What is made for a finished picture is laid over it; what expects light (film stocks, LUTs of cameras) makes the picture in place of Pounce's rendering.
use super::white::units;
use super::*;
use pn_model::PipelineMode;

pub(super) fn is(k: &str) -> bool {
    matches!(k, "look" | "look_amount")
}
/// The look of a photo ("" = none) and how much of it there is, 0 to 1.
pub fn now(c: &Clip) -> (String, f32) {
    let Some(p) = c.grade.as_ref().map(|g| &g.pipeline) else { return (String::new(), 1.0) };
    match p.mode {
        _ if !p.look.is_empty() => (p.look.clone(), p.look_mix),
        PipelineMode::Lut => (p.lut.clone(), p.lut_mix),
        _ => (String::new(), 1.0),
    }
}
fn lay(p: &mut ColorPipeline, look: &str) {
    let light = !look.is_empty() && crate::look_space::expects(look).is_some_and(|s| s != "rec709");
    *p = match light {
        true => ColorPipeline { mode: PipelineMode::Lut, lut: look.into(), ..Default::default() },
        false => ColorPipeline { look: look.into(), ..Default::default() },
    }
}
pub(super) fn put(p: &mut Project, list: &[Photo], alone: bool, v: &serde_json::Map<String, Value>) -> Result<()> {
    if !v.keys().any(|k| is(k)) {
        return Ok(());
    }
    let look = match v.get("look") {
        None => None,
        Some(Value::Null) => Some(String::new()),
        Some(x) => Some(color::lut_id(x.as_str().context("look: the id of a look (clean_cinema), a LUT file, or an empty text for none")?)?),
    };
    let amount = match v.get("look_amount") {
        None => None,
        Some(Value::Null) => Some(1.0),
        Some(x) => {
            let a = x.as_f64().with_context(|| format!("look_amount: {x} is no number"))?;
            ensure!((0.0..=100.0).contains(&a), "look_amount {a} is outside of 0..100");
            Some(a as f32 / 100.0)
        }
    };
    for u in units(p, list, alone) {
        for (s, c) in &u.photos {
            ed::mutate_grade(p, s.id, c.id, |g| {
                // (another look begins with all of it)
                if let Some(l) = look.as_ref().filter(|l| now(c).0 != **l) {
                    lay(&mut g.pipeline, l)
                }
                if let Some(a) = amount {
                    let q = &mut g.pipeline;
                    ensure!(!q.look.is_empty() || q.mode == PipelineMode::Lut, "look_amount: '{}' has no look", c.name);
                    if q.look.is_empty() { q.lut_mix = a } else { q.look_mix = a }
                }
                Ok(())
            })?
        }
    }
    Ok(())
}
