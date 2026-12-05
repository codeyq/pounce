//! cm-hdr10plus, cm-hdrvivid: dynamic HDR metadata of every picture (SMPTE ST 2094-40; CUVA HDR Vivid) is read from movies and from the files in which it
//! is exchanged, shown in runs of frames, written as those files, and carried by renders of HEVC: of the sources that are shown, or of a file. It is not
//! made from pictures, and says why. The movie with metadata is made by x265 (software) and gets its SEI here; the render is an encoder case
//! (`a_movie_carries_its_dynamic_metadata`, ignored: tools/qa/encoder.py).
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::dynamic_hdr::{Carry, of_render};
use pn_model::dynamic_hdr::{self as dh, Kind, st2094_40, vivid};
use pn_base::FrameRate;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

const FRAMES: usize = 36;

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b-hdr").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn app() -> Arc<App> {
    App::new(Engine::with(Document::new(Project::default())))
}
fn run(a: &App, tool: &str, v: Value) -> pn_base::Result<Value> {
    pn_gpu::autorelease(|| a.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, v)).map(|o| o.json)
}
fn call(a: &App, tool: &str, v: Value) -> Value {
    run(a, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
}
/// The metadata of frame n: scenes of ST 2094-40 of ten frames, of HDR Vivid of twelve.
fn plus(n: usize) -> Vec<u8> {
    let peak = [1000, 4000, 200, 600][n / 10];
    st2094_40::Metadata {
        version: 1,
        light: vec![st2094_40::Light { maxscl: [peak, peak * 9 / 10, peak / 2], average_maxrgb: peak / 8, distribution: st2094_40::PERCENTAGES[0].iter().map(|p| (*p, peak * *p as u32 / 100)).collect(), fraction_bright_pixels: 0 }],
        tone: vec![None],
        ..Default::default()
    }
    .write()
    .unwrap()
}
fn vivid_of(n: usize) -> Vec<u8> {
    let tone = vivid::Tone { target_max_pq: 2080, base: Some(vivid::Base { m_p: 9000, m_m: 24, m_a: 900, m_b: 3, m_n: 10, k1: 1, k2: 1, k3: 2, delta_mode: 0, delta: 0 }), splines: None };
    vivid::Metadata { oriented: vivid::VERSION_1, system_start_code: 1, minimum_maxrgb_pq: 0, average_maxrgb_pq: 1500, variance_maxrgb_pq: 200, maximum_maxrgb_pq: [2900, 3300, 2500][n / 12], tone: Some(vec![tone]), saturation: None }.write().unwrap()
}
/// NAL units of an elementary stream (Annex B), and the stream again with a SEI of the payloads in front of the first slice of every picture.
fn with_sei(es: &[u8], payloads: &dyn Fn(usize) -> Vec<Vec<u8>>) -> Vec<u8> {
    let mut starts = vec![];
    let mut i = 0;
    while i + 3 <= es.len() {
        if es[i] == 0 && es[i + 1] == 0 && es[i + 2] == 1 {
            starts.push(i + 3);
            i += 3
        } else {
            i += 1
        }
    }
    let (mut out, mut picture) = (vec![], 0usize);
    for (k, &s) in starts.iter().enumerate() {
        let mut e = starts.get(k + 1).map_or(es.len(), |n| n - 3);
        while e > s && es[e - 1] == 0 {
            e -= 1
        }
        let nal = &es[s..e];
        // a slice that begins a picture (first_slice_segment_in_pic_flag)
        if nal[0] >> 1 & 63 < 32 && nal[2] & 0x80 != 0 {
            out.extend([0, 0, 0, 1]);
            out.extend(dh::sei_nal(&payloads(picture)));
            picture += 1
        }
        out.extend([0, 0, 0, 1]);
        out.extend(nal)
    }
    out
}
/// 36 frames of x265 (in the order shown: no B-frames) of PQ, with both kinds of metadata in every picture; None without ffmpeg.
fn source(d: &Path) -> Option<PathBuf> {
    let es = d.join("x265.hevc");
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25", "-frames:v", "36", "-threads", "4", "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "keyint=12:bframes=0:log-level=none", "-pix_fmt", "yuv420p10le"])
        .args(["-color_primaries", "bt2020", "-color_trc", "smpte2084", "-colorspace", "bt2020nc"])
        .arg(&es)
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        return None;
    }
    let with = d.join("with.hevc");
    std::fs::write(&with, with_sei(&std::fs::read(&es).unwrap(), &|n| vec![plus(n), vivid_of(n)])).unwrap();
    let mov = d.join("source.mov");
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-r", "25", "-i"]).arg(&with).args(["-c", "copy", "-tag:v", "hvc1"]).arg(&mov).status().is_ok_and(|s| s.success());
    assert!(ok, "ffmpeg does not put the stream into a movie");
    Some(mov)
}

