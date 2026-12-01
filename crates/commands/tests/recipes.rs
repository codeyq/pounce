//! Recipes hold only what one undo takes back, whoever brought the command: it is said before anything runs, and refused when it would run.
mod common;
use common::*;
use serde_json::{Value, json};

fn recipe(tool: &str, args: Value) -> Value {
    json!({"recipe": 1, "id": "r", "version": "1.0", "name": {"en": "R", "zh": "R"}, "about": {"en": "R", "zh": "R"}, "params": [],
        "steps": [{"id": "mark", "about": "mark", "tool": "marker", "args": {"op": "add", "at": 0, "name": "m"}}, {"id": "x", "about": "x", "tool": tool, "args": args}]})
}
/// A way out of the project's history, with the arguments that take it.
const OUT: [(&str, &str); 14] = [
    ("project_package", "write"), ("project_package", "archive"), ("media_manage", "move"), ("project_manager", "trash"), ("review", "publish"), ("snapshot", "branch"),
    ("timeline_backup", "keep"), ("report", "write"), ("macro", "run"), ("media_import", ""), ("render", "start"), ("render", "add"), ("variant", "render"), ("transcript", "allow"),
];
#[test]
fn what_cannot_be_taken_back_is_said_before_and_refused() {
    let k = empty("recipes");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 64]}));
    k.ok("timeline", json!({"op": "create", "name": "T"}));
    for (tool, op) in OUT {
        let t = pn_commands::find(tool).unwrap_or_else(|| panic!("{tool}"));
        // the first op of its kind when the list has another name for it
        let op = if t.ops.is_empty() || t.ops.contains(&op) { op } else { panic!("{tool} has {:?}", t.ops) };
        let args = if op.is_empty() { json!({"paths": ["/nowhere.mov"]}) } else { json!({"op": op}) };
        let v = k.ok("recipe", json!({"op": "check", "recipe": recipe(tool, args.clone())}));
        assert!(v["problems"].to_string().contains("works outside of the project's history"), "{tool} {op}: {v}");
        // and not through a batch either
        let before = k.p();
        let e = k.no("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": 0, "name": "m"}}, {"tool": tool, "args": args}]}));
        assert!(*k.p() == *before, "{tool} {op}: {e}");
    }
    let v = k.ok("recipe", json!({"op": "check", "recipe": recipe("render", json!({"op": "add", "start": false}))}));
    assert!(!v["problems"].to_string().contains("outside"), "{v}");
}
