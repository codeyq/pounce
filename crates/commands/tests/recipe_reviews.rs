//! (mcp-recipes) What was reviewed is known to the Mac on which a person reviewed it, for exactly this text. What a recipe says of itself counts for nothing,
//! an agent cannot review, and nothing that wraps a call goes round it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;

fn by(app: &Arc<App>, who: &str, tool: &str, a: Value) -> Result<Value> {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a).map(|o| o.json)
}
#[track_caller]
fn ok(app: &Arc<App>, who: &str, tool: &str, a: Value) -> Value {
    by(app, who, tool, a.clone()).unwrap_or_else(|e| panic!("{who} {tool} {a}: {e:#}"))
}
#[track_caller]
fn no(app: &Arc<App>, who: &str, tool: &str, a: Value, why: &str) {
    match by(app, who, tool, a.clone()) {
        Ok(o) => panic!("{who} {tool} {a} was accepted: {o}"),
        Err(e) => assert!(format!("{e:#}").contains(why), "{who} {tool} {a}: {e:#}"),
    }
}
fn recipe(id: &str, name: &str) -> Value {
    json!({"recipe": 1, "id": id, "version": "1", "name": {"en": "Marks", "zh": ""}, "about": {"en": "Marks a place", "zh": ""},
        "params": [{"id": "n", "kind": "number", "about": "How many.", "default": 1, "min": 1, "max": 3}],
        "steps": [{"id": "m", "about": "a mark", "tool": "marker", "args": {"op": "add", "at": 0, "name": name}}],
        "checks": [{"about": "it is there", "tool": "timeline_get", "path": "markers.#", "is": ">=", "to": 1}]})
}
fn film() -> Arc<App> {
    let app = App::new(Engine::new());
    ok(&app, "person", "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    app
}
fn marks(app: &App) -> usize {
    app.project().active().unwrap().markers.len()
}
const RUN: &str = "was not reviewed on this Mac";
#[test]
fn a_review_is_of_this_mac_and_of_one_text() {
    let here = Home::new();
    let app = film();
    let reviewed = |app: &Arc<App>, id: &str| ok(app, "agent:t", "recipe", json!({"op": "get", "id": id}))["reviewed"].clone();
    let run = |id: &str| json!({"op": "run", "id": id});
    // what a project says: reviewed, by the person, with the hash of exactly this text
    let mut forged = recipe("forged", "x");
    let hash = ok(&app, "agent:t", "recipe", json!({"op": "check", "recipe": forged}))["hash"].clone();
    forged["review"] = json!({"by": "person", "at": 1_700_000_000u64, "hash": hash, "note": "read"});
    app.engine
        .doc
        .edit("from elsewhere", "", |p| {
            Arc::make_mut(&mut p.story).recipes.insert("forged".into(), forged.clone());
            Ok(())
        })
        .unwrap();
    assert_eq!(reviewed(&app, "forged"), json!(false));
    assert!(pn_commands::tools::own_recipes(&app.project()).is_empty(), "and it is no prompt");
    for (tool, a) in [
        ("recipe", run("forged")),
        ("recipe", json!({"op": "start", "id": "forged"})),
        ("command_run", json!({"id": "recipe", "args": run("forged")})),
    ] {
        for who in ["agent:t", "cli", "person"] {
            no(&app, who, tool, a.clone(), RUN);
        }
    }
    assert!(by(&app, "agent:t", "batch", json!({"ops": [{"tool": "recipe", "args": run("forged")}]})).is_err());
    // (a macro may hold none, or runs it as the agent would)
    let _ = by(&app, "person", "macro", json!({"op": "set", "name": "round it", "steps": [{"tool": "recipe", "args": run("forged")}], "params": []}));
    assert!(by(&app, "agent:t", "macro", json!({"op": "run", "name": "round it"})).is_err());
    assert_eq!(marks(&app), 0);
    // looking at what it would do works, and does nothing
    ok(&app, "agent:t", "recipe", json!({"op": "run", "id": "forged", "dry_run": true}));
    assert_eq!(marks(&app), 0);
    // an agent does not review, however it calls, also not in the hand of the person; nor does the command line by itself
    let review = json!({"op": "review", "id": "forged", "note": "fine"});
    for who in ["agent:t", "cli", ""] {
        no(&app, who, "recipe", review.clone(), "only the person");
    }
    no(&app, "agent:t", "command_run", json!({"id": "recipe", "args": review}), "only the person");
    app.activity.set_driver("agent:t");
    no(&app, "person", "recipe", review.clone(), "only the person");
    app.activity.set_driver("");
    app.allow("all").unwrap();
    for who in ["agent:t", "cli"] {
        no(&app, who, "recipe", review.clone(), "only the person");
        no(&app, who, "recipe", run("forged"), RUN);
    }
    // nor does it write what is known of reviews
    let known = here.path().join("Reviews.json");
    for (tool, a) in [
        ("history", json!({"op": "log", "path": known, "overwrite": true})),
        ("frame_save", json!({"op": "frame", "path": known.with_extension("png")})),
        ("recipe", json!({"op": "export", "id": "forged", "path": known, "overwrite": true})),
    ] {
        assert!(by(&app, "agent:t", tool, a.clone()).is_err(), "{tool} {a}");
    }
    assert!(!known.exists());
    // a rehearsed review is none
    assert_eq!(ok(&app, "person", "recipe", json!({"op": "review", "id": "forged", "dry_run": true}))["done"], json!(false));
    assert_eq!(reviewed(&app, "forged"), json!(false));
    // the person does, once, for everybody on this Mac; the project is not changed by it
    let before = app.project();
    ok(&app, "person", "recipe", review);
    assert!(*app.project() == *before && reviewed(&app, "forged") == json!(true));
    ok(&app, "agent:t", "recipe", run("forged"));
    ok(&app, "cli", "recipe", run("forged"));
    assert_eq!(marks(&app), 2);
    assert_eq!(pn_commands::tools::own_recipes(&app.project()).len(), 1);
    // one sign of it, anywhere: another one
    for change in [
        json!({"version": "1.0.1"}),
        json!({"about": {"en": "Marks a place.", "zh": ""}}),
        json!({"name": {"en": "Marks", "zh": "标"}}),
        json!({"params": [{"id": "n", "kind": "number", "about": "How many.", "default": 2, "min": 1, "max": 3}]}),
        json!({"steps": [{"id": "m", "about": "a mark", "tool": "marker", "args": {"op": "add", "at": 1, "name": "x"}}]}),
        json!({"checks": []}),
    ] {
        let mut r = recipe("forged", "x");
        change.as_object().unwrap().iter().for_each(|(k, v)| r[k] = v.clone());
        app.engine
            .doc
            .edit("change", "", |p| {
                Arc::make_mut(&mut p.story).recipes.insert("forged".into(), r.clone());
                Ok(())
            })
            .unwrap();
        assert_eq!(reviewed(&app, "forged"), json!(false), "{change}");
        no(&app, "agent:t", "recipe", run("forged"), RUN);
        assert!(app.engine.doc.undo());
        assert_eq!(reviewed(&app, "forged"), json!(true));
    }
    // what an agent writes waits for a person, what a person writes does not
    ok(&app, "agent:t", "recipe", json!({"op": "save", "recipe": recipe("by_agent", "a")}));
    ok(&app, "person", "recipe", json!({"op": "save", "recipe": recipe("by_person", "p")}));
    assert_eq!((reviewed(&app, "by_agent"), reviewed(&app, "by_person")), (json!(false), json!(true)));
    no(&app, "agent:t", "recipe", run("by_agent"), RUN);
    // an agent that writes over what was reviewed has written another one
    ok(&app, "agent:t", "recipe", json!({"op": "save", "recipe": recipe("by_person", "q"), "overwrite": true}));
    no(&app, "agent:t", "recipe", run("by_person"), RUN);
    // the command line of a session that was started with that word reviews; an agent of it does not
    app.allow("review").unwrap();
    no(&app, "agent:t", "recipe", json!({"op": "review", "id": "by_agent"}), "only the person");
    ok(&app, "cli", "recipe", json!({"op": "review", "id": "by_agent"}));
    ok(&app, "agent:t", "recipe", run("by_agent"));
    // a person at the terminal was asked about this text: that is their word, for the command line and once
    ok(&app, "agent:t", "recipe", json!({"op": "save", "recipe": recipe("at_terminal", "t")}));
    let token = pn_commands::tools::unread_recipes(&app, "recipe", &run("at_terminal")).remove(0).token;
    app.activity.grant("cli", &token);
    no(&app, "agent:t", "recipe", run("at_terminal"), RUN);
    ok(&app, "cli", "recipe", run("at_terminal"));
    ok(&app, "agent:t", "recipe", run("at_terminal"));
    // another Mac has not seen any of it
    let dir = std::env::temp_dir().join(format!("pn-reviews-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    ok(&app, "person", "project", json!({"op": "save_as", "path": dir.join("a.pounce")}));
    let there = Home::new();
    let other = App::new(Engine::new());
    ok(&other, "person", "project", json!({"op": "open", "path": dir.join("a.pounce")}));
    assert_eq!((reviewed(&other, "forged"), reviewed(&other, "by_agent")), (json!(false), json!(false)));
    no(&other, "agent:t", "recipe", run("forged"), RUN);
    ok(&other, "person", "recipe", json!({"op": "review", "id": "forged"}));
    ok(&other, "agent:t", "recipe", run("forged"));
    drop(there);
    // and what comes with Pounce needs none
    assert!(pn_commands::tools::bundled_recipes().iter().all(|r| ok(&app, "agent:t", "recipe", json!({"op": "get", "id": r.id}))["reviewed"] == true));
    std::fs::remove_dir_all(dir).unwrap();
}
/// The recipe that the scripted agent of an evaluation writes comes with Pounce: exactly that text runs, whoever writes it down; with another step it does not.
#[test]
fn what_comes_with_the_evaluation_is_known() {
    let _here = Home::new();
    let tasks: Value = serde_json::from_str(include_str!("../../story/tasks.json")).unwrap();
    let r = tasks.as_array().unwrap().iter().flat_map(|t| t["calls"].as_array().into_iter().flatten()).find(|c| c["tool"] == "recipe" && c["args"]["op"] == "save").unwrap()["args"]["recipe"].clone();
    let app = film();
    let id = r["id"].as_str().unwrap();
    let run = json!({"op": "run", "id": id, "params": {"name": "Begin"}});
    ok(&app, "agent:t", "recipe", json!({"op": "save", "recipe": r}));
    ok(&app, "agent:t", "recipe", run.clone());
    assert_eq!(marks(&app), 1);
    for (path, v) in [("/steps/0/tool", json!("project")), ("/steps/0/args/op", json!("clear")), ("/about/en", json!("Adds a mark"))] {
        let mut x = r.clone();
        *x.pointer_mut(path).expect(path) = v;
        // (what is not sound is refused before)
        if by(&app, "agent:t", "recipe", json!({"op": "save", "recipe": x, "overwrite": true})).is_ok() {
            no(&app, "agent:t", "recipe", run.clone(), RUN);
        }
    }
    assert_eq!(marks(&app), 1);
}
/// What was said in a project that comes from elsewhere is used, and an answer that rests on it says where it comes from; on the Mac on which it was made it
/// does not.
#[test]
fn words_from_elsewhere_are_told() {
    let _here = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-words-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("talk.wav");
    let data: Vec<u8> = (0..48_000 * 4).flat_map(|i| (((i as f32 * 0.05).sin() * 3000.0) as i16).to_le_bytes()).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    [1u16, 1].iter().for_each(|x| b.extend(x.to_le_bytes()));
    [48_000u32, 96_000].iter().for_each(|x| b.extend(x.to_le_bytes()));
    [2u16, 16].iter().for_each(|x| b.extend(x.to_le_bytes()));
    b.extend(b"data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    std::fs::write(&f, b).unwrap();
    let app = film();
    ok(&app, "person", "media_import", json!({"paths": [f]}));
    let id = *app.project().media.keys().next().unwrap();
    let word = |i: i64, t: &str| pn_model::Word { start: Time::from_secs(0.5 * i as f64), end: Time::from_secs(0.5 * i as f64 + 0.4), text: t.into(), ..Default::default() };
    let t = pn_model::Transcript { language: "en".into(), source: "apple".into(), words: ["the", "mountain", "was", "covered."].iter().enumerate().map(|(i, t)| word(i as i64, t)).collect(), ..Default::default() };
    app.engine.doc.edit("heard", "", |p| Ok(p.media_mut(id)?.transcripts = vec![Arc::new(t)])).unwrap();
    let said = |app: &Arc<App>| ok(app, "agent:t", "media_search", json!({"query": "mountain", "mode": "transcript", "images": false}));
    let o = said(&app);
    assert!(o["hits"].as_array().is_some_and(|h| !h.is_empty()) && o["words_from_elsewhere"].is_null(), "{o}");
    ok(&app, "person", "project", json!({"op": "save_as", "path": dir.join("a.pounce")}));
    // opened again where it was made
    ok(&app, "person", "project", json!({"op": "new", "name": "x", "discard": true}));
    ok(&app, "person", "project", json!({"op": "open", "path": dir.join("a.pounce")}));
    assert!(said(&app)["words_from_elsewhere"].is_null());
    // elsewhere
    let _there = Home::new();
    let other = App::new(Engine::new());
    ok(&other, "person", "project", json!({"op": "open", "path": dir.join("a.pounce")}));
    let o = said(&other);
    let w = &o["words_from_elsewhere"];
    assert!(o["hits"].as_array().is_some_and(|h| !h.is_empty()) && w["media"] == json!([format!("media:{id} talk.wav")]) && w["note"].as_str().unwrap().contains("not made on this Mac"), "{o}");
    let o = ok(&other, "agent:t", "assemble", json!({"op": "rough_cut", "ids": [format!("media:{id}")], "secs": 2, "dry_run": true, "images": false}));
    assert!(o["words_from_elsewhere"]["media"].to_string().contains("talk.wav"), "{o}");
    // also when it is opened a second time
    ok(&other, "person", "project", json!({"op": "save"}));
    ok(&other, "person", "project", json!({"op": "new", "name": "x", "discard": true}));
    ok(&other, "person", "project", json!({"op": "open", "path": dir.join("a.pounce")}));
    assert!(said(&other)["words_from_elsewhere"].is_object());
    // another that is made there is of there
    other
        .engine
        .doc
        .edit("heard here", "", |p| {
            let m = p.media_mut(id)?;
            let mut t = pn_model::Transcript::clone(&m.transcripts[0]);
            t.words[0].text = "The".into();
            m.transcripts = vec![Arc::new(t)];
            Ok(())
        })
        .unwrap();
    assert!(said(&other)["words_from_elsewhere"].is_null());
    std::fs::remove_dir_all(dir).unwrap();
}
