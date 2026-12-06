//! What 0.4.x made, in the numbers of then (G-52a: nothing that a person or an agent made then may look or act otherwise because a number is read in
//! the other scale): expressions and their modifiers in films, clips and grades that it copied, saved grades, macros, recipes, scripts and the ends of
//! controls. Contrast and saturation of a grade node were said as the factor that the file keeps (1 = as it is); now as how much more there is.
mod cutting;
mod photos;
use cutting::*;
use pn_base::{Id, Time};
use pn_model::expr::Val;
use pn_model::links::{Eval, Owner};
use serde_json::{Value, json};

/// The film that 0.4.1 wrote (`judge40_film_041.json`), as `edit` makes it, opened here.
fn film_of_041(name: &str, edit: impl Fn(String) -> String) -> photos::Desk {
    let d = photos::desk(name);
    let f = d.dir.join("film.pounce");
    std::fs::write(&f, edit(include_str!("judge40_film_041.json").replace("\"@/", &format!("\"{}/", d.dir.display())))).unwrap();
    d.f.call("project", json!({"op": "open", "path": f}));
    d
}
fn value(app: &pn_commands::App, o: Owner, id: &str, secs: f64) -> f64 {
    let p = app.project();
    let s = p.sequences.values().find(|s| s.video.iter().any(|t| !t.clips.is_empty())).unwrap().clone();
    match Eval::new(&p, &s).value(o, id, Time::from_secs(secs)) {
        Ok(Val::Num(x, _)) => x[0] as f64,
        x => panic!("{}.{id}: {x:?}", o.address()),
    }
}
/// The node that `param_set` of node:<clip>/1 made.
fn first_node(f: &Film) -> Id {
    f.clip().grade.as_ref().expect("a grade").nodes[0].id
}
fn node_link(app: &pn_commands::App, clip: Id, node: Id, id: &str) -> String {
    let p = app.project();
    let c = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).find(|c| c.id == clip).unwrap().clone();
    c.grade.as_ref().unwrap().node(node).unwrap().params.link(id).map_or(String::new(), |e| e.text.to_string())
}

