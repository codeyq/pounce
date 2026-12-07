//! Doors to other programs: drafts of JianYing and CapCut (xchg-jianying), projects that only their own program reads (xchg-proprietary), metadata of Dolby Vision
//! that are handed on (cm-dv-master), and what is answered where there is no way in (out-tape, hw-consoles, fmt-affinity, fmt-dts).
#![allow(dead_code)]
mod common;
use common::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;

const DRAFT: &str = include_str!("../../interchange/tests/jianying/wide.json");
/// An EDL of one cut.
const EDL: &str = "TITLE: Cut\nFCM: NON-DROP FRAME\n\n001  AX       V     C        00:00:00:00 00:00:02:00 01:00:00:00 01:00:02:00\n* FROM CLIP NAME: a.mov\n";
fn film(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36]}));
    k
}
fn draft(k: &Kit, text: &str) -> PathBuf {
    let d = k.dir.join("周末");
    std::fs::create_dir_all(d.join("materials")).unwrap();
    std::fs::write(d.join("draft_content.json"), text).unwrap();
    d
}

// ---- drafts
/// One step that is taken back as one; the same from the folder and from the document in it; a rehearsal does nothing.
#[test]
fn a_draft_is_a_timeline() {
    let k = film("bd-draft");
    let d = draft(&k, DRAFT);
    let before = k.p();
    let o = k.ok("interchange", json!({"op": "import", "path": d, "dry_run": true}));
    assert!(o["outside"].as_array().is_some_and(|x| x.len() == 1 && x[0] == "/Volumes/Cards/Trip"), "{o}");
    assert_eq!(k.p().sequences.len(), before.sequences.len());
    let o = k.ok("interchange", json!({"op": "import", "path": d}));
    assert_eq!((o["active"].clone(), o["timelines"].as_array().map(Vec::len)), (o["timelines"][0].clone(), Some(1)));
    assert!(o["hint"].as_str().is_some_and(|h| h.contains("media_relink")), "{o}");
    let p = k.p();
    let q = p.active().unwrap();
    assert_eq!((q.name.as_str(), q.video.len(), q.audio.len(), q.subs.len()), ("周末", 3, 4, 1));
    // with what it is, not with the project that another program keeps
    assert!(q.came.is_none());
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().sequences.len(), before.sequences.len());
    let o = k.ok("interchange", json!({"op": "import", "path": d.join("draft_content.json"), "name": "Trip"}));
    assert!(o["warnings"].as_array().is_some_and(|w| w.iter().any(|w| w.as_str().unwrap().contains("stickers"))), "{o}");
    assert_eq!(k.p().active().unwrap().name, "Trip");
    let f = k.ok("interchange", json!({"op": "formats"}));
    let f = f["formats"].as_array().unwrap().iter().find(|f| f["id"] == "jianying").unwrap();
    assert_eq!((f["import"].clone(), f["export"].clone()), (json!(true), json!(false)));
}
/// What is encrypted says what to bring instead, and nothing is done; a document that is no medium says what it is.
#[test]
fn an_encrypted_draft_and_a_draft_as_a_medium() {
    let k = film("bd-encrypted");
    let d = draft(&k, &"q83vEjRWeJq83u/+".repeat(99));
    for path in [d.clone(), d.join("draft_content.json")] {
        let e = k.no("interchange", json!({"op": "import", "path": path}));
        assert!(e.contains("encrypted") && e.contains("SRT") && e.contains("movie"), "{e}");
    }
    let d = draft(&k, DRAFT);
    let e = k.no("media_import", json!({"paths": [d.join("draft_content.json")]}));
    assert!(e.contains("is a draft") && e.contains("interchange(op=import)"), "{e}");
    // what a draft does not take is refused
    let e = k.no("interchange", json!({"op": "import", "path": d, "rate": "25"}));
    assert!(e.contains("does not take rate"), "{e}");
}
/// Its media: those of its folder are linked; others when their folder is named.
#[test]
fn media_of_a_draft() {
    let Some(movie) = movie() else { return };
    let k = film("bd-media");
    let other = k.dir.join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::copy(&movie, other.join("out.mov")).unwrap();
    let seg = |m: &str, at: u64| json!({"material_id": m, "target_timerange": {"start": at, "duration": 400000}, "source_timerange": {"start": 0, "duration": 400000}});
    let text = json!({"canvas_config": {"width": 1280, "height": 720}, "fps": 25, "materials": {"videos": [{"id": "a", "path": "materials/in.mov", "type": "video", "duration": 10000000, "width": 320, "height": 180}, {"id": "b", "path": other.join("out.mov"), "type": "video", "duration": 10000000, "width": 320, "height": 180}]}, "tracks": [{"type": "video", "segments": [seg("a", 0), seg("b", 400000)]}]});
    let d = draft(&k, &text.to_string());
    std::fs::copy(&movie, d.join("materials/in.mov")).unwrap();
    let m = |n: &str| k.p().media.values().find(|m| m.name == n).map(|m| (m.offline, m.path.clone(), m.info.video.first().map_or(0, |v| v.width))).unwrap();
    let o = k.ok("interchange", json!({"op": "import", "path": d}));
    assert_eq!(o["outside"], json!([other]));
    assert!(!m("in.mov").0 && m("in.mov").2 > 0, "{:?}", m("in.mov"));
    assert_eq!(m("out.mov"), (true, String::new(), 320));
    // afterwards, by the command that its hint names
    k.ok("media_relink", json!({"op": "auto", "folders": [other], "loose": true}));
    assert!(!m("out.mov").0 && m("out.mov").1.ends_with("elsewhere/out.mov"), "{:?}", m("out.mov"));
    // or before
    k.ok("history", json!({"op": "undo"}));
    k.ok("history", json!({"op": "undo"}));
    let o = k.ok("interchange", json!({"op": "import", "path": d, "search": [other]}));
    assert!(o["outside"].is_null() && !m("out.mov").0, "{o}");
}

