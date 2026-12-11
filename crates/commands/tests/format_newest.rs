//! Films of minor version 14 in the versions that were published before it (release builds, `POUNCE_REL041`, `POUNCE_REL050`, `POUNCE_REL060`, `POUNCE_REL070`, `POUNCE_REL080`, `POUNCE_REL090`, `POUNCE_REL0100`, `POUNCE_REL0110`): they open one, say that a newer
//! version made it, and lose nothing that they know; what they do not know comes back as it was, and the film still says 14.
mod cutting;
mod photos;
mod releases;
use releases::{all_well, release, run};
use serde_json::{Value, json};

/// Everything but what a marker that was added changes.
fn content(p: &pn_model::Project) -> Value {
    let mut v = serde_json::to_value(p).unwrap();
    fn strip(v: &mut Value) {
        match v {
            Value::Object(o) => {
                ["next_id", "origins", "ui", "markers"].iter().for_each(|k| drop(o.remove(*k)));
                o.values_mut().for_each(strip)
            }
            Value::Array(l) => l.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut v);
    v
}
fn apart(a: &Value, b: &Value, at: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))).for_each(|k| match (x.get(k), y.get(k)) {
            (Some(p), Some(q)) => apart(p, q, &format!("{at}/{k}"), out),
            (p, q) => out.push(format!("{at}/{k}: {p:?}, then {q:?}")),
        }),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().for_each(|(i, (p, q))| apart(p, q, &format!("{at}/{i}"), out)),
        _ if a == b => {}
        _ => out.push(format!("{at}: {a}, then {b}")),
    }
}
#[test]
fn published_versions_open_a_film_of_fourteen_and_lose_nothing() {
    assert_eq!(pn_model::FORMAT_MINOR, 14);
    let mut bad = vec![];
    for (var, writes) in [("POUNCE_REL041", "1.7"), ("POUNCE_REL050", "1.8"), ("POUNCE_REL060", "1.9"), ("POUNCE_REL070", "1.10"), ("POUNCE_REL080", "1.11"), ("POUNCE_REL090", "1.12"), ("POUNCE_REL0100", "1.13"), ("POUNCE_REL0110", "1.13")] {
        let Some(rel) = release(var) else { continue };
        let d = photos::desk(&format!("fourteen-{var}"));
        let c = d.album(&[photos::USUAL])[0].clone();
        // what every version knows, what 8 brought (light above white, a brush with its pressure, a recording that is a fisheye) what 9 and 10 did and what 11 does
        d.f.call("photo", json!({"op": "edit", "ids": [c], "values": {"exposure": 0.4, "hdr": 150, "contrast": 20}}));
        d.f.call("photo", json!({"op": "mask", "ids": [c], "part": "brush", "points": [[0.2, 0.2], [0.4, 0.2]], "pressure": [0.3, 0.8], "flow": 0.4, "values": {"exposure": 1}}));
        d.f.call("color_manage", json!({"op": "set", "values": {"monitor_lut": {"output": "builtin:slog3-sgamut3cine_to_rec709"}}}));
        assert_eq!(d.f.app.project().color.drt, "pounce2");
        d.f.call("title", json!({"op": "add", "text": "Fourteen", "at": "0s", "dur": "1s"}));
        let word = json!({"op": "consent", "who": "Ann Example", "agreed": false, "when": "2026-12-02", "for": "the film"});
        pn_gpu::autorelease(|| d.f.app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "audio_process", word)).unwrap();
        // what 14 brought: the border of photos that wait to be rendered
        // (the first of these knows no jobs of photos, and makes jobs of a film of them)
        if var != "POUNCE_REL041" {
            d.f.call("render", json!({"op": "add", "photos": [c], "path": d.dir.join("out"), "start": false, "values": {"border": "strip", "border_shape": "4:5"}}));
        }
        let film = d.dir.join("film.pounce");
        d.f.call("project", json!({"op": "save_as", "path": film}));
        let was = content(&d.f.app.project());
        d.f.call("project", json!({"op": "close"}));
        let minor = || serde_json::from_slice::<Value>(&std::fs::read(&film).unwrap()).unwrap()["minor"].clone();
        assert_eq!(minor(), 14);
        let a = run(&rel, &d.dir.join(format!("home-{var}")), &[("project", json!({"op": "open", "path": film})), ("marker", json!({"op": "add", "at": "0"})), ("project", json!({"op": "save"}))]);
        all_well(var, &a, 3);
        let said = format!("made by a newer Pounce (format 1.14, this one writes {writes})");
        if !a[0].to_string().contains(&said) {
            bad.push(format!("{var} does not say '{said}': {}", a[0]))
        }
        if minor() != 14 {
            bad.push(format!("{var}: the film says {} then", minor()))
        }
        let o = d.f.call("project", json!({"op": "open", "path": film}));
        if o.to_string().contains("newer Pounce") {
            bad.push(format!("{var}: here it is no film of a newer version: {o}"))
        }
        let mut lost = vec![];
        apart(&was, &content(&d.f.app.project()), "", &mut lost);
        bad.extend(lost.into_iter().map(|l| format!("{var}: {l}")));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
