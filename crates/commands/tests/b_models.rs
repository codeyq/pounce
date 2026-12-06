//! ai-models: the networks that Pounce has, packages that people give it, what is refused, what a project does whose network is not on this Mac.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::RenderOpts;
use pn_vision::nets::{self, For, Package};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        // (what the tests wrote there, by its names)
        for f in ["own", "given", "bad", "again"] {
            let _ = std::fs::remove_file(self.dir.join(f).with_extension(nets::ENDING));
        }
        let _ = std::fs::remove_dir(&self.dir);
    }
}
fn rig(name: &str) -> Rig {
    let _home = pn_base::Home::new();
    let dir = std::env::temp_dir().join(format!("pounce-models-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { next_id: 1000, ..Default::default() };
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let mut n = Node { id: 60, ..Default::default() };
    n.params.set_json(schemas::node(), "nr_net", &json!(100), None).unwrap();
    let g = Grade { output: 60, nodes: vec![n], ..Default::default() };
    let c = Clip { id: 51, name: "Bars".into(), kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: Time::SECOND * 4, grade: Some(Arc::new(g)), ..Default::default() };
    let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
    Rig { app: App::new(Engine::with(Document::new(p))), dir, _home }
}
impl Rig {
    fn call(&self, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, "model", a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, a: Value) -> Value {
        self.call(a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, a: Value, says: &[&str]) {
        let e = format!("{:#}", self.call(a.clone()).expect_err(&a.to_string()));
        assert!(says.iter().all(|s| e.contains(s)), "{a}: {e}")
    }
    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name).with_extension(nets::ENDING)
    }
    fn warnings(&self) -> Vec<String> {
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame_info(&q, Time::SECOND, &RenderOpts::new(320, 180)).unwrap().1.warnings
    }
}
/// A package of somebody else: the numbers of Pounce's own, a little weaker.
fn given(id: &str) -> Package {
    let mut p = nets::own(For::FilmNoise);
    let n = p.numbers.len();
    p.numbers[n - 2..].copy_from_slice(&half::f16::from_f32(0.01).to_le_bytes());
    p.licence = "Anybody may use it for anything.".into();
    let m = &mut p.manifest;
    (m.id, m.name.en, m.by, m.licence) = (id.into(), "Somebody's".into(), "Somebody".into(), "Free".into());
    (m.sha256, m.licence_sha256) = (nets::sha256(&p.numbers), nets::sha256(p.licence.as_bytes()));
    p
}
fn put(f: &Path, p: &Package) {
    std::fs::write(f, p.write().unwrap()).unwrap()
}
/// What there is, with everything that is asked before it is used; the numbers that come with Pounce are those that are told, and those that stand for themselves are too.
#[test]
fn every_network_is_listed_with_what_it_is() {
    let r = rig("list");
    let o = r.ok(json!({"op": "list"}));
    let v = o["networks"].as_array().unwrap();
    assert!(v.len() == 4 && o["missing"] == json!([]), "{o}");
    for x in v {
        let has = |k: &str| x[k].as_str().is_some_and(|s| !s.is_empty());
        assert!(["id", "name", "name_zh", "licence", "by", "from"].iter().all(|k| has(k)) && x["bytes"].as_u64().unwrap() > 50_000 && x["sha256"].as_str().unwrap().len() == 64, "{x}");
        assert!(x["runs_here"] == true && x["used"] == true, "{x}");
    }
    // (files of the repository)
    for (f, id) in [("clean/net.bin", "pounce.photo-noise"), ("sky/trees.bin", "pounce.sky"), ("film_noise.bin", "pounce.film-noise"), ("detail.bin", "pounce.detail")] {
        let b = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../vision/src").join(f)).unwrap();
        let x = v.iter().find(|x| x["id"] == id).unwrap();
        assert_eq!((x["sha256"].as_str().unwrap(), x["bytes"].as_u64().unwrap()), (&*nets::sha256(&b), b.len() as u64), "{id}");
    }
    // nothing is loaded from anywhere, and that is said
    assert!(o["download"].as_str().unwrap().contains("no place"), "{o}");
    let c = r.ok(json!({"op": "check"}));
    assert!(c["checked"].as_array().unwrap().iter().all(|x| x["sound"] == true && x["licence_text"].as_str().unwrap().contains("Commons Clause")), "{c}");
}
/// A package goes from Mac to Mac as one file, is used, is taken back, is put aside; a project that asks for one that is gone says so, what stands there, and what helps.
#[test]
fn a_package_is_installed_used_and_missed() {
    let r = rig("use");
    r.ok(json!({"op": "write", "id": "pounce.film-noise", "path": r.file("own")}));
    assert_eq!(nets::look(&r.file("own")).unwrap().numbers, nets::own(For::FilmNoise).numbers);
    put(&r.file("given"), &given("somebody.film"));
    let o = r.ok(json!({"op": "install", "path": r.file("given"), "dry_run": true}));
    assert!(o["dry_run"] == true && nets::given().is_empty(), "{o}");
    let o = r.ok(json!({"op": "install", "path": r.file("given")}));
    assert_eq!((&o["installed"]["id"], &o["installed"]["used"], &o["installed"]["for"]), (&json!("somebody.film"), &json!(false), &json!("film_noise")), "{o}");
    let used = |r: &Rig, id: &str| r.ok(json!({"op": "list"}))["networks"].as_array().unwrap().iter().find(|x| x["id"] == id).map(|x| x["used"] == true);
    assert_eq!((used(&r, "somebody.film"), used(&r, "pounce.film-noise")), (Some(false), Some(true)));
    // (the picture is made with it: another one, and nothing to say)
    let pic = |r: &Rig| { let q = r.app.engine.active().unwrap(); r.app.engine.render_frame(&q, Time::SECOND, &RenderOpts::new(320, 180)).unwrap().px };
    let (own, key) = (pic(&r), |r: &Rig| { let q = r.app.engine.active().unwrap(); pn_render::Plan::build(&r.app.project(), &q, Time::SECOND, &RenderOpts::new(320, 180)).identity().unwrap().key });
    let k0 = key(&r);
    r.ok(json!({"op": "use", "id": "somebody.film"}));
    assert_eq!((used(&r, "somebody.film"), used(&r, "pounce.film-noise")), (Some(true), Some(false)));
    let other = pic(&r);
    assert!(own != other && key(&r) != k0 && r.warnings().is_empty(), "{:?}", r.warnings());
    // taken back is taken back
    r.app.call(&Ctx { actor: "person", ..Ctx::none() }, "history", json!({"op": "undo"})).unwrap();
    assert!(r.app.project().networks.is_empty() && pic(&r) == own && key(&r) == k0);
    r.app.call(&Ctx { actor: "person", ..Ctx::none() }, "history", json!({"op": "redo"})).unwrap();
    // gone: its file is kept, Pounce's own stands there, and the picture is said to be that of another network
    let o = r.ok(json!({"op": "remove", "id": "somebody.film"}));
    assert!(o["used_here"] == true && Path::new(o["kept_aside"].as_str().unwrap()).is_file(), "{o}");
    assert!(pic(&r) == own);
    let w = r.warnings().join(" ");
    assert!(w.contains("Somebody's") && w.contains("model(op=install") && w.contains("not on this Mac"), "{w}");
    let m = r.ok(json!({"op": "list"}))["missing"][0].clone();
    assert!(m["id"] == "somebody.film" && m["instead"] == "pounce.film-noise" && m["help"].as_str().unwrap().contains("install"), "{m}");
    // and back again, from where it was kept
    r.ok(json!({"op": "install", "path": o["kept_aside"]}));
    assert!(pic(&r) == other && r.warnings().is_empty());
    r.ok(json!({"op": "use", "id": "pounce.film-noise"}));
    assert!(r.app.project().networks.is_empty());
    r.no(json!({"op": "use", "id": "nobody.film"}), &["no network nobody.film", "model(op=install"]);
    r.no(json!({"op": "remove", "id": "pounce.film-noise"}), &["comes with Pounce"]);
}
/// What was changed on its way is refused, and so is what has no licence, is for something else, or does not run here; what is damaged in the library is not used.
#[test]
fn a_package_that_was_changed_is_refused() {
    let r = rig("bad");
    let f = r.file("bad");
    let no = |change: &dyn Fn(&mut Package), says: &[&str]| {
        let mut p = given("somebody.film");
        change(&mut p);
        put(&f, &p);
        r.no(json!({"op": "install", "path": f}), says);
        assert!(nets::given().is_empty(), "nothing was installed: {says:?}")
    };
    no(&|p| p.numbers[1000] ^= 1, &["changed after it was made", "SHA-256", "Nothing was installed"]);
    no(&|p| p.numbers.truncate(5000), &["changed after it was made"]);
    no(&|p| p.licence.push('!'), &["licence is not the one"]);
    no(&|p| { p.licence.clear(); p.manifest.licence_sha256 = nets::sha256(b"") }, &["licence of the package is empty"]);
    no(&|p| p.manifest.is_for = "weather".into(), &["'weather'", "film_noise"]);
    no(&|p| { p.numbers.truncate(5000); p.manifest.sha256 = nets::sha256(&p.numbers); p.manifest.bytes = 5000 }, &["bytes of numbers"]);
    no(&|p| { p.numbers[..2].copy_from_slice(&half::f16::NAN.to_le_bytes()); p.manifest.sha256 = nets::sha256(&p.numbers) }, &["numbers that are none"]);
    no(&|p| p.manifest.needs.macos = "99.0".into(), &["does not run here", "macOS 99.0"]);
    no(&|p| p.manifest.needs.memory_gb = 90_000, &["does not run here", "memory"]);
    no(&|p| p.manifest.id = "../up".into(), &["no id of a package"]);
    no(&|p| p.manifest.id = "pounce.detail".into(), &["comes with Pounce"]);
    std::fs::write(&f, b"not a package").unwrap();
    r.no(json!({"op": "install", "path": f}), &["zip"]);
    // one that was damaged where it lies
    put(&r.file("again"), &given("somebody.film"));
    r.ok(json!({"op": "install", "path": r.file("again")}));
    r.ok(json!({"op": "use", "id": "somebody.film"}));
    let at = nets::given()[0].file.clone();
    let mut p = given("somebody.film");
    p.numbers[4242] ^= 4;
    put(&at, &p);
    nets::forget();
    let c = r.ok(json!({"op": "check", "id": "somebody.film"}));
    assert!(c["checked"][0]["sound"] == false && c["checked"][0]["why"].as_str().unwrap().contains("changed after"), "{c}");
    assert!(r.warnings().join(" ").contains("Pounce's own stands in"), "{:?}", r.warnings());
    r.no(json!({"op": "use", "id": "somebody.film"}), &["cannot be used"]);
}
/// What somebody has put into the library stays there: another package of the same name comes in its place only when that is said.
#[test]
fn one_package_stays_where_another_has_its_name() {
    let r = rig("same");
    put(&r.file("first"), &given("somebody.film"));
    let mut other = given("somebody.film");
    other.numbers[1000] ^= 1;
    other.manifest.sha256 = nets::sha256(&other.numbers);
    put(&r.file("other"), &other);
    r.ok(json!({"op": "install", "path": r.file("first")}));
    // the same one again changes nothing
    r.ok(json!({"op": "install", "path": r.file("first")}));
    r.no(json!({"op": "install", "path": r.file("other")}), &["somebody.film is there already", "overwrite=true"]);
    let sum = || nets::given()[0].package.as_ref().unwrap().manifest.sha256.clone();
    assert_eq!(sum(), given("somebody.film").manifest.sha256);
    r.ok(json!({"op": "install", "path": r.file("other"), "overwrite": true}));
    assert_eq!(sum(), other.manifest.sha256);
}