/// What a movie carries is read frame by frame, shown in runs, written as the file of its format and read from that file again: equal.
#[test]
fn what_a_movie_carries_is_read_and_written() {
    let d = dir("read");
    let Some(src) = source(&d) else { return pn_base::skips::missing("ffmpeg") };
    let a = app();
    let r = call(&a, "color_manage", json!({"op": "hdr10plus", "path": src, "to": d.join("plus.json")}));
    assert_eq!((r["frames"].as_u64(), r["with_metadata"].as_u64(), r["scenes"].as_u64()), (Some(36), Some(36), Some(4)), "{r}");
    assert_eq!((r["runs"][1]["from"].as_i64(), r["runs"][1]["frames"].as_i64(), r["runs"][1]["max_nits"].as_f64(), r["runs"][1]["profile"].as_str()), (Some(10), Some(10), Some(400.0), Some("A")), "{r}");
    let json = std::fs::read_to_string(d.join("plus.json")).unwrap();
    assert_eq!(st2094_40::from_json(&json).unwrap(), (0..FRAMES).map(plus).collect::<Vec<_>>());
    // the file shows what the movie shows, and is written again as it is
    let again = call(&a, "color_manage", json!({"op": "hdr10plus", "path": d.join("plus.json"), "to": d.join("again.json")}));
    assert_eq!(again["runs"], r["runs"].as_array().unwrap().iter().map(|x| { let mut x = x.clone(); x.as_object_mut().unwrap().remove("at"); x }).collect::<Value>());
    assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(d.join("again.json")).unwrap()).unwrap(), serde_json::from_str::<Value>(&json).unwrap());
    // HDR Vivid beside it, as XML
    let v = call(&a, "color_manage", json!({"op": "hdrvivid", "path": src, "to": d.join("vivid.xml")}));
    assert_eq!((v["frames"].as_u64(), v["scenes"].as_u64(), v["runs"][2]["from"].as_i64()), (Some(36), Some(3), Some(24)), "{v}");
    assert_eq!(pn_interchange::vivid_from_xml(&std::fs::read(d.join("vivid.xml")).unwrap()).unwrap(), (0..FRAMES).map(vivid_of).collect::<Vec<_>>());
    // a file is not written over without the word
    let e = run(&a, "color_manage", json!({"op": "hdrvivid", "path": src, "to": d.join("vivid.xml")})).unwrap_err();
    assert!(format!("{e:#}").contains("overwrite") || format!("{e:#}").contains("exists"), "{e:#}");
    // imported: the medium says what its pictures carry, and is read by its id
    let m = call(&a, "media_import", json!({"paths": [src]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let id = pn_commands::args::parse_id(&m).unwrap();
    assert_eq!(a.project().media[&id].info.meta.get("video.dynamic_hdr").map(String::as_str), Some("st2094_40, vivid"));
    assert_eq!(call(&a, "color_manage", json!({"op": "hdr10plus", "media": m}))["runs"], r["runs"]);
    // what is not there is named
    let e = format!("{:#}", run(&a, "color_manage", json!({"op": "hdrvivid", "media": "media:99999"})).unwrap_err());
    assert!(e.contains("media:99999"), "{e}");
    std::fs::remove_dir_all(&d).unwrap();
}

/// Making it from pictures is not there: it says why, for both formats, and writes nothing.
#[test]
fn it_is_not_made_from_pictures() {
    let a = app();
    for (op, words) in [("hdr10plus", "adopter agreement"), ("hdrvivid", "CUVA")] {
        let e = format!("{:#}", run(&a, "color_manage", json!({"op": op, "analyze": true})).unwrap_err());
        assert!(e.contains(words) && e.contains("carries what a file has"), "{op}: {e}");
    }
    assert!(Kind::ALL.iter().all(|k| dh::making(*k).is_none()));
}

/// A render takes what the recordings say of the frames that it shows (clips from inside the recording, one after the other, a gap), or what a file
/// says from the first frame of its range on; what does not fit is said, and an output that is not HDR is refused.
#[test]
fn a_render_takes_what_is_shown() {
    let d = dir("render");
    let Some(src) = source(&d) else { return pn_base::skips::missing("ffmpeg") };
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let m = call(&a, "media_import", json!({"paths": [src]}))["imported"][0]["id"].as_str().unwrap().to_string();
    call(&a, "place", json!({"source": {"media": m, "in": "5f", "out": "15f"}, "mode": "append"}));
    call(&a, "place", json!({"source": {"media": m, "in": "20f", "out": "30f"}, "mode": "overwrite", "at": "12f"}));
    let p = a.project();
    let seq = p.seq(p.active_sequence).unwrap().clone();
    let s = pn_engine::export::ExportSettings { dynamic_hdr: Carry::Source, ..Default::default() };
    let rate = FrameRate::new(25, 1);
    let (runs, said) = of_render(&p, &seq, &s, (0, 22), rate, 22, 16, &|| false).unwrap();
    for n in 0..22usize {
        let want = match n {
            0..10 => vec![plus(n + 5), vivid_of(n + 5)],
            10 | 11 => vec![],
            _ => vec![plus(n + 8), vivid_of(n + 8)],
        };
        assert_eq!(dh::at(&runs, n as i64), want.as_slice(), "frame {n}");
    }
    assert!(said.iter().any(|x| x.contains("2 frames show nothing")), "{said:?}");
    // a graded clip is said
    let c = seq.video[0].clips[0].id;
    call(&a, "param_set", json!({"targets": [format!("node:{c}/1")], "values": {"saturation": 1.5}}));
    let p = a.project();
    let seq = p.seq(p.active_sequence).unwrap().clone();
    let (_, said) = of_render(&p, &seq, &s, (0, 22), rate, 22, 16, &|| false).unwrap();
    assert!(said.iter().any(|x| x.contains("10 frames carry the dynamic metadata of a recording whose clip is graded")), "{said:?}");
    // HLG carries HDR Vivid, not ST 2094-40; SDR neither
    let e = of_render(&p, &seq, &s, (0, 22), rate, 22, 18, &|| false).unwrap_err();
    assert!(format!("{e:#}").contains("SMPTE ST 2094-40 is of PQ"), "{e:#}");
    assert!(of_render(&p, &seq, &s, (0, 22), rate, 22, 1, &|| false).is_err());
    // a file, from the first frame of the range on: shorter than the range
    std::fs::write(d.join("plus.json"), serde_json::to_vec(&st2094_40::to_json(&(0..FRAMES).map(plus).collect::<Vec<_>>()[..20], "t", "1").unwrap()).unwrap()).unwrap();
    let f = pn_engine::export::ExportSettings { dynamic_hdr: Carry::File, dynamic_hdr_file: d.join("plus.json").to_string_lossy().into(), ..Default::default() };
    let (runs, said) = of_render(&p, &seq, &f, (0, 22), rate, 22, 16, &|| false).unwrap();
    assert!((0..22).all(|n| dh::at(&runs, n) == if n < 20 { vec![plus(n as usize)] } else { vec![] }.as_slice()));
    assert!(said.iter().any(|x| x.contains("has 20 frames, the render 22")), "{said:?}");
    // the XML file of HDR Vivid on HLG
    std::fs::write(d.join("v.xml"), pn_interchange::vivid_to_xml(&(0..FRAMES).map(vivid_of).collect::<Vec<_>>()).unwrap()).unwrap();
    let x = pn_engine::export::ExportSettings { dynamic_hdr: Carry::File, dynamic_hdr_file: d.join("v.xml").to_string_lossy().into(), ..Default::default() };
    let (runs, _) = of_render(&p, &seq, &x, (0, 22), rate, 22, 18, &|| false).unwrap();
    assert_eq!(dh::at(&runs, 13), [vivid_of(13)].as_slice());
    std::fs::remove_dir_all(&d).unwrap();
}

/// Of several pictures it is that of the one which takes most of the frame: a small one over another is not the picture, nor is one that is hardly there; what
/// covers everything and has no metadata leaves none.
#[test]
fn metadata_is_of_the_picture_that_takes_most_of_the_frame() {
    let d = dir("most");
    let Some(src) = source(&d) else { return pn_base::skips::missing("ffmpeg") };
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let m = call(&a, "media_import", json!({"paths": [src]}))["imported"][0]["id"].clone();
    call(&a, "place", json!({"source": {"media": m, "in": "0f", "out": "10f"}, "mode": "append"}));
    call(&a, "track", json!({"op": "add", "kind": "video"}));
    let up = call(&a, "place", json!({"source": {"media": m, "in": "20f", "out": "30f"}, "mode": "overwrite", "at": "0f", "track": "V2"}))["video"][0].clone();
    let at = |n: usize| {
        let p = a.project();
        let seq = p.seq(p.active_sequence).unwrap().clone();
        let s = pn_engine::export::ExportSettings { dynamic_hdr: Carry::Source, ..Default::default() };
        let (runs, said) = of_render(&p, &seq, &s, (0, 10), FrameRate::new(25, 1), 10, 16, &|| false).unwrap();
        (dh::at(&runs, n as i64).first().cloned(), said.join("; "))
    };
    let set = |v: Value| call(&a, "param_set", json!({"targets": [up], "values": v}));
    assert_eq!(at(3).0, Some(plus(23)), "the upper one covers");
    set(json!({"zoom": 0.5}));
    let x = at(3);
    assert_eq!(x.0, Some(plus(3)), "a quarter of the frame");
    assert!(x.1.contains("more than one picture"), "{}", x.1);
    set(json!({"zoom": 0.9}));
    assert_eq!(at(3).0, Some(plus(23)), "most of it");
    set(json!({"zoom": 1, "opacity": 0.2}));
    assert_eq!(at(3).0, Some(plus(3)), "hardly there");
    set(json!({"opacity": 1, "position": [400, 0]}));
    let x = at(3);
    assert!(x.0 == Some(plus(3)) && !x.1.contains("more than one"), "outside of the frame: {}", x.1);
    set(json!({"position": [0, 0], "opacity": 100, "crop": [0, 290, 0, 0]}));
    let x = at(3);
    assert!(x.0 == Some(plus(3)) && x.1.contains("more than one"), "a tenth of the frame is left of it: {}", x.1);
    set(json!({"crop": [0, 0, 0, 0], "rotation": 90}));
    let x = at(3);
    assert!(x.0 == Some(plus(23)) && x.1.contains("more than one"), "upright it takes nine sixteenths: {}", x.1);
    set(json!({"rotation": 0}));
    // what a mask leaves is not measured: that there is another picture is said
    let fx = call(&a, "fx", json!({"op": "add", "target": up, "type": "mask"}))["fx"][0].clone();
    assert!(at(3).1.contains("more than one"));
    call(&a, "fx", json!({"op": "remove", "fx": fx}));
    assert!(!at(3).1.contains("more than one"));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "10f"}, "mode": "overwrite", "at": "0f", "track": "V2"}));
    assert_eq!(at(3).0, None, "a colour over all of it");
    std::fs::remove_dir_all(&d).unwrap();
}

