//! Whatever way a film goes to another place, what it draws with goes along (`pn_engine::carry::along`, : the templates of its HTML graphics,
//! which each Mac keeps in a library of its own. Another Mac is another support folder (`Home`). Nothing is drawn here (judge45a_graphic.rs draws).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("pn-along-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}
struct K {
    app: Arc<App>,
    _home: Home,
}
fn kit() -> K {
    // (graphics are placed where there is a helper that draws them; none is drawn here)
    let helper = scratch().join("pounce-web");
    std::fs::write(&helper, "").unwrap();
    pn_media::web::set_helper(helper);
    let home = Home::new();
    let mut p = Project { next_id: 1000, uuid: new_uuid(), ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() })], ..Default::default() });
    K { app: App::new(Engine::with(Document::new(p))), _home: home }
}
impl K {
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone())).map(|o| o.json).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
}
/// A template of its own for every name.
fn template(name: &str) -> PathBuf {
    let d = scratch().join(format!("template-{}", name.replace(' ', "-")));
    std::fs::create_dir_all(d.join("parts")).unwrap();
    std::fs::write(d.join("g.ograf.json"), json!({"id": name, "name": name, "main": "parts/graphic.mjs", "supportsRealTime": false, "supportsNonRealTime": true}).to_string()).unwrap();
    std::fs::write(d.join("parts/graphic.mjs"), "export default class G extends HTMLElement {}\n").unwrap();
    d
}
/// Where a film holds a graphic.
const TRACK: &str = "on a track";
const PLACE: &str = "rendered in place";
const VARIANT: &str = "in a variant";
const STATE: &str = "in a named state";
/// A film with a graphic at each of those places, saved at `dir`/film.pounce, and the key of each.
fn film(k: &K, dir: &Path) -> BTreeMap<&'static str, String> {
    std::fs::create_dir_all(dir).unwrap();
    let mut keys = BTreeMap::new();
    for (i, n) in [TRACK, PLACE, VARIANT, STATE].into_iter().enumerate() {
        k.ok("title", json!({"op": "add", "template": template(n), "at": format!("{}s", i * 2), "dur": "2s"}));
        let all: Vec<String> = k.app.project().active().unwrap().video.iter().flat_map(|t| t.clips.iter()).map(|c| c.generator.clone()).collect();
        let key = all.into_iter().find(|g| !keys.values().any(|x: &String| x == g)).unwrap();
        keys.insert(n, key);
    }
    k.ok("snapshot", json!({"op": "add", "name": "With all of them"}));
    let png = dir.join("rendered.png");
    let img = pn_media::Image { w: 32, h: 18, px: vec![[0.5, 0.5, 0.5, 1.0]; 32 * 18], color_space: "srgb".into() };
    std::fs::write(&png, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m: Id = pn_commands::id_of(&k.ok("media_import", json!({"paths": [png]}))["imported"][0]["id"]).unwrap();
    k.app
        .engine
        .doc
        .edit("Places", "", |p: &mut Project| {
            let id = p.active_sequence;
            let s = Arc::make_mut(p.sequences.get_mut(&id).unwrap());
            let mut took = BTreeMap::new();
            for t in s.video.iter_mut() {
                let t = Arc::make_mut(t);
                for n in [PLACE, VARIANT, STATE] {
                    if let Some(i) = t.clips.iter().position(|c| c.generator == keys[n]) {
                        took.insert(n, t.clips[i].clone());
                        if n == PLACE {
                            let c = Arc::make_mut(&mut t.clips[i]);
                            (c.kind, c.media, c.generator) = (ClipKind::Media, m, String::new());
                        } else {
                            t.clips.remove(i);
                        }
                    }
                }
            }
            p.media_mut(m)?.original = took.get(PLACE).cloned();
            let v = p.add_sequence(Sequence { name: "Variant".into(), width: 180, height: 320, rate: FrameRate::new(25, 1), ..Default::default() });
            let made = [("x".to_string(), took[VARIANT].clone())].into();
            Arc::make_mut(&mut p.story).variants.insert(v, story::Variant { master: id, size: [180, 320], made, ..Default::default() });
            Ok(())
        })
        .unwrap();
    k.ok("project", json!({"op": "save_as", "path": dir.join("film.pounce"), "overwrite": true}));
    keys
}
fn film_in(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).find(|f| f.extension().is_some_and(|e| e == "pounce")).unwrap_or_else(|| panic!("a film in {}", dir.display()))
}
fn folder(n: &str) -> PathBuf {
    scratch().join(n)
}

