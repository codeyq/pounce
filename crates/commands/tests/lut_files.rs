//! LUT files: those that a project names and that are gone, pointing them to another file everywhere, and the preview of a LUT, which is the
//! picture that applying it gives.
use pn_base::*;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// A LUT that turns the picture: red and blue change places, weaker by `k`.
fn write(path: &Path, k: f32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let n = 9;
    let at = |i: usize| i as f32 / (n - 1) as f32;
    let mut table = vec![[0f32; 3]; n * n * n];
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                table[b * n * n + g * n + r] = [at(b) * k, at(g) * k + 0.05, at(r) * k];
            }
        }
    }
    std::fs::write(path, pn_color::Lut { title: "turn".into(), n, table, ..Default::default() }.to_cube()).unwrap();
}
impl Rig {
    fn new(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("pounce-luts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        let clips = [51, 52, 53]
            .iter()
            .enumerate()
            .map(|(i, id)| Arc::new(Clip { id: *id, name: format!("C{i}"), kind: ClipKind::Generator, generator: "smpte_bars".into(), start: Time::SECOND * 2 * i as i64, dur: Time::SECOND * 2, ..Default::default() }))
            .collect();
        let v = Track { id: 5, clips, ..Default::default() };
        let id = p.add_sequence(Sequence { name: "T".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        p.active_sequence = id;
        Rig { app: App::new(Engine::with(Document::new(p))), dir }
    }
    fn call(&self, tool: &str, a: Value) -> Out {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a).json
    }
    fn no(&self, a: Value) -> String {
        match self.app.call(&Ctx::none(), "lut", a.clone()) {
            Ok(o) => panic!("{a} should fail: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn file(&self, name: &str) -> String {
        self.dir.join(name).to_string_lossy().into_owned()
    }
    fn edit(&self, f: impl FnOnce(&mut Project)) {
        self.app.engine.doc.edit("t", "", |p: &mut Project| -> Result<()> { f(p); Ok(()) }).unwrap();
    }
    /// The picture of a clip, as it is now.
    fn picture(&self, clip: usize) -> Vec<[f32; 4]> {
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame(&q, Time::SECOND * 2 * clip as i64 + Time::SECOND, &RenderOpts { quality: Quality::High, ..RenderOpts::new(320, 180) }).unwrap().px
    }
    fn missing(&self) -> Vec<(String, u64)> {
        let o = self.ok("lut", json!({"op": "missing"}));
        o["missing"].as_array().unwrap().iter().map(|m| (m["name"].as_str().unwrap().to_string(), m["uses"].as_u64().unwrap())).collect()
    }
    fn pos(&self) -> usize {
        self.app.engine.doc.position().0
    }
}
#[test]
fn a_missing_lut_is_pointed_to_another_file_everywhere() {
    let r = Rig::new("relink");
    let a = r.file("shoot/look.cube");
    let b = r.file("shoot/other.cube");
    write(Path::new(&a), 0.9);
    write(Path::new(&b), 0.5);
    // in every place that a project names a LUT in: nodes, looks, a kept version, a locked track, media, rules, defaults, groups, the timeline
    r.ok("lut", json!({"op": "apply", "clips": ["clip:51"], "lut": a}));
    r.ok("lut", json!({"op": "look", "clips": ["clip:52"], "lut": a}));
    r.ok("lut", json!({"op": "apply", "clips": ["clip:53"], "lut": b}));
    let of = |lut: &str| {
        let n = Node { id: 900, lut: lut.into(), ..Default::default() };
        Arc::new(Grade { nodes: vec![n], output: 900, ..Default::default() })
    };
    r.edit(|p| {
        let pl = ColorPipeline { mode: PipelineMode::Lut, lut: a.clone(), ..Default::default() };
        p.add_media(MediaItem { name: "m".into(), path: "/m.mov".into(), pipeline: pl.clone(), ..Default::default() });
        p.camera_rules.push(CameraRule { matches: "slog3-sgamut3cine".into(), pipeline: pl });
        p.groups.push(GradeGroup { id: 700, name: "g".into(), pre: Some(of(&a)), ..Default::default() });
        let id = p.active_sequence;
        let s = p.seq_mut(id).unwrap();
        s.grade = Some(of(&a));
        s.clip_mut(52).unwrap().versions.push(of(&a));
        let t = Arc::make_mut(&mut s.video[0]);
        t.locked = true;
    });
    let count = |lut: &str| pn_commands::tools::luts::named(&r.app.engine.doc.snapshot()).iter().find(|n| n.lut == lut).map_or(0, |n| n.uses);
    assert_eq!((count(&a), count(&b)), (7, 1));
    assert!(r.missing().is_empty());
    let (was, two) = (r.picture(0), r.picture(1));
    assert!(was != r.picture(2), "the LUT does something");
    // the file moves away
    let moved = r.file("archive/2026/LOOK.cube");
    std::fs::create_dir_all(Path::new(&moved).parent().unwrap()).unwrap();
    std::fs::rename(&a, &moved).unwrap();
    assert_eq!(r.missing(), [("look.cube".to_string(), 7)]);
    let o = r.ok("lut", json!({"op": "missing"}));
    assert!(o["missing"][0]["nodes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().starts_with("node:51/")), "{o}");
    // a file that is no LUT, one that is not there, a folder without it: refused, and nothing is changed
    let before = r.app.engine.doc.snapshot();
    let no = r.file("text.cube");
    std::fs::write(&no, "this is no LUT").unwrap();
    for (v, says) in [
        (json!({"op": "relink", "path": no}), "cannot be used as a LUT"),
        (json!({"op": "relink", "path": r.file("gone.cube")}), "there is no file"),
        (json!({"op": "relink", "path": r.file("shoot")}), "holds none of"),
        (json!({"op": "relink", "path": moved, "lut": "/x/unknown.cube"}), "the project uses no LUT file"),
        (json!({"op": "relink"}), "path"),
    ] {
        let e = r.no(v.clone());
        assert!(e.contains(says), "{v}: {e}");
    }
    assert!(Arc::ptr_eq(&before, &r.app.engine.doc.snapshot()));
    // pointed to the file where it lies now: every place, one step, and the pictures are those of before
    let pos = r.pos();
    let o = r.ok("lut", json!({"op": "relink", "lut": a, "path": moved}));
    assert_eq!((o["relinked"][0]["uses"].as_u64(), o["still_missing"].as_array().map(Vec::len), r.pos()), (Some(7), Some(0), pos + 1), "{o}");
    assert_eq!((count(&a), count(&moved), count(&b)), (0, 7, 1), "every place, and no other LUT");
    assert!(r.missing().is_empty());
    assert!(r.picture(0) == was && r.picture(1) == two, "the same pictures");
    assert!(r.app.engine.doc.undo());
    assert_eq!((count(&a), count(&moved)), (7, 0), "one undo takes all of it back");
    // by the folder that holds it, whatever its capitals and however deep
    std::fs::remove_file(&b).unwrap();
    write(Path::new(&r.file("archive/more/other.cube")), 0.5);
    assert_eq!(r.missing().len(), 2);
    let e = r.no(json!({"op": "relink", "path": moved}));
    assert!(e.contains("2 LUT files are missing"), "{e}");
    let o = r.ok("lut", json!({"op": "relink", "path": r.file("archive")}));
    assert_eq!(o["relinked"].as_array().unwrap().len(), 2, "{o}");
    assert!(r.missing().is_empty() && count(&moved) == 7 && r.picture(0) == was);
    // another file in its place, though it is not missing
    let third = r.file("third.cube");
    write(Path::new(&third), 0.2);
    r.ok("lut", json!({"op": "relink", "lut": moved, "path": third}));
    assert!(count(&third) == 7 && r.picture(0) != was);
}
/// What is shown before is what one gets: the preview of a LUT and the frame with the LUT applied are the same picture, byte by byte.
#[test]
fn a_preview_is_the_result_of_applying() {
    let r = Rig::new("preview");
    let a = r.file("look.cube");
    write(Path::new(&a), 0.8);
    // footage: what stands between the camera and the timeline is there as well
    let still = r.file("still.png");
    let px = (0..320 * 180).map(|i| [(i % 320) as f32 / 320.0, (i / 320) as f32 / 180.0, 0.3, 1.0]).collect();
    std::fs::write(&still, pn_media::encode_image(&pn_media::Image { w: 320, h: 180, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = r.ok("media_import", json!({"paths": [still]}))["imported"][0]["id"].clone();
    let shot = r.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "overwrite", "at": "6s"}))["video"][0].as_str().unwrap().to_string();
    r.ok("param_set", json!({"target": format!("node:{}/1", &shot[5..]), "values": {"exposure": 0.3}}));
    let frame = |r: &Rig| r.call("frame_get", json!({"op": "frame", "at": ["7s"], "width": 320, "format": "png"})).images.remove(0).bytes;
    let plain = frame(&r);
    let mut seen = vec![];
    for (more, tool) in [
        (json!({}), json!({"op": "apply"})),
        (json!({"mix": 0.4}), json!({"op": "apply", "mix": 0.4})),
        (json!({"stage": "camera"}), json!({"op": "apply", "stage": "camera"})),
        (json!({"stage": "look", "mix": 0.7}), json!({"op": "look", "mix": 0.7})),
    ] {
        for lut in [a.as_str(), "builtin:bleach"] {
            if lut.starts_with("builtin:") && !pn_color::looks::exists("bleach") {
                continue;
            }
            let join = |x: &Value, y: Value| {
                let mut o = x.clone();
                o.as_object_mut().unwrap().extend(y.as_object().unwrap().clone());
                o
            };
            let (pos, before) = (r.pos(), r.app.engine.doc.snapshot());
            let p = r.call("lut", join(&more, json!({"op": "preview", "clip": shot, "lut": lut, "at": "7s", "width": 320, "format": "png"})));
            assert!(r.pos() == pos && Arc::ptr_eq(&before, &r.app.engine.doc.snapshot()), "a preview changes nothing");
            let shown = p.images.into_iter().next().unwrap().bytes;
            r.ok("lut", join(&tool, json!({"clips": [shot], "lut": lut})));
            // (frames are rendered as they are shown; the preview as files are)
            let q = r.app.engine.active().unwrap();
            let img = r.app.engine.render_frame(&q, Time::SECOND * 7, &RenderOpts { quality: Quality::High, ..RenderOpts::new(320, 180) }).unwrap();
            let applied = pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 0.86).unwrap();
            assert!(shown == applied, "{more} {lut}: the preview is another picture");
            assert!(shown != plain, "{more} {lut} does something");
            seen.push(shown);
            assert!(r.app.engine.doc.undo());
        }
    }
    assert!(seen.iter().enumerate().all(|(i, a)| seen[i + 1..].iter().all(|b| a != b)), "every one is another picture");
    let e = format!("{:#}", r.app.call(&Ctx::none(), "lut", json!({"op": "preview", "clip": "clip:51", "lut": r.file("gone.cube")})).err().unwrap());
    assert!(e.contains("gone.cube"), "{e}");
}

/// cm-lut-formats: files of every kind come into the library, do what they say on a picture, and are written as .cube and .clf.
#[test]
fn luts_of_every_kind() {
    let r = Rig::new("kinds");
    let home = pn_base::Home::new();
    let n = 9;
    let want = pn_color::Lut::from_fn(n, "kinds", |v| [v[2] * 0.8, v[1] * 0.9 + 0.05, v[0]]);
    let blue: Vec<[f32; 3]> = (0..n * n * n).map(|i| want.table[(i % n) * n * n + (i / n % n) * n + i / (n * n)]).collect();
    let rows = |v: &[[f32; 3]], k: f32, number: bool| -> String { v.iter().enumerate().map(|(i, v)| { let q = v.map(|x| if k > 1.0 { (x * k).round() } else { x }); if number { format!("{i} {} {} {}\n", q[0], q[1], q[2]) } else { format!("{} {} {}\n", q[0], q[1], q[2]) } }).collect() };
    let files = [
        ("a.cube", want.to_cube()),
        ("a.clf", pn_color::clf::write(&want).unwrap()),
        ("b.ctf", pn_color::clf::write(&want).unwrap()),
        ("a.dat", format!("3DLUTSIZE {n}\n{}", rows(&blue, 1.0, false))),
        ("a.mga", format!("channel 3d\nin {}\nout 65536\nformat lut\nvalues red green blue\n{}", n * n * n, rows(&blue, 65535.0, true))),
        ("a.m3d", format!("in {}\nout 65536\nvalues red green blue\n{}", n * n * n, rows(&blue, 65535.0, false))),
        ("a.vlt", format!("# panasonic vlt file version 1.0\n# source vlt file \"v\"\nLUT_3D_SIZE {n}\n\n{}", rows(&want.table, 4095.0, false))),
        ("a.3dl", format!("0 128 256 384 512 640 768 896 1023\n{}", rows(&blue, 4095.0, false))),
        ("a.spi3d", format!("SPILUT 1.0\n3 3\n{n} {n} {n}\n{}", blue.iter().enumerate().map(|(i, v)| format!("{} {} {} {} {} {}\n", i / (n * n), i / n % n, i % n, v[0], v[1], v[2])).collect::<String>())),
    ];
    let dir = r.dir.join("made");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in &files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    std::fs::write(dir.join("notes.txt"), "no LUT").unwrap();
    let o = r.ok("lut", json!({"op": "import", "paths": [dir]}));
    assert_eq!((o["imported"].as_array().unwrap().len(), o["failed"].as_array().unwrap().len()), (files.len(), 0), "{o}");
    let listed = r.ok("lut", json!({"op": "list"}))["files"].to_string();
    let mut shown = vec![];
    for (name, _) in &files {
        let path = o["imported"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).find(|p| p.ends_with(name)).unwrap().to_string();
        assert!(listed.contains(&path), "{name} is not listed");
        let i = r.ok("lut", json!({"op": "info", "lut": path}));
        assert_eq!((i["size_3d"].as_u64(), i["note"].is_null()), (Some(n as u64), true), "{name}: {i}");
        let at = |k: &str| i["maps"][k].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
        for (k, x) in [("0.0", 0.0f32), ("0.18", 0.18), ("0.5", 0.5), ("1.0", 1.0)] {
            let w = want.sample([x; 3]);
            assert!((0..3).all(|c| (at(k)[c] - w[c] as f64).abs() < 2e-4), "{name} at {k}: {i}");
        }
        // on a picture all of them are the same
        r.ok("lut", json!({"op": "apply", "clips": ["clip:51"], "lut": path}));
        shown.push(r.app.engine.render_frame(&r.app.engine.doc.snapshot().active().unwrap().clone(), Time::ZERO, &RenderOpts::new(64, 36)).unwrap().px);
        // written as both kinds, and read again
        for ext in ["cube", "clf"] {
            let to = r.dir.join(format!("{name}.{ext}"));
            let c = r.ok("lut", json!({"op": "convert", "lut": path, "path": to}));
            assert!(c["size_3d"] == json!(n) && c["note"].is_null() && Path::new(c["path"].as_str().unwrap()) == to, "{c}");
            let back = pn_color::Lut::load(&to).unwrap();
            for i in 0..500 {
                let v = [0.13 * i as f32 % 1.0, 0.37 * i as f32 % 1.0, 0.71 * i as f32 % 1.0];
                let (a, b) = (back.sample(v), want.sample(v));
                assert!((0..3).all(|c| (a[c] - b[c]).abs() < 2e-4), "{name} as {ext} at {v:?}: {a:?} {b:?}");
            }
            let e = r.no(json!({"op": "convert", "lut": path, "path": to}));
            assert!(e.contains("overwrite"), "{e}");
        }
    }
    for s in &shown[1..] {
        assert!(s.iter().zip(&shown[0]).all(|(a, b)| (0..3).all(|c| (a[c] - b[c]).abs() < 1.5 / 255.0)));
    }
    // a list of processes that is no table is made one, and that is said
    let baked = r.dir.join("baked.clf");
    let d = "inBitDepth=\"32f\" outBitDepth=\"32f\"";
    std::fs::write(&baked, format!("<ProcessList id=\"x\" compCLFversion=\"3.0\"><Matrix {d}><Array dim=\"3 3\">0.8 0.2 0 0 1 0 0 0.5 0.5</Array></Matrix><Exponent {d} style=\"basicFwd\"><ExponentParams exponent=\"2\"/></Exponent></ProcessList>")).unwrap();
    let i = r.ok("lut", json!({"op": "info", "lut": baked}));
    assert!(i["note"].as_str().is_some_and(|n| n.contains("no table")) && i["size_3d"] == 65, "{i}");
    let c = r.ok("lut", json!({"op": "convert", "lut": baked, "path": r.dir.join("baked.cube")}));
    assert!(c["note"].as_str().is_some_and(|n| n.contains("no table")), "{c}");
    // a look of the program, and a whole grade, as CLF
    let c = r.ok("lut", json!({"op": "convert", "lut": "builtin:teal_orange", "path": r.dir.join("look.clf")}));
    assert!(c["size_3d"].as_u64().is_some_and(|n| n > 8), "{c}");
    let still = r.dir.join("still.png");
    pn_media::save_image(&still, &pn_media::Image { w: 64, h: 36, px: vec![[0.4, 0.5, 0.6, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    r.ok("media_import", json!({"paths": [still]}));
    let media = *r.app.engine.doc.snapshot().media.keys().next().unwrap();
    r.ok("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "2"}}));
    let clip = r.app.engine.doc.snapshot().active().unwrap().video[0].clips.last().unwrap().id;
    r.ok("lut", json!({"op": "export", "clip": format!("clip:{clip}"), "path": r.dir.join("grade.clf"), "size": 9}));
    assert_eq!(pn_color::Lut::load(&r.dir.join("grade.clf")).unwrap().n, 9);
    // refused
    for (a, why) in [
        (json!({"op": "convert", "lut": "builtin:teal_orange", "path": r.dir.join("x.3dl")}), "clf"),
        (json!({"op": "convert", "lut": "builtin:teal_orange"}), "path"),
        (json!({"op": "convert", "path": r.dir.join("x.clf")}), "lut"),
        (json!({"op": "convert", "lut": r.dir.join("none.vlt"), "path": r.dir.join("x.clf")}), "none.vlt"),
    ] {
        let e = r.no(a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    std::fs::write(r.dir.join("bad.clf"), "<ProcessList><LUT9D/></ProcessList>").unwrap();
    std::fs::write(r.dir.join("bad.txt"), "x").unwrap();
    let o = r.ok("lut", json!({"op": "import", "paths": [r.dir.join("bad.clf"), r.dir.join("bad.txt")]}));
    assert!(o["imported"] == json!([]) && o["failed"][0]["error"].as_str().unwrap().contains("LUT9D") && o["failed"][1]["error"].as_str().unwrap().contains(".vlt"), "{o}");
    drop(home);
}
/// A look and a camera LUT are of recordings. On what shows none nothing is seen of them: an agent is told, with the way that is seen.
#[test]
fn a_look_on_what_is_no_recording_is_said() {
    let r = Rig::new("unseen");
    let a = r.file("look.cube");
    write(Path::new(&a), 0.8);
    let plain = r.picture(0);
    for (v, what) in [
        (json!({"op": "look", "clips": ["clip:51"], "lut": a}), "a look is of recordings and is not seen on clip:51"),
        (json!({"op": "apply", "stage": "camera", "clips": ["clip:51", "clip:52"], "lut": a}), "a camera LUT is of recordings and is not seen on clip:51, clip:52"),
    ] {
        let o = r.ok("lut", v);
        assert!(o["warnings"].to_string().contains(what), "{o}");
        assert!(r.picture(0) == plain, "as it was said: {what}");
    }
    let o = r.ok("grade", json!({"op": "look", "clips": ["clip:53"], "lut": a}));
    assert!(o["warnings"].to_string().contains("not seen on clip:53"), "{o}");
    // what is told instead is seen, and nothing is told of it; taking it off neither
    for v in [json!({"op": "apply", "clips": ["clip:51"], "lut": a}), json!({"op": "look", "clips": ["clip:52"], "lut": ""})] {
        let o = r.ok("lut", v.clone());
        assert!(!o["warnings"].to_string().contains("recordings"), "{v}: {o}");
    }
    assert!(r.picture(0) != plain);
    // a recording: seen, and nothing is told
    let still = r.file("still.png");
    let px = (0..320 * 180).map(|i| [(i % 320) as f32 / 320.0, (i / 320) as f32 / 180.0, 0.3, 1.0]).collect();
    std::fs::write(&still, pn_media::encode_image(&pn_media::Image { w: 320, h: 180, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = r.ok("media_import", json!({"paths": [still]}))["imported"][0]["id"].clone();
    let shot = r.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "overwrite", "at": "6s"}))["video"][0].clone();
    let plain = r.picture(3);
    let o = r.ok("lut", json!({"op": "look", "clips": [shot], "lut": a}));
    assert!(!o["warnings"].to_string().contains("recordings") && r.picture(3) != plain, "{o}");
}
