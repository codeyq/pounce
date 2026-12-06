//! b-mend55: what judge 43a's faults of ai-provenance stand beside. Going back and forth in the history past the steps of others, names that burn-ins
//! draw, versions of the grade of a recording. No window, no device; renders only where a test says so.
mod common;
use common::*;
use pn_commands::Ctx;
use serde_json::{Value, json};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// A timeline that a person made, and a grey picture of the pool.
fn grey(name: &str, level: f32) -> (Kit, Value) {
    let k = empty(name);
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [128, 72]}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [128, 72]}));
    let f = k.dir.join("grey.png");
    let img = pn_media::Image { w: 64, h: 36, px: vec![[level, level, level, 1.0]; 64 * 36], color_space: "srgb".into() };
    std::fs::write(&f, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = person(&k, "media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    (k, m)
}
fn clips(k: &Kit) -> Vec<String> {
    k.p().active().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect()
}
/// What the credentials of a movie of this timeline say that the agent t did, and when (seconds).
fn by_agent(k: &Kit, timeline: &str) -> Vec<(String, Vec<(f64, f64)>)> {
    let f = k.ok("deliver", json!({"op": "credentials", "timeline": timeline}));
    let spans = |d: &Value| d["seconds"].as_array().unwrap().iter().map(|s| (s[0].as_f64().unwrap(), s[1].as_f64().unwrap())).collect();
    f["film"].as_array().unwrap().iter().filter(|d| d["by"] == "t").map(|d| (d["what"].as_str().unwrap().to_string(), spans(d))).collect()
}
/// Undo of the history is an agent's step where it goes past the person's (judge 43a fault 5); of its own steps it takes back what it did, and the
/// film is the person's as it was.
#[test]
fn an_agent_that_takes_back_its_own_step_leaves_the_persons_film() {
    let (k, m) = grey("b55-own-undo", 0.4);
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": 1}, "mode": "append"}));
    assert!(!by_agent(&k, "Film").is_empty(), "the agent placed a clip");
    k.ok("history", json!({"op": "undo"}));
    assert!(by_agent(&k, "Film").is_empty(), "the agent took its own clip away again: the film is the person's");
    k.ok("history", json!({"op": "redo"}));
    assert!(!by_agent(&k, "Film").is_empty(), "the agent's clip is there again");
}
/// What the person undid and an agent brings back (redo, or a jump forth past the person's step) is the agent's step: the film shows it again.
#[test]
fn what_the_person_undid_and_an_agent_brings_back_is_in_the_film() {
    let (k, m) = grey("b55-redo", 0.4);
    person(&k, "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": 1}, "mode": "append"}));
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "overwrite", "at": 0}));
    person(&k, "history", json!({"op": "undo"}));
    assert!(by_agent(&k, "Film").is_empty(), "a person made it");
    let before = k.pictures(&[12])[0].clone();
    if let Err(e) = k.run("history", json!({"op": "redo"})) {
        let e = format!("{e:#}");
        let n: u64 = e.split("index=").nth(1).and_then(|x| x.split(|c: char| !c.is_ascii_digit()).next()).and_then(|x| x.parse().ok()).unwrap_or_else(|| panic!("{e}"));
        k.ok("history", json!({"op": "jump", "index": n}));
    }
    assert_ne!(k.pictures(&[12])[0], before, "the person's shot is back");
    assert!(by_agent(&k, "Film").iter().any(|d| d.0 == "cut"), "the agent brought the person's undone shot back into the film: {:?}", by_agent(&k, "Film"));
}
/// A name that an agent gives (of a clip, a take, the timeline) is text of the film where burn-ins draw names (`{clip}`, `{scene}` …), and nothing where
/// none does: renaming is no change of a picture otherwise.
#[test]
fn names_that_an_agent_gives_are_in_the_film_where_burn_ins_draw_them() {
    let (k, m) = grey("b55-names", 0.4);
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    let c = clips(&k);
    k.ok("edit", json!({"op": "rename", "clips": [c[0]], "name": "Made by an agent"}));
    assert!(by_agent(&k, "Film").is_empty(), "no burn-in draws the name: {:?}", by_agent(&k, "Film"));
    person(&k, "title", json!({"op": "burnin", "values": {"top_left": "{clip}"}}));
    assert!(by_agent(&k, "Film").iter().any(|d| d.0 == "text"), "the burn-in of the project draws the name that the agent gave: {:?}", by_agent(&k, "Film"));
    // the time code of the timeline: what time code generators and burn-ins draw
    let (k, _) = grey("b55-names-tc", 0.4);
    person(&k, "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": 1}, "mode": "append"}));
    k.ok("project_settings", json!({"op": "set", "values": {"start_timecode": "01:00:00:00"}}));
    assert!(by_agent(&k, "Film").iter().any(|d| d.0 == "text"), "{:?}", by_agent(&k, "Film"));
}
/// A version of the grade of a recording that an agent made is the colour of the clips that have it, those made later with it included, under whatever
/// name the person gives it later; a clip of the recording without it is the person's alone.
#[test]
fn a_version_that_an_agent_shares_is_the_colour_of_the_clips_that_have_it() {
    let (k, m) = grey("b55-versions", 0.4);
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    let c = clips(&k);
    // the agent grades the first and shares that grade; the second is the person's
    let n = k.ok("grade_node", json!({"op": "add", "clip": c[0]}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{}/{n}", &c[0][5..]), "values": {"exposure": 2}}));
    k.ok("grade_version", json!({"op": "share", "clips": [c[0]], "name": "Look"}));
    let at = by_agent(&k, "Film");
    assert!(at.iter().all(|d| d.1.iter().all(|s| s.1 <= 1.0 + 1e-6)), "the person's second clip has no version of the agent: {at:?}");
    // the person calls it otherwise and makes it the one that new clips get
    person(&k, "grade_version", json!({"op": "rename", "clips": [c[0]], "shared": "Look", "name": "Day"}));
    person(&k, "grade_version", json!({"op": "default", "clips": [c[0]], "shared": "Day"}));
    person(&k, "timeline", json!({"op": "create", "name": "Later", "rate": "24", "size": [128, 72]}));
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    assert!(by_agent(&k, "Later").iter().any(|d| d.0 == "colour"), "the clip made later has the agent's grade: {:?}", by_agent(&k, "Later"));
    // the clip keeps that look as its own when it leaves the version: it is still the agent's
    let later = clips(&k)[0].clone();
    person(&k, "grade_version", json!({"op": "unshare", "clips": [later]}));
    assert!(by_agent(&k, "Later").iter().any(|d| d.0 == "colour"), "the clip shows the agent's grade as its own: {:?}", by_agent(&k, "Later"));
}
/// A clip that a step of the person gave a version that an agent made keeps that agent's colour when an earlier step of the agent on the same clip is
/// taken back from under it (`by_ai::again`): the version is still the agent's, as long as the clip has it.
#[test]
fn a_version_of_an_agent_stays_its_colour_when_an_earlier_step_is_taken_back() {
    let (k, m) = grey("b55-versions-back", 0.4);
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    let c = clips(&k);
    let n = k.ok("grade_node", json!({"op": "add", "clip": c[0]}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{}/{n}", &c[0][5..]), "values": {"exposure": 2}}));
    k.ok("grade_version", json!({"op": "share", "clips": [c[0]], "name": "Look"}));
    // the agent puts the person's second clip in a group (its colour), then the person gives that clip the agent's version
    k.ok("grade_group", json!({"op": "add", "clips": [c[1]], "name": "Day"}));
    let step = k.app.engine.doc.position().0;
    person(&k, "grade_version", json!({"op": "select", "clips": [c[1]], "shared": "Look"}));
    let second = |k: &Kit| k.p().active().unwrap().video[0].clips[1].clone();
    assert!(second(&k).shared == "Look" && second(&k).by_ai.get("t").is_some_and(|w| w.contains("colour")), "{:?}", second(&k).by_ai);
    // the person takes the group back: the clip has the agent's version still, and that is the agent's colour
    let o = person(&k, "history", json!({"op": "revert", "index": step}));
    assert!(second(&k).group == 0 && second(&k).shared == "Look", "{o}");
    assert!(second(&k).by_ai.get("t").is_some_and(|w| w.contains("colour")), "the version is the agent's: {:?}", second(&k).by_ai);
}
