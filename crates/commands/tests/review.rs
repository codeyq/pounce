//! Comments: made, answered, resolved, drawn, carried away and back, as markers, as a page.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;

fn kit(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "R", "rate": "25", "size": [320, 180], "discard": true}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "100f"}, "mode": "append"}));
    k
}
fn comments(k: &Kit) -> Vec<Comment> {
    k.p().active().unwrap().comments.clone()
}
#[test]
fn comments_are_edits_like_others() {
    let k = kit("comments");
    let before = k.p();
    let r = k.ok("review", json!({"op": "add", "at": "20f", "text": " darker ", "shapes": [{"kind": "arrow", "points": [[0.1, 0.1], [0.5, 0.5]]}]}));
    let id = r["id"].as_str().unwrap().to_string();
    assert!(r["diff"].to_string().contains("darker"), "the change is told: {r}");
    k.ok("review", json!({"op": "reply", "id": id, "text": "done", "author": "Li"}));
    k.ok("review", json!({"op": "add", "at": "5f", "text": "first", "author": "Wang"}));
    let c = comments(&k);
    assert_eq!((c.len(), c[0].text.as_str(), c[1].text.as_str(), c[1].author.as_str(), c[1].replies.len()), (2, "first", "darker", "t", 1));
    k.ok("review", json!({"op": "resolve", "id": id, "author": "Li"}));
    let l = k.ok("review", json!({"op": "list", "status": "open"}));
    assert_eq!((l["count"].as_u64(), l["open"].as_u64(), l["comments"][0]["at"].as_str()), (Some(1), Some(1), Some("00:00:00:05")), "{l}");
    k.ok("review", json!({"op": "resolve", "id": id, "on": false}));
    k.ok("review", json!({"op": "set", "id": id, "text": "much darker", "at": "30f", "dur": "10f"}));
    let x = comments(&k).into_iter().find(|c| c.text == "much darker").unwrap();
    assert_eq!((x.t, x.dur, x.resolved), (FrameRate::new(25, 1).from_frame(30), FrameRate::new(25, 1).from_frame(10), false));
    assert_eq!(k.ok("review", json!({"op": "list", "text": "DONE"}))["count"], 1, "answers are searched too");
    k.ok("review", json!({"op": "remove", "id": id}));
    assert_eq!(comments(&k).len(), 1);
    k.ok("history", json!({"op": "undo", "count": 7}));
    assert_eq!(*k.p(), *before);
    for (a, why) in [
        (json!({"op": "add", "at": "20f"}), "text or a drawing"),
        (json!({"op": "add", "at": "2000f", "text": "x"}), "not on the timeline"),
        (json!({"op": "add", "at": "2f", "shapes": [{"kind": "arrow", "points": [[0, 0]]}]}), "points"),
        (json!({"op": "add", "at": "2f", "shapes": [{"kind": "blob"}]}), "cannot be read"),
        (json!({"op": "add", "at": "2f", "shapes": [{"kind": "stroke", "points": [[0, 0]], "color": "red"}]}), "colour"),
        (json!({"op": "reply", "id": "nope", "text": "x"}), "no comment"),
    ] {
        let e = k.no("review", a);
        assert!(e.contains(why), "{e}");
    }
}
#[test]
fn files_and_markers() {
    let k = kit("comment-files");
    k.ok("review", json!({"op": "add", "at": "20f", "text": "one", "author": "A", "shapes": [{"kind": "stroke", "points": [[0.1, 0.1], [0.2, 0.3], [0.4, 0.4]], "color": "#00ff00", "width": 9}]}));
    k.ok("review", json!({"op": "add", "at": "40f", "text": "two", "author": "B"}));
    let was = comments(&k);
    let f = k.dir.join("c");
    let r = k.ok("review", json!({"op": "export", "path": f}));
    let f = r["path"].clone();
    assert!(k.no("review", json!({"op": "export", "path": f})).contains("overwrite"));
    // through a file into an empty timeline: the same
    let o = kit("comment-files-2");
    o.ok("review", json!({"op": "import", "path": f}));
    assert_eq!(comments(&o), was);
    assert_eq!(o.ok("review", json!({"op": "import", "path": f}))["unchanged"], 2);
    // answered there, home again
    let id = format!("comment:{}", was[0].uid);
    o.ok("review", json!({"op": "reply", "id": id, "text": "seen"}));
    o.ok("review", json!({"op": "resolve", "id": id}));
    let g = o.dir.join("back.json");
    o.ok("review", json!({"op": "export", "path": g}));
    let r = k.ok("review", json!({"op": "collect", "path": g}));
    assert_eq!((r["changed"].as_array().unwrap().len(), r["added"].as_array().unwrap().len()), (1, 0), "{r}");
    assert!(comments(&k)[0].resolved && comments(&k)[0].replies.len() == 1);
    // as markers and back
    assert_eq!(k.ok("review", json!({"op": "to_markers"}))["markers"], 2);
    assert_eq!(k.ok("review", json!({"op": "to_markers"}))["markers"], 0, "not twice");
    let m = k.p().active().unwrap().markers.clone();
    assert_eq!((m[0].name.as_str(), m[0].note.as_str(), m[0].color), ("A", "one\nt: seen", LabelColor::Green));
    k.ok("review", json!({"op": "from_markers", "color": "orange", "author": "M"}));
    assert_eq!(comments(&k).iter().filter(|c| c.author == "M").count(), 1);
    // the file keeps them, also with the project
    let p = k.dir.join("p.pounce");
    k.ok("project", json!({"op": "save_as", "path": p}));
    assert_eq!(pn_model::serialize::load_project(&p).unwrap().active().unwrap().comments, comments(&k));
    std::fs::write(k.dir.join("bad.json"), "[1]").unwrap();
    let before = k.p();
    assert!(k.no("review", json!({"op": "import", "path": k.dir.join("bad.json")})).contains("no comments"));
    assert_eq!(*k.p(), *before);
}
#[test]
fn the_page_holds_everything() {
    let Some(m) = fixture("review.mp4", &["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=100", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-movflags", "faststart"]) else { return };
    let k = kit("page");
    k.ok("review", json!({"op": "add", "at": "20f", "text": "look </script> here", "author": "A"}));
    let f = k.dir.join("r.html");
    let r = k.ok("review", json!({"op": "publish", "path": f, "movie": [m], "title": "Cut 2", "language": "zh"}));
    assert_eq!((r["comments"].as_u64(), r["versions"].as_u64()), (Some(1), Some(1)), "{r}");
    let h = std::fs::read_to_string(&f).unwrap();
    assert!(h.contains(&base64_encode(&std::fs::read(&m).unwrap())), "the movie is inside");
    assert!(!h.contains("http:") && !h.contains("https:") && !h.contains(&*home_dir().to_string_lossy()) && h.contains("data:image/jpeg"));
    // the page itself can be taken back
    let o = kit("page-2");
    o.ok("review", json!({"op": "collect", "path": f}));
    assert_eq!(comments(&o), comments(&k));
    // beside the page: the file goes along
    let d = k.dir.join("out");
    assert!(k.no("review", json!({"op": "publish", "path": d.join("r.html"), "movie": [m], "embed": false})).contains("there is no folder"));
    k.ok("project_manager", json!({"op": "folder", "to": k.dir, "name": "out"}));
    let r = k.ok("review", json!({"op": "publish", "path": d.join("r.html"), "movie": [m], "embed": false}));
    assert!(d.join("review.mp4").is_file() && r["bytes"].as_u64().unwrap() < 200_000, "{r}");
    assert!(std::fs::read_to_string(d.join("r.html")).unwrap().contains("\"src\":\"review.mp4\""));
    assert!(k.no("review", json!({"op": "publish", "path": f, "movie": [m]})).contains("overwrite"));
    assert!(k.no("review", json!({"op": "publish", "path": k.dir.join("x.html"), "movie": ["/no/movie.mp4"]})).contains("not there"));
    std::fs::write(k.dir.join("a.mkv"), "").unwrap();
    assert!(k.no("review", json!({"op": "publish", "path": k.dir.join("x.html"), "movie": [k.dir.join("a.mkv")]})).contains("does not play"));
    assert!(!k.dir.join("x.html").exists());
}
/// A page with a password and two versions: nothing of it can be read without the password, the log of calls does not keep it, and the comments come
/// back from the page with it.
#[test]
fn a_page_with_a_password() {
    let k = kit("sealed-page");
    let cut = k.dir.join("cut two.mp4");
    let old = k.dir.join("cut one.mp4");
    std::fs::write(&cut, b"movie two ".repeat(20)).unwrap();
    std::fs::write(&old, b"movie one ".repeat(20)).unwrap();
    k.ok("review", json!({"op": "add", "at": "20f", "text": "a secret remark", "author": "A"}));
    let f = k.dir.join("sealed.html");
    let r = k.ok("review", json!({"op": "publish", "path": f, "movie": [cut, old], "title": "Secret title", "password": "let me in"}));
    assert_eq!((r["versions"].as_u64(), r["password"].as_bool()), (Some(2), Some(true)), "{r}");
    let h = std::fs::read_to_string(&f).unwrap();
    for hidden in ["secret remark", "Secret title", "cut two", "cut one", &base64_encode(&std::fs::read(&cut).unwrap()), "let me in", "movie two"] {
        assert!(!h.contains(hidden), "{hidden}");
    }
    let o = kit("sealed-page-2");
    assert!(o.no("review", json!({"op": "collect", "path": f})).contains("has a password"));
    assert!(o.no("review", json!({"op": "collect", "path": f, "password": "let me on"})).contains("not the password"));
    assert!(comments(&o).is_empty());
    o.ok("review", json!({"op": "collect", "path": f, "password": "let me in"}));
    assert_eq!(comments(&o), comments(&k));
    // without one everybody reads both versions in it
    let open = k.dir.join("open.html");
    let r = k.ok("review", json!({"op": "publish", "path": open, "movie": [cut, old]}));
    assert_eq!(r["password"].as_bool(), Some(false));
    let h = std::fs::read_to_string(&open).unwrap();
    for (m, name) in [(&cut, "cut two"), (&old, "cut one")] {
        assert!(h.contains(&base64_encode(&std::fs::read(m).unwrap())) && h.contains(&format!("\"name\":\"{name}\"")), "{name}");
    }
    assert!(h.find("cut two").unwrap() < h.find("cut one").unwrap(), "the newest first");
    let x = k.dir.join("x.html");
    assert!(k.no("review", json!({"op": "publish", "path": x, "movie": [cut], "password": ""})).contains("password"));
    assert!(k.no("review", json!({"op": "publish", "path": x, "movie": [cut], "password": "p", "embed": false})).contains("without its password"));
    assert!(!x.exists());
    // what was called is written down, the password is not
    let log = k.ok("history", json!({"op": "log", "limit": 100, "format": "full"})).to_string();
    assert!(log.contains("sealed.html") && !log.contains("let me"), "{log}");
}
