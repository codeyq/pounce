//! collab-cloud: a film in a folder that a service keeps in step, by what such services do to files. The service here is a few lines of this test: two folders, which it makes
//! alike; files that lie in the cloud, come late or in part, and copies where both wrote at once. Nothing is sent anywhere.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::load_project;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Files in a folder, by their names in it.
fn files(d: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, d: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            match std::fs::symlink_metadata(&p) {
                Ok(m) if m.is_dir() => walk(root, &p, out),
                Ok(m) if m.is_file() => drop(out.insert(p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap_or_default())),
                _ => {}
            }
        }
    }
    let mut v = BTreeMap::new();
    walk(d, d, &mut v);
    v.retain(|k, _| !k.ends_with(".lock") && !k.contains(".tmp"));
    v
}
/// A service that keeps two folders alike.
struct Service {
    macs: [PathBuf; 2],
    last: BTreeMap<String, Vec<u8>>,
}
impl Service {
    fn put(d: &Path, name: &str, b: &[u8]) {
        let f = d.join(name);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        let tmp = f.with_extension("service.tmp");
        std::fs::write(&tmp, b).unwrap();
        std::fs::rename(&tmp, &f).unwrap();
    }
    /// What one wrote the other one gets. Where both did, the first one's stays, and the other one's is a copy beside it on both. The names of those.
    fn sync(&mut self) -> Vec<String> {
        let [a, b] = [files(&self.macs[0]), files(&self.macs[1])];
        let mut copies = vec![];
        for k in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            let (x, y, was) = (a.get(k), b.get(k), self.last.get(k));
            match (x, y) {
                _ if x == y => {}
                (Some(x), _) if y == was => Service::put(&self.macs[1], k, x),
                (_, Some(y)) if x == was => Service::put(&self.macs[0], k, y),
                (Some(x), Some(y)) => {
                    let (stem, ext) = k.rsplit_once('.').unwrap_or((k, ""));
                    let name = format!("{stem} (Bo's conflicted copy 2026-12-07).{ext}");
                    for m in &self.macs {
                        Service::put(m, &name, y)
                    }
                    Service::put(&self.macs[1], k, x);
                    copies.push(name)
                }
                _ => {}
            }
        }
        self.last = files(&self.macs[0]);
        copies
    }
}
struct Two {
    a: Kit,
    b: Kit,
    svc: Service,
}
fn dump(p: &Project) -> BTreeMap<String, String> {
    let mut d = BTreeMap::new();
    for s in p.sequences.values() {
        for m in &s.markers {
            d.insert(format!("marker {}", m.name), m.note.clone());
        }
        for c in s.video.iter().flat_map(|t| &t.clips) {
            d.insert(format!("clip {}", c.name), format!("{} {}", s.rate.to_frame_round(c.start), c.video.float(schemas::clip_video(), "opacity", Time::ZERO)));
        }
    }
    d
}
impl Two {
    fn new(name: &str, media: bool) -> Option<Two> {
        let a = empty(name);
        let macs = ["a", "b"].map(|m| a.dir.join(m));
        for m in &macs {
            std::fs::create_dir_all(m.join(".stfolder")).unwrap();
        }
        a.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": macs[0].join("Film.pounce")}));
        a.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
        for i in 0..3 {
            let o = a.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "25f"}, "mode": "append"}));
            a.ok("edit", json!({"op": "rename", "clips": [o["video"][0]], "name": format!("c{i}")}));
        }
        if media {
            std::fs::create_dir_all(macs[0].join("Media")).unwrap();
            for (n, f) in [("A001.mov", movie()?), ("B001.mp4", movie2()?)] {
                std::fs::copy(f, macs[0].join("Media").join(n)).unwrap();
                a.ok("media_import", json!({"paths": [macs[0].join("Media").join(n)]}));
            }
        }
        a.ok("project", json!({"op": "save"}));
        let mut svc = Service { macs, last: BTreeMap::new() };
        svc.sync();
        let b = Kit { app: App::new(Engine::new()), dir: a.dir.clone() };
        b.ok("project", json!({"op": "open", "path": svc.macs[1].join("Film.pounce")}));
        Some(Two { a, b, svc })
    }
}
fn id(k: &Kit, name: &str) -> String {
    format!("clip:{}", k.p().active().unwrap().video[0].clips.iter().find(|c| c.name == name).unwrap().id)
}
fn opacity(k: &Kit, name: &str, v: i64) {
    k.ok("param_set", json!({"target": id(k, name), "values": {"opacity": v}}));
}
fn mark(k: &Kit, name: &str) {
    k.ok("marker", json!({"op": "add", "at": "10f", "name": name}));
}
fn save(k: &Kit) {
    k.ok("project", json!({"op": "save"}));
}
fn cloud(k: &Kit, more: Value) -> Value {
    let mut a = json!({"op": "cloud"});
    for (x, v) in more.as_object().unwrap() {
        a[x] = v.clone()
    }
    k.ok("collab", a)
}
fn step<'a>(o: &'a Value, name: &str) -> Option<&'a Value> {
    o["steps"].as_array().unwrap().iter().find(|s| s["step"] == name)
}
/// Both work without a network and save again and again; the service makes a copy of the film; it is one film again, and nobody's work is lost.
#[test]
fn two_who_wrote_at_once_have_one_film_again() {
    let mut t = Two::new("cloud-copies", false).unwrap();
    let o = cloud(&t.a, json!({}));
    assert!(o["kept_by"] == "Syncthing" && o["copies"] == json!([]) && step(&o, "join").is_none(), "{o}");
    // more saves than older states are kept of, and edits that give no number: where they parted is known all the same
    for i in 0..9 {
        opacity(&t.a, "c0", 10 + i);
        save(&t.a);
        opacity(&t.b, "c1", 50 + i);
        save(&t.b);
    }
    mark(&t.a, "of a");
    save(&t.a);
    mark(&t.b, "of b");
    t.b.ok("edit", json!({"op": "delete", "clips": [id(&t.b, "c2")]}));
    save(&t.b);
    let copies = t.svc.sync();
    let film: Vec<&String> = copies.iter().filter(|c| c.starts_with("Film (")).collect();
    assert_eq!(film.len(), 1, "{copies:?}");
    // on the first Mac: the copy is found, and what it costs and needs is said
    let o = cloud(&t.a, json!({}));
    let s = step(&o, "join").unwrap_or_else(|| panic!("{o}"));
    assert!(s["bytes"] == 0 && s["needs"].as_str().unwrap().contains("nothing") && s["offline"].as_str().unwrap().contains("it works") && s["call"]["tool"] == "collab", "{s}");
    assert_eq!((o["copies"].as_array().unwrap().len(), &o["copies"][0]["joined"]), (1, &json!(false)), "{o}");
    let o = cloud(&t.a, json!({"step": "join"}));
    assert!(o["joined"][0]["done"] == true, "{o}");
    let d = dump(&t.a.p());
    assert_eq!(d.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(), ["clip c0=0 18", "clip c1=25 58", "marker of a=", "marker of b="], "what both did, and nothing of it decided by chance");
    // one step, and once
    let last = t.a.app.engine.doc.history().pop().unwrap();
    assert_eq!(last.label, "Bring in a copy");
    let o = cloud(&t.a, json!({}));
    assert!(o["copies"][0]["joined"] == true && step(&o, "join").is_none(), "{o}");
    assert_eq!(cloud(&t.a, json!({"step": "join"}))["joined"], json!([]));
    save(&t.a);
    t.svc.sync();
    // on the second Mac the film is another one now than the one that is open there: the same way
    let e = t.b.no("project", json!({"op": "save"}));
    assert!(e.contains("changed on disk"), "{e}");
    let o = cloud(&t.b, json!({}));
    assert!(o["copies"].as_array().unwrap().iter().any(|c| c["is_the_film"] == true) && step(&o, "join").is_some(), "{o}");
    let o = cloud(&t.b, json!({"step": "join"}));
    assert!(o["joined"].as_array().unwrap().iter().all(|j| j["done"] == true), "{o}");
    assert_eq!(dump(&t.b.p()), d);
    t.b.app.call(&Ctx { actor: "person", ..Ctx::none() }, "project", json!({"op": "save", "overwrite": true})).unwrap();
    assert!(t.svc.sync().iter().all(|c| !c.starts_with("Film (")), "nobody wrote at once any more");
    t.a.ok("project", json!({"op": "open", "path": t.svc.macs[0].join("Film.pounce")}));
    assert_eq!(dump(&t.a.p()), d);
    let p = load_project(&t.svc.macs[0].join("Film.pounce")).unwrap();
    assert!(validate::validate(&p).is_empty() && p.foreign.repairs().is_empty());
    // and they go on: from there they part again
    opacity(&t.a, "c0", 77);
    save(&t.a);
    mark(&t.b, "later");
    save(&t.b);
    t.svc.sync();
    cloud(&t.a, json!({"step": "join"}));
    let d = dump(&t.a.p());
    assert!(d["clip c0"] == "0 77" && d.contains_key("marker later"), "{d:?}");
}
/// What both changed is told, and nothing is done until somebody decides; what loses is kept.
#[test]
fn what_both_changed_is_decided_by_somebody() {
    let mut t = Two::new("cloud-both", false).unwrap();
    opacity(&t.a, "c0", 11);
    mark(&t.a, "of a");
    save(&t.a);
    opacity(&t.b, "c0", 22);
    mark(&t.b, "of b");
    save(&t.b);
    t.svc.sync();
    let before = dump(&t.a.p());
    let o = cloud(&t.a, json!({"step": "join"}));
    let j = &o["joined"][0];
    assert!(j["done"] == false && j["conflicts"].as_array().unwrap().len() == 1 && dump(&t.a.p()) == before, "{o}");
    let key = j["conflicts"][0]["key"].as_str().unwrap().to_string();
    let o = cloud(&t.a, json!({"step": "join", "resolve": {key: "theirs"}}));
    assert!(o["joined"][0]["done"] == true && dump(&t.a.p())["clip c0"] == "0 22" && dump(&t.a.p()).contains_key("marker of a"), "{o}");
    assert!(t.a.no("collab", json!({"op": "cloud", "step": "join", "copy": "/etc/hosts"})).contains("is no copy of this film"));
    // a copy that is still on its way is left alone
    let copy = t.svc.macs[0].join("Film (Bo's conflicted copy 2026-12-07).pounce");
    let b = std::fs::read(&copy).unwrap();
    std::fs::write(&copy, &b[..b.len() / 2]).unwrap();
    let before = dump(&t.a.p());
    let o = cloud(&t.a, json!({}));
    assert!(o["copies"][0]["state"].as_str().unwrap().contains("not all here yet") && step(&o, "join").is_none(), "{o}");
    let o = cloud(&t.a, json!({"step": "join"}));
    assert!(o["joined"][0]["done"] == false && dump(&t.a.p()) == before, "{o}");
    // one of which nobody knows where it parted is not joined by guessing
    std::fs::write(&copy, &b).unwrap();
    opacity(&t.a, "c1", 5);
    for d in [pn_model::synced::bases(&t.svc.macs[0].join("Film.pounce"))] {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            std::fs::remove_file(e.path()).unwrap()
        }
    }
    for p in pn_commands::versions::points(&t.a.p()) {
        let _ = std::fs::remove_file(p.path);
    }
    std::fs::write(&copy, String::from_utf8(b).unwrap().replace("\"of b\"", "\"of b2\"")).unwrap();
    let o = cloud(&t.a, json!({"step": "join"}));
    assert!(o["joined"][0]["done"] == false && o["joined"][0]["note"].as_str().unwrap().contains("parted is not known"), "{o}");
}
/// Files that lie in the cloud, that are on their way, and that only this Mac has.
#[test]
fn files_in_the_cloud_on_their_way_and_only_here() {
    let Some(mut t) = Two::new("cloud-files", true) else { return };
    let (a, b) = (t.svc.macs[0].clone(), t.svc.macs[1].clone());
    // the second Mac: the film came before its recordings
    let m = b.join("Media/A001.mov");
    let whole = std::fs::read(a.join("Media/A001.mov")).unwrap();
    std::fs::remove_file(&m).unwrap();
    let k = &t.b;
    let offline = |k: &Kit| k.p().media.values().find(|m| m.name == "A001.mov").unwrap().offline;
    let o = cloud(k, json!({}));
    assert!(o["not_here"]["files"] == 1 && o["coming"]["files"] == 0, "{o}");
    k.app.engine.doc.refresh_offline();
    assert!(offline(k));
    // half of it
    std::fs::write(&m, &whole[..whole.len() / 2]).unwrap();
    let o = cloud(k, json!({}));
    assert!(o["coming"]["files"] == 1 && o["coming"]["bytes"] == whole.len() && o["not_here"]["files"] == 0, "{o}");
    // all of it: it is there without a word
    std::fs::write(&m, &whole).unwrap();
    let t0 = Instant::now();
    while offline(k) {
        k.app.engine.doc.refresh_offline();
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(50))
    }
    let o = cloud(k, json!({}));
    assert!(o["coming"]["files"] == 0 && o["not_here"]["files"] == 0 && step(&o, "bring").is_none(), "{o}");
    // two that the system has put into the cloud
    let far: Vec<PathBuf> = ["A001.mov", "B001.mp4"].map(|n| b.join("Media").join(n)).to_vec();
    let bytes: u64 = far.iter().map(|f| std::fs::metadata(f).unwrap().len()).sum();
    pn_model::synced::lie_in_the_cloud(&far);
    let o = cloud(k, json!({}));
    let s = step(&o, "bring").unwrap_or_else(|| panic!("{o}"));
    assert!(o["in_the_cloud"]["files"] == 2 && s["bytes"] == bytes && s["costs"].as_str().unwrap().contains("over the network") && s["needs"].as_str().unwrap().contains("the network") && s["offline"].as_str().unwrap().contains("stay in the cloud"), "{o}");
    // a call that does not say what it costs fetches nothing
    for b in [json!({}), json!({"bytes": 1})] {
        let mut a = json!({"op": "cloud", "step": "bring"});
        if let Some(n) = b.get("bytes") {
            a["bytes"] = n.clone()
        }
        let e = k.no("collab", a);
        assert!(e.contains(&format!("bytes={bytes}")) && e.contains("Nothing was fetched"), "{e}");
    }
    // without a network: it is said, and nothing waits for ever
    pn_commands::cloud::PATIENCE.store(700, Ordering::Relaxed);
    let t0 = Instant::now();
    let late = || t0.elapsed() > Duration::from_secs(10);
    let o = k.run_as(&Ctx { actor: "person", cancelled: &late, ..Ctx::none() }, "collab", json!({"op": "cloud", "step": "bring", "bytes": bytes})).unwrap();
    assert!(o["brought"] == 0 && o["still_in_the_cloud"] == 2 && o["note"].as_str().unwrap().contains("network may be away") && t0.elapsed() < Duration::from_secs(10), "{o}");
    // one comes, and then the other one
    let l = far.clone();
    let h = std::thread::spawn(move || {
        for n in 1..=2 {
            std::thread::sleep(Duration::from_millis(400));
            pn_model::synced::lie_in_the_cloud(&l[n..])
        }
    });
    let o = cloud(k, json!({"step": "bring", "bytes": bytes}));
    h.join().unwrap();
    assert!(o["brought"] == 2 && o["bytes"] == bytes && o["still_in_the_cloud"].is_null(), "{o}");
    pn_commands::cloud::PATIENCE.store(120_000, Ordering::Relaxed);
    // a recording that lies elsewhere: the others do not have it
    let own = t.b.dir.join("elsewhere.mov");
    std::fs::copy(movie().unwrap(), &own).unwrap();
    t.b.ok("media_import", json!({"paths": [own]}));
    let o = cloud(&t.b, json!({}));
    let s = step(&o, "gather").unwrap_or_else(|| panic!("{o}"));
    assert!(o["only_here"]["files"] == 1 && s["bytes"] == std::fs::metadata(&own).unwrap().len(), "{o}");
    // every step says what it needs, what it costs and what happens without a network; and what is called is there
    for s in o["steps"].as_array().unwrap() {
        for k in ["does", "needs", "costs", "offline"] {
            assert!(s[k].as_str().is_some_and(|t| t.len() > 3), "{s}");
        }
        let (tool, args) = (s["call"]["tool"].as_str().unwrap(), &s["call"]["args"]);
        assert!(pn_commands::find(tool).is_some_and(|d| d.ops.contains(&args["op"].as_str().unwrap())), "{s}");
    }
    let names: Vec<&str> = o["steps"].as_array().unwrap().iter().map(|s| s["step"].as_str().unwrap()).collect();
    assert_eq!(names, ["gather", "hand_off", "page"], "{o}");
    // the page, with a movie that is rendered already: it lies in the folder, and the other Mac has it
    let mut page = step(&o, "page").unwrap()["call"]["args"].clone();
    page["movie"] = json!([b.join("Media/B001.mp4")]);
    t.b.ok("review", page);
    // the hand-off: a package with proxies alone
    let hand = step(&o, "hand_off").unwrap()["call"]["args"].clone();
    t.b.ok("project_package", hand);
    t.svc.sync();
    assert!(a.join("Film review.html").is_file() && a.join("Film.pouncepkg").is_file());
    // a film in no such folder says so, and one that has no file
    t.b.ok("project", json!({"op": "new", "name": "Elsewhere"}));
    assert!(t.b.no("collab", json!({"op": "cloud"})).contains("has no file yet"));
    t.b.ok("project", json!({"op": "save_as", "path": t.b.dir.join("plain.pounce")}));
    let o = cloud(&t.b, json!({}));
    assert!(o["kept_by"].is_null() && o["warning"].is_string() && o["steps"] == json!([]), "{o}");
}
/// Sharing in such a folder is told for what it is.
#[test]
fn sharing_in_a_folder_that_is_kept_in_step() {
    let t = Two::new("cloud-shared", false).unwrap();
    let o = t.a.ok("collab", json!({"op": "share", "name": "Ann"}));
    assert!(o["warning"].as_str().unwrap().contains("Syncthing"), "{o}");
    assert!(cloud(&t.a, json!({}))["warning"].as_str().unwrap().contains("is shared"));
}