// ---- projects of other programs
/// Every ending that is known is answered with what that program exports and Pounce reads, by whichever command.
#[test]
fn every_project_of_another_program_is_answered() {
    let k = film("bd-native");
    for n in pn_engine::natives::NATIVES {
        for e in n.exts {
            let f = k.dir.join(format!("Cut.{e}"));
            std::fs::write(&f, [0x7fu8, 0xfe, 0x80, 1].repeat(300)).unwrap();
            for (tool, a) in [("interchange", json!({"op": "import", "path": f})), ("media_import", json!({"paths": [f]}))] {
                let x = k.no(tool, a);
                let way = match n.way {
                    pn_engine::natives::Way::Timeline(l) => format!("export its timeline there ({l})"),
                    _ => "export the movie there, its captions as SRT".into(),
                };
                assert!(x.contains(&format!("Cut.{e} is a project that only {} reads", n.program)) && x.contains(&way), "{tool} {e}: {x}");
            }
        }
    }
    assert!(k.p().sequences.is_empty() || k.p().sequences.values().all(|s| s.came.is_none()));
}
/// The export that comes back is linked: to the project that was asked for, that lies beside it, or that is named.
#[test]
fn a_timeline_that_comes_back_is_linked() {
    let k = film("bd-returns");
    let there = k.dir.join("out");
    std::fs::create_dir_all(&there).unwrap();
    let put = |n: &str, b: &str| {
        let f = k.dir.join(n);
        std::fs::write(&f, b).unwrap();
        f
    };
    let came = |t: &Value| k.p().seq(pn_commands::id_of(t).unwrap()).unwrap().came.as_deref().cloned();
    let want = |p: &str, g: &str, f: &str| Some(came::Came { project: p.into(), program: g.into(), file: f.into() });
    // nothing was asked for: nothing is linked
    let o = k.ok("interchange", json!({"op": "import", "path": put("out/plain.edl", EDL)}));
    assert_eq!((o["linked"].clone(), came(&o["active"])), (Value::Null, None));
    // asked for, then exported: under any name
    let project = put("Cut.prproj", "x");
    k.no("interchange", json!({"op": "import", "path": project}));
    let o = k.ok("interchange", json!({"op": "import", "path": put("out/Sequence 01.edl", EDL)}));
    assert_eq!(o["linked"], json!({"project": "Cut.prproj", "program": "Premiere Pro", "file": "Sequence 01.edl"}));
    assert_eq!((came(&o["active"]), o["earlier"].clone()), (want("Cut.prproj", "Premiere Pro", "Sequence 01.edl"), json!([])));
    let first = o["active"].clone();
    // the next one knows the one before
    let o = k.ok("interchange", json!({"op": "import", "path": put("out/Cut.edl", EDL)}));
    assert_eq!(o["earlier"], json!([first]));
    // what that program does not write is not its export
    let o = k.ok("interchange", json!({"op": "import", "path": put("out/x.fcpxml", "<fcpxml version='1.10'><resources><format id='r1' frameDuration='1/25s' width='64' height='36'/></resources><library><event><project name='X'><sequence format='r1' duration='1s'><spine><gap offset='0s' duration='1s'/></spine></sequence></project></event></library></fcpxml>")}));
    assert_eq!(o["linked"], Value::Null, "{o}");
    // beside it, by its name: nobody asked
    put("Night.kdenlive", "x");
    let o = k.ok("interchange", json!({"op": "import", "path": put("Night.otio", &json!({"OTIO_SCHEMA": "Timeline.1", "name": "Night", "tracks": {"OTIO_SCHEMA": "Stack.1", "children": []}}).to_string())}));
    assert_eq!(came(&o["active"]), want("Night.kdenlive", "Kdenlive", "Night.otio"));
    // named
    let o = k.ok("interchange", json!({"op": "import", "path": there.join("plain.edl"), "of": k.dir.join("Other.drp")}));
    assert_eq!(came(&o["active"]), want("Other.drp", "DaVinci Resolve", "plain.edl"));
    // it is told, taken back, and in the file
    let g = k.ok("timeline_get", json!({}));
    assert_eq!(g["came_from"]["program"], "DaVinci Resolve", "{g}");
    let n = k.p().sequences.len();
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().sequences.len(), n - 1);
    k.ok("history", json!({"op": "redo"}));
    let f = k.dir.join("film.pounce");
    k.ok("project", json!({"op": "save_as", "path": f}));
    let on_disk = std::fs::read_to_string(&f).unwrap();
    assert!(on_disk.contains("Other.drp") && !on_disk.contains(&k.dir.join("Other.drp").to_string_lossy().into_owned()), "names only");
    for (a, w) in [(json!({"op": "import", "path": there.join("plain.edl"), "of": k.dir.join("a.mov")}), "is none"), (json!({"op": "import", "path": put("out/s.srt", "1\n00:00:00,000 --> 00:00:01,000\nx\n"), "of": project}), "does not take of")] {
        let e = k.no("interchange", a);
        assert!(e.contains(w), "{e}");
    }
}

