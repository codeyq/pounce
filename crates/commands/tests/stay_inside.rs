//! Gate V-6, run 16 (target/scratch/review16-agent/agent-use-16.md): `media_ingest name="../../x"` copied outside of `to`. A name that becomes a part of a path is the name
//! of one folder or file; whatever text stands in a name, a label, a pattern with placeholders or in the things of a project, files are written where a
//! call says and nowhere else. Swept over the registry: every argument that is no path, of every tool that has to do with files.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat, save_image};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    /// Holds `in` (everything a call may be told) and `outside` (nobody's).
    root: PathBuf,
    clips: Vec<String>,
    title: String,
    media: String,
    home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn walk(d: &Path, out: &mut BTreeSet<String>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        out.insert(e.path().to_string_lossy().into_owned());
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            walk(&e.path(), out)
        }
    }
}
fn call(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:x", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    call(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
impl Rig {
    fn new(name: &str) -> Rig {
        let home = Home::new();
        let root = std::env::temp_dir().join(format!("pn-inside-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        ["in/media", "in/card", "in/out", "outside"].iter().for_each(|x| std::fs::create_dir_all(root.join(x)).unwrap());
        let root = root.canonicalize().unwrap();
        let px = (0..64 * 36).map(|i| [i as f32 / 2304.0, 0.3, 0.4, 1.0]).collect();
        save_image(&root.join("in/media/a.png"), &Image { w: 64, h: 36, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap();
        std::fs::write(root.join("in/card/C1.MOV"), vec![7u8; 4000]).unwrap();
        std::fs::write(root.join("in/media/l.cube"), "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
        std::fs::write(root.join("in/media/s.srt"), "1\n00:00:00,000 --> 00:00:01,000\none\n").unwrap();
        pn_media::write_wav(&root.join("in/media/t.wav"), 48_000, 1, 16, &vec![0.1; 48_000]).unwrap();
        let app = App::new(Engine::new());
        // (nothing is rendered)
        app.engine.exporter.close();
        ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]}));
        let m: Vec<Value> = ["a.png", "t.wav"].map(|f| ok(&app, "media_import", json!({"paths": [root.join("in/media").join(f)], "as_sequence": false}))["imported"][0]["id"].clone()).to_vec();
        let mut clips: Vec<String> = (0..2).map(|_| ok(&app, "place", json!({"source": {"media": m[0], "duration": "1s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
        clips.push(ok(&app, "place", json!({"source": {"media": m[1]}, "mode": "overwrite", "at": 0}))["audio"][0].as_str().unwrap().to_string());
        ok(&app, "place", json!({"source": {"media": m[0], "duration": "1s"}, "mode": "overwrite", "at": 0, "track": "V2"}));
        ok(&app, "grade_node", json!({"op": "add", "clip": clips[0]}));
        ok(&app, "subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 1}));
        let t = ok(&app, "title", json!({"op": "add", "text": "one", "at": 0, "dur": 1}));
        let title = t["clip"].as_str().or(t["clips"][0].as_str()).unwrap_or_else(|| panic!("{t}")).to_string();
        ok(&app, "project", json!({"op": "save_as", "path": root.join("in/film.pounce")}));
        let media = format!("media:{}", app.project().media.keys().next().unwrap());
        Rig { app, root, clips, title, media, home }
    }
    fn at(&self, f: &str) -> PathBuf {
        self.root.join("in").join(f)
    }
    /// A call of every tool that writes or reads files, as it is meant.
    fn recipes(&self) -> Vec<(&'static str, Value)> {
        let (a, o) = (|f: &str| self.at(&format!("media/{f}")), |f: &str| self.at(&format!("out/{f}")));
        let c = &self.clips;
        vec![
            ("media_ingest", json!({"paths": [self.at("card")], "to": self.at("out/copies")})),
            ("media_import", json!({"paths": [a("a.png")]})),
            ("media_relink", json!({"op": "auto", "folders": [self.at("media")]})),
            ("media_browse", json!({"op": "list", "path": self.at("media")})),
            ("media_browse", json!({"op": "luts"})),
            ("media_transcode", json!({"op": "start", "ids": [self.media], "to": o("tr")})),
            ("media_proxy", json!({"op": "generate", "ids": [self.media]})),
            ("media_set", json!({"op": "bin_create", "name": "B"})),
            ("media_set", json!({"op": "set", "ids": ["media:6"], "values": {"name": "n"}})),
            ("lut", json!({"op": "import", "paths": [a("l.cube")]})),
            ("lut", json!({"op": "export", "clip": c[0], "path": o("l.cube"), "overwrite": true})),
            ("lut", json!({"op": "info", "lut": a("l.cube")})),
            ("lut", json!({"op": "apply", "lut": a("l.cube"), "clips": [c[0]]})),
            ("lut", json!({"op": "remove", "paths": [support_dir().join("LUTs/l.cube")]})),
            ("grade", json!({"op": "save", "clip": c[0], "name": "n", "album": "al"})),
            ("grade", json!({"op": "cdl_export", "clips": [c[0]], "path": o("c.cdl"), "overwrite": true})),
            ("grade_version", json!({"op": "add", "clips": [c[0]], "name": "v"})),
            ("grade_group", json!({"op": "add", "clips": [c[0]], "name": "g"})),
            ("still", json!({"op": "grab", "clip": c[0], "name": "s", "album": "al"})),
            ("subtitle", json!({"op": "import_srt", "path": a("s.srt")})),
            ("subtitle", json!({"op": "export_srt", "path": o("s.srt"), "overwrite": true})),
            ("frame_save", json!({"op": "frame", "path": o("f.png"), "overwrite": true})),
            ("render", json!({"op": "add", "start": false})),
            ("render", json!({"op": "add", "start": false, "path": o("r.mov"), "overwrite": true})),
            ("render", json!({"op": "set", "job": "job:0", "values": {"location": o("jobs"), "file_name": "f"}})),
            ("render", json!({"op": "validate", "path": o("v.mov")})),
            ("interchange", json!({"op": "export", "format": "edl", "path": o("e.edl"), "overwrite": true})),
            ("interchange", json!({"op": "export", "format": "otiod", "path": o("e.otiod"), "overwrite": true})),
            ("interchange", json!({"op": "import", "path": o("e.edl"), "search": [self.at("media")]})),
            ("library", json!({"op": "save", "type": "fx:gaussian_blur", "name": "p"})),
            ("library", json!({"op": "duplicate", "keys": ["lut:builtin:alpine"], "folder": "F", "name": "x"})),
            ("project", json!({"op": "archive", "path": o("arch"), "media": false})),
            ("project", json!({"op": "autosave"})),
            ("project", json!({"op": "versions"})),
            ("project", json!({"op": "open", "path": self.at("film.pounce"), "version": "backup:1", "discard": true})),
            ("project_settings", json!({"op": "set", "values": {"name": "n"}})),
            ("timeline", json!({"op": "rename", "name": "t"})),
            ("track", json!({"op": "set", "track": "V1", "values": {"name": "x"}})),
            ("mask", json!({"op": "list"})),
            // (what is named by a text of its own, and lies in a folder of the library or of the call)
            ("macro", json!({"op": "set", "name": "m", "steps": [{"tool": "marker", "args": {"op": "list"}}]})),
            ("title", json!({"op": "template_save", "clip": self.title, "name": "t", "overwrite": true})),
            ("project_template", json!({"op": "save", "name": "n"})),
            ("project_template", json!({"op": "preset_save", "name": "n"})),
            ("render_preset", json!({"op": "save", "name": "x", "job": "job:0"})),
            ("recipe", json!({"op": "save", "recipe": {"recipe": 1, "id": "mine", "version": "1.0", "name": {"en": "Mine"}, "about": {"en": "Mine"}, "steps": [{"id": "a", "tool": "app_info", "args": {}}]}})),
            ("shared_bin", json!({"op": "create", "bin": "b"})),
            ("keywords", json!({"op": "apply", "ids": [self.media], "names": ["k"]})),
            ("report", json!({"op": "write", "list": "events", "path": o("e.csv"), "overwrite": true})),
            ("project_package", json!({"op": "archive", "path": o("pack")})),
            ("still_export", json!({"op": "times", "at": ["0f"], "folder": o("shots"), "name": "s", "overwrite": true})),
        ]
    }
    fn evil(&self) -> Vec<String> {
        let mut v: Vec<String> = ["../../evil17", "../evil17", "a/../../../evil17", "..", ".", "./evil17", ".evil17", "evil17/x", "evil17\\..\\x", "evil17:x", "  ../evil17", "evil17\u{0}x", "evil17\nx", "\u{2024}\u{2024}/evil17"].map(String::from).to_vec();
        v.push(self.root.join("outside/evil17").to_string_lossy().into_owned());
        v.push("evil17".repeat(60));
        v
    }
    /// Everything that could be reached and is nobody's to write: beside the work, beside the library, and where the test runs.
    fn elsewhere(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        walk(&self.root.join("outside"), &mut out);
        let here = std::env::current_dir().unwrap();
        let around: Vec<PathBuf> = [self.root.clone(), self.root.parent().unwrap().into(), self.home.path().parent().unwrap().into(), here.clone(), here.join(".."), here.join("../.."), "/".into()].to_vec();
        for d in around {
            let names = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path().to_string_lossy().into_owned());
            out.extend(names.filter(|n| n.contains("evil17") || Path::new(n).starts_with(&self.root)));
        }
        out
    }
    /// What lies in the library with that name, outside of the folders that are for names of people.
    fn in_library(&self) -> Vec<String> {
        let mut all = BTreeSet::new();
        walk(self.home.path(), &mut all);
        let named = ["Grades/", "LUTs/", "Autosave/", "Macros/", "Templates/", "Recipes/", "Settings Presets/", "Render Presets/", "Stills/"].map(|f| self.home.path().join(f).to_string_lossy().into_owned());
        let depth = |p: &str| p.matches('/').count();
        (all.into_iter())
            .filter(|p| p.contains("evil17"))
            // one folder (an album) deep at most, but for the folders of the LUT library
            .filter(|p| !named.iter().any(|n| p.starts_with(n.as_str()) && (n.ends_with("LUTs/") || depth(p) <= depth(n) + 1)))
            .collect()
    }
}
/// Every argument that is no path, with texts that lead away.
#[test]
fn a_text_that_is_no_path_leads_nowhere() {
    let r = Rig::new("sweep");
    let before = r.elsewhere();
    let mut n = 0;
    let path = |k: &str| ["path", "paths", "to", "also", "folders", "search", "volume", "folder"].contains(&k);
    for (tool, base) in r.recipes() {
        let schema = pn_commands::find(tool).unwrap().input_schema();
        let props = schema["properties"].as_object().unwrap().clone();
        let mut spots: Vec<(String, Option<String>)> = props.iter().filter(|(k, p)| !path(k) && *k != "op" && (p["type"] == "string" || p["type"] == "array" && p["items"]["type"] == "string")).map(|(k, _)| (k.clone(), None)).collect();
        if let Some(v) = base["values"].as_object() {
            spots.extend(v.keys().filter(|k| *k != "location").map(|k| ("values".to_string(), Some(k.clone()))))
        }
        // (a folder of the library is named by a path in it)
        spots.extend((tool == "library").then(|| ("folder".to_string(), None)));
        for (k, inner) in spots {
            for e in r.evil() {
                let mut a = base.clone();
                match &inner {
                    Some(x) => a[&k][x] = json!(e),
                    None if props.get(&k).is_some_and(|p| p["type"] == "array") => a[&k] = json!([e]),
                    None => a[&k] = json!(e),
                }
                let o = call(&r.app, tool, a.clone());
                n += 1;
                // what it says it writes lies where it was told, or in the library
                if let Ok(o) = &o {
                    for p in ["path", "image", "folder", "archived", "files"].iter().flat_map(|k| match &o[*k] {
                        Value::Array(v) => v.clone(),
                        v => vec![v.clone()],
                    }) {
                        let Some(p) = p.as_str().filter(|p| p.starts_with('/')) else { continue };
                        let plain = abs_path(p);
                        assert!(plain.starts_with(r.root.join("in")) || plain.starts_with(r.home.path()), "{tool} {a}: {o}");
                    }
                }
                if e.starts_with("../") {
                    assert_eq!(r.elsewhere(), before, "{tool} {a}: {o:?}");
                }
            }
            assert_eq!(r.elsewhere(), before, "{tool} {base} {k} {inner:?}");
            assert_eq!(r.in_library(), Vec::<String>::new(), "{tool} {base} {k} {inner:?}");
        }
        if tool == "project" && base["op"] == "open" {
            ok(&r.app, "project", json!({"op": "open", "path": r.at("film.pounce"), "discard": true}));
        }
    }
    assert!(n > 2500, "{n}");
}
/// What a project calls its things becomes the names of files: of archives, autosaves, exports, stills, saved grades and jobs.
#[test]
fn names_of_things_lead_nowhere() {
    for e in Rig::new("list").evil() {
        let r = Rig::new("names");
        let app = &r.app;
        let before = r.elsewhere();
        let media: Vec<String> = app.project().media.keys().map(|m| format!("media:{m}")).collect();
        // (some of them are refused as names, with a reason)
        for (tool, a) in [
            ("project_settings", json!({"op": "set", "values": {"name": e}})),
            ("timeline", json!({"op": "rename", "name": e})),
            ("edit", json!({"op": "rename", "clips": "all", "name": e})),
            ("track", json!({"op": "set", "track": "V1", "values": {"name": e}})),
            ("track", json!({"op": "set", "track": "V2", "values": {"name": e}})),
            ("media_set", json!({"op": "set", "ids": media, "values": {"name": e}})),
            ("render", json!({"op": "set", "job": "job:0", "values": {"location": r.at("out/jobs"), "file_name": "{timeline} {project} {preset}"}})),
        ] {
            let _ = call(app, tool, a);
        }
        let o = |f: &str| r.at("out").join(f);
        let mut wrote = vec![];
        for (tool, a) in [
            ("project", json!({"op": "archive", "path": o("arch")})),
            ("project", json!({"op": "autosave"})),
            ("still", json!({"op": "grab", "clip": r.clips[0]})),
            ("grade", json!({"op": "save", "clip": r.clips[0]})),
            ("interchange", json!({"op": "export", "format": "edl", "path": o("x.edl")})),
            ("interchange", json!({"op": "export", "format": "otio", "path": o("x.otio")})),
            ("interchange", json!({"op": "export", "format": "fcpxml", "path": o("x.fcpxml")})),
            ("render", json!({"op": "duplicate", "job": "job:0"})),
            ("render", json!({"op": "add", "start": false})),
        ] {
            let v = match call(app, tool, a.clone()) {
                Err(x) if tool == "render" && e.len() > 255 => {
                    assert!(format!("{x:#}").contains("file name is too long"), "{x:#}");
                    continue;
                }
                v => v.unwrap_or_else(|x| panic!("{e:?} {tool} {a}: {x:#}")),
            };
            for k in ["archived", "autosaved", "image", "path"] {
                if let Some(p) = v[k].as_str() {
                    wrote.push(p.to_string())
                }
            }
            assert_eq!(r.elsewhere(), before, "{e:?} {tool} {a}: {v}");
            assert_eq!(r.in_library(), Vec::<String>::new(), "{e:?} {tool} {a}");
        }
        for p in &wrote {
            let q = abs_path(p);
            assert!(q.starts_with(r.root.join("in")) || q.starts_with(r.home.path()), "{e:?}: {p}");
            assert!(file_name(p).len() < 256 && !file_name(p).starts_with('.'), "{e:?}: {p}");
        }
        assert!(wrote.len() >= 4, "{wrote:?}");
        // the archive has it, under one name, and opens
        let a = wrote.iter().find(|p| p.contains("/arch/")).unwrap();
        assert!(Path::new(a).is_file() && Path::new(a).parent() == Some(&o("arch")), "{a}");
        ok(app, "project", json!({"op": "open", "path": a, "discard": true}));
        // the jobs say where they write
        for j in ok(app, "job", json!({"op": "list"}))["jobs"].as_array().unwrap() {
            let p = abs_path(j["path"].as_str().unwrap());
            assert!(p.starts_with(r.home.path()) || p.parent() == Some(&o("jobs")), "{e:?}: {j}");
        }
    }
}
/// The case of the report, and what else a name may be.
#[test]
fn the_name_of_a_copy_is_one_folder() {
    let r = Rig::new("ingest");
    let before = r.elsewhere();
    let ingest = |n: &str| call(&r.app, "media_ingest", json!({"paths": [r.at("card")], "to": r.at("out/copies"), "name": n, "import": false}));
    for (n, why) in [
        ("../../x", "separator"), ("..", "above"), (".", "folder itself"), ("/tmp/x", "a path of its own"), ("~/x", "a path of its own"), ("a/b", "separator"), ("a\\b", "separator"), ("a:b", "separator"),
        (".hidden", "begins with a dot"), ("  ", "it is empty"), ("a\u{0}b", "cannot be seen"), ("a\nb", "cannot be seen"), (&"ä".repeat(100), "200 bytes"), ("...", "begins with a dot"),
    ] {
        let e = format!("{:#}", ingest(n).expect_err(n));
        assert!(e.contains("is not the name of one folder or file") && e.contains(why) && e.contains("Nothing was done"), "{n:?}: {e}");
        assert!(!r.at("out/copies").exists() && r.elsewhere() == before, "{n:?}");
    }
    // what people call their cards
    for n in ["Day 1", "A001", "第一天", "a.b", "x..y", "-x", "50% off", "ä"] {
        let o = ingest(n).unwrap_or_else(|e| panic!("{n}: {e:#}"));
        assert!(o["copied"] == 1 && r.at("out/copies").join(n).is_dir(), "{n}: {o}");
    }
    // the longest has room for its list and for a copy that is not finished
    let o = ingest(&"a".repeat(pn_base::MAX_PART)).unwrap();
    assert!(o["copied"] == 1, "{o}");
    assert!(ingest("").unwrap()["folder"].as_str().is_none_or(|f| f.ends_with("/card")));
}
/// Links in the library lead to what is somebody else's; what is no LUT does not come into it.
#[test]
fn the_library_of_luts_is_a_folder_of_luts() {
    let r = Rig::new("library");
    let theirs = r.root.join("outside/theirs.cube");
    std::fs::copy(r.at("media/l.cube"), &theirs).unwrap();
    let lib = support_dir().join("LUTs");
    std::fs::create_dir_all(&lib).unwrap();
    std::os::unix::fs::symlink(r.root.join("outside"), lib.join("link")).unwrap();
    let e = format!("{:#}", call(&r.app, "lut", json!({"op": "remove", "paths": [lib.join("link/theirs.cube")]})).unwrap_err());
    assert!(e.contains("behind a link") && theirs.is_file(), "{e}");
    std::fs::write(r.root.join("outside/secret.txt"), "secret").unwrap();
    let e = format!("{:#}", call(&r.app, "library", json!({"op": "duplicate", "keys": [format!("lut:{}", r.root.join("outside/secret.txt").display())]})).unwrap_err());
    assert!(e.contains("is not a LUT"), "{e}");
    // a name in the library, not a way out of it
    std::fs::copy(r.at("media/l.cube"), support_dir().join("beside.cube")).unwrap();
    std::fs::copy(r.at("media/l.cube"), lib.join("inside.cube")).unwrap();
    assert!(call(&r.app, "lut", json!({"op": "info", "lut": "../beside.cube"})).is_err());
    ok(&r.app, "lut", json!({"op": "info", "lut": "inside.cube"}));
    for f in ["../Grades", ".Removed", "a/../../x"] {
        assert!(call(&r.app, "library", json!({"op": "duplicate", "keys": ["lut:builtin:alpine"], "folder": f})).is_err(), "{f}");
    }
    ok(&r.app, "library", json!({"op": "duplicate", "keys": ["lut:builtin:alpine"], "folder": "mine/deep"}));
    assert!(lib.join("mine/deep/alpine.cube").is_file());
}