/// What cannot carry it says what can.
#[test]
fn jobs_that_cannot_carry_it_say_why() {
    let seq = Sequence::default();
    let base = pn_engine::export::ExportSettings { codec: pn_media::VideoCodec::Hevc10, dynamic_hdr: Carry::Source, ..Default::default() };
    let has = |s: &pn_engine::export::ExportSettings, ext: &str, words: &str| s.problems(&seq, ext).iter().any(|x| x.contains(words));
    assert!(!has(&base, "mov", "dynamic") && !has(&base, "mp4", "dynamic"));
    assert!(has(&pn_engine::export::ExportSettings { codec: pn_media::VideoCodec::H264, ..base.clone() }, "mp4", "pictures of H.265"));
    assert!(has(&pn_engine::export::ExportSettings { codec: pn_media::VideoCodec::Prores422Hq, ..base.clone() }, "mov", "pictures of H.265"));
    assert!(has(&base, "mkv", "pictures of H.265"));
    let file = pn_engine::export::ExportSettings { dynamic_hdr: Carry::File, ..base.clone() };
    assert!(has(&file, "mov", "needs dynamic_hdr_file"));
    assert!(has(&pn_engine::export::ExportSettings { dynamic_hdr_file: "/nowhere/x.json".into(), ..file.clone() }, "mov", "is not there"));
    assert!(has(&pn_engine::export::ExportSettings { dynamic_hdr_file: "/nowhere/x.txt".into(), ..file }, "mov", ".json file"));
    // the settings of a job say it, and come back
    let s = pn_engine::export::ExportSettings { dynamic_hdr: Carry::File, dynamic_hdr_file: "/a/b.xml".into(), ..base };
    let back = pn_engine::export::ExportSettings::from_params(&s.to_params("mov").unwrap()).unwrap();
    assert_eq!((back.dynamic_hdr, back.dynamic_hdr_file.as_str()), (Carry::File, "/a/b.xml"));
}