// ---- metadata of Dolby Vision
/// As such a document is written: a mark of its encoding, lines that end as on Windows, a comment, spaces, no line at its end.
const DV: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<!-- made elsewhere -->\r\n<DolbyLabsMDF  version = '4.0.2'\txmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\r\n  <Outputs><Output><Video><Track><EditRate>25 1</EditRate>\r\n<Shot><UniqueID>a</UniqueID><Record><In>0</In><Duration>30</Duration></Record><PluginNode><DVDynamicData><Level1 level=\"1\"><ImageCharacter>0.0001 0.1 0.7</ImageCharacter></Level1></DVDynamicData></PluginNode></Shot>\r\n<Shot><Record><In>30</In><Duration>20</Duration></Record></Shot></Track></Video></Output></Outputs>\u{4e2d}\u{6587}&amp;&#x41;</DolbyLabsMDF>";
/// In, kept in the project, through a file of it and a copy of the timeline, out: every byte is the same.
#[test]
fn metadata_of_dolby_vision_are_handed_on_byte_for_byte() {
    let k = film("bd-dolby");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [64, 36]}));
    let (f, out) = (k.dir.join("cm.xml"), |n: &str| k.dir.join(n));
    std::fs::write(&f, DV).unwrap();
    let none = k.ok("color_manage", json!({"op": "dolby"}));
    assert!(none["metadata"].is_null() && none["making"].as_str().is_some_and(|m| m.contains("Dolby's own module")), "{none}");
    assert!(k.no("color_manage", json!({"op": "dolby", "to": out("a.xml")})).contains("has no metadata of Dolby Vision"));
    let o = k.ok("color_manage", json!({"op": "dolby", "path": f}));
    let m = &o["metadata"];
    assert_eq!((m["name"].clone(), m["version"].clone(), m["shots"].clone(), m["frames"].clone(), m["bytes"].clone()), (json!("cm.xml"), json!("4.0.2"), json!(2), json!(50), json!(DV.len())));
    // the timeline has no frames: that is said, and nothing is changed for it
    assert!(m["differs"].as_array().is_some_and(|d| d.len() == 1 && d[0].as_str().unwrap().contains("50 frames")), "{o}");
    let same = |n: &str| assert!(std::fs::read(out(n)).unwrap() == DV.as_bytes(), "{n} is not what came in");
    k.ok("color_manage", json!({"op": "dolby", "to": out("a.xml")}));
    same("a.xml");
    // the file that it came from is not needed any more
    std::fs::remove_file(&f).unwrap();
    k.ok("project", json!({"op": "save_as", "path": out("film.pounce")}));
    k.ok("project", json!({"op": "close"}));
    k.run_as(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "project", json!({"op": "open", "path": out("film.pounce"), "discard": true})).unwrap();
    k.ok("color_manage", json!({"op": "dolby", "to": out("b.xml")}));
    same("b.xml");
    assert_eq!(k.ok("timeline_get", json!({}))["dolby_metadata"], "cm.xml");
    // a file that is there is replaced when it is said
    assert!(k.no("color_manage", json!({"op": "dolby", "to": out("b.xml")})).contains("overwrite"));
    // taken away, and back
    k.ok("color_manage", json!({"op": "dolby", "remove": true}));
    assert!(k.ok("color_manage", json!({"op": "dolby"}))["metadata"].is_null());
    k.ok("history", json!({"op": "undo"}));
    k.ok("color_manage", json!({"op": "dolby", "to": out("c.xml")}));
    same("c.xml");
}
/// No verb of it makes, analyses or trims anything; what is no such document is refused and nothing is kept.
#[test]
fn nothing_of_dolby_vision_is_made_here() {
    let k = film("bd-dolby-not");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [64, 36]}));
    assert!(k.no("color_manage", json!({"op": "dolby", "analyze": true})).contains("Dolby's own module"));
    for a in [json!({"op": "dolby", "values": {"lift": 1}}), json!({"op": "dolby", "target": "SDR"}), json!({"op": "dolby", "clips": "all"})] {
        assert!(k.run("color_manage", a.clone()).is_err(), "{a}");
    }
    // (of every command and every word of it)
    for t in pn_commands::tools::all() {
        for op in t.ops {
            assert!(!(op.contains("dolby") && op.contains("trim")) && !op.contains("dv_"), "{} {op}", t.name);
        }
    }
    for (n, b) in [("x.xml", &b"<?xml version='1.0'?><fcpxml/>"[..]), ("y.xml", b"\xff\xfe<\0"), ("z.xml", b"")] {
        let f = k.dir.join(n);
        std::fs::write(&f, b).unwrap();
        assert!(k.no("color_manage", json!({"op": "dolby", "path": f})).contains("is no metadata of Dolby Vision"));
    }
    std::fs::write(k.dir.join("big.xml"), [b"<DolbyLabsMDF>".to_vec(), vec![b' '; 17 << 20]].concat()).unwrap();
    assert!(k.no("color_manage", json!({"op": "dolby", "path": k.dir.join("big.xml")})).contains("bytes"));
    assert!(k.p().sequences.values().all(|s| s.dolby.is_none()));
}

