//! What is kept to be run later (a macro, a command on a control) says what it acts on by a number: media:5. Agents edit the project, and say what has that number. So what
//! it was is kept beside, when it is made; and what cannot be taken back (files that go, renders, copies) is only done with that, whoever has changed what meanwhile. What
//! one undo takes back is done with whatever stands there.
use crate::*;
use std::collections::BTreeMap;

/// The address, and what it was.
pub(crate) type Means = BTreeMap<String, String>;
/// What has this address, as what it is and not as what it is called: the file of a recording, where a job writes. Empty: it is not there, or is not known by that.
fn what(p: &Project, at: &str) -> String {
    let Some((kind, id)) = at.split_once(':').and_then(|(k, n)| Some((k, n.split(['.', '/']).next()?.parse::<Id>().ok()?))) else { return String::new() };
    let media = |i: Id| p.media.get(&i).map(|m| pn_base::ground::plain(std::path::Path::new(&*m.path)).to_string_lossy().into_owned()).unwrap_or_default();
    match kind {
        "media" => media(id),
        "clip" => p.sequences.having_id(id).find_map(|s| s.clip(id)).map(|c| if c.media == 0 { format!("{:?} {}", c.kind, c.name) } else { media(c.media) }).unwrap_or_default(),
        "timeline" => p.sequences.get(&id).map(|s| s.name.to_string()).unwrap_or_default(),
        "bin" => p.bins.iter().find(|b| b.id == id).map(|b| b.name.to_string()).unwrap_or_default(),
        "job" => p.queue.iter().find(|j| j.id == id).and_then(|j| Some(pn_engine::job::output_path(j, p, pn_engine::job::sequence(p, j)?).to_string_lossy().into_owned())).unwrap_or_default(),
        _ => String::new(),
    }
}
/// The addresses in what a command is given, also where only the number stands.
fn named(tool: &str, a: &Value) -> Vec<String> {
    fn numbers(tool: &str, v: &Value, key: &str, out: &mut Vec<String>) {
        let kind = match key.trim_end_matches('s') {
            "id" if tool.starts_with("media") || tool == "photo" => "media",
            k @ ("media" | "clip" | "timeline" | "bin" | "job") => k,
            _ => "",
        };
        match v {
            Value::Array(l) => l.iter().for_each(|x| numbers(tool, x, key, out)),
            Value::Object(o) => o.iter().for_each(|(k, x)| numbers(tool, x, k, out)),
            v if !kind.is_empty() => {
                if let Some(n) = v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()) {
                    out.push(format!("{kind}:{n}"))
                }
            }
            _ => {}
        }
    }
    let mut out = activity::addresses(a);
    numbers(tool, a, "", &mut out);
    out
}
/// What it does stays, whatever is undone.
fn for_good(tool: &str, a: &Value) -> bool {
    find(tool).is_some_and(|t| !t.read_only) && Args::new(a.clone()).is_ok_and(|a| !reach(tool, &a).1)
}
/// What the things are that this call would act on.
pub(crate) fn of(app: &App, tool: &str, a: &Value) -> Means {
    let p = app.project();
    if !for_good(tool, a) {
        return Means::new();
    }
    named(tool, a).into_iter().map(|at| (what(&p, &at), at)).filter(|x| !x.0.is_empty()).map(|(w, at)| (at, w)).collect()
}
/// They are still these. (What was not there when it was made has nothing to be held to: a value that is given now, a result of a step.)
pub(crate) fn still(app: &App, tool: &str, a: &Value, means: &Means) -> Result<()> {
    if means.is_empty() || !for_good(tool, a) {
        return Ok(());
    }
    let p = app.project();
    for at in named(tool, a) {
        let Some(was) = means.get(&at) else { continue };
        let now = what(&p, &at);
        ensure!(now == *was, "{at} was {was} when this was made, and is {} now: it is not done with another thing. Nothing was done; make it again if that is meant", if now.is_empty() { "nothing" } else { &*now })
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A number, a text and an address are one thing, and what is undone is held to nothing.
    #[test]
    fn what_a_number_means() {
        for a in [json!({"op": "move", "ids": [5], "to": "/x"}), json!({"op": "move", "ids": ["5"], "to": "/x"}), json!({"op": "move", "ids": ["media:5"], "to": "/x"})] {
            assert_eq!(named("media_manage", &a), ["media:5"], "{a}");
            assert!(for_good("media_manage", &a));
        }
        assert_eq!(named("render", &json!({"op": "start", "jobs": [7]})), ["job:7"]);
        assert!(!for_good("edit", &json!({"op": "delete", "clips": ["clip:1"]})) && !for_good("project_get", &json!({})));
    }
}
