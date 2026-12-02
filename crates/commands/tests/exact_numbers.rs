//! title-callouts, "counter values exact": numbers of which 24 bits hold too little, wherever a counter gets its own.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn timeline(name: &str) -> Kit {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    k
}
fn counter(k: &Kit, at: &str, values: Value) -> (Id, String) {
    let mut v = json!({"anim": "none", "decimals": 2});
    v.as_object_mut().unwrap().extend(values.as_object().unwrap().clone());
    let o = k.ok("generator", json!({"op": "add", "type": "callout.counter", "at": at, "dur": "5", "values": v}));
    (o["clip"].as_str().unwrap()[5..].parse().unwrap(), o["comp"].as_str().unwrap().to_string())
}
/// The text that the number is at a time of the timeline.
fn shown(k: &Kit, clip: Id, comp: &str, at: f64) -> String {
    let p = k.p();
    let s = p.active().unwrap().clone();
    let g = p.comp(comp[5..].parse().unwrap()).unwrap();
    let n = g.nodes.iter().find(|n| n.kind == "text").unwrap();
    let c = s.clip(clip).unwrap();
    let t = c.start + Time::from_secs(at);
    let e = links::Eval::of_comp(&p, &s, links::User::new(&p, c, None, g.id, t));
    let v = e.node(g.id, n, links::comp_time(&p, c, t), s.rate.frame_dur()).unwrap();
    v.text("text").to_string()
}

/// Given when it is made, set, set relatively, through a file, in a template, a copy, a part, as the value of the node itself; and said as it is.
#[test]
fn a_number_is_the_one_that_was_given() {
    let _home = Home::new();
    let k = timeline("exact-given");
    let (c, comp) = counter(&k, "0", json!({"from": 100_000.01, "to": 987_654.32}));
    let is = |k: &Kit, c: Id, comp: &str, a: &str, b: &str| assert_eq!([shown(k, c, comp, 0.0), shown(k, c, comp, 3.0)], [a.to_string(), b.into()]);
    is(&k, c, &comp, "100,000.01", "987,654.32");
    let params = |k: &Kit, c: Id| k.ok("param_get", json!({"target": format!("generator:{c}"), "params": ["from", "to"]})).to_string();
    assert!(params(&k, c).contains("987654.32") && params(&k, c).contains("100000.01"), "{}", params(&k, c));
    // half of the way between, as it is counted
    let a = shown(&k, c, &comp, 0.48);
    let x: f64 = a.replace(',', "").parse().unwrap();
    assert!(x > 100_000.0 && x < 987_654.0, "{a}");
    // set, then another number, then nothing
    for (v, want) in [(json!(123_456_789.25), "123,456,789.25"), (json!(16_777_217), "16,777,217.00"), (json!("87654321.87"), "87,654,321.87"), (json!(50), "50.00"), (json!(0.1), "0.10"), (json!(null), "100.00")] {
        k.ok("param_set", json!({"target": format!("generator:{c}"), "values": {"to": v}}));
        assert_eq!(shown(&k, c, &comp, 3.0), want, "{v}");
    }
    // relatively
    k.ok("param_set", json!({"target": format!("generator:{c}"), "values": {"to": 987_654.32}}));
    k.ok("param_set", json!({"target": format!("generator:{c}"), "values": {"to": {"add": 0.01}}}));
    assert_eq!(shown(&k, c, &comp, 3.0), "987,654.33");
    k.ok("param_set", json!({"target": format!("generator:{c}"), "values": {"to": {"mul": 100}}}));
    assert_eq!(shown(&k, c, &comp, 3.0), "98,765,433.00");
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(shown(&k, c, &comp, 3.0), "987,654.33");
    // off and on again
    k.ok("param_set", json!({"target": format!("generator:{c}"), "values": {"to": {"enabled": false}}}));
    assert_eq!(shown(&k, c, &comp, 3.0), "100.00");
    k.ok("param_set", json!({"target": format!("generator:{c}"), "values": {"to": {"enabled": true}}}));
    assert_eq!(shown(&k, c, &comp, 3.0), "987,654.33");
    // a file
    let file = k.dir.join("exact.pounce");
    k.ok("project", json!({"op": "save_as", "path": file}));
    let back = timeline("exact-file");
    back.ok("project", json!({"op": "open", "path": file, "discard": true}));
    is(&back, c, &comp, "100,000.01", "987,654.33");
    // a copy, and a part that was cut
    let d = k.ok("edit", json!({"op": "duplicate", "clips": [format!("clip:{c}")], "dt": "6"}));
    let d: Id = d["clips"][0].as_str().unwrap()[5..].parse().unwrap();
    is(&k, d, &comp, "100,000.01", "987,654.33");
    // a template
    k.ok("title", json!({"op": "template_save", "clip": format!("clip:{c}"), "name": "Exact"}));
    let o = k.ok("title", json!({"op": "template_apply", "name": "Exact", "at": "20"}));
    let (e, ec) = (o["clip"].as_str().unwrap()[5..].parse().unwrap(), o["comp"].as_str().unwrap().to_string());
    is(&k, e, &ec, "100,000.01", "987,654.33");
    // the node itself
    let p = k.p();
    let g = p.comp(ec[5..].parse().unwrap()).unwrap();
    let node = g.nodes.iter().find(|n| n.kind == "control").unwrap().id;
    k.ok("param_set", json!({"target": format!("{ec}/{node}"), "values": {"to": 76_543_210.99}}));
    is(&k, e, &ec, "100,000.01", "76,543,210.99");
    assert!(k.ok("comp", json!({"op": "get", "comp": ec})).to_string().contains("76543210.99"));
    // another clip reads it
    let (f, fc) = counter(&k, "40", json!({}));
    k.ok("link", json!({"op": "set", "target": format!("generator:{f}.to"), "expression": format!("@generator:{c}.to * 2")}));
    assert_eq!(shown(&k, f, &fc, 3.0), "1,975,308.66");
    assert!(validate::validate(&k.p()).is_empty());
}
/// Of keyframes that hold too little it is said; what they hold exactly they are quiet about.
#[test]
fn a_keyframe_says_what_it_holds() {
    let k = timeline("exact-keys");
    let (c, _) = counter(&k, "0", json!({}));
    let set = |v: Value| k.ok("param_set", json!({"target": format!("generator:{c}"), "values": {"to": v}})).to_string();
    let told = set(json!({"keys": [{"t": 0, "v": 5}, {"t": 2, "v": 987_654.32}]}));
    assert!(told.contains("987654.3125"), "{told}");
    let told = set(json!({"keys": [{"t": 0, "v": 5}, {"t": 2, "v": 987_654.5}]}));
    assert!(!told.contains("holds"), "{told}");
}
