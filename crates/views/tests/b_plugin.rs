//! Plug-ins of pictures in the window (fx-plugin): they are installed, read, reviewed and taken out in the application's Inspector; what they are is listed where the
//! built-in ones are, and what cannot be chosen says why; their parameters are rows with words of their own; an agent that uses one asks the person.
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_ui::core::{Event, Phase};
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use pn_views::{Edge, Obj, plugs};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pn_gpu::shader_host!();

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    fn new(lang: Lang, width: f32, height: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        for _ in 0..2 {
            call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
        }
        let mut h = Headless::new(width, height, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        r.sh.host.set_limit(Duration::from_secs(180));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn reveal(&mut self, path: &str) {
        for _ in 0..300 {
            let nodes = self.h.tree().nodes.clone();
            let Some(n) = nodes.iter().find(|n| n.path == path) else { return };
            if n.visible.h > n.rect.h - 1.0 {
                return;
            }
            let root: String = path.split('/').take(4).collect::<Vec<_>>().join("/");
            let Some(c) = nodes.iter().filter(|m| m.path.starts_with(&root) && m.visible.h > 12.0).map(|m| m.visible.center()).nth(2) else { return };
            self.h.event(Event::MouseMove { pos: c, delta: vec2(0.0, 0.0) });
            self.h.event(Event::Scroll { pos: c, delta: vec2(0.0, if n.rect.y < c.y { 160.0 } else { -160.0 }), precise: true, phase: Phase::Changed });
            self.step();
        }
    }
    #[track_caller]
    fn click(&mut self, path: &str) {
        self.reveal(path);
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(&format!("click {path}"), &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{path}: {e:#}");
        }
        self.settle();
    }
    fn asks(&mut self, actor: &'static str, tool: &'static str, args: Value) -> Result<Out, String> {
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = pn_base::sys::spawn("test.asks", pn_base::sys::Qos::UserInitiated, move || {
            let ctx = Ctx { actor, ..Ctx::none() };
            let _ = tx.send(app.call(&ctx, tool, args).map_err(|e| format!("{e:#}")));
        });
        let t = Instant::now();
        while !call.is_finished() {
            assert!(t.elapsed().as_secs() < 240, "no answer");
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(1));
        }
        self.step();
        call.join().unwrap();
        answer.recv().unwrap()
    }
    #[track_caller]
    fn person(&mut self, tool: &'static str, args: Value) -> Value {
        self.asks("person", tool, args.clone()).unwrap_or_else(|e| panic!("{tool} {args}: {e}")).json
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        self.within(what, Duration::from_secs(60), f)
    }
    #[track_caller]
    fn within(&mut self, what: &str, most: Duration, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < most, "{what}: {:?}\n{}", self.said(), self.h.dump());
            self.settle();
        }
        self.settle();
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    fn node(&self, part: &str, label: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == label && n.path.contains(part)).map(|n| n.path.clone())
    }
    fn reads(&self, part: &str, what: &str) -> bool {
        self.h.tree().nodes.iter().any(|n| n.path.contains(part) && n.label.contains(what))
    }
}
fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/plugin_views").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn write(dir: &Path, id: &str, rgb: &str) {
    let m = json!({"pounce_plugin": 1, "id": id, "version": "1.0.0", "kind": "effect", "name": {"en": "Paint over", "zh": "涂满"}, "about": {"en": "Paints all of it.", "zh": "涂满整个画面。"}, "category": "color", "light": "display",
        "params": [{"id": "level", "name": {"en": "Level of paint", "zh": "涂料电平"}, "type": "float", "default": 1, "min": 0, "max": 1, "group": "paint"},
            {"id": "how", "name": {"en": "How", "zh": "方式"}, "type": "choice", "choices": [{"id": "plain", "name": {"en": "Quite plain", "zh": "纯色涂法"}}, {"id": "other", "name": {"en": "Otherwise", "zh": "另一种涂法"}}], "group": "paint"}],
        "groups": {"paint": {"en": "The paint", "zh": "涂料"}}});
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
    std::fs::write(dir.join("kernels.metal"), format!("float4 shade(Pixel at, Params p, Picture source) {{\n    return float4(float3({rgb}) * p.level, 1.0);\n}}\n")).unwrap();
}
/// Installed, read with its kernels, found good; the hand of an agent does not press it; in both languages; taken out.
#[test]
fn plug_ins_are_reviewed_in_the_window() {
    let mut r = Rig::new(Lang::En, 3600.0, 3000.0);
    let dir = scratch("review").join("p.pounceplug");
    write(&dir, "views.review", "1.0, 0.0, 0.0");
    r.h.ui.persist.set_bool("section/app/plugs", true);
    r.h.ui.run("app.settings");
    r.settle();
    assert!(r.reads("", "Effects, transitions and generators of others") && r.node("", "Install a plug-in…").is_some(), "{}", r.h.dump());
    r.person("fx", json!({"op": "install", "path": dir}));
    let state = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.role == Role::Row && n.label == "Paint over" && n.path.contains("/plug.")).map(|n| n.value.clone()).unwrap_or_default();
    r.until("the list", |r| !state(r).is_empty());
    assert_eq!(state(&r), "Not reviewed here");
    assert!(r.node("/plug.", "It is good").is_none(), "nothing is found good before it was read");
    let p = r.node("/plug.", "Show what Paint over is").unwrap();
    r.click(&p);
    r.until("what it is", |r| r.reads("/plug.", "return float4(float3(1.0, 0.0, 0.0)"));
    assert!(r.reads("/plug.", "views.review 1.0.0 · Effect") && r.reads("/plug.", "Paints all of it.") && r.reads("/plug.", "Level of paint, How"), "{}", r.h.dump());
    assert!(r.node("/plug.", "It is good, as it changes").is_none(), "it follows nothing");
    assert!(r.reads("/plug.", "they are compiled when you review it"), "that the compiler has not seen it is said: {}", r.h.dump());
    // in the hand of an agent it does nothing
    r.sh.s.agent.set_rights(1);
    let p = r.node("/plug.", "It is good").unwrap();
    r.reveal(&p);
    let _ = r.asks("agent:test", "ui_control", json!({"op": "act", "path": p}));
    r.settle();
    assert!(!pn_model::plug::find("plug:views.review@1").unwrap().reviewed && r.said().iter().any(|t| t.contains("A person reviews plug-ins")), "{:?}", r.said());
    std::thread::sleep(Duration::from_millis(500));
    r.settle();
    // the person
    let p = r.node("/plug.", "It is good").unwrap();
    r.click(&p);
    r.until("reviewed", |r| state(r) == "Reviewed here");
    assert!(!r.reads("/plug.", "they are compiled when you review it"));
    assert!(pn_model::plug::find("plug:views.review@1").unwrap().runs() && r.said().iter().any(|t| t.contains("Paint over is reviewed on this Mac")), "{:?}", r.said());
    // in Chinese
    r.person("prefs", json!({"op": "set", "values": {"language": "zh"}}));
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    r.settle();
    r.until("Chinese", |r| r.h.tree().nodes.iter().any(|n| n.label == "涂满" && n.value.contains("本机已审核")));
    let p = r.node("/plug.", "隐藏 涂满 的内容").unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.click(&p);
    r.until("closed", |r| !r.reads("/plug.", "return float4"));
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    r.person("prefs", json!({"op": "set", "values": {"language": "en"}}));
    r.settle();
    let p = r.node("/plug.", "Show what Paint over is").unwrap();
    r.click(&p);
    r.until("what it is", |r| r.node("/plug.", "Take Paint over out of the library").is_some());
    let p = r.node("/plug.", "Take Paint over out of the library").unwrap();
    r.click(&p);
    r.until("gone", |r| state(r).is_empty() && pn_model::plug::find("plug:views.review@1").is_none());
}
/// ai-models in the window: the networks of this Mac with what they are, one that somebody gave is used by the project with a press, and taken out; what the project then misses
/// is said. In both languages.
#[test]
fn networks_are_chosen_in_the_window() {
    let mut r = Rig::new(Lang::En, 3600.0, 3000.0);
    r.h.ui.persist.set_bool("section/app/nets", true);
    r.h.ui.run("app.settings");
    r.settle();
    let row = |r: &Rig, name: &str| r.h.tree().nodes.iter().find(|n| n.role == Role::Row && n.label == name && n.path.contains("/net.")).map(|n| n.value.clone());
    r.until("the list", |r| row(r, "Noise of film").is_some());
    assert_eq!((row(&r, "Noise of film").as_deref(), row(&r, "Detail").as_deref()), (Some("In use"), Some("In use")));
    assert!(r.node("", "Install a network…").is_some() && r.reads("", "Nothing is downloaded") && r.node("/remove.", "Take Noise of film out of the library").is_none(), "{}", r.h.dump());
    // somebody's: the same numbers under another name
    let d = scratch("nets");
    let file = d.join("a.pouncenet");
    r.person("model", json!({"op": "write", "id": "pounce.detail", "path": file}));
    let refused = r.asks("person", "model", json!({"op": "install", "path": file})).err().unwrap();
    assert!(refused.contains("comes with Pounce"), "{refused}");
    let names = pn_base::zip::names(&std::fs::read(&file).unwrap()).unwrap();
    let b = std::fs::read(&file).unwrap();
    let entry = |n: &str| pn_base::zip::take(&b, names.iter().find(|x| x.0 == n).unwrap().1, 1 << 26).unwrap();
    let mut m: Value = serde_json::from_slice(&entry("network.json")).unwrap();
    (m["id"], m["name"]) = (json!("somebody.detail"), json!({"en": "Somebody's", "zh": "别人的"}));
    let mut numbers = entry("network.bin");
    let n = numbers.len();
    numbers[n - 1] ^= 0x80;
    m["sha256"] = json!(pn_base::sys::tls::sha256(&numbers).iter().map(|b| format!("{b:02x}")).collect::<String>());
    std::fs::write(&file, pn_base::zip::write(&[("network.json".into(), m.to_string().into_bytes()), ("LICENSE.txt".into(), entry("LICENSE.txt")), ("network.bin".into(), numbers)]).unwrap()).unwrap();
    r.h.platform().open_answers.push_back(vec![file.clone()]);
    let p = r.node("", "Install a network…").unwrap();
    r.click(&p);
    r.until("it is listed", |r| row(r, "Somebody's").is_some());
    let p = r.node("/use.", "Use Somebody's in this project").unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.click(&p);
    r.until("used", |r| row(r, "Somebody's").as_deref() == Some("In use") && row(r, "Detail").as_deref() == Some("Comes with Pounce"));
    assert_eq!(r.sh.s.app.project().networks["detail"].id, "somebody.detail");
    let p = r.node("/remove.", "Take Somebody's out of the library").unwrap();
    r.click(&p);
    r.until("missed", |r| row(r, "Somebody's").as_deref() == Some("Not on this Mac"));
    // back to Pounce's own by a press
    let p = r.node("/use.", "Use Detail in this project").unwrap();
    r.click(&p);
    r.until("own", |r| row(r, "Somebody's").is_none() && row(r, "Detail").as_deref() == Some("In use"));
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    r.person("prefs", json!({"op": "set", "values": {"language": "zh"}}));
    r.settle();
    r.until("Chinese", |r| row(r, "视频降噪").as_deref() == Some("使用中"));
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(&d).unwrap();
}
/// The viewer says which network is missing, for as long as the clip asks for it.
#[test]
fn the_viewer_says_which_network_is_missing() {
    let mut r = Rig::new(Lang::En, 2400.0, 1400.0);
    let said = |r: &mut Rig| { r.settle(); r.h.tree().nodes.iter().find(|n| n.label.starts_with("Network is missing")).map(|n| n.label.clone()) };
    r.sh.s.app.engine.doc.edit("from another Mac", "", |p| {
        p.networks.insert("detail".into(), pn_model::Network { id: "somebody.detail".into(), name: "Somebody's".into(), sha256: "00".repeat(32) });
        Ok(())
    }).unwrap();
    assert_eq!(said(&mut r), None, "nothing asks for it");
    let clip = r.sh.s.app.project().active().unwrap().video[0].clips[0].id;
    r.person("fx", json!({"op": "add", "target": format!("clip:{clip}"), "type": "detail_recovery", "values": {"method": "network"}}));
    assert_eq!(said(&mut r).as_deref(), Some("Network is missing: Somebody's"), "{}", r.h.dump());
    r.person("model", json!({"op": "use", "id": "pounce.detail"}));
    assert_eq!(said(&mut r), None);
}
#[path = "../../media/tests/ofx/bundle.rs"]
mod openfx;
/// Hosts plug-ins of OpenFX when this program is started as their helper.
#[test]
fn openfx_helper() {
    if std::env::var_os("POUNCE_OFX_BE_HELPER").is_some() {
        let _ = pn_media::ofx::host::run();
        std::process::exit(0)
    }
}
/// The folders of OpenFX plug-ins stand under the others, with what it means to add one. The person adds one with the panel, and what is in it is looked at; in the hand of an
/// agent the button does nothing.
#[test]
fn the_person_adds_a_folder_of_openfx_plug_ins() {
    use pn_media::ofx;
    ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "openfx_helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1")]);
    let mut r = Rig::new(Lang::En, 3600.0, 3000.0);
    r.h.ui.persist.set_bool("section/app/plugs", true);
    r.h.ui.run("app.settings");
    r.settle();
    r.until("what it means", |r| r.reads("", "whatever is in them may run"));
    let dir = openfx::bundle().parent().unwrap().canonicalize().unwrap();
    r.sh.s.agent.set_rights(1);
    let add = r.node("", "Add folder…").unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.reveal(&add);
    r.h.platform().open_answers.push_back(vec![dir.clone()]);
    let _ = r.asks("agent:test", "ui_control", json!({"op": "act", "path": add}));
    r.settle();
    assert!(ofx::added().is_empty() && r.said().iter().any(|t| t.contains("Only the person at this Mac adds folders")), "{:?} {:?}", ofx::added(), r.said());
    std::thread::sleep(Duration::from_millis(500));
    r.settle();
    // the person
    let add = r.node("", "Add folder…").unwrap();
    r.click(&add);
    r.until("it is added", |r| ofx::added() == [dir.clone()] && r.reads("/openfx.", &dir.to_string_lossy()));
    r.until("it is looked at", |_| ofx::known("app.pounce.test.invert").is_some());
    let gone = r.node("/openfx.", &format!("Do not use plug-ins in {} any more", dir.display())).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.click(&gone);
    r.until("it is taken away", |_| ofx::added().is_empty() && ofx::known("app.pounce.test.invert").is_none());
}
/// One that the compiler does not take in its time: while it is compiled that stands in the place of the buttons, then why it is not reviewed, in both languages.
#[test]
fn what_is_compiled_too_long_is_not_reviewed() {
    let mut r = Rig::new(Lang::En, 3600.0, 3000.0);
    let dir = scratch("endless").join("p.pounceplug");
    write(&dir, "views.endless", "1.0, 0.0, 0.0");
    let n = std::process::id();
    std::fs::write(dir.join("kernels.metal"), format!("float4 shade(Pixel at, Params p, Picture source) {{ float3x3 m = float3x3(at.uv.x); float4 v = float4(at.uv, {n}.0, 0.7); {} return v + float4(m[0].x); }}\n", "m[int(v.y * 3.0)] = m[int(v.x * 3.0)];".repeat(36))).unwrap();
    r.h.ui.persist.set_bool("section/app/plugs", true);
    r.h.ui.run("app.settings");
    r.settle();
    r.person("fx", json!({"op": "install", "path": dir}));
    r.until("the list", |r| r.node("/plug.", "Show what Paint over is").is_some());
    let p = r.node("/plug.", "Show what Paint over is").unwrap();
    r.click(&p);
    r.until("what it is", |r| r.node("/plug.", "It is good").is_some());
    let p = r.node("/plug.", "It is good").unwrap();
    r.click(&p);
    assert!(r.reads("/plug.", "Compiling…") && r.node("/plug.", "It is good").is_none(), "{}", r.h.dump());
    // the limit is of the time of processors: on a busy Mac that comes later by the clock, which ends it after its own limit at the latest
    r.within("the refusal", pn_gpu::apart::LIMITS.clock + Duration::from_secs(30), |r| r.reads("/plug.", "Compiling its kernels took longer than 15 s and was ended"));
    assert!(!pn_model::plug::find("plug:views.endless@1").unwrap().reviewed && r.node("/plug.", "It is good").is_some() && !r.reads("/plug.", "Compiling…"), "{}", r.h.dump());
    assert!(r.said().iter().any(|t| t.contains("longer than 15 s")), "{:?}", r.said());
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    r.person("prefs", json!({"op": "set", "values": {"language": "zh"}}));
    r.settle();
    r.until("Chinese", |r| r.reads("/plug.", "编译它的内核超过 15 秒，已终止"));
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    r.person("prefs", json!({"op": "set", "values": {"language": "en"}}));
}
/// It is in the lists of effects with a reason until it was reviewed, then as any other; its parameters are rows with its own words, in both languages.
#[test]
fn it_is_an_effect_among_effects() {
    let mut r = Rig::new(Lang::En, 2560.0, 1600.0);
    let dir = scratch("lists").join("p.pounceplug");
    write(&dir, "views.lists", "0.0, 1.0, 0.0");
    let key = "plug:views.lists@1";
    r.person("fx", json!({"op": "install", "path": dir}));
    let preset = Obj::Preset(format!("fx:{key}").into());
    let clip = r.sh.s.app.project().active().unwrap().video[0].clips[0].id;
    assert_eq!(pn_views::browser::apply::command(&r.sh.s, &preset, &[clip]).unwrap_err(), "This plug-in was not reviewed on this Mac");
    assert_eq!(plugs::why_not(key).as_deref(), Some("This plug-in was not reviewed on this Mac"));
    assert!(plugs::why_not("gaussian_blur").is_none() && plugs::why_not("plug:views.nobody@1").unwrap().contains("views.nobody@1 is not on this Mac"));
    r.person("fx", json!({"op": "review", "type": key}));
    let (tool, a) = pn_views::browser::apply::command(&r.sh.s, &preset, &[clip]).unwrap();
    assert_eq!((tool, &a["type"]), ("fx", &json!(key)));
    assert_eq!(pn_views::browser::apply::preset_title(&format!("fx:{key}")), "Paint over");
    r.person("fx", a);
    r.sh.s.click(Obj::Clip(clip), None);
    r.settle();
    for k in pn_views::inspector::grid::known(&mut r.h.ui) {
        r.h.ui.persist.set_bool(&format!("section/{k}"), true)
    }
    r.settle();
    r.until("its rows", |r| r.reads("", "Level of paint"));
    let group = || pn_views::params::group_name("plug:views.lists@1/paint").to_string();
    assert_eq!(group(), "The paint");
    assert!(r.reads("", "Paint over") && r.h.tree().nodes.iter().any(|n| n.value.contains("Quite plain") || n.label.contains("Quite plain")), "{}", r.h.dump());
    r.person("prefs", json!({"op": "set", "values": {"language": "zh"}}));
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    r.settle();
    r.until("its rows in Chinese", |r| r.reads("", "涂料电平") && r.h.tree().nodes.iter().any(|n| n.value.contains("纯色涂法") || n.label.contains("纯色涂法")));
    assert_eq!(group(), "涂料");
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    r.person("prefs", json!({"op": "set", "values": {"language": "en"}}));
    // it is gone: the effect says so and stays
    r.person("fx", json!({"op": "uninstall", "type": key}));
    r.settle();
    r.until("the reason", |r| r.reads("", "The plug-in views.lists@1 is not on this Mac"));
    assert_eq!(r.sh.s.app.project().active().unwrap().video[0].clips[0].fx.len(), 1);
}
/// An agent that uses one that nobody has reviewed: the person is asked by its name, whatever the rights say; their yes is the review of exactly this.
#[test]
fn an_agent_asks_before_it_uses_one() {
    let mut r = Rig::new(Lang::En, 1728.0, 1117.0);
    let dir = scratch("agent").join("p.pounceplug");
    write(&dir, "views.agent", "0.0, 0.0, 1.0");
    let key = "plug:views.agent@1";
    pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
    r.sh.s.agent.set_rights(1);
    let o = r.asks("agent:test", "fx", json!({"op": "install", "path": dir})).unwrap().json;
    assert_eq!(o["reviewed"], false);
    let clip = format!("clip:{}", r.sh.s.app.project().active().unwrap().video[0].clips[0].id);
    let app = r.sh.s.app.clone();
    let add = json!({"op": "add", "target": clip, "type": key});
    let (tx, rx) = std::sync::mpsc::channel();
    let a = add.clone();
    pn_base::sys::spawn("test.agent", pn_base::sys::Qos::UserInitiated, move || {
        let _ = tx.send(app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "fx", a).map(|o| o.json).map_err(|e| format!("{e:#}")));
    });
    let t = Instant::now();
    let q = loop {
        r.step();
        if let Some(q) = r.sh.s.agent.waiting().into_iter().next() {
            break q;
        }
        assert!(t.elapsed().as_secs() < 60, "nobody was asked: {:?}", rx.try_recv());
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(q.what.contains("Paint over") && q.what.contains("views.agent@1") && q.what.contains("effect 1.0.0") && q.once, "{q:?}");
    r.sh.s.agent.answer(q.id, true, false);
    let o = loop {
        r.step();
        if let Ok(o) = rx.try_recv() {
            break o;
        }
        std::thread::sleep(Duration::from_millis(5));
        assert!(t.elapsed().as_secs() < 120);
    };
    o.unwrap();
    assert!(pn_model::plug::find(key).unwrap().reviewed, "their yes is the review");
}
/// Transitions and generators: where the built-in ones are, with a reason until they were reviewed; the rows that say the kind say theirs, and offer it. A transition
/// that is a composition is called what that is called.
#[test]
fn it_is_a_kind_among_kinds() {
    let mut r = Rig::new(Lang::En, 1728.0, 1117.0);
    let make = |id: &str, kind: &str, en: &str, zh: &str, body: &str| {
        let d = scratch(id).join("p.pounceplug");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("plugin.json"), json!({"pounce_plugin": 1, "id": id, "version": "1.0.0", "kind": kind, "name": {"en": en, "zh": zh}, "about": {"en": "A test.", "zh": "测试。"}, "params": []}).to_string()).unwrap();
        std::fs::write(d.join("kernels.metal"), body).unwrap();
        d
    };
    let t = make("views.cross", "transition", "Plain cross", "朴素交叉", "float4 shade(Pixel at, Params p, Picture before, Picture after) {\n    return mix(before.sample(at.uv), after.sample(at.uv), at.progress);\n}\n");
    let g = make("views.field", "generator", "Red field", "红场", "float4 shade(Pixel at, Params p) {\n    return float4(1.0, 0.0, 0.0, 1.0);\n}\n");
    for d in [t, g] {
        r.person("fx", json!({"op": "install", "path": d}));
    }
    let (tk, gk) = ("plug:views.cross@1", "plug:views.field@1");
    let clips: Vec<u64> = r.sh.s.app.project().active().unwrap().video[0].clips.iter().map(|c| c.id as u64).collect();
    for k in ["transition", "generator"] {
        let o = Obj::Preset(format!("{k}:{}", if k == "transition" { tk } else { gk }).into());
        assert_eq!(pn_views::browser::apply::command(&r.sh.s, &o, &[]).unwrap_err(), "This plug-in was not reviewed on this Mac", "{k}");
    }
    // what nobody reviewed is in no row
    let rows = |r: &Rig, o: &Obj, id: &str| {
        let p = pn_views::params::Params::own(&r.sh.s, std::slice::from_ref(o), |_| true).unwrap();
        let l: Vec<String> = p.desc_of(id).unwrap_or_else(|| panic!("{id}")).choices.iter().map(|c| c.text.to_string()).collect();
        (l.get(p.val_of(id).unwrap().v[0] as usize).cloned().unwrap_or_default(), l)
    };
    r.person("transition", json!({"op": "set", "edits": [format!("clip:{}.head", clips[1])], "type": "push", "dur": "1"}));
    let trans = Obj::Transition(clips[1] as _, Edge::Head);
    let (now, l) = rows(&r, &trans, "type");
    assert!(now == "Push" && !l.contains(&"Plain cross".to_string()), "{now} {l:?}");
    for k in [tk, gk] {
        r.person("fx", json!({"op": "review", "type": k}));
    }
    r.settle();
    assert!(rows(&r, &trans, "type").1.contains(&"Plain cross".to_string()));
    r.person("param_set", json!({"target": format!("transition:{}.head", clips[1]), "values": {"type": tk}}));
    assert_eq!(rows(&r, &trans, "type").0, "Plain cross");
    assert_eq!(r.sh.s.name(&trans), "Plain cross");
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    assert_eq!(rows(&r, &trans, "type").0, "朴素交叉");
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    // a generator is placed, and is one
    let (tool, a) = pn_views::browser::apply::command(&r.sh.s, &Obj::Preset(format!("generator:{gk}").into()), &[]).unwrap();
    assert!(tool == "place" && a["source"]["generator"] == gk, "{tool} {a}");
    let o = r.person("place", a);
    let id = r.sh.s.app.project().active().unwrap().video.iter().flat_map(|t| &t.clips).find(|c| c.generator == gk).unwrap_or_else(|| panic!("{o}")).id;
    assert_eq!(rows(&r, &Obj::Clip(id), "generator").0, "Red field");
    r.person("param_set", json!({"target": format!("clip:{id}"), "values": {"generator": "solid"}}));
    let (now, l) = rows(&r, &Obj::Clip(id), "generator");
    assert!(now == "Solid Colour", "{now}");
    assert!(l.contains(&"Red field".to_string()));
    r.person("param_set", json!({"target": format!("clip:{id}"), "values": {"generator": gk}}));
    assert_eq!(rows(&r, &Obj::Clip(id), "generator").0, "Red field");
    // in their sections: why they are not drawn
    r.person("param_set", json!({"target": format!("transition:{}.head", clips[1]), "values": {"type": tk}}));
    for k in [tk, gk] {
        r.person("fx", json!({"op": "uninstall", "type": k}));
    }
    for (o, id) in [(trans.clone(), "views.cross@1"), (Obj::Clip(id), "views.field@1")] {
        r.sh.s.click(o, None);
        r.settle();
        for k in pn_views::inspector::grid::known(&mut r.h.ui) {
            r.h.ui.persist.set_bool(&format!("section/{k}"), true)
        }
        r.settle();
        r.until(id, |r| r.reads("", &format!("The plug-in {id} is not on this Mac")));
    }
    assert_eq!(r.sh.s.name(&trans), "views.cross@1");
    for d in ["views.cross", "views.field"] {
        let k = format!("plug:{d}@1");
        r.person("fx", json!({"op": "install", "path": Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/plugin_views").join(format!("{d}-{}", std::process::id())).join("p.pounceplug")}));
        assert!(pn_model::plug::find(&k).unwrap().runs(), "it was reviewed here as it is");
    }
    // what is of another kind cannot stand there
    for (target, values) in [(format!("clip:{id}"), json!({"generator": tk})), (format!("transition:{}.head", clips[1]), json!({"type": gk}))] {
        assert!(r.asks("person", "param_set", json!({"target": target, "values": values})).is_err());
    }
    // a composition as a transition
    let c = r.person("comp", json!({"op": "create", "name": "My way over", "duration": "1"}))["comp"].clone();
    for s in [0, 1] {
        let n = r.person("comp", json!({"op": "add", "comp": c, "kind": "input"}))["node"].clone();
        r.person("comp", json!({"op": "set", "comp": c, "node": n, "values": {"stream": s}}));
    }
    r.person("transition", json!({"op": "set", "edits": [format!("clip:{}.head", clips[1])], "type": "custom", "template": c, "dur": "1"}));
    assert_eq!((rows(&r, &trans, "type").0, r.sh.s.name(&trans)), ("My way over".to_string(), "My way over".to_string()));
    r.person("param_set", json!({"target": format!("transition:{}.head", clips[1]), "values": {"type": "push"}}));
    assert_eq!(rows(&r, &trans, "type").0, "Push");
    assert_eq!(r.sh.s.app.project().active().unwrap().clip(clips[1] as _).unwrap().head.as_ref().unwrap().comp, 0);
}
