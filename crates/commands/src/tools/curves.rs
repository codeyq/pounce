//! Free curves and motion paths in the `keyframe` command: handles in value units, smoothing, changes of interpolation that keep the shape.
use super::*;
use pn_model::{Keyframe, curves, params::ParamDef};

pub(super) const INTERP: &str = "interp must be linear|hold|bezier|spline|path|bounce|elastic|spring";

fn arm(d: &ParamDef, v: &Value, old: [f32; 4]) -> Result<[f32; 4]> {
    let n = d.ty.comps();
    Ok(match v {
        Value::Null => old,
        Value::Array(a) => {
            ensure!(a.len() <= n, "handles of {} have at most {n} components", d.id);
            let mut o = old;
            for (c, x) in a.iter().enumerate().filter(|x| !x.1.is_null()) {
                o[c] = x.as_f64().filter(|x| x.is_finite()).with_context(|| format!("handles: {x} is not a number"))? as f32
            }
            o
        }
        Value::Number(x) => {
            let x = x.as_f64().unwrap_or(0.0) as f32;
            std::array::from_fn(|c| if c < n { x } else { old[c] })
        }
        v => bail!("handles: {v} is not a number or a list of numbers"),
    })
}
/// `handles`: {out, in}, in the units of the value, relative to this key and to the next one.
pub(super) fn set_handles(k: &mut Keyframe, next: Option<&Keyframe>, d: &ParamDef, v: &Value) -> Result<()> {
    ensure!(!d.ty.discrete() && d.ty.comps() > 0, "{} has steps: no curve goes between them", d.id);
    let o = v.as_object().context("handles: {out, in}")?;
    for k in o.keys() {
        ensure!(matches!(k.as_str(), "out" | "in"), "handles: unknown '{k}'; valid: out, in")
    }
    shaped(k, next, pn_model::Interp::Spline);
    k.h = [arm(d, v.get("out").unwrap_or(&Value::Null), k.h[0])?, arm(d, v.get("in").unwrap_or(&Value::Null), k.h[1])?];
    Ok(())
}
/// Another interpolation of the segment after a key. To a free curve it keeps its shape, and a motion path stays one.
pub(super) fn shaped(k: &mut Keyframe, next: Option<&Keyframe>, to: pn_model::Interp) {
    use pn_model::Interp::*;
    match (k.interp, to) {
        (a, b) if a == b => {}
        (Path, Spline) => {}
        (Spline, Path) => (k.interp, k.ease) = (Path, curves::EASE_LINEAR),
        (_, Spline | Path) => {
            let line = Keyframe { interp: Linear, ..*k };
            let from = if k.interp == Hold || k.interp.is_course() { &line } else { &*k };
            let mut f = next.map_or(Keyframe { interp: Spline, ..*k }, |n| curves::freed(from, n));
            if to == Path {
                // along the line, as it was eased
                let d: [f32; 4] = std::array::from_fn(|c| next.map_or(0.0, |n| n.v[c] - k.v[c]));
                f.h = [d.map(|x| x / 3.0), d.map(|x| -x / 3.0)];
                f.ease = if k.interp == Bezier { k.ease } else { curves::EASE_LINEAR };
                f.interp = Path
            }
            *k = f
        }
        (Spline | Path, b) => {
            k.interp = b;
            k.h = Default::default();
            k.ease = if b.is_course() { pn_model::CourseSide::default().ease() } else { EASE_DEFAULT }
        }
        (_, b) => {
            // (a side is no handle)
            if b != Bezier || k.interp.is_course() {
                k.ease = EASE_DEFAULT
            }
            k.interp = b;
            if b.is_course() {
                k.ease = pn_model::CourseSide::default().ease()
            }
        }
    }
}
/// Keys where an edit adds one into a free curve, so that the curve stays what it is.
pub(super) fn opened(old: &mut Vec<Keyframe>, at: Time, tol: Time) {
    use pn_model::Interp::*;
    if old.iter().any(|k| (k.t - at).abs() <= tol) {
        return;
    }
    let Some(i) = old.iter().position(|k| k.t > at).filter(|i| *i > 0) else { return };
    if !matches!(old[i - 1].interp, Spline | Path) {
        return;
    }
    if let Some((l, k)) = curves::split(&old[i - 1], &old[i], at) {
        old[i - 1] = l;
        old.insert(i, k)
    }
}
