//! b-mend35: where files of agents may go, and what nobody puts anywhere .
mod common;
use common::*;
use pn_commands::activity::{Gate, Op};
use pn_commands::rights::{self, Right};
use pn_commands::{App, Ctx};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

fn by(app: &Arc<App>, who: &str, tool: &str, a: Value) -> pn_base::Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
/// A project in `dir/Film` with a picture in it, and a folder that nobody has given.
fn start(name: &str) -> (Kit, PathBuf, PathBuf) {
    let k = empty(name);
    let (film, other) = (k.dir.join("Film"), k.dir.join("Other"));
    for d in [&film, &other] {
        std::fs::create_dir_all(d).unwrap();
    }
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [160, 90], "path": film.join("p.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [160, 90]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": "3f"}, "mode": "append"}));
    // (what Cargo starts gives its agents the folder that it builds in)
    k.app.with_cargo.store(false, Ordering::Relaxed);
    (k, film, other)
}
fn card(d: &Path) -> PathBuf {
    let c = d.join("Card");
    std::fs::create_dir_all(&c).unwrap();
    let px = vec![[0.5, 0.5, 0.5, 1.0]; 64 * 64];
    pn_media::save_image(&c.join("a.png"), &pn_media::Image { w: 64, h: 64, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    c
}
fn tree(d: &Path) -> Vec<String> {
    let mut v = vec![];
    let mut todo = vec![d.to_path_buf()];
    while let Some(x) = todo.pop() {
        for e in std::fs::read_dir(&x).into_iter().flatten().flatten() {
            v.push(e.path().strip_prefix(d).unwrap().display().to_string());
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                todo.push(e.path())
            }
        }
    }
    v.sort();
    v
}
/// Calls that write, each into the folder that is named.
fn calls(c: &Path, to: &Path) -> Vec<(&'static str, Value)> {
    vec![
        ("frame_save", json!({"op": "frame", "at": ["0"], "path": to.join("one.png")})),
        ("still_export", json!({"op": "times", "at": ["0f"], "folder": to.join("stills")})),
        ("media_ingest", json!({"paths": [c], "to": to, "name": "copied"})),
        ("media_manage", json!({"op": "clone", "paths": [c], "to": to, "name": "cloned"})),
        ("interchange", json!({"op": "export", "format": "fcpxml", "path": to.join("list.fcpxml")})),
        ("project", json!({"op": "save_copy", "path": to.join("copy.pounce")})),
        ("project_package", json!({"op": "write", "path": to.join("all.pouncepkg"), "media": "none"})),
        ("render", json!({"op": "add", "path": to.join("film.mxf"), "settings": {"codec": "dnxhr_lb", "audio": "none"}})),
        ("fx", json!({"op": "new", "to": to.join("Mine"), "name": "Mine"})),
        ("prefs", json!({"op": "keymap_export", "path": to.join("keys.json")})),
    ]
}
/// Into the folder of the project, and into folders that were given; anywhere else a person is asked, and without one it is refused and nothing is there.
#[test]
fn files_of_agents_go_where_they_were_given() {
    let (k, film, other) = start("mend35-given");
    let c = card(&k.dir);
    let linked = film.join("away");
    std::os::unix::fs::symlink(&other, &linked).unwrap();
    for to in [other.clone(), linked, film.join("../Other")] {
        for (tool, a) in calls(&c, &to) {
            let e = format!("{:#}", by(&k.app, "agent:t", tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a} was done unasked")));
            assert!(e.contains("write into") && e.contains("--allow place") || e.contains("has given it"), "{tool} {a}: {e}");
            assert_eq!(tree(&other), [""; 0], "{tool} {a}: {e}");
        }
    }
    // the folder that is named is one of its own, and the one that is made in it leads out: nothing foresees that, and what is made asks by itself
    for (tool, a) in [("media_ingest", json!({})), ("media_manage", json!({"op": "clone"}))] {
        let mut a = a;
        (a["paths"], a["to"], a["name"]) = (json!([c]), json!(film), json!("away"));
        assert!(rights::needed(&k.app, tool, &a).is_empty());
        let e = format!("{:#}", by(&k.app, "agent:t", tool, a).unwrap_err());
        assert!(e.contains("has given it") && tree(&other).is_empty(), "{tool}: {e}");
    }
    // what a person at a window would be asked about; what they type is nobody's question
    let needs = rights::needed(&k.app, "frame_save", &calls(&c, &other)[0].1);
    assert_eq!(needs.iter().map(|n| (n.0, n.1.to_string())).collect::<Vec<_>>(), [(Right::Place, other.display().to_string())]);
    for (tool, a) in calls(&c, &film) {
        let r = by(&k.app, "agent:t", tool, a.clone());
        assert!(r.is_ok() || tool == "prefs", "{tool} {a}: {:#}", r.unwrap_err());
    }
    // the folder for temporary files of this session
    let may = by(&k.app, "agent:t", "app_info", json!({"topic": "server"})).unwrap()["may"]["writes_into"].clone();
    let tmp = PathBuf::from(may[0].as_str().unwrap());
    assert!(tmp.starts_with(std::env::temp_dir()) && may.as_array().unwrap().contains(&json!(film)), "{may}");
    assert_eq!(tmp, std::env::temp_dir().join(format!("Pounce {}", std::process::id())), "a folder of this process alone");
    by(&k.app, "agent:t", "frame_save", json!({"op": "frame", "at": ["0"], "path": tmp.join("one.png")})).unwrap();
    // (its one file by its name, and the folder only when nothing else is in it: this path is an answer of the program)
    std::fs::remove_file(tmp.join("one.png")).unwrap();
    let _ = std::fs::remove_dir(&tmp);
    // given with the start of the session, or by the right to all of them
    by(&k.app, "cli", "frame_save", json!({"op": "frame", "at": ["0"], "path": other.join("typed.png")})).unwrap();
    k.app.allow("place").unwrap();
    by(&k.app, "agent:t", "frame_save", json!({"op": "frame", "at": ["0"], "path": other.join("allowed.png")})).unwrap();
    let mut made = tree(&other);
    made.retain(|f| f.ends_with(".png"));
    assert_eq!(made, ["allowed.png", "typed.png"]);
}
#[test]
fn a_folder_is_given_with_the_start_of_a_session() {
    let (k, _, other) = start("mend35-folders");
    let one = |f: &str| by(&k.app, "agent:t", "frame_save", json!({"op": "frame", "at": ["0"], "path": other.join(f)}));
    assert!(one("a.png").is_err());
    k.app.limit_session("", &format!("{}\n{}", k.dir.join("Film").display(), other.display())).unwrap();
    one("b.png").unwrap();
    assert_eq!(tree(&other), ["b.png"]);
}
/// The person at the window is asked about the folder, and what they say holds for this call.
#[test]
fn the_person_is_asked_about_a_folder() {
    struct Says(Arc<App>, std::sync::Mutex<Vec<String>>);
    impl Gate for Says {
        fn admit(&self, op: &Op, args: &Value, _: &(dyn Fn() -> bool + Sync)) -> pn_base::Result<()> {
            let n = rights::needed(&self.0, op.tool, args);
            self.1.lock().unwrap().extend(n.into_iter().filter(|n| n.0 == Right::Place).map(|n| n.1.to_string()));
            Ok(())
        }
    }
    let (k, _, other) = start("mend35-asked");
    let g = Arc::new(Says(k.app.clone(), Default::default()));
    k.app.activity.set_gate(Some(g.clone()));
    for f in ["a.png", "b.png"] {
        by(&k.app, "agent:t", "frame_save", json!({"op": "frame", "at": ["0"], "path": other.join(f)})).unwrap();
    }
    // a render goes on with it when it runs
    let j = by(&k.app, "agent:t", "render", json!({"op": "add", "path": other.join("film.mxf"), "settings": {"codec": "dnxhr_lb", "audio": "none"}})).unwrap();
    let r = by(&k.app, "agent:t", "job", json!({"op": "wait", "job": j["job"], "timeout": 60})).unwrap();
    assert_eq!(r["state"], "done", "{r}");
    k.app.activity.set_gate(None);
    assert_eq!(*g.1.lock().unwrap(), vec![other.display().to_string(); 3]);
    assert!(by(&k.app, "agent:t", "frame_save", json!({"op": "frame", "at": ["0"], "path": other.join("c.png")})).is_err());
}
/// Not even with every right, nor typed, nor by the name that a copy gets, nor by what is in it: places whose files run by themselves. (The home of this program is
/// another one: `whose_files_run`.)
#[test]
fn whose_files_run_in_another_home() {
    if std::env::var_os("MEND35_HOME").is_none() {
        return;
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    assert!(home.starts_with(env!("CARGO_TARGET_TMPDIR")));
    let (k, film, _) = start("mend35-runs");
    k.app.allow("all").unwrap();
    let c = card(&home);
    for (d, f) in [("Library/LaunchAgents", "a.plist"), ("LaunchAgents", "b.plist"), ("Free.ofx.bundle/Contents/MacOS", "Free.ofx"), (".git/hooks", "pre-commit")] {
        std::fs::create_dir_all(c.join(d)).unwrap();
        std::fs::write(c.join(d).join(f), "x").unwrap();
    }
    for d in ["Library/LaunchAgents", "Library/Audio", ".config", "Applications", "Movies"] {
        std::fs::create_dir_all(home.join(d)).unwrap();
    }
    std::os::unix::fs::symlink(home.join("Library"), film.join("lib")).unwrap();
    let before = tree(&home);
    for who in ["agent:t", "cli"] {
        for to in [home.join("Library/LaunchAgents"), home.join("library/LAUNCHAGENTS"), home.join("Library/Scripts"), home.join(".config"), home.join("Applications"), film.join("lib/LaunchAgents"), home.join("Movies/Free.app/Contents"), home.join("Movies/film/.git/hooks")] {
            for (tool, a) in calls(&c, &to) {
                assert!(by(&k.app, who, tool, a.clone()).is_err(), "{who}: {tool} {a}");
                assert_eq!(tree(&home), before, "{who}: {tool} {a}");
            }
        }
        // by its name
        for (tool, mut a) in [("media_ingest", json!({})), ("media_manage", json!({"op": "clone"}))] {
            for (to, name) in [(home.clone(), "Library"), (home.join("Library"), "LaunchAgents"), (home.clone(), ".config")] {
                (a["paths"], a["to"], a["name"]) = (json!([c.join("LaunchAgents")]), json!(to), json!(name));
                let r = by(&k.app, who, tool, a.clone());
                assert!(r.is_err(), "{who}: {tool} {a}: {r:?}");
                assert_eq!(tree(&home), before, "{who}: {tool} {a}");
            }
        }
        // a program in a folder is left out, and that is said; the picture is copied
        let r = by(&k.app, who, "media_ingest", json!({"paths": [c], "to": film, "name": who.replace(':', "-")})).unwrap();
        assert!(r["failed"].to_string().contains("Free.ofx"), "{r}");
        let t = tree(&film.join(who.replace(':', "-")));
        assert!(t.iter().any(|f| f.ends_with("a.png")) && !t.iter().any(|f| f.contains("Free.ofx")), "{t:?}");
    }
    // the person in the window may
    by(&k.app, "person", "frame_save", json!({"op": "frame", "at": ["0"], "path": home.join("Library/Audio/one.png")})).unwrap();
    assert!(home.join("Library/Audio/one.png").exists());
    // (also what is made behind the call)
    let j = by(&k.app, "person", "render", json!({"op": "add", "path": home.join("Library/Audio/film.mxf"), "settings": {"codec": "dnxhr_lb", "audio": "none"}})).unwrap();
    let r = by(&k.app, "cli", "job", json!({"op": "wait", "job": j["job"], "timeout": 60})).unwrap();
    assert_eq!(r["state"], "done", "{r}");
}
#[test]
fn whose_files_run() {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend35-home-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "whose_files_run_in_another_home", "--test-threads=1"]).env("MEND35_HOME", "1").env("HOME", &home).output().unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    assert!(o.status.success(), "{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}
/// A folder of plug-ins is the person's to take away.
#[test]
fn a_folder_of_plug_ins_is_taken_away_by_the_person() {
    let k = empty("mend35-plugs");
    let d = k.dir.join("Looks");
    std::fs::create_dir_all(&d).unwrap();
    by(&k.app, "person", "openfx", json!({"op": "folders", "folders": [d]})).unwrap();
    let e = by(&k.app, "agent:t", "openfx", json!({"op": "folders", "folders": []})).unwrap_err();
    assert!(format!("{e:#}").contains("takes a folder of plug-ins away"), "{e:#}");
    assert_eq!(by(&k.app, "agent:t", "openfx", json!({"op": "folders"})).unwrap()["added"], json!([d]));
    by(&k.app, "person", "openfx", json!({"op": "folders", "folders": []})).unwrap();
}
