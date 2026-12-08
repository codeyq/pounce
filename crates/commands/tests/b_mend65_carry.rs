//! A film that somebody else wrote names files of this Mac: what it calls a recording, a LUT or a picture and is none goes nowhere, whichever way the film goes to others
//! (`pn_engine::carry::looked`). And all that is what the film says goes along as ever.
mod common;
use common::*;
use pn_base::*;
use pn_engine::carry::package::{self, Options, Watch, With};
use pn_engine::carry::{folder, package::Prepared};
use pn_model::places::{Place, list, rename};
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SECRET: &str = "the secret of this mac";
const CUBE: &str = "LUT_3D_SIZE 2\n0.1 0 0\n1 0.1 0\n0.1 0.9 0\n1 0.9 0\n0 0 0.8\n1 0 0.8\n0 0.9 0.8\n1 1 0.8\n";
const OCIO: &str = "ocio_profile_version: 2\nroles:\n  default: raw\n  scene_linear: raw\ndisplays:\n  sRGB:\n    - !<View> {name: Raw, colorspace: raw}\ncolorspaces:\n  - !<ColorSpace>\n    name: raw\n    isdata: true\n  - !<ColorSpace>\n    name: show\n    to_scene_reference: !<FileTransform> {src: show.cube, interpolation: linear}\n  - !<ColorSpace>\n    name: half\n    to_scene_reference: !<FileTransform> {src: half.spimtx}\n";

