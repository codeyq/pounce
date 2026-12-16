//! Names of colour spaces that this version does not know (I-5, R-3): kept, named wherever they count, and never set by an edit.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::{project_bytes, project_from_str};
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn project() -> (Project, Id, Id, Id) {
    let r = FrameRate::new(25, 1);
    let mut p = Project::default();
    let dur = Time::SECOND * 10;
    let video = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 250, duration: dur, par: 1.0, ..Default::default() };
    let info = MediaInfo { duration: dur, video: vec![video], color_space: "nlog".into(), ..Default::default() };
    let m = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info, ..Default::default() });
    let s = edit::new_sequence(&mut p, "one", r, 64, 64, 1, 1).unwrap();
    p.active_sequence = s;
    let src = edit::SourceSpec { media: m, src_in: Some(Time::SECOND), src_out: Some(Time::SECOND * 5), ..Default::default() };
    let c = edit::place(&mut p, s, &src, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
    edit::add_node(&mut p, s, c, NodeType::Transform, 0, false, false).unwrap();
    (p, s, m, c)
}
/// As a file that another version, or nobody, has written.
fn damaged() -> (Project, Id, Id, Id) {
    let (p, s, m, c) = project();
    let mut v: Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    v["color"]["output"] = json!("pq-2031");
    v["color"]["peak_nits"] = json!(1000);
    v["color"]["working"] = json!("wide-2031");
    v["color"]["drt"] = json!("new");
    v["media"][m.to_string()]["color_space_override"] = json!("zlog");
    let nodes = v["sequences"][s.to_string()]["video"][0]["clips"][0]["grade"]["nodes"].as_array_mut().unwrap();
    nodes.iter_mut().find(|n| n["type"] == "transform").unwrap()["params"] = json!({"out_space": "nowhere"});
    (project_from_str(&v.to_string(), None).unwrap(), s, m, c)
}
fn app(p: Project) -> Arc<App> {
    let a = App::new(Engine::new());
    a.engine.doc.reset(p);
    a
}
fn run(a: &Arc<App>, tool: &str, v: Value) -> Result<Value> {
    pn_gpu::autorelease(|| a.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, v)).map(|o| o.json)
}
#[test]
fn the_model_knows_the_spaces_of_the_picture() {
    let ours: Vec<&str> = pn_color::SPACES.iter().map(|s| s.id).collect();
    assert_eq!(ours, colour_ids::SPACES);
    let others: Vec<&str> = pn_color::ALIASES.iter().map(|a| a.0).collect();
    assert_eq!(others, colour_ids::ALIASES);
    for id in ours.iter().chain(&others).map(|s| s.to_string()).chain(["PQ".into(), " rec709 ".into(), "S-Log3".into(), "foo".into(), "".into()]) {
        assert_eq!(colour_ids::known_space(&id), pn_color::find_space(&id).is_some(), "{id}");
    }
    // curves without a formula: inputs, and nothing else
    let closed: Vec<&str> = pn_color::UNPUBLISHED.iter().map(|u| u.id).collect();
    assert_eq!(closed, colour_ids::CLOSED);
    for id in closed {
        assert!(colour_ids::known_input(id) && !colour_ids::known_space(id) && pn_color::input_space(id).is_some() && pn_color::find_space(id).is_none(), "{id}");
    }
    // curves and gamuts apart
    assert_eq!(pn_color::GAMUTS.iter().map(|g| g.0).collect::<Vec<_>>(), colour_ids::GAMUTS);
    for id in ours.iter().flat_map(|c| colour_ids::GAMUTS.iter().map(move |g| format!("{c}+{g}"))).chain(["nlog+".into(), "+ap1".into(), "nlog+xyz".into(), "n-log+ap1".into(), "NLog+AP1".into(), "nlog+ap1+ap0".into()]) {
        assert_eq!(colour_ids::known_space(&id), pn_color::find_space(&id).is_some(), "{id}");
    }
    for g in &pn_model::decode::RawGamut::ALL[1..] {
        assert!(colour_ids::GAMUTS.contains(&g.id()), "{g:?}");
    }
    // the stand-ins are what the notes call them
    let name = |id: &str| pn_color::find_space(id).unwrap().name;
    assert!(name("rec709").starts_with(colour_ids::OUTPUT) && name("rec709").starts_with(colour_ids::INPUT));
    assert!(name("davinci-intermediate").starts_with(colour_ids::WORKING));
    assert_eq!(pn_color::space("foo"), pn_color::find_space("rec709").unwrap().space);
    for d in colour_ids::DRTS {
        assert!(matches!(*d, "pounce" | "ocio") || pn_color::Drt::parse(d) != pn_color::Drt::Pounce, "{d}");
    }
    assert_eq!(pn_color::Drt::parse("foo"), pn_color::Drt::Pounce);
}
#[test]
fn a_name_that_is_not_known_is_kept_and_said() {
    let (p, s, m, c) = damaged();
    let notes = p.foreign.notes.join("\n");
    for say in [
        "the project: its output colour space 'pq-2031' is unknown, Rec.709 Gamma 2.4 stands in for it",
        "the project: its working colour space 'wide-2031' is unknown, DaVinci Intermediate stands in for it",
        "the project: its display transform 'new' is unknown, Pounce stands in for it",
        "media 1 'm': its colour space 'zlog' is unknown, Rec.709 Gamma 2.4 stands in for it",
        "of 'one': its output colour space 'nowhere' is unknown, the space it works in stands in for it",
    ] {
        assert!(notes.contains(say), "{say}\n{notes}");
    }
    assert!(p.foreign.repaired() == 0 && p.foreign.repairs().is_empty());
    let text = project_bytes(&p, None).unwrap();
    assert!(text.contains("pq-2031") && text.contains("zlog") && text.contains("nowhere"));
    // the picture has the stand-ins
    let seq = p.seq(s).unwrap().clone();
    let plan = pn_render::Plan::build(&Arc::new(p.clone()), &seq, Time::ZERO, &pn_render::RenderOpts::new(64, 64));
    let space = |id: &str| pn_color::find_space(id).unwrap().space;
    assert_eq!((plan.out, plan.working, plan.drt), (space("rec709"), space("davinci-intermediate"), pn_color::Drt::Pounce));
    // checks name them
    let a = app(p);
    let v = run(&a, "project", json!({"op": "validate"})).unwrap().to_string();
    for id in ["pq-2031", "wide-2031", "'new'", "zlog", "nowhere"] {
        assert!(v.contains(id), "{id}: {v}");
    }
    let job = |values: Value| RenderJob { params: { let mut x = params::ParamSet::default(); values.as_object().unwrap().iter().for_each(|(k, v)| _ = x.apply_json(schemas::job(), k, v, None).unwrap()); x }, ..Default::default() };
    let found = |j: &RenderJob| pn_engine::job::quick_check(&a.project(), j, &|_| false).into_iter().filter(|f| f.kind == "colour").map(|f| f.message).collect::<Vec<_>>();
    let all = found(&job(json!({})));
    assert!(all.iter().any(|f| f == "the output colour space 'pq-2031' of the project is unknown here, Rec.709 Gamma 2.4 stands in for it") && all.len() == 5, "{all:#?}");
    let own = found(&job(json!({"color_space": "rec709"})));
    assert!(own.len() == 4 && !own.iter().any(|f| f.contains("pq-2031")), "{own:#?}");
    // edits of what has such names go on
    let clip = format!("clip:{c}");
    run(&a, "split", json!({"at": 2.0})).or_else(|_| run(&a, "edit", json!({"op": "split", "at": 2.0}))).unwrap();
    run(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"rating": 3}})).unwrap();
    run(&a, "param_set", json!({"target": clip, "values": {"opacity": 50}})).unwrap();
    assert!(a.project().seq(s).unwrap().video[0].clips.len() == 2);
    // the same name in another place is another one
    let e = run(&a, "color_manage", json!({"op": "set", "values": {"output": "wide-2031"}})).unwrap_err().to_string();
    assert!(e.contains("unknown color space 'wide-2031'. Try: "), "{e}");
    // a known name ends it
    run(&a, "color_manage", json!({"op": "set", "values": {"output": "pq", "working": "davinci-intermediate", "drt": "aces"}})).unwrap();
    assert!(colour_ids::unknown(&a.project()).iter().all(|u| u.of != "the project"));
}
#[test]
fn no_way_in_for_a_new_one() {
    let (p, s, _, c) = project();
    let a = app(p);
    let before = a.project();
    let node = before.seq(s).unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.iter().find(|n| n.kind == NodeType::Transform).unwrap().id;
    let e = run(&a, "param_set", json!({"target": format!("node:{c}/{node}"), "values": {"in_space": "foo"}})).unwrap_err().to_string();
    assert!(e.contains(&format!("node {node}: the input colour space 'foo' is unknown")), "{e}");
    for (target, key) in [("project", "lut_input"), ("project", "working"), ("media:1", "lut_output"), ("media:1", "color_space")] {
        let e = run(&a, "param_set", json!({"target": target, "values": {key: "foo"}})).unwrap_err().to_string();
        assert!(e.contains("unknown color space 'foo'"), "{target} {key}: {e}");
    }
    assert!(a.engine.doc.edit("x", "", |p| { p.color.output = "foo".into(); Ok(()) }).unwrap_err().to_string().contains("the project: the output colour space 'foo' is unknown; nothing was changed"));
    assert!(Arc::ptr_eq(&before, &a.project()));
    run(&a, "param_set", json!({"target": format!("node:{c}/{node}"), "values": {"in_space": "S-Log3", "out_space": "PQ"}})).unwrap();
}
/// The finished job says what stood in for a font and for names of colours.
#[test]
fn a_finished_job_says_what_stood_in() {
    let dir = std::env::temp_dir().join(format!("pounce-standin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut p, s, _, c) = project();
    p.seq_mut(s).unwrap().video[0] = Arc::new(Track { clips: vec![], ..(*p.seq(s).unwrap().video[0]).clone() });
    assert!(p.seq(s).unwrap().clip(c).is_none());
    let a = app(p);
    run(&a, "title", json!({"op": "add", "text": "t", "at": 0, "dur": 2})).unwrap();
    let title = a.project().seq(s).unwrap().tracks().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title).unwrap().id;
    a.engine.doc.edit("font", "", |p| { p.clip_mut(s, title)?.gen_params.set_text("font", "No Such Font 2031"); Ok(()) }).unwrap();
    let mut v: Value = serde_json::from_str(&project_bytes(&a.project(), None).unwrap()).unwrap();
    v["color"]["drt"] = json!("new");
    a.engine.doc.reset(project_from_str(&v.to_string(), None).unwrap());
    let r = run(&a, "render", json!({"op": "add", "path": dir.join("s.png"), "settings": {"kind": "still", "image_format": "png8", "width": 64, "height": 64}})).unwrap();
    let job = run(&a, "job", json!({"op": "wait", "job": r["job"], "timeout": 25})).unwrap();
    let said = job.to_string();
    for say in ["the font 'No Such Font 2031' is not installed, another one stands in for it in 1 titles", "the display transform 'new' of the project is unknown here, Pounce stands in for it"] {
        assert!(said.contains("\"done\"") && said.contains("warnings") && said.contains(say), "{say}: {said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
