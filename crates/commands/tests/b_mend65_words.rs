//! What else a film of somebody else, or whoever writes into a shared folder, could have shown to others: the words of a file of this Mac as those of a title, and a file that a link
//! called "cut.mp4" leads to as a version of the film.
mod common;
use common::*;
use pn_base::*;
use serde_json::json;
use std::path::PathBuf;

const SECRET: &str = "the secret of this mac";
fn key(k: &Kit) -> PathBuf {
    let f = k.dir.join("id_ed25519");
    std::fs::write(&f, format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{SECRET}\n")).unwrap();
    f
}
#[test]
fn a_title_is_filled_from_a_table() {
    let k = empty("mend65-title");
    let (secret, table, film) = (key(&k), k.dir.join("names.csv"), k.dir.join("Film.pounce"));
    std::fs::write(&table, "Name,Role\nAnn,Pilot\n").unwrap();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": film}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    k.ok("title", json!({"op": "from_csv", "path": table, "mapping": {"text": "{Name}"}, "at": 0, "dur": 2}));
    std::fs::write(&table, "Name,Role\nBea,Pilot\n").unwrap();
    k.ok("title", json!({"op": "data_update"}));
    let words = || k.p().active().unwrap().tracks().flat_map(|t| &t.clips).map(|c| c.gen_params.text("text").to_string()).collect::<Vec<_>>().join(" ");
    assert_eq!(words(), "Bea");
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "close"}));
    // somebody else writes it: the table is the key, whose first line is the name of its one column
    let t = std::fs::read_to_string(&film).unwrap();
    let t = t.replace(&*table.to_string_lossy(), &secret.to_string_lossy()).replace("{Name}", "{-----BEGIN OPENSSH PRIVATE KEY-----}");
    std::fs::write(&film, t).unwrap();
    k.ok("project", json!({"op": "open", "path": film}));
    let o = k.run("title", json!({"op": "data_update"}));
    assert!(!words().contains(SECRET), "{o:?}");
    let o = o.map_or_else(|e| format!("{e:#}"), |o| o.to_string());
    assert!(o.contains("is no table by its name"), "{o}");
}
#[test]
fn a_version_of_the_film_is_a_movie() {
    let Some(m) = movie() else { return };
    let k = empty("mend65-version");
    let secret = key(&k);
    let (shared, review) = (k.dir.join("Shared"), k.dir.join("Review"));
    for d in [&shared, &review] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::os::unix::fs::symlink(&secret, shared.join("cut.mp4")).unwrap();
    std::os::unix::fs::symlink(&m, shared.join("right.mov")).unwrap();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": k.dir.join("Film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    for f in [shared.join("cut.mp4"), secret.clone()] {
        for a in [json!({"op": "sync", "folder": review, "movie": [f]}), json!({"op": "publish", "path": review.join("page.html"), "movie": [f]}), json!({"op": "publish", "path": review.join("page.html"), "movie": [f], "embed": false})] {
            let e = k.no("review", a.clone());
            assert!(e.contains("is no movie") || e.contains("a browser does not play"), "{a}: {e}");
        }
    }
    assert_eq!(std::fs::read_dir(&review).unwrap().count(), 0);
    // a link to one is one
    k.ok("review", json!({"op": "sync", "folder": review, "movie": [shared.join("right.mov")]}));
    assert!(review.join("right.mov").is_file());
}
