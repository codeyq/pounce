//! What a call kept of steps that were undone and were another's before it dropped them (`pn_model::Undone`): named in its answer and said to whoever made it.
use crate::App;
use serde_json::{Value, json};

/// Into the answer of an outer call: `kept` (where that names something else, `kept_undone`), and a warning.
pub(crate) fn told(app: &App, o: &mut Value) {
    let v = pn_model::kept_undone();
    if v.is_empty() || !o.is_object() {
        return;
    }
    let all: Vec<Value> = v.iter().map(|k| one(app, k)).collect();
    for (k, x) in v.iter().zip(&all) {
        let back = x["note"].as_str().unwrap_or_default().split_once(" are kept as ").map_or("", |x| x.1);
        crate::value::warn(format!(
            "the steps of {} that were undone ({}) went with this one: they are kept as {back}",
            who(k),
            steps(&k.steps)
        ));
    }
    let free = o.get("kept").is_none_or(Value::is_null);
    let states = o["kept"].as_array().is_some_and(|l| l.iter().all(|x| x.get("whose").is_some()));
    match (free, states) {
        (true, _) => o["kept"] = if all.len() == 1 { all[0].clone() } else { json!(all) },
        (_, true) => o["kept"].as_array_mut().into_iter().for_each(|l| l.extend(all.iter().cloned())),
        _ => o["kept_undone"] = json!(all),
    }
}
fn who(k: &pn_model::Undone) -> String {
    k.who.iter().map(|w| pn_model::whose(w)).collect::<Vec<_>>().join(", ")
}
/// The first of them by name.
fn steps(l: &[String]) -> String {
    let mut s = l.iter().take(3).map(|x| format!("'{x}'")).collect::<Vec<_>>().join(", ");
    if l.len() > 3 {
        s += &format!(" and {} more", l.len() - 3)
    }
    s
}
fn one(app: &App, k: &pn_model::Undone) -> Value {
    if !k.film {
        let note = format!(
            "steps that were undone and went with this call are kept as work in no file: project(op=recover, path={}) opens it",
            k.path.display()
        );
        return json!({"whose": who(k), "autosave": k.path, "undone": k.steps, "note": note});
    }
    // (another project may be open now: the state is one of the film it was made in)
    let here = app.project().path == k.of.to_string_lossy();
    let version = crate::versions::of_file(&k.of).own.into_iter().find(|p| p.path == k.path).map(|p| p.id);
    let back = version.clone().unwrap_or_else(|| k.path.display().to_string());
    let open = if here { String::new() } else { format!("project(op=open, path={}), then ", k.of.display()) };
    let note = format!(
        "steps that were undone and went with this call are kept as a state of the film, and no save turns it out: {open}project(op=restore, path={back}) brings it back as a step, the panel History has it among the versions"
    );
    json!({"whose": who(k), "path": k.path, "film": k.of, "version": version, "undone": k.steps, "note": note})
}
