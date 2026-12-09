//! Kept states of a film in a folder that a service keeps in step (`pn_model::synced`): what this version writes there, those before it read, and the other way round. `POUNCE_REL060`, `POUNCE_REL070`: the
//! programs of 0.6.0 and 0.7.0. The service is a few lines of this test; nothing is sent anywhere.
mod common;
mod releases;
use common::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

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
    v.retain(|k, _| !k.ends_with(".lock"));
    v
}
/// What is on one of them is on the other one; where both have written a file, the second one's is a copy beside it.
fn in_step(a: &Path, b: &Path) {
    let (x, y) = (files(a), files(b));
    let put = |d: &Path, n: &str, b: &[u8]| {
        std::fs::create_dir_all(d.join(n).parent().unwrap()).unwrap();
        std::fs::write(d.join(n), b).unwrap()
    };
    for k in x.keys().chain(y.keys()).collect::<BTreeSet<_>>() {
        match (x.get(k), y.get(k)) {
            (Some(p), Some(q)) if p != q => {
                let (stem, ext) = k.rsplit_once('.').unwrap_or((k, ""));
                [a, b].iter().for_each(|d| put(d, &format!("{stem} (Bo's conflicted copy 2026-12-08).{ext}"), q));
                put(b, k, p)
            }
            (Some(p), None) => put(b, k, p),
            (None, Some(q)) => put(a, k, q),
            _ => {}
        }
    }
}
fn me(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// The folders of two Macs with one film, as it was when they parted.
fn two(name: &str) -> (Kit, Kit, [PathBuf; 2]) {
    let a = empty(name);
    let macs = ["a", "b"].map(|m| a.dir.join(m));
    macs.iter().for_each(|m| std::fs::create_dir_all(m.join(".stfolder")).unwrap());
    let f = macs[0].join("Film.pounce");
    a.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": f}));
    a.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    a.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "25f"}, "mode": "append"}));
    a.ok("project", json!({"op": "save"}));
    a.ok("project", json!({"op": "close"}));
    in_step(&macs[0], &macs[1]);
    let b = Kit { app: App::new(Engine::new()), dir: a.dir.clone() };
    (a, b, macs)
}
fn marks(p: &pn_model::Project) -> BTreeSet<String> {
    p.sequences.values().flat_map(|s| &s.markers).map(|m| m.name.clone()).collect()
}
/// Both are offline, and each opens, changes and saves the film six times; then an older Pounce joins the two.
#[test]
fn versions_before_join_what_this_one_wrote() {
    for (var, name) in [("POUNCE_REL060", "0.6.0"), ("POUNCE_REL070", "0.7.0")] {
        let Some(build) = releases::release(var) else { continue };
        let (a, b, macs) = two(&format!("m71-cloud-{name}"));
        for i in 0..6 {
            for (k, f, n) in [(&a, 0, "a"), (&b, 1, "b")] {
                me(k, "project", json!({"op": "open", "path": macs[f].join("Film.pounce")}));
                me(k, "marker", json!({"op": "add", "at": format!("{}f", i + 10 * f), "name": format!("{n}{i}")}));
                me(k, "project", json!({"op": "save"}));
            }
        }
        for k in [&a, &b] {
            k.ok("project", json!({"op": "close"}));
        }
        in_step(&macs[0], &macs[1]);
        let mut calls = vec![("project", json!({"op": "open", "path": macs[0].join("Film.pounce")})), ("marker", json!({"op": "add", "at": "24f", "name": "old"})), ("project", json!({"op": "save"}))];
        // (0.6.0 joins nothing: it opens and saves the film, and the two are joined here)
        if name == "0.7.0" {
            calls.insert(1, ("collab", json!({"op": "cloud", "step": "join"})))
        }
        let o = releases::run(&build, &a.dir.join("home"), &calls);
        releases::all_well(name, &o, calls.len());
        assert!(name != "0.7.0" || o[1]["joined"][0]["done"] == true, "{name}: {o:?}");
        me(&a, "project", json!({"op": "open", "path": macs[0].join("Film.pounce")}));
        if name == "0.6.0" {
            let o = a.ok("collab", json!({"op": "cloud", "step": "join"}));
            assert!(o["joined"][0]["done"] == true, "{name}: {o}");
        }
        let m = marks(&a.p());
        assert!(m.contains("old"), "{name}: {m:?}");
        assert!((0..6).all(|i| m.contains(&format!("a{i}")) && m.contains(&format!("b{i}"))), "{name}: {m:?}");
    }
}
/// And this one joins what an older one wrote in the same folder, between saves of its own.
#[test]
fn this_one_joins_what_versions_before_wrote() {
    let Some(build) = releases::release("POUNCE_REL070") else { return };
    let (a, b, macs) = two("m71-cloud-mixed");
    for i in 0..3 {
        for (k, f, n) in [(&a, 0, "a"), (&b, 1, "b")] {
            me(k, "project", json!({"op": "open", "path": macs[f].join("Film.pounce")}));
            me(k, "marker", json!({"op": "add", "at": format!("{}f", i + 10 * f), "name": format!("{n}{i}")}));
            me(k, "project", json!({"op": "save"}));
            k.ok("project", json!({"op": "close"}));
        }
        let calls = [("project", json!({"op": "open", "path": macs[1].join("Film.pounce")})), ("marker", json!({"op": "add", "at": format!("{}f", 20 + i), "name": format!("old{i}")})), ("project", json!({"op": "save"}))];
        releases::all_well("0.7.0", &releases::run(&build, &a.dir.join("home"), &calls), calls.len());
    }
    in_step(&macs[0], &macs[1]);
    me(&a, "project", json!({"op": "open", "path": macs[0].join("Film.pounce")}));
    let o = a.ok("collab", json!({"op": "cloud", "step": "join"}));
    let m = marks(&a.p());
    assert!(o["joined"][0]["done"] == true && (0..3).all(|i| ["a", "b", "old"].iter().all(|n| m.contains(&format!("{n}{i}")))), "{o} {m:?}");
}