/// The render: a movie of HEVC carries the metadata of the sources that it shows, or of a file, frame by frame (encoder case).
#[test]
#[ignore]
fn a_movie_carries_its_dynamic_metadata() {
    let d = dir("movie");
    let Some(src) = source(&d) else { return pn_base::skips::missing("ffmpeg") };
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    call(&a, "color_manage", json!({"op": "set", "values": {"output": "pq", "peak_nits": 1000}}));
    let m = call(&a, "media_import", json!({"paths": [src]}))["imported"][0]["id"].as_str().unwrap().to_string();
    call(&a, "place", json!({"source": {"media": m, "in": "5f", "out": "15f"}, "mode": "append"}));
    call(&a, "place", json!({"source": {"media": m, "in": "20f", "out": "32f"}, "mode": "append"}));
    std::fs::write(d.join("plus.json"), serde_json::to_vec(&st2094_40::to_json(&(0..FRAMES).map(plus).collect::<Vec<_>>()[..22], "t", "1").unwrap()).unwrap()).unwrap();
    for (name, settings) in [("of-sources.mov", json!({"dynamic_hdr": "source"})), ("file.mp4", json!({"dynamic_hdr": "file", "dynamic_hdr_file": d.join("plus.json")}))] {
        let out = d.join(name);
        let mut s = json!({"codec": "hevc10", "quality": 0.8, "audio": "none", "color_space": "pq"});
        s.as_object_mut().unwrap().extend(settings.as_object().unwrap().clone());
        let j = call(&a, "render", json!({"op": "add", "path": out, "settings": s}));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            let r = call(&a, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
            if !matches!(r["state"].as_str(), Some("queued" | "running")) {
                assert_eq!(r["state"], "done", "{r}");
                break;
            }
            assert!(std::time::Instant::now() < end, "{r}");
        }
        let got = pn_demux::dynamic::read(&out, &|| false).unwrap();
        assert_eq!(got.frames.len(), 22, "{name}");
        for n in 0..22 {
            let want = if name == "file.mp4" { vec![plus(n)] } else if n < 10 { vec![plus(n + 5), vivid_of(n + 5)] } else { vec![plus(n + 10), vivid_of(n + 10)] };
            assert_eq!(got.frames[n], want, "{name}: frame {n}");
        }
        let r = call(&a, "color_manage", json!({"op": "hdr10plus", "path": out}));
        assert_eq!(r["with_metadata"].as_u64(), Some(22), "{r}");
        let i = pn_media::probe(&out).unwrap();
        assert_eq!(i.color_space, "pq", "{name}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
