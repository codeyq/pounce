//! b-mend69: one way gathers what a film needs (`pn_engine::carry::package::prepare`), and File > Archive project, `project_package` op=archive and op=write, hand-offs and copies of media all take
//! what it says. One film that needs a file of every kind there is goes every way: each of its files is there, byte for byte, or is said by its name. And on another Mac it is the same film.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const CUBE: &str = "LUT_3D_SIZE 2\n0.1 0 0\n1 0.1 0\n0.1 0.9 0\n1 0.9 0\n0 0 0.8\n1 0 0.8\n0 0.9 0.8\n1 1 0.8\n";
const OCIO: &str = "ocio_profile_version: 2\nsearch_path: .\nroles:\n  default: raw\n  scene_linear: raw\ndisplays:\n  sRGB:\n    - !<View> {name: Raw, colorspace: raw}\nactive_displays: []\nactive_views: []\ncolorspaces:\n  - !<ColorSpace>\n    name: raw\n    isdata: true\n  - !<ColorSpace>\n    name: show\n    to_scene_reference: !<FileTransform> {src: show.cube, interpolation: linear}\n";
/// Frames of the timeline that are looked at: of both pieces of the recording, of the others.
const SEEN: [i64; 7] = [0, 49, 50, 99, 110, 130, 160];

fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// Every file below a folder, by its name.
fn below(d: &Path) -> BTreeMap<String, Vec<PathBuf>> {
    let (mut out, mut todo) = (BTreeMap::<String, Vec<PathBuf>>::new(), vec![d.to_path_buf()]);
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()) {
            match e.is_dir() {
                true => todo.push(e),
                false => out.entry(file_name(&e.to_string_lossy()).to_string()).or_default().push(e),
            }
        }
    }
    out
}
struct Film {
    k: Kit,
    home: PathBuf,
    /// Every file that it needs, and what it is called in the pool where that is another name.
    needs: Vec<(PathBuf, &'static str)>,
    /// What is in no archive: it is said.
    said: Vec<&'static str>,
}
fn everything(name: &str) -> Option<Film> {
    let part = |i: u32| {
        let v = format!("testsrc2=size=320x180:rate=25,trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS", (i - 1) * 50, i * 50);
        fixture(&format!("piece{i}.mp4"), &["-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", "sine=440:d=2:r=48000", "-c:v", "libx264", "-preset", "ultrafast", "-g", "25", "-c:a", "aac"])
    };
    let (one, two, mov) = (part(1)?, part(2)?, movie()?);
    let (png, exr) = (fixture("one.png", &["-f", "lavfi", "-i", "testsrc2=size=32x18", "-frames:v", "1"])?, fixture("one.exr", &["-f", "lavfi", "-i", "testsrc2=size=32x18", "-frames:v", "1"])?);
    // (graphics are placed where there is a helper that draws them; none is drawn here)
    let k = empty(name);
    let helper = k.dir.join("pounce-web");
    std::fs::write(&helper, "").unwrap();
    pn_media::web::set_helper(helper);
    let home = k.dir.join("Film");
    let mut needs: Vec<(PathBuf, &'static str)> = vec![];
    // each with bytes of its own behind its end, where its kind does not mind
    let mut put = |rel: &str, from: Result<&Path, &str>, called: &'static str| {
        let f = home.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        match from {
            Ok(x) => _ = std::fs::copy(x, &f).unwrap(),
            Err(text) => std::fs::write(&f, text).unwrap(),
        }
        if f.extension().is_some_and(|e| e == "png") {
            let mut b = std::fs::read(&f).unwrap();
            b.extend(rel.as_bytes());
            std::fs::write(&f, b).unwrap()
        }
        needs.push((f.clone(), called));
        f
    };
    // the pool: a recording of two files with what the camera wrote beside each, a movie with a small copy, a sequence, a still, a sound, one that is gone
    let card = put("card/GX010123.MP4", Ok(&one), "GX010123.MP4").parent().unwrap().to_path_buf();
    put("card/GX020123.MP4", Ok(&two), "GX010123.MP4");
    put("card/GX010123.THM", Err("thumb 1"), "GX010123.MP4");
    put("card/GX020123.THM", Err("thumb 2"), "GX010123.MP4");
    let movie = put("src/A001.mov", Ok(&mov), "A001.mov");
    put("src/A001.xml", Err("<sidecar/>"), "A001.mov");
    let small = put("small/A001_Proxy.mov", Ok(&mov), "A001.mov");
    let run: Vec<PathBuf> = (1..=3).map(|i| put(&format!("run/r_000{i}.png"), Ok(&png), "r_0001-0003.png")).collect();
    let still = put("src/P1.png", Ok(&png), "P1.png");
    let sound = home.join("src/s.wav");
    pn_media::write_wav(&sound, 48000, 2, 24, &vec![0.1f32; 96000]).unwrap();
    // by their places
    let (mark, own, cover, letter) = (put("art/mark.png", Ok(&png), "mark.png"), put("art/own.png", Ok(&png), "own.png"), put("art/cover.png", Ok(&png), "cover.png"), put("art/letter.png", Ok(&png), "letter.png"));
    let table = put("art/names.csv", Err("Name\nAnn\n"), "names.csv");
    let (hdr, font) = (put("art/hdr.json", Err("{\"JSONInfo\": {}}"), "hdr.json"), put("art/cinema.ttf", Err("\0\x01\0\0font"), "cinema.ttf"));
    let (node, effect, shared) = (put("luts/node.cube", Err(CUBE), "node.cube"), put("luts/effect.cube", Err(CUBE), "effect.cube"), put("luts/media.cube", Err(CUBE), "media.cube"));
    let model = put("model/m.obj", Err("mtllib m.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl a\nf 1/1 2/2 3/3\n"), "m.obj");
    put("model/m.mtl", Err("newmtl a\nKd 1 1 1\nmap_Kd skin.png\n"), "m.obj");
    put("model/skin.png", Ok(&png), "m.obj");
    let deep = put("deep/d.0001.exr", Ok(&exr), "d.####.exr").with_file_name("d.####.exr");
    put("deep/d.0002.exr", Ok(&exr), "d.####.exr");
    let config = put("ocio/config.ocio", Err(OCIO), "config.ocio");
    put("ocio/show.cube", Err(CUBE), "config.ocio");
    let room = home.join("art/church.wav");
    pn_media::write_wav(&room, 48000, 1, 24, &vec![0.1f32; 4800]).unwrap();
    needs.extend([(sound.clone(), "s.wav"), (room.clone(), "church.wav")]);
    let (gone, dcp) = (home.join("src/gone.png"), home.join("First DCP"));
    std::fs::copy(&png, &gone).unwrap();
    std::fs::create_dir_all(&dcp).unwrap();
    let template = k.dir.join("template");
    std::fs::create_dir_all(&template).unwrap();
    std::fs::write(template.join("g.ograf.json"), json!({"id": "g", "name": "g", "main": "graphic.mjs", "supportsRealTime": false, "supportsNonRealTime": true}).to_string()).unwrap();
    std::fs::write(template.join("graphic.mjs"), "export default class G extends HTMLElement {}\n").unwrap();

    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": home.join("Film.pounce")}));
    let import = |paths: Value, run: bool| k.ok("media_import", json!({"paths": paths, "as_sequence": run}))["imported"][0]["id"].as_str().unwrap().to_string();
    let (rec, a, seq, p1, s) = (import(json!([card]), false), import(json!([movie]), false), import(json!([run[0]]), true), import(json!([still]), false), import(json!([sound]), false));
    import(json!([gone]), false);
    person(&k, "media_proxy", json!({"op": "attach", "ids": [a], "path": small}));
    k.ok("timeline", json!({"op": "create", "name": "Other", "rate": "25", "size": [320, 180]}));
    person(&k, "title", json!({"op": "add", "template": template, "at": "0s", "dur": "2s"}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180], "video_tracks": 2}));
    k.ok("place", json!({"source": {"media": rec}, "mode": "append", "track": "V1"}));
    let c = k.ok("place", json!({"source": {"media": a, "in": "100f", "duration": "25f"}, "mode": "append", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"media": seq}, "mode": "append", "track": "V1"}));
    k.ok("place", json!({"source": {"media": p1, "duration": "2s"}, "mode": "append", "track": "V1"}));
    k.ok("place", json!({"source": {"media": s}, "mode": "overwrite", "at": 0, "track": "A2"}));
    k.ok("lut", json!({"op": "apply", "clips": [c], "lut": node}));
    k.ok("fx", json!({"op": "add", "clips": [c], "type": "lut", "values": {"path": effect}}));
    k.ok("still", json!({"op": "grab", "clip": c, "name": "one"}));
    person(&k, "fx", json!({"op": "add", "target": "master", "type": "convolution", "values": {"ir": room}}));
    k.ok("title", json!({"op": "add", "text": "t", "at": "110f", "dur": "20f", "track": "V2", "values": {"font": "Menlo"}}));
    person(&k, "title", json!({"op": "from_csv", "path": table, "mapping": {"text": "{Name}"}, "at": "150f", "dur": "20f", "track": "V2"}));
    person(&k, "title", json!({"op": "burnin", "values": {"watermark": mark}}));
    person(&k, "title", json!({"op": "burnin", "clips": [c], "values": {"watermark": own}}));
    person(&k, "render", json!({"op": "set", "job": "job:0", "values": {"cover": cover}}));
    k.ok("color_manage", json!({"op": "ocio", "config": config}));
    k.ok("color_manage", json!({"op": "set", "values": {"drt": "pounce2"}}));
    k.ok("comp", json!({"op": "create", "name": "Space"}));
    let comp = k.p().comps.keys().copied().max().unwrap();
    for (kind, f) in [("3d.model", &model), ("deep.read", &deep)] {
        person(&k, "comp", json!({"op": "add", "comp": format!("comp:{comp}"), "kind": kind, "values": {"path": f}}));
    }
    let of: Id = a[6..].parse().unwrap();
    let text = |f: &Path| f.to_string_lossy().into_owned();
    k.app
        .engine
        .doc
        .edit("What commands would ask for", "", |p: &mut Project| {
            p.media_mut(of)?.pipeline = ColorPipeline { mode: PipelineMode::Lut, lut: text(&shared), ..Default::default() };
            p.draft.params.set_text("dynamic_hdr_file", &text(&hdr));
            p.draft.params.set_text("subtitle_font", &text(&font));
            p.draft.params.set_text("base_package", &text(&dcp));
            p.networks.insert("detail".into(), Network { id: "n".into(), name: "A network of mine".into(), sha256: "00".into() });
            let id = p.active_sequence;
            let plug = Effect::new(p.new_id(), "au:aufx:none:none");
            let s = Arc::make_mut(p.sequences.get_mut(&id).unwrap());
            Arc::make_mut(&mut s.audio[1]).afx.push(plug);
            let t = Arc::make_mut(&mut s.video[1]);
            let c = t.clips.iter_mut().find(|c| c.kind == ClipKind::Title).unwrap();
            Arc::make_mut(c).runs.push(TextRun { from: 0, to: 1, image: text(&letter), ..Default::default() });
            Ok(())
        })
        .unwrap();
    k.ok("project", json!({"op": "save"}));
    std::fs::remove_file(&gone).unwrap();
    k.ok("project_get", json!({}));
    let template = pn_engine::carry::along::of(&k.p()).files;
    assert!(!template.is_empty());
    needs.extend(template.into_iter().map(|f| (f.1, "a graphic")));
    needs.extend(k.p().stills.iter().map(|s| (PathBuf::from(&s.image_path), "one")));
    needs.iter().for_each(|f| assert!(f.0.is_file(), "{}", f.0.display()));
    Some(Film { k, home, needs, said: vec!["gone.png", "Menlo", "First DCP", "au:aufx:none:none", "A network of mine"] })
}
/// What of `files` is neither below `d`, as it is, nor said.
fn lacks<'a>(files: impl Iterator<Item = &'a (PathBuf, &'static str)>, d: &Path, said: &str) -> Vec<String> {
    let there = below(d);
    let same = |f: &Path| there.get(file_name(&f.to_string_lossy())).is_some_and(|v| v.iter().any(|x| std::fs::read(x).unwrap() == std::fs::read(f).unwrap()));
    files.filter(|(f, called)| !same(f) && !said.contains(file_name(&f.to_string_lossy())) && !said.contains(called)).map(|f| f.0.display().to_string()).collect()
}
fn says(w: &Value) -> String {
    ["warnings", "left_out", "fonts", "failed"].map(|k| w[k].to_string()).join(" ")
}
/// Every way that takes a film, or its media, to another place.
#[test]
fn every_way_has_every_file_or_says_which_it_has_not() {
    let _home = Home::new();
    let Some(f) = everything("mend69-ways") else { return };
    let (k, at) = (&f.k, |n: &str| f.k.dir.join(n));
    let mut bad = vec![];
    // the archives have all of it
    let archives = [("window", person(k, "project", json!({"op": "archive", "path": at("window")}))), ("agent", k.ok("project_package", json!({"op": "archive", "path": at("agent"), "media": "both"})))];
    for (way, w) in &archives {
        println!("{way}: {w:#}");
        let said = says(w);
        bad.extend(lacks(f.needs.iter(), &at(way), "").into_iter().map(|x| format!("{way}: {x} is not in it")));
        bad.extend(f.said.iter().filter(|n| !said.contains(**n)).map(|n| format!("{way}: {n} is not said: {said}")));
        // (whoever reads the warnings alone)
        let warned = w["warnings"].to_string();
        bad.extend(f.said.iter().filter(|n| *way == "window" && !warned.contains(**n)).map(|n| format!("{way}: no warning of {n}: {warned}")));
        // (nothing else is said: whoever reads it can believe it)
        let n = w["left_out"].as_array().unwrap().len();
        if n != f.said.len() - 1 {
            bad.push(format!("{way}: {n} things are said to be left out: {}", w["left_out"]))
        }
    }
    assert_eq!(below(&at("window")).keys().collect::<Vec<_>>(), below(&at("agent")).keys().collect::<Vec<_>>(), "one archive is as the other");
    assert_eq!(k.ok("project_package", json!({"op": "verify", "path": at("window")}))["intact"], true);
    // without media: one line for them, and all the rest
    let w = person(k, "project", json!({"op": "archive", "path": at("bare"), "media": false}));
    assert!(w["warnings"].to_string().contains("media are not in it, as asked (6)"), "{w}");
    let rest = f.needs.iter().filter(|x| ["art", "luts", "model", "ocio"].iter().any(|d| x.0.starts_with(f.home.join(d))));
    bad.extend(lacks(rest, &at("bare"), &says(&w)).into_iter().map(|x| format!("without media: {x}")));
    // packages
    for (way, a) in [("write", json!({"media": "both"})), ("write", json!({"media": "none"})), ("handoff", json!({}))] {
        let (n, mut args) = (at(&format!("{way}-{}.pouncepkg", a["media"].as_str().unwrap_or("proxies"))), a.clone());
        (args["op"], args["path"]) = (json!(way), json!(n));
        let w = k.ok("project_package", args);
        let to = at(&format!("unpacked-{way}-{}", a["media"].as_str().unwrap_or("proxies")));
        pn_engine::carry::package::unpack(&n, &to, &pn_engine::carry::package::Watch::none()).unwrap();
        let said = says(&w);
        bad.extend(lacks(f.needs.iter(), &to, if a["media"] == "both" { "" } else { &said }).into_iter().map(|x| format!("{way} {a}: {x}")));
        bad.extend(f.said.iter().filter(|n| !said.contains(**n)).map(|n| format!("{way} {a}: {n} is not said: {said}")));
    }
    // copies of media
    let ids: Vec<String> = k.p().media.keys().map(|i| format!("media:{i}")).collect();
    let w = person(k, "media_manage", json!({"op": "copy", "to": at("copies"), "ids": ids}));
    let pool = f.needs.iter().filter(|x| ["card", "src", "run"].iter().any(|d| x.0.starts_with(f.home.join(d))));
    bad.extend(lacks(pool, &at("copies"), "").into_iter().map(|x| format!("copies: {x}")));
    assert!(w["failed"].to_string().contains("gone.png"), "{w}");
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The archive of the window is opened where it lies, on another Mac: another library, and nothing of the film but the archive. The same pictures, and every file that it names is in it.
#[test]
fn on_another_mac_it_is_the_same_film() {
    let here = Home::new();
    let Some(f) = everything("mend69-there") else { return };
    let (was, places) = (f.k.pictures(&SEEN), |p: &Project| places::list(p).into_keys().filter(|x| x.0.read()).collect::<Vec<_>>());
    let before = places(&f.k.p());
    person(&f.k, "project", json!({"op": "archive", "path": f.k.dir.join("Archive")}));
    f.k.ok("project", json!({"op": "close"}));
    let away = f.k.dir.join("Away");
    std::fs::rename(&f.home, &away).unwrap();
    let moved = f.k.dir.join("On another disk");
    std::fs::rename(f.k.dir.join("Archive"), &moved).unwrap();
    drop(here);
    let _there = Home::new();
    let o = empty("mend69-there-2");
    o.ok("project", json!({"op": "open", "path": moved.join("Film.pounce")}));
    let p = o.p();
    let after = places(&p);
    assert_eq!(after.len(), before.len(), "{after:#?}\n{before:#?}");
    let lost: Vec<_> = after.iter().filter(|(k, s)| !(Path::new(s).starts_with(&moved) && places::there(*k, s))).map(|x| x.1.clone()).collect();
    assert!(lost.len() == 2 && lost.iter().any(|s| s.ends_with("gone.png")) && lost.iter().any(|s| s.ends_with("First DCP")), "{lost:#?}");
    assert_eq!(p.media.values().filter(|m| m.offline).map(|m| m.name.as_str()).collect::<Vec<_>>(), ["gone.png"]);
    let rec = p.media.values().find(|m| m.path.ends_with("GX010123.MP4")).unwrap();
    assert_eq!(pn_media::probe(Path::new(&rec.path)).unwrap().video[0].frames, 100, "both pieces of the recording");
    let keys = pn_engine::carry::along::keys(&p);
    assert!(!keys.is_empty() && keys.iter().all(|k| pn_media::web::installed(k).is_ok()), "its graphics are in the library there");
    let now = o.pictures(&SEEN);
    for (i, n) in SEEN.iter().enumerate() {
        assert!(was[i] == now[i], "frame {n} is another picture")
    }
    // and whoever goes on there hands on all of it
    let w = person(&o, "project", json!({"op": "archive", "path": o.dir.join("Again")}));
    let moved = |x: &(PathBuf, &'static str)| (x.0.strip_prefix(&f.home).map_or_else(|_| x.0.clone(), |r| away.join(r)), x.1);
    let all: Vec<(PathBuf, &'static str)> = f.needs.iter().map(moved).filter(|x| x.0.is_file()).collect();
    assert_eq!(lacks(all.iter(), &o.dir.join("Again"), ""), Vec::<String>::new(), "{w:#}");
}
/// A recording of two files, of which the second is not there any more: the archive has the first, and says by its name which one it has not. So do a package and copies of media.
#[test]
fn a_piece_that_is_not_there_is_said() {
    let _home = Home::new();
    let Some(f) = everything("mend69-piece") else { return };
    let second = f.home.join("card/GX020123.MP4");
    std::fs::remove_file(&second).unwrap();
    let k = &f.k;
    let w = person(k, "project", json!({"op": "archive", "path": k.dir.join("window")}));
    assert!(w["warnings"].to_string().contains("GX020123.MP4 is a part of the recording, and is not there"), "{w:#}");
    assert_eq!(lacks(f.needs.iter().filter(|x| x.0.is_file() && !x.0.ends_with("GX020123.THM")), &k.dir.join("window"), ""), Vec::<String>::new());
    let w = k.ok("project_package", json!({"op": "write", "path": k.dir.join("a.pouncepkg"), "media": "originals"}));
    assert!(w["left_out"].to_string().contains("GX020123.MP4 is a part"), "{w:#}");
    let id = k.p().media.values().find(|m| m.path.ends_with("GX010123.MP4")).map(|m| format!("media:{}", m.id)).unwrap();
    let w = person(k, "media_manage", json!({"op": "copy", "to": k.dir.join("copies"), "ids": [id]}));
    assert!(w["failed"].to_string().contains("GX020123.MP4 is a part"), "{w:#}");
}