/// The notes say what was written again; saved, the film is of now, and opened again it is not written a second time: the values stay.
#[test]
fn a_film_of_041_says_it_and_is_brought_up_once() {
    let d = film_of_041("m45-once", |t| t);
    let notes = d.f.call("project_get", json!({}))["project"]["notes"].to_string();
    assert!(notes.contains("3 expression(s) said contrast or saturation of a node as the factor of 0.4") && notes.contains("node:7/9.saturation") && notes.contains("clip:8.opacity"), "{notes}");
    assert_eq!(node_link(&d.f.app, 7, 9, "saturation"), "(((value / 100 + 1) * 1.5) - 1) * 100");
    let before = [value(&d.f.app, Owner::Node(7, 9), "saturation", 0.5), value(&d.f.app, Owner::Clip(8), "opacity", 2.5)];
    d.f.call("project", json!({"op": "save"}));
    let f = d.dir.join("film.pounce");
    d.f.call("project", json!({"op": "open", "path": f}));
    let after = [value(&d.f.app, Owner::Node(7, 9), "saturation", 0.5), value(&d.f.app, Owner::Clip(8), "opacity", 2.5)];
    let notes = d.f.call("project_get", json!({}))["project"]["notes"].to_string();
    assert!(before == after && (after[0] - 1.65).abs() < 1e-3 && !notes.contains("expression(s)"), "{before:?} {after:?} {notes}");
}
/// A modifier behind a value of 0.4.x shakes as much as it shook: the same expression on a parameter that is said as the file keeps it (the zoom
/// of the same clip, 1.1 as well) is what the saturation is, at every moment.
#[test]
fn modifiers_of_041_do_what_they_did() {
    let d = film_of_041("m45-shake", |t| {
        // (clip 7 is the first that has a grade)
        t.replace("\"link\": \"value * 1.5\"", "\"link\": \"value | shake(0.1, 4) | random(every: 0.5)\"")
            .replacen("\"grade\": {", "\"video\": {\"zoom\": {\"link\": \"value | shake(0.1, 4) | random(every: 0.5)\", \"v\": 1.1}}, \"grade\": {", 1)
    });
    for secs in [0.1, 0.45, 0.8, 1.3] {
        let (sat, zoom) = (value(&d.f.app, Owner::Node(7, 9), "saturation", secs), value(&d.f.app, Owner::Clip(7), "zoom", secs));
        assert!((sat - zoom).abs() < 1e-4 && (sat - 1.1).abs() > 1e-3, "at {secs} s: saturation {sat}, the same of the zoom {zoom}; {}", node_link(&d.f.app, 7, 9, "saturation"));
    }
}
/// What a person records now is kept in the numbers of now (version 2) and does what it did when it is run.
#[test]
fn a_macro_that_is_made_now_speaks_the_numbers_of_now() {
    let f = picture_film("m45-macro", 1, (16, 16), (64, 64), |_, _, _| [0.4; 3]);
    let id: Id = pn_commands::id_of(&json!(f.clip)).unwrap();
    let node = format!("node:{id}/1");
    f.call("macro", json!({"op": "record"}));
    f.call("param_set", json!({"target": node, "values": {"saturation": 20}}));
    f.call("macro", json!({"op": "stop", "name": "Fifth more"}));
    let kept: Value = serde_json::from_slice(&std::fs::read(pn_base::support_dir().join("Macros").join("Fifth more.json")).unwrap()).unwrap();
    f.call("param_set", json!({"target": node, "values": {"saturation": 0}}));
    f.call("macro", json!({"op": "run", "name": "Fifth more"}));
    let n = first_node(&f);
    let sat = value(&f.app, Owner::Node(id, n), "saturation", 0.0);
    let got = f.call("macro", json!({"op": "get", "name": "Fifth more"}));
    assert!(kept["version"] == 2 && (sat - 1.2).abs() < 1e-4 && got.get("numbers").is_none(), "{kept} {sat} {got}");
    // and what get says of one of then
    let dir = pn_base::support_dir().join("Macros");
    std::fs::write(dir.join("Then.json"), include_str!("judge40_macro_041.json").replace("node:8/1", &node).replace("Black and white", "Then")).unwrap();
    let then = f.call("macro", json!({"op": "get", "name": "Then"}));
    assert!(then["numbers"].as_str().is_some_and(|t| t.starts_with("of 0.4")), "{then}");
    // an expression that a macro of then gives speaks the numbers of then too
    let link = json!({"format": "pounce-macro", "version": 1, "name": "Linked", "steps": [{"tool": "param_set", "args": {"target": node, "values": {"contrast": {"link": "1.25"}, "saturation": {"link": "value * 1.5"}}}}]});
    std::fs::write(dir.join("Linked.json"), link.to_string()).unwrap();
    f.call("param_set", json!({"target": node, "values": {"saturation": 10}}));
    f.call("macro", json!({"op": "run", "name": "Linked"}));
    let (con, sat) = (value(&f.app, Owner::Node(id, n), "contrast", 0.0), value(&f.app, Owner::Node(id, n), "saturation", 0.0));
    assert!((con - 1.25).abs() < 1e-4 && (sat - 1.65).abs() < 1e-3, "contrast {con}, saturation {sat}");
}
fn recipe(format: u32, id: &str, node: &str) -> Value {
    json!({"recipe": format, "id": id, "version": "1", "name": {"en": id, "zh": id}, "about": {"en": "", "zh": ""}, "params": [],
        "steps": [{"id": "grey", "about": "grey", "tool": "param_set", "args": {"target": node, "values": {"saturation": 0}}}]})
}
/// A recipe of format 1 was written for 0.4.x: saturation 0 is none there (grey). One of format 2 says 0 = as it is.
#[test]
fn a_recipe_of_format_1_runs_in_the_numbers_of_then() {
    let f = picture_film("m45-recipe", 1, (16, 16), (64, 64), |_, _, _| [0.4; 3]);
    let id: Id = pn_commands::id_of(&json!(f.clip)).unwrap();
    let node = format!("node:{id}/1");
    let mut seen = vec![];
    for (format, name) in [(1, "then"), (2, "now")] {
        f.call("param_set", json!({"target": node, "values": {"saturation": 50}}));
        let person = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        f.app.call(&person, "recipe", json!({"op": "save", "recipe": recipe(format, name, &node)})).unwrap();
        // (what the person saved may be read already)
        let _ = f.app.call(&person, "recipe", json!({"op": "review", "id": name}));
        f.app.call(&person, "recipe", json!({"op": "run", "id": name})).unwrap_or_else(|e| panic!("run {name}: {e:#}"));
        seen.push(value(&f.app, Owner::Node(id, first_node(&f)), "saturation", 0.0));
    }
    assert!(seen[0].abs() < 1e-4 && (seen[1] - 1.0).abs() < 1e-4, "factors after recipes of format 1 and 2: {seen:?}");
}
/// A script that 0.4.x kept in the library speaks the factor, in what it sets and in what it reads.
#[test]
fn a_script_of_041_runs_in_the_numbers_of_then() {
    let f = picture_film("m45-script", 1, (16, 16), (64, 64), |_, _, _| [0.4; 3]);
    let id: Id = pn_commands::id_of(&json!(f.clip)).unwrap();
    let node = format!("node:{id}/1");
    pn_commands::doors::with_all();
    f.app.doors.set(&[pn_commands::doors::Door::Scripts]);
    f.call("param_set", json!({"target": node, "values": {"saturation": 50}}));
    let dir = pn_base::support_dir().join("Scripts");
    std::fs::create_dir_all(&dir).unwrap();
    // (it doubles what there is more of, as a factor: 1.5 becomes 2)
    let code = format!("v = pounce.param_get(target='{node}')['values']['saturation']\npounce.param_set(target='{node}', values={{'saturation': (v - 1) * 2 + 1}})\nv");
    std::fs::write(dir.join("Twice.json"), serde_json::to_vec(&json!({"format": "pounce-script", "version": 1, "name": "Twice", "lang": "python", "code": code, "by": "person"})).unwrap()).unwrap();
    let person = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    let review = f.app.call(&person, "script", json!({"op": "review", "name": "Twice"})).map(|o| o.json);
    let r = f.app.call(&person, "script", json!({"op": "run", "name": "Twice"})).map(|o| o.json);
    let sat = value(&f.app, Owner::Node(id, first_node(&f)), "saturation", 0.0);
    assert!((sat - 2.0).abs() < 1e-4, "the factor after it: {sat}; {r:?} (review {review:?})");
}
/// A control that 0.4.x bound to saturation from 0.5 to 1.5 (the factor) goes from half to one and a half of it, as it did.
#[test]
fn the_ends_of_a_control_of_041_are_what_they_were() {
    use pn_commands::control::{Bare, Event, Raw};
    let f = picture_film("m45-knob", 1, (16, 16), (64, 64), |_, _, _| [0.4; 3]);
    let id: Id = pn_commands::id_of(&json!(f.clip)).unwrap();
    f.call("param_set", json!({"target": format!("node:{id}/1"), "values": {"saturation": -10}}));
    let n = f.clip().grade.as_ref().unwrap().nodes[0].id;
    let controls = json!({"format": "pounce-controls", "version": 1, "protocols": {}, "profiles": [{"name": "Controls", "bindings": [
        {"control": "midi:*/cc/1/20", "param": format!("node:{id}/{n}.saturation"), "mode": "absolute", "min": 0.5, "max": 1.5, "by": "person"}]}]});
    std::fs::write(pn_base::support_dir().join("Controls.json"), serde_json::to_vec(&controls).unwrap()).unwrap();
    pn_commands::doors::with_all();
    f.app.doors.set(&[pn_commands::doors::Door::Surfaces]);
    let frame = || f.app.control.frame(&f.app, &mut Bare);
    f.app.control.feed(Event::now("midi:K", Raw::Came));
    frame();
    let kept = || f.clip().grade.as_ref().unwrap().nodes[0].params.f(pn_model::schemas::node(), pn_model::schemas::node().find("saturation").unwrap(), Time::ZERO);
    let mut seen = vec![];
    for v in [127u8, 0] {
        f.app.control.feed(Event::now("midi:K", Raw::Midi(vec![0xb0, 20, v])));
        frame();
        std::thread::sleep(std::time::Duration::from_millis(450));
        frame();
        seen.push(kept());
    }
    let _ = std::fs::remove_file(pn_base::support_dir().join("Controls.json"));
    assert!((seen[0] - 1.5).abs() < 0.01 && (seen[1] - 0.5).abs() < 0.01, "factors at the top and the bottom: {seen:?}, not 1.5 and 0.5");
}
/// Clips that 0.4.x put on the clipboard of the Mac (they say no `minor`) come with their expressions as they meant them.
#[test]
fn clips_that_041_copied_paste_as_they_were() {
    let f = picture_film("m45-paste", 1, (16, 16), (64, 64), |_, _, _| [0.4; 3]);
    let id: Id = pn_commands::id_of(&json!(f.clip)).unwrap();
    let node = format!("node:{id}/1");
    f.call("param_set", json!({"target": node, "values": {"saturation": 10}}));
    f.call("edit", json!({"op": "copy", "clips": [f.clip]}));
    // as 0.4.x copied it: the factor, and no minor
    let mut c = f.app.clipboard();
    c.as_object_mut().unwrap().remove("minor");
    let text = c.to_string().replacen("\"saturation\":1.1", "\"saturation\":{\"v\":1.1,\"link\":\"value * 1.5\"}", 1);
    assert!(text.contains("value * 1.5"), "{text}");
    f.app.set_clipboard(serde_json::from_str(&text).unwrap());
    let r = f.call("edit", json!({"op": "paste", "at": "10"}));
    let pasted: Id = r.to_string().split("clip:").filter_map(|x| x.split(|ch: char| !ch.is_ascii_digit()).next()?.parse().ok()).find(|x| *x != id).unwrap_or_else(|| panic!("{r}"));
    let n = f.app.project().active().unwrap().clip(pasted).unwrap().grade.as_ref().unwrap().nodes[0].id;
    let sat = value(&f.app, Owner::Node(pasted, n), "saturation", 0.0);
    assert!((sat - 1.65).abs() < 1e-3, "pasted: {sat}; {}", node_link(&f.app, pasted, n, "saturation"));
}
/// A grade that 0.4.x saved into the library (version 1) looks as it did, with its expressions.
#[test]
fn a_saved_grade_of_041_looks_as_it_did() {
    let f = picture_film("m45-saved", 1, (16, 16), (64, 64), |_, _, _| [0.4; 3]);
    let id: Id = pn_commands::id_of(&json!(f.clip)).unwrap();
    let dir = pn_base::support_dir().join("Grades").join("m45");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("Then {}.pgrade", std::process::id()));
    let grade = json!({"nodes": [{"id": 1, "type": "corrector", "pos": [0.0, 0.0], "inputs": [0], "params": {"contrast": {"link": "1.25", "v": 1.0}, "saturation": {"link": "value * 1.5", "v": 1.1}}}], "output": 1});
    std::fs::write(&path, serde_json::to_vec(&json!({"format": "pounce-grade", "version": 1, "name": "Then", "grade": grade})).unwrap()).unwrap();
    let r = f.app.call(&pn_commands::Ctx::none(), "grade", json!({"op": "load", "clips": [f.clip], "path": path})).map(|o| o.json);
    let _ = std::fs::remove_file(&path);
    let n = f.clip().grade.as_ref().unwrap_or_else(|| panic!("{r:?}")).nodes[0].id;
    let (sat, con) = (value(&f.app, Owner::Node(id, n), "saturation", 0.0), value(&f.app, Owner::Node(id, n), "contrast", 0.0));
    assert!((sat - 1.65).abs() < 1e-3 && (con - 1.25).abs() < 1e-3, "{sat} {con}; {r:?}");
}
