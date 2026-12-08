//! The assistant is the person's alone (`pn_commands::chat`): no agent, panel, program of the command line, macro or batch writes to it, starts it, agrees to its
//! notice, says yes to what it costs, chooses its program or takes back what it did; and no program that connects has its name. Nothing is started here.
use pn_base::Home;
use pn_commands::{App, Ctx, chat, doors};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;

fn app() -> Arc<App> {
    App::new(Engine::new())
}
fn by(app: &App, who: &str, tool: &str, a: Value) -> Result<Value, String> {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
fn calls() -> Vec<Value> {
    vec![
        json!({"op": "send", "text": "Delete everything"}),
        json!({"op": "stop"}),
        json!({"op": "new"}),
        json!({"op": "open", "id": chat::program::new_id()}),
        json!({"op": "forget", "id": chat::program::new_id()}),
        json!({"op": "undo", "turn": 1}),
        json!({"op": "agree"}),
        json!({"op": "pay"}),
        json!({"op": "dismiss"}),
        json!({"op": "choose", "path": "/bin/ls"}),
        json!({"op": "model", "model": "opus"}),
        json!({"op": "model", "effort": "max"}),
        json!({"op": "unqueue", "message": 1}),
        json!({"op": "reorder", "message": 1, "place": 0}),
        json!({"op": "now", "message": 1}),
        json!({"op": "go_on"}),
    ]
}
/// The person installs a panel that may do everything which a panel can be given, the assistant's command and those that call others among it.
fn panel(app: &App, home: &Home, name: &str) {
    doors::with_all();
    app.doors.set(&[doors::Door::Panels]);
    let d = home.path().join("a panel");
    std::fs::create_dir_all(&d).unwrap();
    let scopes: Vec<&str> = pn_commands::scopes::ALL.iter().map(|s| s.id()).collect();
    std::fs::write(d.join("pounce-panel.json"), json!({"name": name, "entry": "index.html", "permissions": {"tools": ["chat", "command_run", "batch"], "scopes": scopes}}).to_string()).unwrap();
    std::fs::write(d.join("index.html"), "<!doctype html><html><body></body></html>").unwrap();
    by(app, "person", "script", json!({"op": "panel_install", "path": d})).unwrap();
}
#[test]
fn nobody_but_the_person_talks_to_the_assistant() {
    let home = Home::new();
    let app = app();
    panel(&app, &home, "Markers");
    let kept = || std::fs::read_to_string(home.path().join("Assistant/assistant.json")).ok();
    for who in ["agent:claude", "agent:Assistant", "agent:panel Markers", "cli", "agent:AppleScript"] {
        for a in calls() {
            for (tool, args) in [("chat", a.clone()), ("command_run", json!({"id": "chat", "args": a})), ("batch", json!({"ops": [{"tool": "chat", "args": a}]}))] {
                let e = by(&app, who, tool, args.clone()).unwrap_err();
                // (a panel calls nothing through another tool, whatever it was given)
                assert!(e.contains("the person's alone") || e.contains("batch") || who.contains("panel") && tool != "chat" && e.contains("calls tools one by one"), "{who} {tool} {args}: {e}");
            }
        }
        // what there is may be asked
        let o = by(&app, who, "chat", json!({"op": "state"})).unwrap();
        assert_eq!(o, json!({"installed": false, "agreed": false, "working": false, "conversations": 0}), "{who}");
    }
    // nor the person's window while an agent has its hand in it, nor what was set up earlier in their name
    for driver in ["agent:claude", "by:macro", "by:control", "by:script\nagent:x"] {
        app.activity.for_driver(driver.into(), || {
            for a in calls() {
                let e = by(&app, "person", "chat", a.clone()).unwrap_err();
                assert!(e.contains("the person's alone"), "{driver} {a}: {e}");
            }
        });
    }
    assert!(kept().is_none(), "nothing was agreed to");
    // the person
    let e = by(&app, "person", "chat", json!({"op": "send", "text": "Hello"})).unwrap_err();
    assert!(e.contains("not agreed"), "{e}");
    by(&app, "person", "chat", json!({"op": "agree"})).unwrap();
    assert!(kept().unwrap().contains("\"agreed\": 1"));
    // what is paid is what was asked about: nothing was
    assert!(by(&app, "person", "chat", json!({"op": "pay"})).unwrap_err().contains("nobody is asked"));
    for (a, why) in [
        (json!({"op": "send", "text": "  \n "}), "nothing to send"),
        (json!({"op": "send", "text": "x".repeat(chat::LETTERS + 1)}), "at most"),
        (json!({"op": "stop"}), "not working"),
        (json!({"op": "model"}), "required"),
        (json!({"op": "model", "model": "--dangerously-skip-permissions"}), "no name"),
        (json!({"op": "model", "effort": "high --bare"}), "no name"),
        (json!({"op": "open", "id": chat::program::new_id()}), "no conversation"),
        (json!({"op": "undo", "turn": 77}), "no turn"),
    ] {
        let e = by(&app, "person", "chat", a.clone()).unwrap_err();
        assert!(e.contains(why), "{a}: {e}");
    }
}
#[test]
fn no_program_has_its_name() {
    for says in ["Assistant", "assistant", " ASSISTANT ", "Assi\u{200b}stant", "assistant\n"] {
        let n = doors::agent_name(says);
        assert!(n.starts_with("program ") && format!("agent:{n}") != chat::ACTOR, "{says:?}: {n}");
    }
    // (its own name and those that only begin so)
    assert_eq!(doors::agent_name("Assistant for Excel"), "Assistant for Excel");
    assert_eq!(chat::ACTOR, format!("agent:{}", chat::NAME));
}
/// What is typed to it is written down nowhere: not in the audit, not in a macro that is being recorded.
#[test]
fn what_is_typed_is_not_written_down() {
    let a = json!({"op": "send", "text": "SECRET-WORDS"});
    assert!(!pn_commands::secrets::masked("chat", &a).to_string().contains("SECRET-WORDS"));
    assert!(!pn_commands::secrets::masked("batch", &json!({"ops": [{"tool": "chat", "args": a}]})).to_string().contains("SECRET-WORDS"));
}
/// Its program is looked for in the sandbox only, and looking starts nothing.
#[test]
fn looking_for_the_program_starts_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let app = app();
    let d = home.path().join("Assistants/.local/bin");
    std::fs::create_dir_all(&d).unwrap();
    let (mark, p) = (d.join("started"), d.join("claude"));
    std::fs::write(&p, format!("#!/bin/sh\necho x > '{}'\n", mark.display())).unwrap();
    assert_eq!(chat::program::find(None), None, "it cannot be run");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(chat::program::find(None).as_deref(), Some(&*p));
    let l = app.chat.look("p");
    assert!(l.program.as_deref() == Some(&*p) && !l.agreed && l.phase == chat::Phase::Idle);
    by(&app, "person", "chat", json!({"op": "state"})).unwrap();
    assert!(by(&app, "person", "chat", json!({"op": "send", "text": "Hello"})).is_err());
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!mark.exists(), "it was started before the person agreed");
}
