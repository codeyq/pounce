//! The input space, the levels and the bypass that a person or an agent sets: the picture is the direct transform of the space that was said
//! (tools/qa/grade_reference.py), of exactly the media that were named.
mod patches;
use patches::*;
use serde_json::json;

#[test]
fn the_space_that_was_said_is_the_transform() {
    let r = Rig::new("space", 1);
    let reference = reference();
    let own = r.shown(0);
    for (id, want) in reference["spaces"].as_object().unwrap() {
        let want = rows(want);
        assert!(apart(&own, &want) > 0.05, "{id} and the space of the file look alike");
        r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": id}));
        r.is(0, &want, id);
    }
    // auto is what the file says
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "auto"}));
    r.is(0, &own, "auto");
    // one step back each
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "nlog"}));
    r.ok("history", json!({"op": "undo"}));
    r.is(0, &own, "undone");
    assert!(r.err("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "no-such-space"})).contains("no-such-space"));
    assert!(r.err("color_manage", json!({"op": "input", "space": "nlog"})).contains("ids"));
    r.is(0, &own, "refused");
}
/// Several at once, by media and by clips, in one step; the others stay.
#[test]
fn several_at_once_and_nobody_else() {
    let r = Rig::new("several", 3);
    let reference = reference();
    let own = r.shown(0);
    let nlog = rows(&reference["spaces"]["nlog"]);
    let slog = rows(&reference["spaces"]["slog3-sgamut3cine"]);
    let steps = r.app.engine.doc.history().len();
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0), r.addr(2)], "space": "nlog"}));
    assert_eq!(r.app.engine.doc.history().len(), steps + 1, "one step");
    for (k, want) in [(0, &nlog), (1, &own), (2, &nlog)] {
        r.is(k, want, "by media");
    }
    r.ok("color_manage", json!({"op": "input", "clips": [r.clip(1), r.clip(2)], "space": "slog3-sgamut3cine"}));
    for (k, want) in [(0, &nlog), (1, &slog), (2, &slog)] {
        r.is(k, want, "by clips");
    }
    r.ok("history", json!({"op": "undo"}));
    for (k, want) in [(0, &nlog), (1, &own), (2, &nlog)] {
        r.is(k, want, "undone");
    }
}
/// Bypass shows the codes of the camera as they are: of the media, of one clip of it, and of nothing else.
#[test]
fn bypass_is_the_codes_as_they_are() {
    let r = Rig::new("bypass", 2);
    let reference = reference();
    let nlog = rows(&reference["spaces"]["nlog"]);
    let codes: Vec<V3> = rows(&reference["codes"]).iter().map(|c| c.map(|v| v / 65535.0)).collect();
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0), r.addr(1)], "space": "nlog"}));
    // a second clip of the first file
    r.ok("place", json!({"source": {"media": r.addr(0), "in": "0", "out": "2"}, "mode": "append"}));
    let all = |want: [&[V3]; 3], what: &str| (0..3).for_each(|k| r.is(k, want[k], what));
    all([&nlog, &nlog, &nlog], "managed");
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "bypass"}));
    all([&codes, &nlog, &nlog], "one clip");
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "inherit"}));
    all([&nlog, &nlog, &nlog], "as before");
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(1), r.clip(2)], "mode": "bypass"}));
    all([&nlog, &codes, &codes], "two clips");
    r.ok("history", json!({"op": "undo"}));
    // a rule for all clips of that space, and a clip that says otherwise
    r.ok("color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "bypass"}));
    all([&codes, &codes, &codes], "the rule");
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(1)], "mode": "managed"}));
    all([&codes, &nlog, &codes], "the clip over the rule");
}
