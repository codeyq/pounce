//! b-mend52: what is said of the numbers of a recipe; the guard of what 0.4.x makes of what 0.5 writes is `crates/v041/model/tests`.
mod cutting;
use cutting::*;
use serde_json::{Value, json};

fn recipe(format: u32, id: &str, node: &str) -> Value {
    json!({"recipe": format, "id": id, "version": "1", "name": {"en": id, "zh": id}, "about": {"en": "", "zh": ""}, "params": [],
        "steps": [{"id": "more", "about": "more", "tool": "param_set", "args": {"target": node, "values": {"contrast": 20}}}]})
}
/// The tool tells agents format 2 (the numbers of now); what is said of a recipe of format 1 (check, save, get, run) says that it runs in the numbers of 0.4,
/// and nothing of the kind is said of one of format 2.
#[test]
fn a_recipe_of_format_1_says_that_it_runs_in_the_numbers_of_04() {
    let t = pn_commands::tools::all().iter().find(|t| t.name == "recipe").unwrap();
    assert!(t.desc.contains("{\"recipe\": 2,") && !t.desc.contains("{\"recipe\": 1,"), "{}", t.desc);
    let f = picture_film("m52-recipe", 1, (16, 16), (64, 64), |_, _, _| [0.4; 3]);
    let id: pn_base::Id = pn_commands::id_of(&json!(f.clip)).unwrap();
    let node = format!("node:{id}/1");
    f.call("param_set", json!({"target": node, "values": {"saturation": 10}}));
    let person = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    for (format, name) in [(1, "then"), (2, "now")] {
        let r = recipe(format, name, &node);
        let check = f.call("recipe", json!({"op": "check", "recipe": r}));
        let saved = f.app.call(&person, "recipe", json!({"op": "save", "recipe": r})).unwrap().json;
        let get = f.call("recipe", json!({"op": "get", "id": name}));
        let _ = f.app.call(&person, "recipe", json!({"op": "review", "id": name}));
        let run = f.app.call(&person, "recipe", json!({"op": "run", "id": name})).unwrap().json;
        for (what, o) in [("check", &check), ("save", &saved), ("get", &get), ("run", &run)] {
            let said = o["numbers"].as_str().unwrap_or("");
            match format {
                1 => assert!(said.contains("0.4") && said.contains("factor"), "{what} of format 1: {o}"),
                _ => assert!(o.get("numbers").is_none(), "{what} of format 2: {o}"),
            }
        }
    }
}
