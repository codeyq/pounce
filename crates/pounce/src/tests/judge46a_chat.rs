//! Judge 46a: the assistant in the window, by this program's real MCP server (the rig of chat.rs).
use super::*;

/// The window goes on until the assistant is done: what it does in the window is done, and the person says yes to what it asks.
fn goes_on(r: &mut Rig) {
    let end = Instant::now() + Duration::from_secs(60);
    while r.app.chat.phase() != Phase::Idle {
        assert!(Instant::now() < end, "it is never done: {:?}", r.words());
        for q in r.sh.s.agent.waiting() {
            r.sh.s.agent.answer(q.id, true, true)
        }
        let host = r.sh.host.clone();
        for e in host.replay(&mut r.h.ui) {
            r.h.event(e);
        }
        r.step();
        host.after(&mut r.h.ui, &mut r.paint);
        std::thread::sleep(Duration::from_millis(2));
    }
    r.until("its hand is gone", |r| !r.sh.host.driven())
}
/// What came of its operating the window (`ui_control`) stood in the history as the person's, and was left there when they took back "what the assistant did".
#[test]
fn what_it_did_by_the_window_is_taken_back_with_the_turn() {
    let mut r = Rig::agreed(json!({}));
    r.script(json!({"turns": [[{"call": "ui_control", "args": {"op": "command", "id": "marker.add"}}, {"say": "Marked."}]]}));
    r.say("Mark this place");
    goes_on(&mut r);
    // (b-chat2: it does not operate the window, so that nothing of it can be left behind)
    let marks = |r: &Rig| r.app.project().active().unwrap().markers.len();
    let called = r.log().into_iter().find(|l| l["call"] == "ui_control").unwrap();
    assert!(called["error"] == true && called.to_string().contains("does not operate the window"), "{called}");
    assert_eq!(marks(&r), 0, "{:?}", r.app.engine.doc.history());
    // nor by any other way to it; what only looks or shows may stay
    for (a, no) in [
        (json!({"op": "act", "path": "top/app.palette", "gesture": "click"}), true),
        (json!({"op": "script", "value": "key cmd+z"}), true),
        (json!({"op": "gesture", "kind": "scroll", "path": "edit/timeline", "value": "0 10"}), true),
        (json!({"op": "menu"}), true),
        (json!({"op": "seek", "at": "1"}), false),
    ] {
        let e = r.app.call(&Ctx { actor: chat::ACTOR, ..Ctx::none() }, "ui_control", a.clone()).map(|o| o.json).map_err(|e| format!("{e:#}"));
        assert_eq!(e.as_ref().is_err_and(|e| e.contains("does not operate the window")), no, "{a}: {e:?}");
    }
    let e = r.app.call(&Ctx { actor: chat::ACTOR, ..Ctx::none() }, "command_run", json!({"id": "marker.add"})).map(|o| o.json).map_err(|e| format!("{e:#}"));
    assert!(e.as_ref().is_err_and(|e| e.contains("does not operate the window")), "{e:?}");
}
/// The person makes a new project while it works: by the real server too, it goes on in that one.
#[test]
fn it_does_not_go_on_in_another_project() {
    let mut r = Rig::agreed(json!({}));
    let make = json!({"call": "timeline", "args": {"op": "create", "name": "Of the assistant", "rate": "25", "size": [640, 360]}});
    r.script(json!({"turns": [[{"say": "Working on it."}, {"sleep": 3}, make, {"say": "Done."}]]}));
    r.say("Make a timeline");
    r.until("it works", |r| r.sees("Working on it."));
    r.person("project", json!({"op": "new", "name": "Another film"}));
    goes_on(&mut r);
    assert!(r.log().iter().any(|l| l["call"] == "timeline"), "it called");
    let names: Vec<String> = r.app.project().sequences.values().map(|q| q.name.clone()).collect();
    assert!(!names.contains(&"Of the assistant".into()), "the other film has {names:?}");
}
