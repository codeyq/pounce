//! Programs of custom nodes as code of a stranger (comp-custom under the rule of fx-plugin, `pn_engine::code`): what a call writes into a node is its
//! writer's own; what a project, a template or a macro brings is reviewed by the person at this Mac (`comp op=review`) before the compiler sees it.
use super::*;
use pn_engine::code::{self, State};
use pn_model::code_here;
use pn_model::pixel_code;

/// What is said where a program from elsewhere is not drawn.
pub(crate) const UNREVIEWED: &str = "came with the project from elsewhere and was not reviewed on this Mac: it is not compiled, the node hands its first picture on. The person reviews it in the Inspector of the node, or with comp(op=review, comp, node)";

/// Every program of a custom node in a project: its text, and where (comp:5/7).
pub(crate) fn programs(p: &Project) -> Vec<(String, String)> {
    let mut v = vec![];
    for c in p.comps.values() {
        for n in c.all_nodes() {
            let t = n.params.text(pixel_code::CODE);
            if n.kind == "custom" && !t.trim().is_empty() && pixel_code::program(t).is_ok() {
                v.push((t.to_string(), format!("comp:{}/{}", c.id, n.id)))
            }
        }
    }
    v
}
/// Strings of a call, nested ones too.
fn strings<'v>(v: &'v Value, out: &mut Vec<&'v str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(l) => l.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}
/// After a call that changed the project: the programs that it wrote into nodes as they were given to it are its caller's own.
pub(crate) fn written(app: &App, c: &Ctx, before: &Project, after: &Project, args: &Value) {
    // (what changes no composition writes no program: the most of calls)
    let same = before.comps.len() == after.comps.len() && before.comps.iter().zip(&after.comps).all(|(x, y)| x.0 == y.0 && Arc::ptr_eq(x.1, y.1));
    if same {
        return;
    }
    let mut given = vec![];
    strings(args, &mut given);
    let person = super::plug::person(app, c, "");
    // (what a macro, a profile of controls or a workflow has brought in a file came from elsewhere, whoever pressed the button)
    if crate::doors::from_file(app, c.actor) {
        code::came(given.iter().copied().filter(|g| pixel_code::program(g).is_ok()))
    }
    let mut seen = std::collections::HashSet::new();
    for (t, at) in programs(after) {
        if seen.insert(t.clone()) && given.iter().any(|g| *g == t) && !code::written(&t, c.actor, person) {
            logw!("code", "{at}: an agent wrote a program that came from elsewhere unreviewed: it stays unreviewed")
        }
    }
}
/// What a node's program is on this Mac, for `comp op=get`.
pub(crate) fn told(text: &str) -> Option<Value> {
    if text.trim().is_empty() || pixel_code::program(text).is_err() {
        return None;
    }
    Some(match code::state(text) {
        State::Own => json!("written on this Mac"),
        State::Reviewed => match code_here::may_compile(text) {
            Ok(()) => json!("reviewed on this Mac"),
            Err(w) => json!(format!("reviewed on this Mac; it {}", w.words())),
        },
        State::Stranger => json!(false),
    })
}
/// Programs of an opened project that are not drawn, and why: said with what opening it answers.
pub(crate) fn not_drawn(p: &Project) -> Vec<String> {
    let all = programs(p);
    code::came(all.iter().map(|x| x.0.as_str()));
    let mut v: Vec<String> = all.into_iter().filter_map(|(t, at)| code_here::may_compile(&t).err().map(|w| format!("{at}: the program {}", if w == code_here::Not::Unreviewed { UNREVIEWED.to_string() } else { w.words() }))).collect();
    v.truncate(20);
    v
}
/// Programs that came into the open project with a merge or with what others saved (not there before it): from elsewhere, as those of a project that is
/// opened (an agent that writes one of them again does not make it its own), and said where they are not drawn.
pub(crate) fn came_with(before: &Project, after: &Project) -> Vec<String> {
    let had: std::collections::HashSet<String> = programs(before).into_iter().map(|x| x.0).collect();
    let new: Vec<(String, String)> = programs(after).into_iter().filter(|x| !had.contains(&x.0)).collect();
    if new.is_empty() {
        return vec![];
    }
    code::came(new.iter().map(|x| x.0.as_str()));
    let mut v: Vec<String> = new.into_iter().filter_map(|(t, at)| code_here::may_compile(&t).err().map(|w| format!("{at}: the program {}", if w == code_here::Not::Unreviewed { UNREVIEWED.to_string() } else { w.words() }))).collect();
    v.truncate(20);
    v
}
/// `comp op=review(comp, node, values: {code}?)`: the person at this Mac has read the program of a node (exactly `code`, when it is given).
pub(super) fn review(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let id = super::comp::comp_id(app, a)?;
    let g = p.comp(id).context("composition")?;
    let node = a.str("node").and_then(super::comp::number).context("give node: the custom node whose program is reviewed")?;
    let n = g.all_nodes().into_iter().find(|n| n.id == node).with_context(|| format!("comp:{id} has no node {node}"))?;
    ensure!(n.kind == "custom", "comp:{id}/{node} is a node of kind {}, which has no program", n.kind);
    let text = n.params.text(pixel_code::CODE).to_string();
    if let Some(seen) = a.get("values").and_then(|v| v["code"].as_str()) {
        ensure!(seen == text, "the program of comp:{id}/{node} is another one than the one that was read: read it again. Nothing was done");
    }
    if let Err(e) = &*pixel_code::program(&text) {
        bail!("there is nothing sound to review in comp:{id}/{node}: {e}")
    }
    ensure!(
        super::plug::person(app, c, ""),
        "only the person at this Mac reviews programs that came from elsewhere: in the Inspector of comp:{id}/{node}. Nothing was done"
    );
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("the program of comp:{id}/{node} is reviewed on this Mac, as it is now")}).into());
    }
    let was = code::state(&text);
    let s = code::review(&text, "person", "")?;
    app.plugs_changed();
    let same = programs(&p).into_iter().filter(|x| x.0 == text).count();
    Ok(json!({"node": format!("comp:{id}/{node}"), "reviewed": told(&text), "on": "this Mac", "was": match was { State::Own => "written here", State::Reviewed => "reviewed", State::Stranger => "from elsewhere" },
        "nodes": same, "note": if s == State::Reviewed && was == State::Stranger { "compiled apart first; it is drawn from now on, in every project of this Mac" } else { "nothing to do: it is drawn" }}).into())
}
