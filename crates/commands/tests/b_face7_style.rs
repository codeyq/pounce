//! b-face7: the style of a whole subtitle track as parameters (`track:S1`), what lies under it, and what lies under the values of one subtitle.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn captions(name: &str) -> Kit {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    for (at, t) in [(0.0, "one"), (2.0, "two")] {
        k.ok("subtitle", json!({"op": "add", "text": t, "at": at, "dur": 1.5}));
    }
    k
}
fn q(k: &Kit) -> SequenceRef {
    k.p().active().unwrap().clone()
}
/// What a subtitle is drawn with.
fn drawn(k: &Kit, n: usize, id: &str) -> [f32; 4] {
    let s = q(k);
    pn_render::titles::params(&s, &s.subs[0].clips[n]).value(schemas::title(), id, Time::ZERO)
}
/// One parameter of an object, as it is told.
fn told(k: &Kit, target: &str, id: &str) -> Value {
    k.ok("param_get", json!({"target": target, "params": [id]}))["params"][0]["value"].clone()
}
/// Set once, all subtitles have it, the new ones too; one step takes it back; what one of them has of its own stays its own.
#[test]
fn a_style_is_of_the_whole_track() {
    let k = captions("b-face7-style");
    let c = q(&k).subs[0].clips[1].id;
    k.ok("param_set", json!({"target": format!("title:{c}"), "values": {"color": "#00ff00"}}));
    let before = serde_json::to_string(&*k.p()).unwrap();
    k.ok("param_set", json!({"target": "track:S1", "values": {"size": 64, "color": "#ff0000"}}));
    assert_eq!((drawn(&k, 0, "size")[0], drawn(&k, 1, "size")[0]), (64.0, 64.0));
    assert_eq!((drawn(&k, 0, "color")[0], drawn(&k, 1, "color")[0]), (1.0, 0.0), "what is its own");
    k.ok("subtitle", json!({"op": "add", "text": "three", "at": 4, "dur": 1}));
    assert_eq!((drawn(&k, 2, "size")[0], drawn(&k, 2, "color")[0]), (64.0, 1.0), "a new one");
    k.ok("history", json!({"op": "undo", "count": 2}));
    assert_eq!(serde_json::to_string(&*k.p()).unwrap(), before, "one step");
}
/// What is not set is what is seen: the look that all have, not the default of a title. From there relative changes and parts of a value go, and null goes back there.
#[test]
fn what_lies_under_is_what_counts() {
    let k = captions("b-face7-under");
    assert_eq!((told(&k, "track:S1", "size"), told(&k, "track:S1", "stroke_width"), told(&k, "track:S1", "shadow")), (json!(46), json!(2.5), json!(true)));
    // (72, 0 and off are the defaults of a title: here they are values)
    k.ok("param_set", json!({"target": "track:S1", "values": {"size": 72, "stroke_width": 0, "shadow": false}}));
    assert_eq!((drawn(&k, 0, "size")[0], drawn(&k, 0, "stroke_width")[0], drawn(&k, 0, "shadow")[0]), (72.0, 0.0, 0.0));
    assert_eq!((told(&k, "track:S1", "size"), told(&k, "track:S1", "stroke_width"), told(&k, "track:S1", "shadow")), (json!(72), json!(0), json!(false)));
    k.ok("param_set", json!({"target": "track:S1", "values": {"size": null, "stroke_width": null, "shadow": null}}));
    assert!(q(&k).subs[0].style.is_empty(), "{:?}", q(&k).subs[0].style);
    k.ok("param_set", json!({"target": "track:S1", "values": {"size": {"add": 4}}}));
    assert_eq!(drawn(&k, 0, "size")[0], 50.0);
    let y = drawn(&k, 0, "position")[1];
    assert!(y > 0.9);
    k.ok("param_set", json!({"target": "track:S1", "values": {"position": [0.3, null]}}));
    assert_eq!(drawn(&k, 0, "position")[..2], [0.3, y]);
    // the older way does the same, and takes back too
    k.ok("subtitle", json!({"op": "style", "track": "S1", "values": {"size": null, "position": null}}));
    assert_eq!((drawn(&k, 0, "size")[0], drawn(&k, 0, "position")[0]), (46.0, 0.5));
    // and of one subtitle: under its values lies the style of its track
    k.ok("param_set", json!({"target": "track:S1", "values": {"size": 60, "box": true}}));
    let c = format!("title:{}", q(&k).subs[0].clips[0].id);
    assert_eq!((told(&k, &c, "size"), told(&k, &c, "box")), (json!(60), json!(true)));
    k.ok("param_set", json!({"target": c, "values": {"size": {"mul": 1.5}, "box": false, "stroke_width": 0}}));
    assert_eq!((drawn(&k, 0, "size")[0], drawn(&k, 0, "box")[0], drawn(&k, 0, "stroke_width")[0]), (90.0, 0.0, 0.0));
    assert_eq!((drawn(&k, 1, "size")[0], drawn(&k, 1, "box")[0], drawn(&k, 1, "stroke_width")[0]), (60.0, 1.0, 2.5), "the other one is as the track says");
    k.ok("param_set", json!({"target": c, "values": {"size": null, "box": null, "stroke_width": null}}));
    assert_eq!((drawn(&k, 0, "size")[0], drawn(&k, 0, "box")[0], drawn(&k, 0, "stroke_width")[0]), (60.0, 1.0, 2.5));
    k.ok("title", json!({"op": "set", "clips": [c.replace("title:", "clip:")], "values": {"shadow": false, "weight": 600}}));
    assert_eq!((drawn(&k, 0, "shadow")[0], drawn(&k, 0, "weight")[0], drawn(&k, 1, "shadow")[0]), (0.0, 600.0, 1.0));
    let why = k.ok("param_get", json!({"target": "track:S1", "params": ["weight"], "why": true}))["why"]["weight"].clone();
    assert_eq!(why[0]["value"], json!(500), "{why}");
    // a title of its own is as it was: its defaults are nothing
    let t = k.ok("title", json!({"op": "add", "text": "x", "at": 0, "dur": 2}));
    let t = t["clip"].as_str().or(t["clips"][0].as_str()).or(t["video"][0].as_str()).unwrap_or_else(|| panic!("{t}")).replace("clip:", "title:");
    k.ok("param_set", json!({"target": t, "values": {"tracking": 0}}));
    assert_eq!(told(&k, &t, "tracking"), json!(0));
}
/// All subtitles at once have no moment and no text: keyframes, links and words are of each. Nothing of sound is taken. Whatever was refused left nothing behind.
#[test]
fn what_a_style_is_not() {
    let k = captions("b-face7-not");
    let before = serde_json::to_string(&*k.p()).unwrap();
    for (tool, a, part) in [
        ("param_set", json!({"target": "track:S1", "values": {"size": {"keys": [{"t": 0, "v": 40}, {"t": 1, "v": 60}]}}}), "no keyframes"),
        ("keyframe", json!({"op": "add", "target": "track:S1", "param": "size", "at": 1, "value": 40}), "no keyframes"),
        ("param_set", json!({"target": "track:S1", "values": {"text": "x"}}), "every subtitle has its own"),
        ("param_set", json!({"target": "track:S1", "values": {"volume": -6}}), "is of sound"),
        ("param_set", json!({"target": "track:S1", "values": {"sise": 3}}), "size"),
    ] {
        let e = k.no(tool, a.clone());
        assert!(e.contains(part), "{tool} {a}: {e}");
        assert_eq!(serde_json::to_string(&*k.p()).unwrap(), before, "{tool} {a}");
    }
    // a track of sound is a strip, as it was, and one name is never two things of a track
    k.ok("param_set", json!({"target": "track:A1", "values": {"volume": -6}}));
    assert!(k.no("param_set", json!({"target": "track:A1", "values": {"size": 40}})).contains("unknown parameter"));
    let own = pn_commands::tools::objects::track();
    let twice: Vec<&str> = own.defs.iter().chain(schemas::track_audio().defs).map(|d| d.id).filter(|id| schemas::title().def(id).is_some()).collect();
    assert!(twice.is_empty(), "{twice:?}");
}
/// Two languages that stand on each other do so after another size, whichever way it is set; where somebody puts one of them it stays.
#[test]
fn a_pair_stands_on_each_other() {
    let of = |tool: &str| {
        let k = captions("b-face7-pair");
        k.ok("subtitle", json!({"op": "pair", "track": "S1", "texts": ["eins", "zwei"], "language": "de"}));
        let at = |k: &Kit| q(k).subs.iter().map(|t| t.style.value(schemas::title(), "position", Time::ZERO)[1]).collect::<Vec<_>>();
        let was = at(&k);
        for s in ["S1", "S2"] {
            match tool {
                "param_set" => k.ok(tool, json!({"target": format!("track:{s}"), "values": {"size": 80}})),
                _ => k.ok(tool, json!({"op": "style", "track": s, "values": {"size": 80}})),
            };
        }
        let now = at(&k);
        assert_ne!(was, now, "{tool}: larger ones need more room");
        k.ok("param_set", json!({"target": "track:S1", "values": {"position": [0.5, 0.5]}}));
        assert_eq!(at(&k)[0], 0.5);
        now
    };
    assert_eq!(of("param_set"), of("subtitle"));
}
