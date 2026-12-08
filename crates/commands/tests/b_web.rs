//! HTML graphics as titles (title-html) and panels of others (script-panels), by command: an OGraf template is placed with its fields and actions,
//! its fields are parameters of the clip (keyframes, undo as one step), its picture comes into the render with alpha at the timeline's size, the
//! identity of a frame knows the template's files, the fields, the actions and the time; a panel is installed by the person alone, and its page calls
//! commands as an agent of its own, held to its manifest and to the person's scopes.
//!
//! The helper `pounce-web` is that of pn-media (`cargo build -p pn-media --bin pounce-web`), signed here as tools/bundle.sh signs it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::{Plan, RenderOpts};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
fn fixture(name: &str) -> PathBuf {
    Path::new(ROOT).join("crates/media/tests/web").join(name)
}
fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("pn-commands-b-web-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}
/// The helper, signed with the entitlements of tools/bundle.sh.
fn helper() {
    static P: OnceLock<PathBuf> = OnceLock::new();
    let p = P.get_or_init(|| {
        let exe = std::env::current_exe().unwrap();
        let built = exe.ancestors().map(|d| d.join("pounce-web")).find(|f| f.is_file()).expect("cargo build -p pn-media --bin pounce-web");
        let p = scratch().join("pounce-web");
        std::fs::copy(built, &p).unwrap();
        let o = std::process::Command::new("/usr/bin/codesign").args(["--force", "--sign", "-", "--options", "runtime", "--entitlements"]).arg(Path::new(ROOT).join("tools/PounceWeb.entitlements")).arg(&p).output().unwrap();
        assert!(o.status.success(), "codesign: {}", String::from_utf8_lossy(&o.stderr));
        p
    });
    pn_media::web::set_helper(p.clone());
}
struct K {
    app: Arc<App>,
    _home: Home,
}
fn kit() -> K {
    helper();
    let home = Home::new();
    let app = App::new(Engine::new());
    let k = K { app, _home: home };
    k.call("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [320, 180]}));
    k
}
impl K {
    #[track_caller]
    fn call(&self, tool: &str, v: Value) -> Value {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    #[track_caller]
    fn no(&self, tool: &str, v: Value) -> String {
        let before = self.app.project();
        let e = match pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, v.clone())) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{tool} {v} went through: {}", o.json),
        };
        assert!(*self.app.project() == *before, "{tool} {v}: a refusal changed the project");
        e
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    /// Code values of a frame, at a size (the timeline's when None).
    fn picture(&self, frame: i64, size: Option<(u32, u32)>) -> (u32, u32, Vec<[f32; 4]>) {
        let s = self.seq();
        let (w, h) = size.unwrap_or((s.width, s.height));
        let px = pn_gpu::autorelease(|| self.app.engine.render_frame(&s, s.rate.from_frame(frame), &pn_render::RenderOpts { raw: true, ..RenderOpts::new(w, h) }).unwrap().px);
        (w, h, px)
    }
    fn identity(&self, frame: i64) -> Option<pn_render::identity::Key> {
        let p = self.app.project();
        let s = p.active().unwrap().clone();
        Plan::build(&p, &s, s.rate.from_frame(frame), &RenderOpts::new(64, 36)).identity().ok().map(|i| i.key)
    }
    fn undo(&self) {
        self.app.engine.doc.undo();
    }
    fn clip(&self, id: &str) -> Clip {
        let i = pn_commands::id_of(&json!(id)).unwrap();
        (**self.seq().clip(i).unwrap()).clone()
    }
}
fn place(k: &K, fields: Value) -> String {
    let o = k.call("title", json!({"op": "add", "template": fixture("lower-third"), "fields": fields, "at": "0s", "dur": "4s"}));
    o["clip"].as_str().unwrap().to_string()
}
/// What the helper draws for the same data at the same time: RGBA of 8 bits, premultiplied.
fn drawn(data: Value, schedule: Value, t: f64, size: [u32; 2], zoom: f64) -> Vec<u8> {
    let t0 = pn_media::web::Template::read(&fixture("lower-third")).unwrap();
    pn_media::web::frame(&t0, &pn_media::web::Ask { data, schedule, t, size, zoom, rate: 25.0 }).unwrap()
}
fn data(name: &str, accent: &str, width: f64) -> Value {
    json!({"name": name, "role": "Mathematician", "accent": accent, "width": width, "shown": true})
}
fn usual() -> Value {
    json!([{"timestamp": 0.0, "action": {"type": "playAction", "params": {"delta": 1, "skipAnimation": false}}}, {"timestamp": 3600.0, "action": {"type": "stopAction", "params": {"skipAnimation": false}}}])
}
/// The largest difference of a rendered picture and that of the helper over `under` (what lies below it: the helper's is premultiplied), in 255ths.
fn differs_over(px: &[[f32; 4]], helper: &[u8], under: &[[f32; 4]]) -> f32 {
    let one = |(a, (b, u)): (&[f32; 4], (&[u8], &[f32; 4]))| (0..3).map(|i| (a[i] - (b[i] as f32 + (255.0 - b[3] as f32) * u[i]) / 255.0).abs()).fold(0.0, f32::max);
    px.iter().zip(helper.chunks(4).zip(under)).map(one).fold(0.0, f32::max) * 255.0
}
/// The same over the black of an empty timeline.
fn differs(px: &[[f32; 4]], helper: &[u8]) -> f32 {
    differs_over(px, helper, &vec![[0.0; 4]; px.len()])
}
#[test]
fn a_graphic_is_placed_with_its_fields_and_comes_into_the_render_with_alpha() {
    let k = kit();
    let before = pn_model::serialize::project_bytes(&k.app.project(), None).unwrap();
    let id = place(&k, json!({"name": "Grace Hopper", "accent": "#2060ff"}));
    let c = k.clip(&id);
    assert!(c.generator.starts_with("ograf:") && c.kind == ClipKind::Generator && c.name == "Lower third (fixture)", "{c:?}");
    // as it is said
    let g = k.call("title", json!({"op": "get", "clips": [id]}));
    let said = &g["titles"][0]["graphic"];
    assert_eq!((said["fields"]["name"].as_str(), said["fields"]["accent"].as_str(), said["fields"]["width"].as_f64()), (Some("Grace Hopper"), Some("#2060ff"), Some(40.0)), "{g}");
    assert_eq!(said["actions"].as_array().map(Vec::len), Some(2), "{g}");
    // the picture: what the helper draws, at the timeline's size, with alpha (frame 25: one second)
    let (_, _, px) = k.picture(25, None);
    let d = differs(&px, &drawn(data("Grace Hopper", "#2060ff", 40.0), usual(), 1000.0, [320, 180], 1.0));
    assert!(d <= 1.0, "the render differs from the helper's picture by {d}/255");
    // at half the size the page is laid out as at the timeline's (the bar's right edge, on the row of its top)
    let (_, _, half) = k.picture(25, Some((160, 90)));
    let d = differs(&half, &drawn(data("Grace Hopper", "#2060ff", 40.0), usual(), 1000.0, [160, 90], 0.5));
    assert!(d <= 1.0, "half: {d}/255");
    let edge = |px: &[[f32; 4]], w: usize, y: usize| (0..w).rev().find(|x| px[y * w + x][2] > 0.5).unwrap();
    let (full_edge, half_edge) = (edge(&px, 320, 128), edge(&half, 160, 64));
    assert!((full_edge as f64 / 2.0 - half_edge as f64).abs() <= 1.0, "{full_edge} {half_edge}");
    // one step takes it back, and again
    let placed = k.app.project();
    k.undo();
    assert!(pn_model::serialize::project_bytes(&k.app.project(), None).unwrap() == before, "undo");
    k.app.engine.doc.redo();
    assert!(*k.app.project() == *placed, "redo");
    // with alpha: over a clip below it, where it is not and where it is half there (a quarter of a second: half in, half opaque)
    k.call("track", json!({"op": "add", "kind": "video"}));
    k.call("title", json!({"op": "add", "template": fixture("lower-third"), "fields": {"name": "Grace Hopper", "accent": "#2060ff"}, "at": "0s", "dur": "4s", "track": "V2"}));
    k.call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}, "at": "0s", "track": "V1", "mode": "overwrite"}));
    let under = k.picture(0, None).2;
    assert!(under[0][0] > 0.05 || under[0][1] > 0.05 || under[0][2] > 0.05, "a solid that is seen: {:?}", under[0]);
    for (frame, ms) in [(25, 1000.0), (6, 240.0)] {
        let px = k.picture(frame, None).2;
        let d = differs_over(&px, &drawn(data("Grace Hopper", "#2060ff", 40.0), usual(), ms, [320, 180], 1.0), &under);
        assert!(d <= 1.5, "{ms} ms over the clip below: {d}/255");
    }
}
#[test]
fn fields_are_parameters_with_keyframes_and_undo() {
    let k = kit();
    let id = place(&k, json!({}));
    let n = pn_commands::id_of(&json!(id)).unwrap();
    let base = k.picture(50, None).2;
    // a field by the parameters of the clip, one step
    let was = k.app.project();
    k.call("param_set", json!({"target": format!("generator:{n}"), "values": {"name": "Hedy Lamarr"}}));
    assert_eq!(k.clip(&id).gen_params.text("name"), "Hedy Lamarr");
    let named = k.picture(50, None).2;
    assert!(named != base);
    let d = differs(&named, &drawn(data("Hedy Lamarr", "#e0a020", 40.0), usual(), 2000.0, [320, 180], 1.0));
    assert!(d <= 1.0, "{d}");
    k.undo();
    assert!(*k.app.project() == *was, "one step");
    // keyframes: the width from 40 at 0 s to 80 at 2 s, as the keyframes say at each moment
    k.call("keyframe", json!({"op": "add", "target": format!("generator:{n}"), "param": "width", "at": "0s", "value": 40}));
    k.call("keyframe", json!({"op": "add", "target": format!("generator:{n}"), "param": "width", "at": "2s", "value": 80}));
    for (frame, width) in [(25, 60.0), (50, 80.0)] {
        let px = k.picture(frame, None).2;
        let s = pn_model::links::own_schema(&k.app.project(), &k.clip(&id)).unwrap();
        let v = k.clip(&id).gen_params.value(s, "width", Time::from_secs(frame as f64 / 25.0))[0] as f64;
        assert!((v - width).abs() < 0.5, "{frame}: {v}");
        let d = differs(&px, &drawn(data("Ada Lovelace", "#e0a020", v), usual(), frame as f64 * 40.0, [320, 180], 1.0));
        assert!(d <= 1.0, "{frame}: {d}");
    }
    // by the title tool, too; what it does not have is refused with what it has
    k.call("title", json!({"op": "set", "clips": [id], "fields": {"role": "Actress", "shown": false}}));
    assert_eq!(k.clip(&id).gen_params.text("role"), "Actress");
    let e = k.no("title", json!({"op": "set", "clips": [id], "fields": {"colour": "#ffffff"}}));
    assert!(e.contains("no field 'colour'") && e.contains("name, role, accent, width, shown"), "{e}");
    let e = k.no("title", json!({"op": "set", "clips": [id], "fields": {"accent": "orange"}}));
    assert!(e.contains("#rrggbb"), "{e}");
}
#[test]
fn actions_are_when_it_comes_goes_and_does_what_it_offers() {
    let k = kit();
    let id = place(&k, json!({}));
    let plain = k.picture(29, None).2;
    k.call("title", json!({"op": "set", "clips": [id], "actions": [{"at": 0, "type": "play"}, {"at": 1.0, "type": "custom", "id": "highlight"}, {"at": 2.0, "type": "stop"}]}));
    let sched = json!([
        {"timestamp": 0.0, "action": {"type": "playAction", "params": {"delta": 1, "skipAnimation": false}}},
        {"timestamp": 1000.0, "action": {"type": "customAction", "params": {"id": "highlight", "payload": null, "skipAnimation": false}}},
        {"timestamp": 2000.0, "action": {"type": "stopAction", "params": {"skipAnimation": false}}}
    ]);
    // 1.16 s: the highlight; 2.6 s: it has gone out
    let lit = k.picture(29, None).2;
    assert!(lit != plain, "the highlight is seen");
    assert!(differs(&lit, &drawn(data("Ada Lovelace", "#e0a020", 40.0), sched.clone(), 1160.0, [320, 180], 1.0)) <= 1.0);
    let gone = k.picture(65, None).2;
    assert!(gone.iter().all(|p| p[0] == 0.0 && p[1] == 0.0 && p[2] == 0.0), "gone after it went out");
    for (bad, says) in [
        (json!([{"at": 1, "type": "custom", "id": "spin"}]), "has no action 'spin'; it has highlight"),
        (json!([{"at": 9, "type": "play"}]), "outside of the clip"),
        (json!([{"at": 1, "type": "jump"}]), "play, stop, update or custom"),
        (json!([{"at": 1, "type": "play", "step": 3}]), "step 3"),
        (json!([{"at": 1, "type": "play", "when": 2}]), "unknown field `when`"),
        (json!([{"at": "1s", "type": "play"}]), "invalid type"),
    ] {
        let e = k.no("title", json!({"op": "set", "clips": [id], "actions": bad}));
        assert!(e.contains(says), "{e}");
    }
}
#[test]
fn the_identity_of_a_frame_knows_the_files_the_fields_the_actions_and_the_time() {
    let k = kit();
    let id = place(&k, json!({}));
    let n = pn_commands::id_of(&json!(id)).unwrap();
    let first = k.identity(25).expect("a picture that can be kept");
    assert!(k.identity(25) == Some(first), "the same every time");
    assert!(k.identity(26) != Some(first), "the time");
    k.call("param_set", json!({"target": format!("generator:{n}"), "values": {"name": "Hedy Lamarr"}}));
    assert!(k.identity(25) != Some(first), "a field");
    k.undo();
    k.call("title", json!({"op": "set", "clips": [id], "actions": [{"at": 0.5, "type": "play"}]}));
    assert!(k.identity(25) != Some(first), "the actions");
    k.undo();
    assert!(k.identity(25) == Some(first));
    // another file of the template is another template: another key, another identity
    let other = scratch().join("lower-third-changed");
    std::fs::create_dir_all(&other).unwrap();
    for f in ["lower-third.ograf.json", "graphic.mjs"] {
        std::fs::copy(fixture("lower-third").join(f), other.join(f)).unwrap();
    }
    std::fs::write(other.join("note.txt"), "one more file").unwrap();
    let o = k.call("title", json!({"op": "add", "template": other, "at": "0s", "dur": "4s", "track": "V1"}));
    let changed = k.clip(o["clip"].as_str().unwrap());
    assert!(changed.generator.starts_with("ograf:") && changed.generator != k.clip(&id).generator);
    assert!(k.identity(25) != Some(first), "the files");
}
#[test]
fn what_cannot_be_drawn_is_refused_or_said() {
    let k = kit();
    let d = scratch().join("not-stepped");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(fixture("lower-third/graphic.mjs"), d.join("graphic.mjs")).unwrap();
    let mut m: Value = serde_json::from_str(&std::fs::read_to_string(fixture("lower-third/lower-third.ograf.json")).unwrap()).unwrap();
    m["supportsNonRealTime"] = json!(false);
    std::fs::write(d.join("a.ograf.json"), m.to_string()).unwrap();
    let e = k.no("title", json!({"op": "add", "template": d}));
    assert!(e.contains("cannot be stepped frame by frame"), "{e}");
    let e = k.no("title", json!({"op": "add", "template": scratch().join("nothing-there")}));
    assert!(e.contains("is not there"), "{e}");
    let e = k.no("title", json!({"op": "add", "template": fixture("lower-third"), "fields": {"name": 7}}));
    assert!(e.contains("name: a text"), "{e}");
}

