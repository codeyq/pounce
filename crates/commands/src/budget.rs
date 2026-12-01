//! Answers that fit: a reader with a limited context says how much it can take, and what is left out is named instead of silently missing.
use serde_json::{Value, json};

/// Tokens of a text, as language models count them: an estimate on the safe side for JSON.
pub fn tokens(chars: usize) -> usize {
    chars.div_ceil(3)
}
pub fn of(v: &Value) -> usize {
    tokens(v.to_string().len())
}
/// Shortens the longest lists (and then the longest texts) until the answer fits. Members of objects are never dropped: an answer keeps its shape.
/// Returns what was cut, for `left_out`.
pub fn fit(v: &mut Value, max: usize) -> Vec<String> {
    let mut cut: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    // a list is halved at a time, the largest first; the bound holds because every round takes something away
    for _ in 0..400 {
        let now = of(v);
        if now <= max {
            break;
        }
        let mut best: Option<(usize, String)> = None;
        largest(v, "", &mut best);
        let Some((_, path)) = best else { break };
        let Some(x) = at(v, &path) else { break };
        match x {
            Value::Array(a) => {
                let was = a.len();
                // as many as fit, judged by their mean length
                let mean = a.iter().map(|e| e.to_string().len() + 1).sum::<usize>() / was.max(1);
                let over = (now - max) * 3;
                let drop = (over / mean.max(1) + 1).clamp(1, was.div_ceil(2));
                a.truncate(was - drop);
                let e = cut.entry(path).or_insert((was, 0));
                e.1 = a.len();
            }
            Value::String(s) => {
                let n = s.chars().count();
                let keep = (n / 2).max(40).min(n.saturating_sub(1));
                *s = format!("{}…", s.chars().take(keep).collect::<String>());
                cut.entry(path).or_insert((n, 0)).1 = keep;
            }
            _ => break,
        }
    }
    cut.into_iter().map(|(p, (was, now))| format!("{p}: {now} of {was}")).collect()
}
/// The largest list of more than one entry, or text of more than 80 characters.
fn largest(v: &Value, path: &str, best: &mut Option<(usize, String)>) {
    let mut take = |n: usize| {
        if best.as_ref().is_none_or(|b| n > b.0) {
            *best = Some((n, path.to_string()))
        }
    };
    match v {
        Value::Array(a) => {
            if a.len() > 1 {
                take(v.to_string().len());
            }
            for (i, x) in a.iter().enumerate() {
                largest(x, &format!("{path}/{i}"), best);
            }
        }
        Value::Object(o) => o.iter().for_each(|(k, x)| largest(x, &format!("{path}/{}", k.replace('~', "~0").replace('/', "~1")), best)),
        Value::String(s) if s.chars().count() > 80 => take(s.len() / 2),
        _ => {}
    }
}
fn at<'a>(v: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    v.pointer_mut(path)
}
/// Fits the answer of a command that was asked to.
pub(crate) fn apply(out: &mut Value, max: i64) {
    let max = max.clamp(50, 1_000_000) as usize;
    let cut = fit(out, max.saturating_sub(40));
    if let (false, Some(o)) = (cut.is_empty(), out.as_object_mut()) {
        o.insert("left_out".into(), json!(cut));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_keep_their_shape_and_fit() {
        let big = json!({"name": "x", "rows": (0..5000).map(|i| format!("clip:{i} [0..10) something")).collect::<Vec<_>>(), "other": [1, 2, 3], "text": "a".repeat(9000)});
        for max in [100, 500, 2000, 20_000] {
            let mut v = big.clone();
            apply(&mut v, max);
            assert!(of(&v) <= max as usize + 10, "{} > {max}", of(&v));
            assert!(v["name"] == "x" && v["other"].as_array().unwrap().len() >= 1 && v["rows"].is_array());
            assert!(v["left_out"][0].as_str().unwrap().contains("of"), "{}", v["left_out"]);
        }
        let mut v = json!({"a": [1, 2]});
        apply(&mut v, 500);
        assert_eq!(v, json!({"a": [1, 2]}), "what fits stays as it is");
    }
}