// ---- where there is no way in
fn kind(tool: &str, e: &str) -> String {
    pn_commands::errors::told(tool, e)["code"].as_str().unwrap().to_string()
}
/// A tape is not recorded: the answer is of its kind and names what takes its place.
#[test]
fn a_tape_is_answered_with_a_file() {
    let k = film("bd-tape");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [64, 36]}));
    k.ok("param_set", json!({"target": format!("timeline:{}", k.p().active_sequence), "values": {"start_timecode": "10:00:00:00"}}));
    let e = k.no("capture", json!({"op": "tape_out"}));
    assert!(e.contains("tape output is not supported") && e.contains("10:00:00:00"), "{e}");
    let t = pn_commands::errors::told("capture", &e);
    assert_eq!((t["code"].as_str(), t["call"]["tool"].as_str(), t["call"]["args"]["op"].as_str()), (Some("unsupported"), Some("render"), Some("add")), "{t}");
    // and what it names does that
    k.ok("place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "1"}, "mode": "append"}));
    k.ok("render", json!({"op": "add", "start": false}));
    assert_eq!(k.p().queue.len(), 1);
}
/// A console that speaks a protocol of its own: the same. What a desk of Mackie Control or HUI does is in b_surfaces.rs, with a desk that is simulated.
#[test]
fn a_console_is_answered_with_what_is_driven() {
    let k = film("bd-console");
    for a in [json!({"op": "console"}), json!({"op": "console", "device": "S6"})] {
        let e = k.no("device", a);
        assert!(e.contains("not supported") && e.contains("Mackie Control") && e.contains("HUI") && e.contains("OSC"), "{e}");
        let t = pn_commands::errors::told("device", &e);
        assert_eq!((t["code"].as_str(), t["call"]["tool"].as_str()), (Some("unsupported"), Some("device")), "{t}");
    }
}
/// The refusals of what others keep to themselves are of one kind.
#[test]
fn what_only_others_read_is_of_one_kind() {
    for f in ["Cut.prproj", "Film.imovielibrary", "Poster.afphoto", "Mix.dts"] {
        let e = pn_engine::natives::way_round(std::path::Path::new(f)).unwrap();
        assert_eq!(kind("interchange", &e), "unsupported", "{e}");
    }
}
/// What Affinity exports and the answer names: the same picture as PSD, TIFF, PDF and SVG is opened, and its colours are the document's within a dE of 1.
#[test]
fn what_affinity_exports_is_opened() {
    use pn_image::psd::make::{L, psd, tiff};
    const N: u32 = 64;
    // four fields
    let fields: [[u8; 3]; 4] = [[200, 40, 60], [30, 120, 210], [240, 220, 40], [60, 60, 60]];
    let of = |x: u32, y: u32| fields[(y * 2 / N * 2 + x * 2 / N) as usize];
    let px: Vec<[u16; 4]> = (0..N * N).map(|i| { let c = of(i % N, i / N); [c[0], c[1], c[2], 255].map(|v| v as u16 * 257) }).collect();
    let layer = || L { name: "all", rect: [0, 0, N as i32, N as i32], opacity: 255, visible: true, blend: b"norm", section: 0, px: px.clone(), packed: false };
    let rect = |i: usize| (i as u32 % 2 * N / 2, i as u32 / 2 * N / 2);
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{N}\" height=\"{N}\">{}</svg>", (0..4).map(|i| format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"rgb({},{},{})\"/>", rect(i).0, rect(i).1, N / 2, N / 2, fields[i][0], fields[i][1], fields[i][2])).collect::<String>());
    let k = film("bd-affinity");
    let icc = std::fs::read("/System/Library/ColorSync/Profiles/sRGB Profile.icc").unwrap();
    for (n, b) in [("a.psd", psd(N, N, 8, &[layer()], &px)), ("a.tif", tiff(N, N, 8, &[layer()], &px, true)), ("a.svg", svg.into_bytes()), ("a.pdf", pdf(N, &fields, &icc))] {
        let f = k.dir.join(n);
        std::fs::write(&f, b).unwrap();
        let o = k.ok("media_import", json!({"paths": [f]}));
        assert_eq!(o["imported"].as_array().map(Vec::len), Some(1), "{n}: {o}");
        // (a page is drawn in a space of its own)
        let m = k.p().media.values().find(|m| m.name == n).unwrap().clone();
        let space = pn_color::space(m.color_space());
        let (w, h, got) = pn_media::thumbnail(&f, 0, pn_base::Time::ZERO, N, N, true).unwrap();
        for i in 0..4u32 {
            let (x, y) = ((i % 2 * 2 + 1) * w / 4, (i / 2 * 2 + 1) * h / 4);
            let p = &got[((y * w + x) * 4) as usize..][..3];
            let light = space.gamut.to(pn_color::Gamut::Rec709).apply([p[2], p[1], p[0]].map(|v| space.tf.decode(v as f64 / 255.0)));
            let want = fields[i as usize].map(|v| { let v = v as f64 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
            let d = delta(light, want);
            assert!(d < 1.0, "{n}, field {i}: dE {d:.2}, {p:?}");
        }
    }
}
/// A page with four fields in the colours of a profile, as programs of pictures write it.
fn pdf(n: u32, fields: &[[u8; 3]; 4], icc: &[u8]) -> Vec<u8> {
    let (mut o, mut at) = (b"%PDF-1.4\n".to_vec(), vec![]);
    let h = n / 2;
    let s: String = fields.iter().enumerate().map(|(i, c)| format!("/C cs {:.5} {:.5} {:.5} sc {} {} {h} {h} re f ", c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0, i as u32 % 2 * h, if i < 2 { h } else { 0 })).collect();
    let text = |s: String| s.into_bytes();
    for b in [
        text("<< /Type /Catalog /Pages 2 0 R >>".into()),
        text("<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into()),
        text(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {n} {n}] /Contents 4 0 R /Resources << /ColorSpace << /C [/ICCBased 5 0 R] >> >> >>")),
        text(format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len())),
        [text(format!("<< /N 3 /Length {} >>\nstream\n", icc.len())), icc.to_vec(), text("\nendstream".into())].concat(),
    ] {
        at.push(o.len());
        o.extend(format!("{} 0 obj\n", at.len()).bytes());
        o.extend(b);
        o.extend(b"\nendobj\n");
    }
    let x = o.len();
    o.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    at.iter().for_each(|a| o.extend(format!("{a:010} 00000 n \n").bytes()));
    o.extend(format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n", at.len() + 1).bytes());
    o
}
/// CIE 1976 dE of two lights on the primaries of Rec.709.
fn delta(a: [f64; 3], b: [f64; 3]) -> f64 {
    let lab = |l: [f64; 3]| {
        let v = pn_color::Gamut::Rec709.to_xyz().apply(l);
        let w = pn_color::white_xyz(pn_color::D65);
        let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
        let x = [0, 1, 2].map(|i| f(v[i] / w[i]));
        [116.0 * x[1] - 16.0, 500.0 * (x[0] - x[1]), 200.0 * (x[1] - x[2])]
    };
    let (a, b) = (lab(a), lab(b));
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}
/// A movie whose sound is DTS: it is in the project with what it is, its sound is said to have no decoder, with the way to PCM, where it comes in, where it is read
/// and where it would be heard. No other sound, and no fewer channels, take its place.
#[test]
fn sound_in_dts_is_said_not_made_up() {
    let args = ["-f", "lavfi", "-i", "testsrc2=s=64x36:r=25:d=2", "-f", "lavfi", "-i", "aevalsrc=0.2*sin(440*2*PI*t)|0.2*sin(550*2*PI*t)|0.1*sin(660*2*PI*t)|0|0.1*sin(770*2*PI*t)|0.1*sin(880*2*PI*t):c=5.1:s=48000:d=2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "dca", "-strict", "-2", "-b:a", "768k"];
    let Some(f) = fixture("dts.mkv", &args) else { return };
    let k = film("bd-dts");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    let o = k.ok("media_import", json!({"paths": [f]}));
    let way = |t: &str| assert!(t.contains("sound in DTS, for which there is no decoder") && t.contains("WAV or FLAC") && t.contains("all its channels"), "{t}");
    way(o["no_sound_decoder"][0]["why"].as_str().unwrap_or_else(|| panic!("{o}")));
    assert!(o.to_string().contains("the sound of dts.mkv is sound in DTS"), "{o}");
    let id = o["imported"][0]["id"].clone();
    let g = k.ok("media_get", json!({"ids": [id], "fields": ["streams"]}));
    let a = &g["items"][0]["streams"]["audio"][0];
    assert_eq!((a["codec"].clone(), a["channels"].clone()), (json!("dts"), json!(6)), "{g}");
    way(a["no_decoder"].as_str().unwrap_or_else(|| panic!("{g}")));
    // opened, it is an error of the kind that a decoder would take away
    let e = pn_media::open_audio(&f, 0, 48000).err().unwrap_or_else(|| panic!("something was opened"));
    way(&format!("{e:#}"));
    assert_eq!(pn_media::MediaError::of(&e), Some(pn_media::Fault::Decoder));
    assert_eq!(kind("media_get", &format!("{e:#}")), "unsupported");
    // and a render refuses rather than being silent
    k.ok("place", json!({"source": {"media": id}, "mode": "append"}));
    assert!(k.p().active().unwrap().audio.iter().any(|t| !t.clips.is_empty()), "its sound is on the timeline, as what it is");
    let to = k.dir.join("mix.wav");
    let said = match k.run("render", json!({"op": "add", "path": to, "settings": {"kind": "audio_only", "audio": "pcm24"}})) {
        Err(e) => format!("{e:#}"),
        Ok(j) => k.run("job", json!({"op": "wait", "job": j["job"], "timeout": 25})).map_or_else(|e| format!("{e:#}"), |v| v.to_string()),
    };
    assert!(said.contains("the sound of dts.mkv cannot be read") && !to.exists(), "{said}");
}
/// Whoever is kept to folders is kept to them by what a document spells out, however it spells it: in JSON every letter can be a number.
#[test]
fn a_path_in_other_letters_is_the_same_path() {
    let k = film("bd-fence");
    k.app.set_limits("", &k.dir.to_string_lossy()).unwrap();
    let agent = pn_commands::Ctx { actor: "agent:x", ..pn_commands::Ctx::none() };
    let hidden = "\\u002fVolumes\\u002fSecret\\u002fa.mov";
    let seg = r#"{"material_id": "a", "target_timerange": {"start": 0, "duration": 1000000}}"#;
    let draft_text = |p: &str| format!(r#"{{"canvas_config": {{}}, "materials": {{"videos": [{{"id": "a", "path": "{p}"}}]}}, "tracks": [{{"type": "video", "segments": [{seg}]}}]}}"#);
    let otio = |p: &str| format!(r#"{{"OTIO_SCHEMA": "Timeline.1", "name": "T", "tracks": {{"OTIO_SCHEMA": "Stack.1", "children": [{{"OTIO_SCHEMA": "Track.1", "kind": "Video", "children": [{{"OTIO_SCHEMA": "Clip.1", "name": "a", "source_range": {{"OTIO_SCHEMA": "TimeRange.1", "start_time": {{"OTIO_SCHEMA": "RationalTime.1", "rate": 25, "value": 0}}, "duration": {{"OTIO_SCHEMA": "RationalTime.1", "rate": 25, "value": 25}}}}, "media_reference": {{"OTIO_SCHEMA": "ExternalReference.1", "target_url": "{p}"}}}}]}}]}}}}"#);
    for (name, text) in [("draft", &draft_text as &dyn Fn(&str) -> String), ("otio", &otio)] {
        let read = |p: &str| {
            let f = if name == "draft" { draft(&k, &text(p)) } else { k.dir.join("cut.otio") };
            if name == "otio" {
                std::fs::write(&f, text(p)).unwrap();
            }
            k.run_as(&agent, "interchange", json!({"op": "import", "path": f})).map_err(|e| format!("{e:#}"))
        };
        let own = k.dir.join("mine.mov").to_string_lossy().into_owned();
        assert!(read(&own).is_ok(), "{name}: {:?}", read(&own).err());
        for p in ["/Volumes/Secret/a.mov", hidden] {
            let n = k.p().sequences.len();
            let e = read(p).err().unwrap_or_else(|| panic!("{name} {p} was read"));
            assert!(e.contains("none of the folders") && k.p().sequences.len() == n, "{name} {p}: {e}");
        }
    }
}