/// Every way by which a film comes to another Mac brings the templates of its graphics into the library there, wherever the film holds one.
#[test]
fn every_way_to_another_mac_brings_what_the_film_draws_with() {
    let dir = folder("home");
    let home = kit();
    // (before there is a graphic: what two copies of a film were)
    std::fs::create_dir_all(&dir).unwrap();
    home.ok("project", json!({"op": "save_as", "path": dir.join("film.pounce"), "overwrite": true}));
    home.ok("project", json!({"op": "save_copy", "path": folder("base.pounce")}));
    let keys = film(&home, &dir);
    home.ok("project", json!({"op": "archive", "path": folder("archive")}));
    home.ok("project_package", json!({"op": "archive", "path": folder("package-archive")}));
    home.ok("project_package", json!({"op": "write", "path": folder("film.pouncepkg")}));
    let (storage, job) = (folder("storage"), home.ok("render", json!({"op": "add", "path": folder("out.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone());
    std::fs::create_dir_all(storage.join("media")).unwrap();
    // (a job reads what lies in the folder)
    home.ok("media_manage", json!({"op": "copy", "to": storage.join("media")}));
    home.ok("deliver", json!({"op": "dispatch", "job": job, "folder": storage}));
    let everywhere = [TRACK, PLACE, VARIANT, STATE];
    // (named states go along where what is private does)
    let public = [TRACK, PLACE, VARIANT];
    let mut bad = vec![];
    let mut walk = |way: &str, want: &[&str], go: &dyn Fn(&K)| {
        let other = kit();
        for n in want {
            assert!(pn_media::web::installed(&keys[n]).is_err(), "{way}: {n}: another Mac has it already");
        }
        go(&other);
        for n in want {
            if let Err(e) = pn_media::web::installed(&keys[n]) {
                bad.push(format!("{way}: the graphic {n}: {e:#}"))
            }
        }
        // and what is open there finds all that it draws with
        bad.extend(pn_engine::carry::along::of(&other.app.project()).missing.into_iter().map(|m| format!("{way}: {m:?}")));
    };
    walk("an archive that is opened", &everywhere, &|o| drop(o.ok("project", json!({"op": "open", "path": film_in(&folder("archive"))}))));
    walk("an archive that is opened to be looked at", &everywhere, &|o| drop(o.ok("project", json!({"op": "open", "path": film_in(&folder("archive")), "readonly": true}))));
    walk("an archive that is opened beside another film", &everywhere, &|o| drop(o.ok("project", json!({"op": "open", "path": film_in(&folder("archive")), "beside": true}))));
    walk("an archive with its list, restored", &everywhere, &|o| drop(o.ok("project_package", json!({"op": "restore", "path": folder("package-archive"), "to": folder("restored-archive")}))));
    walk("an archive with its list, merged", &public, &|o| drop(o.ok("project_package", json!({"op": "merge", "path": folder("package-archive")}))));
    walk("a package that is restored", &public, &|o| drop(o.ok("project_package", json!({"op": "restore", "path": folder("film.pouncepkg"), "to": folder("restored")}))));
    walk("a package that is merged", &public, &|o| drop(o.ok("project_package", json!({"op": "merge", "path": folder("film.pouncepkg")}))));
    walk("a film that is joined with a copy of it", &public, &|o| {
        o.ok("project", json!({"op": "open", "path": folder("base.pounce")}));
        let r = o.ok("project", json!({"op": "merge", "base": folder("base.pounce"), "b": film_in(&folder("archive")), "prefer": "b"}));
        assert_eq!(r["merged"], true, "{r}");
    });
    // (a job: what it draws lies in it, and the Mac that renders it takes it from there; judge45a_graphic `another_mac_renders_a_film_with_a_graphic` renders one)
    let mut all = vec![];
    fn under(d: &Path, out: &mut Vec<PathBuf>) {
        std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).for_each(|p| if p.is_dir() { under(&p, out) } else { out.push(p) })
    }
    under(&storage, &mut all);
    let there = |k: &str| all.iter().any(|f| f.ends_with(Path::new(&pn_engine::carry::along::dir(k)).join("parts/graphic.mjs")));
    if !there(&keys[TRACK]) {
        bad.push(format!("a job for another Mac holds no template of the graphic on its track: {all:?}"))
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Everything in the sources that writes a film is here, with what it does about what the film draws with: a new way is decided about. `along`: what it
/// draws with goes along. `stays`: another file on this Mac, whose library has it. `told`: a file for others that takes nothing along, and says so.
const WRITES: &[(&str, &str, usize, &str)] = &[
    ("commands/src/tools/bins.rs", "project_bytes(", 1, "told: a bin as a file, without its media"),
    ("commands/src/tools/manager.rs", "project_bytes(", 2, "stays: a film of the project manager under another name"),
    ("commands/src/tools/project.rs", "save_project(", 1, "stays: save_copy"),
    ("commands/src/tools/snapshots.rs", "project_bytes(", 2, "stays: a state as a film of its own, the copy of a timeline"),
    ("commands/src/tools/snapshots.rs", "project_value(", 1, "stays: what a step of the history is recognised by"),
    ("commands/src/tools/templates.rs", "project_bytes(", 3, "stays: the library of templates; told: one that is exported"),
    ("commands/src/tools/together_files.rs", "project_bytes(", 1, "stays: what is compared"),
    ("commands/src/tools/together_files.rs", "serialize::prepare(", 1, "stays: two films joined into a third"),
    ("commands/src/versions.rs", "project_bytes(", 1, "stays: the states of a film"),
    ("engine/src/carry/folder.rs", "project_bytes(", 1, "along: an archive"),
    ("engine/src/carry/package.rs", "project_value(", 1, "along: a package, a hand-off, an archive with its list"),
    ("engine/src/farm.rs", "project_bytes(", 1, "along: a job for another Mac"),
    ("views/src/files.rs", "save_project(", 1, "stays: a copy"),
];
#[test]
fn every_way_that_writes_a_film_is_decided_about() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    fn under(d: &Path, out: &mut Vec<PathBuf>) {
        std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !p.ends_with("tests")).for_each(|p| if p.is_dir() { under(&p, out) } else if p.extension().is_some_and(|e| e == "rs") { out.push(p) })
    }
    for c in ["commands", "engine", "views", "mcp", "pounce", "ui"] {
        let mut files = vec![];
        under(&root.join(c).join("src"), &mut files);
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            // (tests of the sources, at their end or in folders of their own, write what they like; a list of calls names them)
            let text = text.split("\n#[cfg(test)]\nmod ").next().unwrap_or_default();
            let name = format!("{c}/src/{}", f.strip_prefix(root.join(c).join("src")).unwrap().display());
            for call in ["project_bytes(", "project_value(", "serialize::prepare(", "save_project(", "plain_bytes(", "tree_bytes("] {
                let n = text.lines().filter(|l| !l.trim_start().starts_with("//") && l.contains(call)).count();
                if n > 0 {
                    seen.insert((name.clone(), call.into()), n);
                }
            }
        }
    }
    let known: BTreeMap<(String, String), usize> = WRITES.iter().map(|w| ((w.0.into(), w.1.into()), w.2)).collect();
    let apart: Vec<_> = seen.iter().filter(|(k, n)| known.get(*k) != Some(*n)).map(|x| format!("{x:?} (known: {:?})", known.get(x.0))).chain(known.keys().filter(|k| !seen.contains_key(*k)).map(|k| format!("{k:?} is gone"))).collect();
    assert!(apart.is_empty(), "what writes a film is in WRITES, with what it does about what the film draws with:\n{}", apart.join("\n"));
}
