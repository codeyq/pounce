//! What a project, or a clip of it, writes over its pictures when they are delivered with it: the same words and watermark that a render can have of its
//! own (`schemas::job`), by the same names. A clip's goes before the project's, a render's before both.
use crate::params::ParamType;
use pn_base::*;
use std::collections::BTreeMap;

pub type Burn = BTreeMap<String, String>;
pub const TEXTS: [&str; 6] = ["burn_top_left", "burn_top", "burn_top_right", "burn_bottom_left", "burn_bottom", "burn_bottom_right"];
pub const NAMES: [&str; 11] =
    ["burn_top_left", "burn_top", "burn_top_right", "burn_bottom_left", "burn_bottom", "burn_bottom_right", "burn_size", "watermark", "watermark_position", "watermark_size", "watermark_opacity"];
/// "top_left" and "size" say the same as the long names.
pub fn name(k: &str) -> Option<&'static str> {
    NAMES.into_iter().find(|n| *n == k || n.strip_prefix("burn_") == Some(k))
}
/// A value as it is kept; an error says what it can be.
pub fn check(k: &str, v: &serde_json::Value) -> Result<(&'static str, String)> {
    let n = name(k).with_context(|| format!("'{k}' is no burn-in. Valid: {}", NAMES.join(", ")))?;
    let d = crate::schemas::job().def(n).context("a parameter of jobs")?;
    let text = match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(x) => x.to_string(),
        _ => bail!("{n} is a {}, not {v}", if d.ty == ParamType::Str { "text" } else { "number" }),
    };
    if d.ty == ParamType::Str {
        ensure!(text.len() <= 2000, "{n} is too long");
        return Ok((n, text));
    }
    if d.choices.is_empty() {
        let x: f32 = text.trim().parse().with_context(|| format!("{n} is a number, not '{text}'"))?;
        ensure!(x.is_finite() && (d.min..=d.max).contains(&x), "{n} must be from {} to {}, not {text}", d.min, d.max);
    } else {
        ensure!(d.choices.contains(&text.as_str()), "{n} must be one of {}, not '{text}'", d.choices.join(", "));
    }
    Ok((n, text))
}