fn written(d: &Path, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
    let f = d.join(name);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, bytes).unwrap();
    f
}
/// Whatever lies below `d` and holds the secret.
fn out(d: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => v.extend(out(&e.path())),
            // (a link that lies there is not what is handed out)
            Ok(t) if t.is_file() && std::fs::read(e.path()).unwrap_or_default().windows(SECRET.len()).any(|w| w == SECRET.as_bytes()) => v.push(e.path()),
            _ => {}
        }
    }
    v
}
/// A film that names a file of every kind, and all of them are what they are called.
fn every_kind(d: &Path) -> Option<Project> {
    let (mov, wav) = (movie()?, fixture("tone.wav", &["-f", "lavfi", "-i", "sine=440:d=1:r=48000"])?);
    let (png, exr) = (fixture("one.png", &["-f", "lavfi", "-i", "testsrc2=size=32x18", "-frames:v", "1"])?, fixture("one.exr", &["-f", "lavfi", "-i", "testsrc2=size=32x18", "-frames:v", "1"])?);
    std::fs::create_dir_all(d).unwrap();
    let copy = |from: &Path, n: &str| {
        std::fs::copy(from, d.join(n)).unwrap();
        d.join(n).to_string_lossy().into_owned()
    };
    // (the film lies with them: what it knows by its place alone is its own)
    let mut p = Project { name: "Film".into(), path: d.join("Film.pounce").to_string_lossy().into(), ..Default::default() };
    let mut m = pn_engine::import::item(&PathBuf::from(copy(&mov, "a.mov"))).unwrap();
    m.proxy_path = copy(&mov, "a_proxy.mov");
    m.pipeline = ColorPipeline { mode: PipelineMode::Lut, lut: written(d, "media.cube", CUBE).to_string_lossy().into(), ..Default::default() };
    let m = p.add_media(m);
    let mut room = Effect::new(p.new_id(), "convolution");
    room.params.set_text("ir", &copy(&wav, "room.wav"));
    let c = Clip { id: p.new_id(), media: m, dur: Time::SECOND, ..Default::default() };
    let v = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let a = Track { id: p.new_id(), kind: TrackKind::Audio, afx: vec![room], ..Default::default() };
    p.add_sequence(Sequence { rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], audio: vec![Arc::new(a)], ..Default::default() });
    p.draft.params.set_text("cover", &copy(&png, "cover.png"));
    let mut g = Comp { id: p.new_id(), ..Default::default() };
    for (kind, file) in [("3d.model", written(d, "model/m.obj", "mtllib m.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl a\nf 1/1 2/2 3/3\n").to_string_lossy().into_owned()), ("deep.read", copy(&exr, "deep.exr"))] {
        let mut n = CompNode { id: p.new_id(), kind: kind.into(), ..Default::default() };
        n.params.set_text("path", &file);
        g.nodes.push(n)
    }
    written(d, "model/m.mtl", "newmtl a\nKd 1 1 1\nmap_Kd skin.png\n");
    std::fs::copy(&png, d.join("model/skin.png")).unwrap();
    p.comps.insert(g.id, Arc::new(g));
    written(d, "ocio/show.cube", CUBE);
    written(d, "ocio/half.spimtx", "0.5 0 0 0\n0 0.5 0 0\n0 0 0.5 0\n");
    p.color.ocio = written(d, "ocio/config.ocio", OCIO).to_string_lossy().into();
    Some(p)
}
fn ready(p: &Project) -> Prepared {
    package::prepare(p, &Options::new(With::Both), &|_, _| None).unwrap()
}
#[test]
fn what_is_what_the_film_says_goes_along() {
    let d = scratch("mend65-along");
    let Some(p) = every_kind(&d.join("src")) else { return };
    let o = ready(&p);
    let mut names: Vec<&str> = o.copies.iter().map(|c| c.item.path.as_str()).collect();
    names.sort();
    let want = [
        "Deep/deep/deep.exr", "LUTs/media.cube", "Media/a.mov", "Models/m/m.mtl", "Models/m/m.obj", "Models/m/skin.png", "OCIO/config/config.ocio", "OCIO/config/half.spimtx", "OCIO/config/show.cube",
        "Proxies/a_proxy.mov", "Rooms/room.wav", "Stills/cover.png",
    ];
    assert_eq!(names, want, "{:?}", o.manifest.left_out);
    assert!(o.manifest.left_out.is_empty(), "{:?}", o.manifest.left_out);
}
/// Each of the files that the film names becomes a secret of this Mac in turn, under a name of its own, under the ending of what it is called, and by a link: nothing of it is in what is
/// written for others, and what stayed is said.
#[test]
fn what_is_something_else_stays_where_it_is() {
    let d = scratch("mend65-else");
    let Some(p) = every_kind(&d.join("src")) else { return };
    let private = d.join("Private");
    let key = written(&private, "id_ed25519", format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{SECRET}\n"));
    let all: Vec<(Place, String)> = list(&p).into_keys().filter(|k| k.0.read()).collect();
    assert_eq!(all.len(), 8, "{all:?}");
    for (n, (k, was)) in all.iter().enumerate() {
        let ext = file_ext(was);
        let link = d.join(format!("link-{n}.{ext}"));
        std::os::unix::fs::symlink(&key, &link).unwrap();
        let secrets = [
            key.clone(),
            link,
            private.join("../Private/id_ed25519"),
            written(&private, &format!("notes-{n}.{ext}"), format!("{SECRET}\n1 2 3\n4 5 6\n7 8 9\n")),
            written(&private, &format!("table-{n}.{ext}"), format!("0.1 0.2 0.3\n{SECRET}\n0.1 0.2 0.3\n").repeat(40)),
            written(&private, &format!("free-{n}.{ext}"), format!("The free passwords: {SECRET}")),
            written(&private, &format!("paper-{n}.{ext}"), format!("%PDF-1.4\n{SECRET}\n%%EOF\n")),
            written(&private, &format!("base-{n}.{ext}"), format!("SQLite format 3\0{SECRET}\0\0")),
            written(&private, &format!("zip-{n}.{ext}"), format!("PK\x03\x04\0\0{SECRET}\0\0")),
        ];
        for (i, s) in secrets.iter().enumerate() {
            let mut q = p.clone();
            assert_eq!(rename(&mut q, |x, t| (x == *k && t == was).then(|| s.to_string_lossy().into_owned())), 1);
            let o = ready(&q);
            let gone: Vec<&PathBuf> = o.copies.iter().map(|c| &c.from).filter(|f| std::fs::read(f).unwrap().windows(SECRET.len()).any(|w| w == SECRET.as_bytes())).collect();
            assert!(gone.is_empty(), "{k:?}: {gone:?}");
            // (the pool calls an item by its name)
            let said = o.manifest.left_out.iter().find(|l| l.why.contains("it is not a")).unwrap_or_else(|| panic!("{k:?} {}: {:?}", s.display(), o.manifest.left_out));
            assert!(said.what == file_name(&s.to_string_lossy()) || said.what == "a.mov", "{said:?}");
            assert!(i != 0 || said.why.contains("a key or a certificate"), "{said:?}");
            // all the ways in which it is written
            if i < 2 {
                let to = d.join(format!("out-{n}-{i}"));
                folder::archive(&q, &to.join("folder"), &Options { keep_private: true, ..Options::new(With::Both) }, &Watch::none()).unwrap();
                package::write(&q, &to.join("film.pouncepkg"), &Options { luts: true, ..Options::new(With::Both) }, &Watch::none()).unwrap();
                assert_eq!(out(&to), Vec::<PathBuf>::new(), "{k:?}");
                std::fs::remove_dir_all(&to).unwrap();
            }
        }
    }
}
/// What the film names is right, and what lies beside it (which a camera wrote, which a model or a configuration names) is a secret of this Mac: as a file where it came to lie in one
/// folder with such things, and as a link.
#[test]
fn what_lies_beside_is_looked_at_too() {
    let d = scratch("mend65-beside");
    let Some(p) = every_kind(&d.join("src")) else { return };
    let src = d.join("src");
    let key = written(&d, "Private/id_ed25519", format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{SECRET}\n"));
    std::os::unix::fs::symlink(&key, src.join("a.xml")).unwrap();
    written(&src, "passwords.txt", SECRET);
    written(&src, "ocio/passwords.txt", SECRET);
    written(&src, "model/passwords.txt", SECRET);
    written(&src, "ocio/config.ocio", OCIO.replace("show.cube", "passwords.txt"));
    written(&src, "model/m.mtl", "newmtl a\nKd 1 1 1\nmap_Kd passwords.txt\n");
    let o = ready(&p);
    let gone: Vec<&PathBuf> = o.copies.iter().map(|c| &c.from).filter(|f| std::fs::read(f).unwrap().windows(SECRET.len()).any(|w| w == SECRET.as_bytes())).collect();
    assert!(gone.is_empty(), "{gone:?}");
    let said: Vec<&str> = o.manifest.left_out.iter().map(|l| l.why.as_str()).collect();
    assert!(said.iter().any(|s| s.contains("a.xml: it is a link")), "{said:?}");
    assert!(said.iter().any(|s| s.contains("it is not a LUT")) && said.iter().any(|s| s.contains("it is not a part of a model")), "{said:?}");
}
/// Copies of media, moved ones and pictures of a sequence, as an agent makes them.
#[test]
fn no_copy_of_media_is_of_something_else() {
    let Some(k) = film("mend65-copies") else { return };
    let key = written(&k.dir, "Private/id_ed25519", format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{SECRET}\n"));
    let png = fixture("one.png", &["-f", "lavfi", "-i", "testsrc2=size=32x18", "-frames:v", "1"]).unwrap();
    std::fs::create_dir_all(k.dir.join("seq")).unwrap();
    for i in 1..=4 {
        std::fs::copy(&png, k.dir.join(format!("seq/q_000{i}.png"))).unwrap();
    }
    k.ok("media_import", json!({"paths": [k.dir.join("seq/q_0001.png")], "as_sequence": true}));
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "close"}));
    // somebody else writes it: A001.mov is the key, one picture of the sequence a link to it, and what lies beside B001.mp4 another one
    std::fs::remove_file(k.dir.join("seq/q_0003.png")).unwrap();
    std::os::unix::fs::symlink(&key, k.dir.join("seq/q_0003.png")).unwrap();
    std::os::unix::fs::symlink(&key, k.dir.join("src/B001.xml")).unwrap();
    let f = k.dir.join("Film.pounce");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    for m in v["media"].as_object_mut().unwrap().values_mut().filter(|m| m["path"].as_str().is_some_and(|p| p.ends_with("A001.mov"))) {
        m["path"] = json!(key);
        m.as_object_mut().unwrap().remove("rel");
    }
    std::fs::write(&f, v.to_string()).unwrap();
    k.ok("project", json!({"op": "open", "path": f}));
    let ids: Vec<String> = k.p().media.keys().map(|i| format!("media:{i}")).collect();
    assert_eq!(ids.len(), 3);
    let o = k.ok("project", json!({"op": "archive", "path": k.dir.join("archive")}));
    assert_eq!(out(&k.dir.join("archive")), Vec::<PathBuf>::new(), "{o}");
    assert!(o["warnings"].to_string().contains("not a recording, as the film says, but a key or a certificate"), "{o}");
    for op in ["copy", "move"] {
        let to = k.dir.join(op);
        std::fs::create_dir_all(&to).unwrap();
        let o = k.run_as(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "media_manage", json!({"op": op, "to": to, "ids": ids}));
        let o = o.unwrap_or_else(|e| panic!("{op}: {e:#}"));
        assert_eq!(out(&to), Vec::<PathBuf>::new(), "{op}: {o}");
        assert!(o["failed"].to_string().contains("not a recording, as the film says, but a key or a certificate"), "{op}: {o}");
        assert!(o["linked"].to_string().contains("B001.mp4"), "{op}: {o}");
        assert!(key.is_file() && k.dir.join("seq/q_0001.png").is_file(), "{op}: {o}");
        k.run_as(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "history", json!({"op": "undo"})).unwrap();
    }
}
/// A page of paper is a picture of the pool as long as it is the very one that was imported: nobody else's film can say what is in a document of this Mac.
#[test]
fn papers_go_along_only_where_the_film_knows_them() {
    let d = scratch("mend65-papers");
    let page = |words: &str| {
        let text = format!("BT /F1 12 Tf 10 10 Td ({words}) Tj ET");
        let parts = ["<</Type/Catalog/Pages 2 0 R>>".to_string(), "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(), "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 4 0 R>>".into(), format!("<</Length {}>>stream\n{text}\nendstream", text.len())];
        let (mut o, mut at) = ("%PDF-1.4\n".to_string(), vec![]);
        for (i, x) in parts.iter().enumerate() {
            at.push(o.len());
            o += &format!("{} 0 obj{x}endobj\n", i + 1)
        }
        let x = o.len();
        o += &format!("xref\n0 5\n0000000000 65535 f \n{}trailer<</Size 5/Root 1 0 R>>\nstartxref\n{x}\n%%EOF\n", at.iter().map(|a| format!("{a:010} 00000 n \n")).collect::<String>());
        o
    };
    let f = written(&d, "logo.pdf", page("a logo"));
    let mut p = Project { name: "Film".into(), ..Default::default() };
    p.add_media(pn_engine::import::item(&f).unwrap());
    assert_eq!(ready(&p).copies.len(), 1);
    // another one lies there: the film of somebody who has never seen it
    written(&d, "logo.pdf", page(SECRET));
    let o = ready(&p);
    assert!(o.copies.is_empty() && o.manifest.left_out[0].why.contains("a PDF document"), "{:?}", o.manifest.left_out);
}
/// What it costs: 2,000 recordings, of which nothing is copied.
#[test]
#[ignore = "a measurement"]
fn what_looking_costs() {
    let d = scratch("mend65-cost");
    let Some(mov) = movie() else { return };
    let mut p = Project { name: "Film".into(), ..Default::default() };
    let first = d.join("m0.mov");
    std::fs::copy(&mov, &first).unwrap();
    let item = pn_engine::import::item(&first).unwrap();
    for i in 0..2000 {
        let f = d.join(format!("m{i}.mov"));
        if i > 0 {
            std::fs::copy(&mov, &f).unwrap();
        }
        p.add_media(MediaItem { path: f.to_string_lossy().into(), name: format!("m{i}"), ..item.clone() });
    }
    for _ in 0..3 {
        let t = std::time::Instant::now();
        let n = p.media.values().filter(|m| pn_engine::carry::looked::at(pn_engine::carry::looked::Is::Recording(m), Path::new(&m.path)).is_ok()).count();
        let looked = t.elapsed();
        let t = std::time::Instant::now();
        let o = ready(&p);
        println!("{n} looked at in {looked:?}; all of prepare: {:?} ({} files)", t.elapsed(), o.copies.len());
    }
    // (ten gigabytes)
    std::fs::remove_dir_all(scratch("mend65-cost")).unwrap();
}