// ------------------------------------------------------------------ panels
fn panel_folder(name: &str, tools: &[&str], scopes: &[&str]) -> PathBuf {
    let d = scratch().join(format!("panel-{name}"));
    let _ = std::fs::create_dir_all(&d);
    std::fs::write(d.join("pounce-panel.json"), json!({"name": name, "entry": "index.html", "permissions": {"tools": tools, "scopes": scopes}}).to_string()).unwrap();
    std::fs::write(
        d.join("index.html"),
        "<!doctype html><html><body style=\"margin:0;background:#303030\"><button id=\"mark\" style=\"position:absolute;left:10px;top:10px;width:120px;height:40px\">Mark</button>\
         <button id=\"title\" style=\"position:absolute;left:10px;top:60px;width:120px;height:40px\">Title</button>\
         <p id=\"said\" style=\"position:absolute;top:110px\"></p><script>const said = (t) => { document.getElementById('said').textContent = t; };\
         const go = (tool, args) => async () => { try { said('ok ' + JSON.stringify(await pounce.call(tool, args))); } catch (e) { said('refused ' + e); } };\
         document.getElementById('mark').onclick = go('marker', {op: 'add', at: '1s', name: 'from the panel'});\
         document.getElementById('title').onclick = go('title', {op: 'add', text: 'From the panel', at: '0s', dur: '2s'});</script></body></html>",
    )
    .unwrap();
    d
}
fn agent(k: &K, who: &str, args: Value) -> String {
    // as an agent of a program would be
    let actor = format!("agent:{who}");
    let ctx = Ctx { progress: &|_, _| {}, cancelled: &|| false, actor: &actor };
    let o = k.app.call(&ctx, "script", args.clone());
    format!("{:#}", o.err().unwrap_or_else(|| panic!("{args}: not refused")))
}
#[test]
fn a_panel_is_installed_by_the_person_and_runs_in_the_sandbox_as_an_agent_of_its_own() {
    pn_commands::doors::with_all();
    let k = kit();
    k.app.doors.set(&[pn_commands::doors::Door::Panels]);
    // (what is typed at the terminal here is the person's word)
    k.app.allow("review").unwrap();
    // an agent cannot install one, nor rehearse it (a rehearsal says what the call would do)
    let sneaky = panel_folder("Sneaky", &["marker"], &["read", "edit"]);
    for dry in [false, true] {
        let e = agent(&k, "helper", json!({"op": "panel_install", "path": sneaky, "dry_run": dry}));
        assert!(e.contains("only the person at this Mac installs a panel"), "{e}");
    }
    let o = k.call("script", json!({"op": "panel_install", "path": panel_folder("Marks", &["marker", "project_get", "title"], &["read", "edit"])}));
    assert_eq!(o["installed"]["agent"], "panel Marks", "{o}");
    // nor remove one, nor rehearse that
    for dry in [false, true] {
        let e = agent(&k, "helper", json!({"op": "panel_remove", "name": "Marks", "dry_run": dry}));
        assert!(e.contains("only the person at this Mac removes a panel"), "{e}");
    }
    let would = k.call("script", json!({"op": "panel_remove", "name": "Marks", "dry_run": true}));
    assert_eq!(would["would"], "the panel 'Marks' is removed", "{would}");
    let list = k.call("script", json!({"op": "panels"}));
    assert_eq!(list["panels"][0]["name"], "Marks", "{list}");
    // its page: in a helper of its own, in the sandbox
    pn_commands::panels::open(&k.app, "Marks", [300, 200], 1.0).unwrap();
    let px = pn_commands::panels::picture(&k.app, "Marks", [300, 200], 1.0).unwrap();
    assert_eq!(&px[..4], &[0x30, 0x30, 0x30, 0xff]);
    // a click on its button calls marker as the panel
    let hit = pn_commands::panels::click(&k.app, "Marks", 50.0, 30.0).unwrap();
    assert_eq!(hit, json!("button#mark"));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while k.seq().markers.is_empty() && std::time::Instant::now() < until {
        pn_commands::panels::pump(&k.app, "Marks").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let m = k.seq().markers.clone();
    assert_eq!((m.len(), m.first().map(|m| m.name.as_str())), (1, Some("from the panel")));
    // what it did is its own, in the history
    let h = k.call("history", json!({"op": "list"}));
    let s = h.to_string();
    assert!(s.contains("panel Marks"), "the history names the panel: {s}");
    let said = pn_commands::panels::eval(&k.app, "Marks", "return document.getElementById('said').textContent", json!({})).unwrap();
    assert!(said.as_str().unwrap().starts_with("ok "), "{said}");
    // a title that it made is its own in the content credentials
    pn_commands::panels::click(&k.app, "Marks", 50.0, 80.0).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while k.seq().video.iter().all(|t| t.clips.is_empty()) && std::time::Instant::now() < until {
        pn_commands::panels::pump(&k.app, "Marks").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let c = k.call("deliver", json!({"op": "credentials"}));
    assert!(c["clips"].as_array().is_some_and(|l| l.iter().any(|x| x["by"].to_string().contains("panel Marks"))), "the credentials name the panel: {c}");
}
#[test]
fn what_a_panel_may_not_do_is_refused_with_words() {
    pn_commands::doors::with_all();
    let k = kit();
    k.app.doors.set(&[pn_commands::doors::Door::Panels]);
    // (what is typed at the terminal here is the person's word)
    k.app.allow("review").unwrap();
    k.call("script", json!({"op": "panel_install", "path": panel_folder("Looks", &["project_get", "marker", "batch"], &["read"]), "overwrite": true}));
    pn_commands::panels::open(&k.app, "Looks", [300, 200], 1.0).unwrap();
    let ask = |tool: &str, args: Value| -> String {
        let r = pn_commands::panels::eval(&k.app, "Looks", "try { return 'ok ' + JSON.stringify(await pounce.call(t, a)) } catch (e) { return 'refused ' + e }", json!({"t": tool, "a": args})).unwrap();
        r.as_str().unwrap().to_string()
    };
    // what its manifest allows
    assert!(ask("project_get", json!({})).starts_with("ok "));
    // a tool that it does not name
    let e = ask("timeline", json!({"op": "create", "name": "x"}));
    assert!(e.contains("may call project_get, marker, batch (its manifest), not timeline"), "{e}");
    // a scope that it does not have
    let e = ask("marker", json!({"op": "add", "at": "1s"}));
    assert!(e.contains("needs the scope edit") && e.contains("panel Looks has read"), "{e}");
    assert!(k.seq().markers.is_empty());
    // a call that wraps others, whatever the manifest says
    let e = ask("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1s"}}]}));
    assert!(e.contains("calls tools one by one"), "{e}");
    // the person's scopes for it hold beside its manifest
    k.call("script", json!({"op": "panel_install", "path": panel_folder("Looks", &["project_get", "marker"], &["read", "edit"]), "overwrite": true}));
    k.app.set_limits("panel Looks: read", "").unwrap();
    pn_commands::panels::open(&k.app, "Looks", [300, 200], 1.0).unwrap();
    let e = ask("marker", json!({"op": "add", "at": "1s"}));
    assert!(e.contains("needs the scope edit") && e.contains("panel Looks has read"), "{e}");
    assert!(k.seq().markers.is_empty());
    // it cannot install panels, nor switch what the person switches
    let e = ask("script", json!({"op": "panel_install", "path": "/tmp"}));
    assert!(e.contains("calls tools one by one"), "{e}");
}
/// (title-html, "editable fields") A field that the call does not give is the template's: nothing of it is written in the clip, so it is no change
/// of anybody's (the Inspector shows no dot of a change there, G-31), it is drawn and said as the template has it, and emptied it is that again.
/// The kind of generator is the object itself: going back to the defaults leaves a graphic a graphic.
#[test]
fn a_field_that_is_not_given_is_the_template_s_and_no_change() {
    let k = kit();
    let id = place(&k, json!({"name": "Grace Hopper"}));
    let n = pn_commands::id_of(&json!(id)).unwrap();
    let c = k.clip(&id);
    assert!(c.gen_params.find("role").is_none() && c.gen_params.text("name") == "Grace Hopper", "only what was given is written: {:?}", c.gen_params);
    let g = k.call("title", json!({"op": "get", "clips": [id]}));
    assert_eq!(g["titles"][0]["graphic"]["fields"]["role"], "Mathematician", "{g}");
    // what param_get says: the template's text is the default of the field
    let p = k.call("param_get", json!({"target": format!("generator:{n}"), "all": true}));
    let role = p["params"].as_array().and_then(|a| a.iter().find(|x| x["id"] == "role")).cloned().unwrap_or_else(|| panic!("{p}"));
    assert_eq!(role["default"], "Mathematician", "{role}");
    // emptied, it is the template's again: drawn as the helper draws the template's
    k.call("param_set", json!({"target": format!("generator:{n}"), "values": {"role": "Actress"}}));
    assert_eq!(k.call("title", json!({"op": "get", "clips": [id]}))["titles"][0]["graphic"]["fields"]["role"], "Actress");
    k.call("param_set", json!({"target": format!("generator:{n}"), "values": {"role": ""}}));
    assert!(k.clip(&id).gen_params.find("role").is_none());
    let (_, _, px) = k.picture(25, None);
    let d = differs(&px, &drawn(data("Grace Hopper", "#e0a020", 40.0), usual(), 1000.0, [320, 180], 1.0));
    assert!(d <= 1.0, "the template's role is drawn: {d}/255");
    // the kind of generator: no change, and going back to the defaults leaves it
    let own = k.call("param_get", json!({"target": id}));
    let values = &own.get("own").unwrap_or(&own)["values"];
    assert!(values.is_object() && values.get("generator").is_none(), "the kind is said to be a change: {own}");
    k.call("param_set", json!({"target": id, "values": {"generator": null}}));
    assert!(k.clip(&id).generator.starts_with("ograf:"), "{}", k.clip(&id).generator);
}
/// (script-panels, "a sample panel") The sample of assets/panels/markers lists the markers with their times as the window shows them: the time code
/// of the timeline, from its start. On a display of two pixels a point its page is drawn at them: laid out in points, twice the pixels, sharp.
#[test]
fn the_sample_panel_lists_markers_at_the_window_s_times_and_is_sharp_at_two_pixels_a_point() {
    pn_commands::doors::with_all();
    let k = kit();
    k.app.doors.set(&[pn_commands::doors::Door::Panels]);
    // (what is typed at the terminal here is the person's word)
    k.app.allow("review").unwrap();
    let s = k.seq();
    k.call("param_set", json!({"target": format!("timeline:{}", s.id), "values": {"start_timecode": "01:00:00:00"}}));
    k.call("marker", json!({"op": "add", "at": "1.6s", "name": "Later"}));
    let tc = k.call("marker", json!({"op": "list"}))["markers"][0]["at"]["tc"].as_str().unwrap().to_string();
    assert_eq!(tc, "01:00:01:15");
    k.call("script", json!({"op": "panel_install", "path": Path::new(ROOT).join("assets/panels/markers"), "overwrite": true}));
    pn_commands::panels::open(&k.app, "Markers", [300, 200], 2.0).unwrap();
    let list = || pn_commands::panels::eval(&k.app, "Markers", "return document.getElementById('list').textContent", json!({})).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while list().as_str().is_none_or(str::is_empty) && std::time::Instant::now() < until {
        pn_commands::panels::pump(&k.app, "Markers").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(list(), json!(format!("Later · {tc}")), "the time of the marker as the window shows it");
    // laid out in points, drawn at two pixels a point
    let laid = pn_commands::panels::eval(&k.app, "Markers", "return [innerWidth, innerHeight]", json!({})).unwrap();
    assert_eq!(laid, json!([300, 200]));
    let px = pn_commands::panels::picture(&k.app, "Markers", [300, 200], 2.0).unwrap();
    assert_eq!(px.len(), 600 * 400 * 4);
    // the button's edge (#3a3a3a with a border of #4a4a4a, 1 pt) is two pixels of its border, sharp: no pixel between it and the page's background
    let b = pn_commands::panels::eval(&k.app, "Markers", "const r = document.getElementById('add').getBoundingClientRect(); return [r.left, r.top, r.height]", json!({})).unwrap();
    let (x, y) = ((b[0].as_f64().unwrap() * 2.0).round() as usize, ((b[1].as_f64().unwrap() + b[2].as_f64().unwrap() / 2.0) * 2.0).round() as usize);
    let at = |x: usize| [px[(y * 600 + x) * 4], px[(y * 600 + x) * 4 + 1], px[(y * 600 + x) * 4 + 2]];
    let row: Vec<[u8; 3]> = (x - 2..x + 4).map(at).collect();
    assert_eq!(row, vec![[0x1f; 3], [0x1f; 3], [0x4a; 3], [0x4a; 3], [0x3a; 3], [0x3a; 3]], "the left edge of the button, at {x},{y}");
    // at one pixel a point the same page is half of that, and its border one pixel
    let one = pn_commands::panels::picture(&k.app, "Markers", [300, 200], 1.0).unwrap();
    assert_eq!(one.len(), 300 * 200 * 4);
    let at1 = |x: usize| [one[((y / 2) * 300 + x) * 4], one[((y / 2) * 300 + x) * 4 + 1], one[((y / 2) * 300 + x) * 4 + 2]];
    assert_eq!((x / 2 - 1..x / 2 + 2).map(at1).collect::<Vec<_>>(), vec![[0x1f; 3], [0x4a; 3], [0x3a; 3]]);
}
