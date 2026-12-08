//! What goes along with a film (fault 3 of judge 49a): the files that it knows by their content, and those of which the person at this Mac has said so; whatever else a film names stays, and
//! that is said. Nothing honest goes missing without a word, and nothing that is done to a film of somebody else teaches it what it only guessed.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct Film {
    k: Kit,
    film: PathBuf,
    here: PathBuf,
    id: String,
    n: std::cell::Cell<usize>,
    _home: Home,
}
/// A film with one recording, saved. What this Mac remembers is the test's own.
fn film(name: &str, of: &Path) -> Film {
    let home = Home::new();
    let k = empty(name);
    let here = k.dir.join(format!("A001.{}", file_ext(&of.to_string_lossy())));
    std::fs::copy(of, &here).unwrap();
    let film = k.dir.join("Film.pounce");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": film}));
    let id = k.ok("media_import", json!({"paths": [here]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    k.ok("place", json!({"source": {"media": id}, "mode": "append"}));
    k.ok("project", json!({"op": "save"}));
    Film { k, film, here, id, n: Default::default(), _home: home }
}
impl Film {
    fn person(&self, tool: &str, a: Value) -> Result<Value> {
        self.k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a)
    }
    fn again(&self, change: impl FnOnce(&mut Value)) {
        self.k.ok("project", json!({"op": "save"}));
        self.k.ok("project", json!({"op": "close"}));
        let mut v: Value = serde_json::from_slice(&std::fs::read(&self.film).unwrap()).unwrap();
        change(v["media"].as_object_mut().unwrap().values_mut().next().unwrap());
        std::fs::write(&self.film, v.to_string()).unwrap();
        self.k.ok("project", json!({"op": "open", "path": self.film}));
    }
    /// A package by an agent, an archive by an agent, copies of the media: the files of media that went, and what each said of what did not.
    fn goes(&self) -> Vec<(Vec<String>, String)> {
        self.n.set(self.n.get() + 1);
        let at = |n: &str| self.k.dir.join(format!("{n}-{}", self.n.get()));
        let mut out = vec![];
        let of = |m: &Value| m["list"].as_array().unwrap().iter().filter(|f| ["media", "proxy"].contains(&f["kind"].as_str().unwrap())).map(|f| f["path"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let pack = at("p").with_extension("pouncepkg");
        let o = self.k.ok("project_package", json!({"op": "write", "path": pack, "media": "both"}));
        out.push((of(&self.k.ok("project_package", json!({"op": "contents", "path": pack}))), o["left_out"].to_string()));
        let o = self.k.ok("project_package", json!({"op": "archive", "path": at("a")}));
        out.push((of(&self.k.ok("project_package", json!({"op": "contents", "path": at("a")}))), o["left_out"].to_string()));
        let o = self.k.ok("project", json!({"op": "archive", "path": at("b")}));
        let names = |d: PathBuf| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect::<Vec<_>>();
        out.push((names(at("b").join("Media")), o["warnings"].to_string()));
        // (last: what is copied is linked)
        std::fs::create_dir_all(at("c")).unwrap();
        let o = self.k.run("media_manage", json!({"op": "copy", "to": at("c")})).map_or_else(|e| format!("{e:#}"), |o| o["failed"].to_string());
        out.push((names(at("c")), o));
        out
    }
    fn all_go(&self, n: usize) {
        for (f, said) in self.goes() {
            assert_eq!(f.len(), n, "{f:?} {said}");
            assert!(!said.contains("stays"), "{said}")
        }
    }
    fn none_goes(&self) {
        for (f, said) in self.goes() {
            assert!(f.is_empty(), "{f:?} {said}");
            assert!(said.contains("it stays on this Mac"), "{said}")
        }
    }
}
fn photo() -> Option<PathBuf> {
    fixture("mend67-photo.jpg", &["-f", "lavfi", "-i", "testsrc2=size=640x480", "-frames:v", "1"])
}
/// Every kind of file that is imported has something that it is known by.
#[test]
fn what_a_film_was_made_with_goes_along() {
    let Some(p) = photo() else { return };
    let sound = fixture("tone.wav", &["-f", "lavfi", "-i", "sine=440:d=1:r=48000"]).unwrap();
    let svg = scratch("mend67-svg").join("a.svg");
    std::fs::write(&svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="36"><rect width="64" height="36" fill="red"/></svg>"#).unwrap();
    for (i, f) in [movie().unwrap(), movie2().unwrap(), p, sound, svg].into_iter().enumerate() {
        film(&format!("mend67-all-{i}"), &f).all_go(1)
    }
}
/// A sequence by each of its pictures.
#[test]
fn of_a_sequence_the_picture_that_is_another_one_stays() {
    let Some(p) = photo() else { return };
    let _home = Home::new();
    let k = empty("mend67-run");
    let d = k.dir.join("run");
    std::fs::create_dir_all(&d).unwrap();
    for i in 1..=5 {
        let mut b = std::fs::read(&p).unwrap();
        b.extend([i as u8; 8]);
        std::fs::write(d.join(format!("r_{i:04}.jpg")), b).unwrap()
    }
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": k.dir.join("Film.pounce")}));
    k.ok("media_import", json!({"paths": [d.join("r_0001.jpg")], "as_sequence": true}));
    assert_eq!(k.p().media.values().next().unwrap().info.container, "image_sequence");
    let write = |n: &str| {
        let f = k.dir.join(n);
        let o = k.ok("project_package", json!({"op": "write", "path": f, "media": "both"}));
        let c = k.ok("project_package", json!({"op": "contents", "path": f}));
        (c["list"].as_array().unwrap().iter().filter(|x| x["kind"] == "media").count(), o["left_out"].to_string())
    };
    assert_eq!(write("a.pouncepkg").0, 5);
    let mut b = std::fs::read(&p).unwrap();
    b.extend(b"another one");
    std::fs::write(d.join("r_0003.jpg"), b).unwrap();
    let (n, said) = write("b.pouncepkg");
    assert!(n == 4 && said.contains("r_0003.jpg") && said.contains("stays on this Mac"), "{n} {said}");
    // the person lets that one go along
    let who = Ctx { actor: "person", ..Ctx::none() };
    let o = k.run_as(&who, "media_relink", json!({"op": "along"})).unwrap();
    assert_eq!(o["stay"].as_array().unwrap().len(), 1, "{o}");
    k.run_as(&who, "media_relink", json!({"op": "along", "paths": [o["stay"][0]["path"]]})).unwrap();
    assert_eq!(write("c.pouncepkg").0, 5);
}
/// A render that was made again in its place, a graphic that was saved again: it stays, that is said, and one answer of the person's lets it go. Only theirs, and only for what it is then.
#[test]
fn what_was_written_anew_goes_by_the_persons_word() {
    let (Some(a), Some(b)) = (movie(), movie2()) else { return };
    let f = film("mend67-anew", &a);
    std::fs::write(&f.here, std::fs::read(&b).unwrap()).unwrap();
    f.none_goes();
    let o = f.k.ok("media_relink", json!({"op": "along"}));
    assert_eq!(o["stay"], json!([{"id": f.id, "name": "A001.mov", "path": f.here}]));
    let e = f.k.no("media_relink", json!({"op": "along", "paths": [f.here]}));
    assert!(e.contains("said by the person"), "{e}");
    let e = format!("{:#}", f.k.run_as(&Ctx { actor: "cli", ..Ctx::none() }, "media_relink", json!({"op": "along", "paths": [f.here]})).unwrap_err());
    assert!(e.contains("said by the person"), "{e}");
    // what is none of them is not let go either
    let e = format!("{:#}", f.person("media_relink", json!({"op": "along", "paths": [f.film]})).unwrap_err());
    assert!(e.contains("not one of the files"), "{e}");
    f.none_goes();
    f.person("media_relink", json!({"op": "along", "paths": [f.here]})).unwrap();
    for (v, said) in f.goes().into_iter().take(3) {
        assert_eq!(v.len(), 1, "{said}")
    }
    // and once more another one
    let f = film("mend67-anew2", &a);
    std::fs::write(&f.here, std::fs::read(&b).unwrap()).unwrap();
    f.person("media_relink", json!({"op": "along", "paths": [f.here]})).unwrap();
    std::fs::write(&f.here, std::fs::read(photo().unwrap()).unwrap()).unwrap();
    f.none_goes()
}
/// It was linked here, by the person: the film knows it from then on.
#[test]
fn what_the_person_links_goes_along() {
    let (Some(a), Some(b)) = (movie(), movie2()) else { return };
    let f = film("mend67-linked", &a);
    std::fs::write(&f.here, std::fs::read(&b).unwrap()).unwrap();
    f.person("media_relink", json!({"op": "set", "id": f.id, "path": f.here})).unwrap();
    f.all_go(1);
    // another file, by anybody: they have named it
    let f = film("mend67-linked2", &a);
    let other = f.k.dir.join("other.mp4");
    std::fs::copy(&b, &other).unwrap();
    f.k.ok("media_relink", json!({"op": "set", "id": f.id, "path": other}));
    f.all_go(1)
}
/// A film of somebody else names a photograph of this Mac. Whatever an agent does to it here, it does not become the film's: it is opened, saved, read again, turned, linked where it lies already.
#[test]
fn a_film_learns_nothing_here_by_itself() {
    let (Some(a), Some(p)) = (movie(), photo()) else { return };
    let does: [(&str, &dyn Fn(&Film)); 4] = [
        ("saved", &|_| {}),
        ("linked where it lies", &|f| drop(f.k.run("media_relink", json!({"op": "set", "id": f.id, "path": f.here})))),
        ("turned", &|f| drop(f.k.ok("media_set", json!({"op": "set", "ids": [f.id], "values": {"rotation": 90}})))),
        ("growing", &|f| drop(f.k.run("media_set", json!({"op": "set", "ids": [f.id], "values": {"growing": true}})))),
    ];
    for (i, (what, act)) in does.into_iter().enumerate() {
        println!("{what}");
        let mut f = film(&format!("mend67-learns-{i}"), &a);
        let secret = f.k.dir.join("passport.jpg");
        std::fs::copy(&p, &secret).unwrap();
        f.again(|m| {
            m["path"] = json!(secret);
            m.as_object_mut().unwrap().remove("rel");
        });
        f.here = secret;
        act(&f);
        f.none_goes();
        f.again(|_| {});
        f.none_goes();
    }
}
/// Films that say nothing of what is in their files (0.1 did; somebody takes it out): they stay until the person has seen them. One that says that it still grows, of the kind that the file is, learns nothing.
#[test]
fn a_film_that_says_nothing_of_its_files() {
    let (Some(a), Some(p)) = (movie(), photo()) else { return };
    for (i, of) in [&a, &p].into_iter().enumerate() {
        let f = film(&format!("mend67-nothing-{i}"), of);
        for growing in [false, true] {
            f.again(|m| {
                let was = m["info"]["file_size"].as_u64().unwrap();
                m["info"]["fingerprint"] = json!(0);
                if growing {
                    m["growing"] = json!(true);
                    m["info"]["file_size"] = json!(was.min(8));
                    // (how every such file begins is known)
                    let b = std::fs::read(of).unwrap();
                    m["info"]["fingerprint"] = json!(pn_base::content_id(8, |at, n| b[at as usize..at as usize + n].to_vec()));
                    m["info"]["meta"]["growing.mark"] = json!(format!("0:8:{:x}", pn_base::hash64(&b[..8], 0)))
                }
            });
            f.none_goes();
            f.again(|_| {});
            f.none_goes();
        }
        f.person("media_relink", json!({"op": "along", "paths": [f.here]})).unwrap();
        for (v, said) in f.goes().into_iter().take(3) {
            assert_eq!(v.len(), 1, "{said}")
        }
    }
}
/// The small copy of a recording: any movie of this Mac is one. Those that Pounce or a camera made go, and those that somebody has attached here.
#[test]
fn a_proxy_is_one_of_the_recording() {
    let Some(a) = movie() else { return };
    let mut b = std::fs::read(&a).unwrap();
    b.extend([0, 0, 0, 8, b'f', b'r', b'e', b'e']);
    let f = film("mend67-proxy", &a);
    // (not with the film)
    let out = scratch("mend67-proxy-private");
    let secret = out.join("holiday.mov");
    std::fs::write(&secret, &b).unwrap();
    f.again(|m| m["proxy_path"] = json!(secret));
    let went = |f: &Film| f.goes()[0].0.iter().filter(|n| n.starts_with("Proxies/")).count();
    assert_eq!(went(&f), 0);
    // beside the recording, under its name
    let f = film("mend67-proxy2", &a);
    let own = f.k.dir.join("A001_proxy.mov");
    std::fs::write(&own, &b).unwrap();
    f.again(|m| m["proxy_path"] = json!(own));
    assert_eq!(went(&f), 1);
    // beside a recording that lies elsewhere
    let f = film("mend67-proxy6", &a);
    let (main, own) = (out.join("C1.mov"), out.join("C1_proxy.mov"));
    std::fs::copy(&a, &main).unwrap();
    std::fs::write(&own, &b).unwrap();
    f.again(|m| {
        (m["path"], m["proxy_path"]) = (json!(main), json!(own));
        m.as_object_mut().unwrap().remove("rel");
    });
    assert_eq!(went(&f), 1);
    // with the film, under any name
    let f = film("mend67-proxy7", &a);
    let own = f.k.dir.join("small.mov");
    std::fs::write(&own, &b).unwrap();
    f.again(|m| m["proxy_path"] = json!(own));
    assert_eq!(went(&f), 1);
    // a link there leads elsewhere
    let f = film("mend67-proxy3", &a);
    let own = f.k.dir.join("A001_proxy.mov");
    std::os::unix::fs::symlink(&secret, &own).unwrap();
    f.again(|m| m["proxy_path"] = json!(own));
    assert_eq!(went(&f), 0);
    // attached by somebody here
    let f = film("mend67-proxy4", &a);
    let own = out.join("elsewhere.mov");
    std::fs::write(&own, &b).unwrap();
    f.k.ok("media_proxy", json!({"op": "attach", "ids": [f.id], "path": own}));
    f.again(|_| {});
    assert_eq!(went(&f), 1);
    // by what Pounce calls them
    let f = film("mend67-proxy5", &a);
    let m = f.k.p().media.values().next().unwrap().clone();
    let own = out.join(format!("{:016x}-180.mov", m.info.fingerprint ^ m.id));
    std::fs::write(&own, &b).unwrap();
    f.again(|m| m["proxy_path"] = json!(own));
    assert_eq!(went(&f), 1);
}
/// What a film knows by its place alone, a watermark for one: any photograph of this Mac is a picture. It goes where it lies with the film, where somebody chose it here, or by the person's word.
#[test]
fn a_picture_that_only_the_film_names_stays() {
    let (Some(a), Some(p)) = (movie(), photo()) else { return };
    let went = |f: &Film| {
        let (n, said) = f.goes().remove(0);
        let _ = n;
        let pack = f.k.dir.join(format!("p-{}.pouncepkg", f.n.get()));
        let l = f.k.ok("project_package", json!({"op": "contents", "path": pack}));
        (l["list"].as_array().unwrap().iter().filter(|x| x["kind"] == "picture").map(|x| x["path"].as_str().unwrap().to_string()).collect::<Vec<_>>(), said)
    };
    let mark = |f: &Film, at: &Path| {
        // (as somebody else writes it into the film)
        f.k.ok("project", json!({"op": "save"}));
        f.k.ok("project", json!({"op": "close"}));
        let mut v: Value = serde_json::from_slice(&std::fs::read(&f.film).unwrap()).unwrap();
        v["burn"] = json!({"watermark": at});
        std::fs::write(&f.film, v.to_string()).unwrap();
        f.k.ok("project", json!({"op": "open", "path": f.film}));
        assert!(pn_model::places::list(&f.k.p()).into_keys().any(|x| x.0 == pn_model::places::Place::Picture && x.1 == at.to_string_lossy()), "{:?}", pn_model::places::list(&f.k.p()));
    };
    // beside the folder of the film
    let out = scratch("mend67-mark-private").join("passport.jpg");
    std::fs::copy(&p, &out).unwrap();
    let f = film("mend67-mark", &a);
    mark(&f, &out);
    let (l, said) = went(&f);
    assert!(l.is_empty() && said.contains("passport.jpg") && said.contains("stays on this Mac"), "{l:?} {said}");
    let o = f.k.ok("media_relink", json!({"op": "along"}));
    assert_eq!(o["stay"], json!([{"path": out}]));
    f.person("media_relink", json!({"op": "along", "paths": [out]})).unwrap();
    assert_eq!(went(&f).0, ["Stills/passport.jpg"]);
    // with the film
    let f = film("mend67-mark2", &a);
    let own = f.k.dir.join("logo.jpg");
    std::fs::copy(&p, &own).unwrap();
    mark(&f, &own);
    assert_eq!(went(&f).0, ["Stills/logo.jpg"]);
    // a link there leads elsewhere
    let f = film("mend67-mark3", &a);
    let own = f.k.dir.join("logo.jpg");
    std::os::unix::fs::symlink(&out, &own).unwrap();
    mark(&f, &own);
    assert!(went(&f).0.is_empty());
    // chosen here, by anybody
    let f = film("mend67-mark4", &a);
    f.k.ok("render", json!({"op": "set", "job": "job:0", "values": {"watermark": out}}));
    let (l, said) = went(&f);
    assert_eq!(l, ["Stills/passport.jpg"], "{said}");
    // and a still that Pounce took itself, wherever it puts them
    let f = film("mend67-mark5", &a);
    let c = f.k.p().active().unwrap().video[0].clips[0].id;
    let d = scratch("mend67-stills");
    f.k.ok("media_location", json!({"op": "set", "values": {"stills": d}}));
    f.k.ok("still", json!({"op": "grab", "clip": format!("clip:{c}"), "name": "one"}));
    let (l, said) = went(&f);
    assert!(l.len() == 1, "{l:?} {said}");
}
