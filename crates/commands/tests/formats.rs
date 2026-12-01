//! Formats from the import to the render through commands: RAW time-lapses, image sequences, layers and vector graphics, animations, alpha, what is
//! burned in, individual clips, stems, names and presets. Pictures and sound only: the hardware encoder is not used (`formats_movies.rs` does).
#[path = "../../media/tests/common/dng.rs"]
mod dng;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/formats").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn call(a: &App, tool: &str, v: Value) -> Value {
    a.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
fn fails(a: &App, tool: &str, v: Value) -> String {
    match a.call(&Ctx::none(), tool, v) {
        Ok(o) => panic!("{tool} worked: {}", o.json),
        Err(e) => format!("{e:#}"),
    }
}
fn empty() -> Arc<App> {
    App::new(Engine::with(Document::new(Project::default())))
}
/// A timeline of 25 fps with a solid for a second.
fn solid(w: u32, h: u32) -> Arc<App> {
    let a = empty();
    call(&a, "timeline", json!({"op": "create", "name": "EP01", "rate": "25", "size": [w, h]}));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}));
    a
}
fn render(a: &App, v: Value) -> Value {
    let j = call(a, "render", v);
    loop {
        let r = call(a, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
        if !matches!(r["state"].as_str(), Some("queued" | "running")) {
            assert_eq!(r["state"], "done", "{r}");
            return r;
        }
    }
}
fn tool(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).output().ok()?;
    assert!(o.status.success(), "{cmd} {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}
/// RGBA of every frame of an animation, as ffmpeg decodes it.
fn decoded(f: &Path) -> Option<Vec<u8>> {
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(f).args(["-fps_mode", "passthrough", "-pix_fmt", "rgba", "-f", "rawvideo", "-"]).output().ok()?;
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    Some(o.stdout)
}
/// Value of a parameter in an answer of param_get.
fn param(v: &Value, id: &str) -> Value {
    v["params"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap_or_else(|| panic!("{id} is not in {v}"))["value"].clone()
}
fn media(a: &App, r: &Value) -> Id {
    r["imported"][0]["id"].as_str().unwrap_or_else(|| panic!("{r}")).trim_start_matches("media:").parse().unwrap_or_else(|_| panic!("{a:p} {r}"))
}
fn mean(img: &pn_media::Image) -> [f32; 3] {
    let n = img.px.len() as f32;
    std::array::from_fn(|c| img.px.iter().map(|p| p[c]).sum::<f32>() / n)
}

// ------------------------------------------------------------------ in
/// A time-lapse of RAW photographs: one clip, because its intervals say so, with its hole told; single when asked; developed, rendered, undone.
#[test]
fn raw_time_lapse() {
    let d = dir("lapse");
    for i in (1..=26u32).filter(|i| *i != 9) {
        dng::write(&d.join(format!("DSC_{i:04}.DNG")), 512, 320, &format!("2026:09:03 06:{:02}:{:02}", i * 5 / 60, i * 5 % 60), |_, _| [0.01 * i as f64; 3]);
    }
    let a = empty();
    // photographs one by one when that is asked for; what looks like a time-lapse is said
    let r = call(&a, "media_import", json!({"paths": [d], "bins": false, "as_sequence": false}));
    assert_eq!(r["imported"].as_array().unwrap().len(), 25);
    assert_eq!((r["lapses"][0]["count"].as_u64(), r["lapses"][0]["interval_s"].as_f64().map(|x| x.round()), r["lapses"][0]["one_clip"].as_bool()), (Some(25), Some(5.0), Some(false)), "{r}");
    a.engine.doc.undo();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [512, 320]}));
    // and one clip by itself
    let held = a.engine.doc.snapshot();
    let r = call(&a, "media_import", json!({"paths": [d], "bins": false}));
    assert_eq!((r["lapses"][0]["count"].as_u64(), r["lapses"][0]["one_clip"].as_bool()), (Some(25), Some(true)), "{r}");
    a.engine.doc.undo();
    assert_eq!(*a.engine.doc.snapshot(), *held, "one step");
    a.engine.doc.redo();
    // the folder again brings nothing new; a picture that is named by itself is one
    let again = call(&a, "media_import", json!({"paths": [d], "bins": false}));
    assert_eq!((again["imported"].as_array().unwrap().len(), again["existing"].as_array().unwrap().len()), (0, 1), "{again}");
    let one = call(&a, "media_import", json!({"paths": [d.join("DSC_0005.DNG")], "bins": false}));
    assert_eq!((one["imported"].as_array().unwrap().len(), one["imported"][0]["name"].as_str()), (1, Some("DSC_0005.DNG")), "{one}");
    a.engine.doc.undo();
    // photographs of a walk, and numbered pictures without a date, are asked about: single, and listed
    let walk = dir("lapse-walk");
    for i in 1..=30u32 {
        dng::write(&walk.join(format!("DSC_{i:04}.DNG")), 512, 320, &format!("2026:09:03 06:{:02}:{:02}", i * i / 60, i * i % 60), |_, _| [0.1; 3]);
    }
    let w = call(&a, "media_import", json!({"paths": [walk], "bins": false}));
    assert_eq!((w["imported"].as_array().unwrap().len(), w["lapses"].is_null(), w["alike"][0]["count"].as_u64()), (30, true, Some(30)), "{w}");
    assert!(w["alike"][0]["first"].as_str().unwrap().ends_with("DSC_0001.DNG"), "{w}");
    a.engine.doc.undo();
    let m = media(&a, &r);
    assert_eq!(r["imported"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["imported"][0]["name"], "DSC_0001-0026.DNG");
    assert!(r["imported"][0]["video"].as_str().unwrap().starts_with("512x320 25 fps"), "{r}");
    assert!(r["imported"][0]["holes"].as_str().unwrap().contains("no files for 9"), "{r}");
    // the same again is there already
    assert_eq!(call(&a, "media_import", json!({"paths": [d], "as_sequence": true}))["existing"].as_array().unwrap().len(), 1);
    let p = a.engine.doc.snapshot();
    let item = p.media[&m].clone();
    assert_eq!((item.info.video[0].frames, item.info.start_tc, item.info.duration), (26, Some(1), FrameRate::new(25, 1).from_frame(26)));
    call(&a, "timeline", json!({"op": "from_media", "name": "lapse", "media": [format!("media:{m}")]}));
    let light = |frame: i64| {
        let out = d.join(format!("f{frame}-{}.exr", a.engine.doc.revision()));
        render(&a, json!({"op": "add", "path": out, "from": frame as f64 / 25.0, "to": (frame + 1) as f64 / 25.0, "settings": {"kind": "still", "image_format": "exr", "color_space": "linear-rec709", "bypass_grades": true, "damaged": "conceal"}}));
        mean(&pn_media::load_image(&out).unwrap())[1]
    };
    let base = light(19);
    assert!(light(4) < base, "the pictures get brighter");
    // a stop up, through the same door as every other parameter; the copy for renders is another picture
    call(&a, "param_set", json!({"target": format!("media:{m}"), "values": {"raw_exposure": 1.0}}));
    assert_eq!(a.engine.doc.snapshot().media[&m].decode.raw.exposure, 100);
    let up = light(19);
    assert!(up > base * 1.3, "{base} {up}");
    let words = call(&a, "param_get", json!({"target": format!("media:{m}"), "params": ["raw_exposure", "raw_temperature", "sequence_rate"]}));
    assert_eq!((param(&words, "raw_exposure").as_f64(), param(&words, "sequence_rate")), (Some(1.0), json!("25")));
    // undo takes it back, byte for byte
    call(&a, "param_set", json!({"target": format!("media:{m}"), "values": {"raw_exposure": 2.0}}));
    a.engine.doc.undo();
    assert_eq!(a.engine.doc.snapshot().media[&m].decode.raw.exposure, 100);
    call(&a, "param_set", json!({"target": format!("media:{m}"), "values": {"raw_exposure": null}}));
    assert_eq!(a.engine.doc.snapshot().media[&m].decode, item.decode);
    assert!((light(19) - base).abs() < 1e-3);
    // the other names of the same thing
    call(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"raw": {"temperature": 4000, "highlights": false}, "attributes": {}}}));
    let x = a.engine.doc.snapshot().media[&m].decode.raw;
    assert!(x.kelvin == 4000 && x.clip_highlights);
    assert!(fails(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"raw": {"temperature": 100}}})).contains("2000 to 50000"));
    assert!(fails(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"part": 2}})).contains("no layers"));
    // another rate: as long as it has frames
    call(&a, "param_set", json!({"target": format!("media:{m}"), "values": {"sequence_rate": "12"}}));
    assert_eq!(a.engine.doc.snapshot().media[&m].info.duration, FrameRate::new(12, 1).from_frame(26));
    // a render does not deliver the hole without a word
    let out = d.join("all.png");
    let set = json!({"kind": "image_sequence", "image_format": "png8"});
    assert!(fails(&a, "render", json!({"op": "add", "path": out, "settings": set})).contains("DSC_0009.DNG is missing"));
    let j = call(&a, "render", json!({"op": "add", "path": out, "force": true, "settings": set}));
    let r = call(&a, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert!(r["state"] == "failed" && r["error"].as_str().unwrap().contains("damaged"), "{r}");
    // three pictures that came to it later are its own (too few to be a clip of their own): the folder again brings no stills
    let other = dir("lapse-later");
    let shot = |i: u32| dng::write(&other.join(format!("DSC_{i:04}.DNG")), 512, 320, &format!("2026:09:03 06:{:02}:{:02}", i * 5 / 60, i * 5 % 60), |_, _| [0.01 * i as f64; 3]);
    (1..=26).for_each(shot);
    let b = empty();
    assert_eq!(call(&b, "media_import", json!({"paths": [other], "bins": false}))["imported"].as_array().unwrap().len(), 1);
    (27..=29).for_each(shot);
    let held = b.engine.doc.snapshot().media.len();
    let r = call(&b, "media_import", json!({"paths": [other], "bins": false}));
    assert!(r["imported"].as_array().unwrap().is_empty() && !r["existing"].as_array().unwrap().is_empty(), "{r}");
    assert_eq!(b.engine.doc.snapshot().media.len(), held);
    // photographs that only have the next numbers are no part of it: they come
    for i in 30..=32u32 {
        dng::write(&other.join(format!("DSC_{i:04}.DNG")), 512, 320, &format!("2026:09:03 09:{:02}:{:02}", i * i % 50, i * 7 % 60), |_, _| [0.2; 3]);
    }
    let r = call(&b, "media_import", json!({"paths": [other], "bins": false}));
    let names: Vec<&str> = r["imported"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).collect();
    assert_eq!(names, ["DSC_0030.DNG", "DSC_0031.DNG", "DSC_0032.DNG"], "{r}");
    assert!(r["existing"].as_array().unwrap().len() == 1, "{r}");
    // a clip that was asked for keeps its pictures, and what came later is single
    let c = empty();
    call(&c, "media_import", json!({"paths": [walk], "bins": false, "as_sequence": true}));
    let again = |n: usize| {
        let r = call(&c, "media_import", json!({"paths": [walk], "bins": false}));
        assert_eq!((r["imported"].as_array().unwrap().len(), r["existing"].as_array().unwrap().len()), (n, 1), "{r}");
    };
    again(0);
    for i in 31..=32u32 {
        dng::write(&walk.join(format!("DSC_{i:04}.DNG")), 512, 320, &format!("2026:09:03 08:{:02}:{:02}", i * i / 60, i * i % 60), |_, _| [0.1; 3]);
    }
    again(2);
}
#[test]
fn image_sequence_with_a_gap() {
    let d = dir("sequence");
    for i in (1..=100u32).filter(|i| *i != 42) {
        let px = vec![[i as f32 / 100.0, 0.5, 0.5, 1.0]; 64 * 36];
        pn_media::save_image(&d.join(format!("shot.{i:04}.exr")), &pn_media::Image { w: 64, h: 36, px, color_space: "linear-rec709".into() }, pn_media::ImageFormat::Exr, 1.0).unwrap();
    }
    let a = empty();
    let r = call(&a, "media_import", json!({"paths": [d], "rate": "24"}));
    assert_eq!(r["imported"].as_array().unwrap().len(), 1, "{r}");
    let m = media(&a, &r);
    let i = a.engine.doc.snapshot().media[&m].info.clone();
    assert_eq!((i.video[0].frames, i.video[0].rate, i.meta["sequence.holes"].as_str(), i.start_tc), (100, FrameRate::new(24, 1), "42", Some(1)));
    // a pattern is the same run
    let r = call(&a, "media_import", json!({"paths": [d.join("shot.%04d.exr")]}));
    assert_eq!((r["existing"].as_array().unwrap().len(), r["failed"].as_array().unwrap().len()), (1, 0), "{r}");
    // each as a picture of its own when that is wanted
    let r = call(&a, "media_import", json!({"paths": [d.join("shot.0007.exr")], "as_sequence": false}));
    assert_eq!(a.engine.doc.snapshot().media[&media(&a, &r)].info.video[0].frames, 1);
}
#[test]
fn layers_pages_and_drawings() {
    use pn_image::psd::make::{L, psd};
    let d = dir("documents");
    let l = |name, rect: [i32; 4], c: [u16; 4]| L { name, rect, opacity: 255, visible: true, blend: b"norm", section: 0, px: vec![c; ((rect[3] - rect[1]) * (rect[2] - rect[0])) as usize], packed: true };
    let layers = [l("ground", [0, 0, 60, 80], [0x4000, 0x8000, 0xc000, 0xffff]), l("标题", [10, 20, 30, 50], [0xffff, 0, 0, 0x8000])];
    std::fs::write(d.join("poster.psd"), psd(80, 60, 8, &layers, &vec![[0x4000, 0x8000, 0xc000, 0xffff]; 80 * 60])).unwrap();
    std::fs::write(d.join("logo.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50" viewBox="0 0 100 50"><rect x="10" y="10" width="30" height="30" fill="#ff0000"/><circle cx="70" cy="25" r="15" fill="#00ff00" fill-opacity="0.5"/></svg>"##).unwrap();
    std::fs::write(d.join("plan.pdf"), pdf(&[(200, 100), (100, 300)])).unwrap();
    let a = empty();
    let names = |r: &Value| r["imported"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    // documents in a folder of footage stay where they are, drawings come along
    let r = call(&a, "media_import", json!({"paths": [d], "bins": false}));
    assert_eq!(names(&r), ["logo.svg", "poster.psd"]);
    let r = call(&a, "media_import", json!({"paths": [d.join("poster.psd"), d.join("plan.pdf")], "parts": true}));
    assert_eq!(names(&r), ["poster.psd · ground", "poster.psd · 标题", "plan.pdf · 1", "plan.pdf · 2"]);
    let p = a.engine.doc.snapshot();
    let size = |n: &str| p.media.values().find(|m| m.name == n).map(|m| (m.info.video[0].width, m.info.video[0].height, m.info.video[0].alpha)).unwrap();
    assert_eq!((size("plan.pdf · 1"), size("plan.pdf · 2"), size("logo.svg"), size("poster.psd · 标题")), ((200, 100, true), (100, 300, true), (100, 50, true), (80, 60, true)));
    // the layer: where it is, as transparent as it is
    let m = p.media.values().find(|m| m.name == "poster.psd · 标题").unwrap().clone();
    let s = pn_media::open_video(Path::new(&m.path), 0, pn_media::OpenOptions { downscale: 0, decode: m.source(), ..Default::default() }).unwrap();
    let f = s.get(0).unwrap();
    let at = |x: usize, y: usize| f.pb.map_read(0, |b, row| [0, 1, 2, 3].map(|c| b[y * row + x * 4 + c])).unwrap();
    assert_eq!((at(35, 20), at(5, 5), at(19, 20)), ([0, 0, 255, 128], [0; 4], [0; 4]));
    // drawings are as sharp as they are large: the edge of the square lies between two pixels at 8 times its size
    let m = p.media.values().find(|m| m.name == "logo.svg").unwrap().clone();
    for (side, k) in [(100u16, 1usize), (800, 8)] {
        let o = pn_media::OpenOptions { downscale: 0, decode: Decode { long_side: side, ..Default::default() }, ..Default::default() };
        let f = pn_media::open_video(Path::new(&m.path), 0, o).unwrap().get(0).unwrap();
        assert_eq!(f.pb.width(), side as u32);
        let at = |x: usize, y: usize| f.pb.map_read(0, |b, row| [0, 1, 2, 3].map(|c| u16::from_le_bytes([b[y * row + x * 8 + c * 2], b[y * row + x * 8 + c * 2 + 1]]))).unwrap();
        assert_eq!((at(10 * k, 25 * k), at(10 * k - 1, 25 * k), at(40 * k - 1, 25 * k), at(40 * k, 25 * k)), ([65535, 0, 0, 65535], [0; 4], [65535, 0, 0, 65535], [0; 4]), "{side}");
        let green = at(70 * k, 25 * k);
        assert!(green[1] > 65000 && green[0] < 300 && (green[3] as i32 - 32768).abs() < 400, "{green:?}");
    }
    // what is no document says so
    std::fs::write(d.join("broken.pdf"), b"%PDF-1.4 nothing").unwrap();
    std::fs::write(d.join("broken.svg"), b"<svg").unwrap();
    let r = call(&a, "media_import", json!({"paths": [d.join("broken.pdf"), d.join("broken.svg"), d.join("logo.svg")], "bins": false}));
    assert_eq!(r["failed"].as_array().unwrap().len(), 2, "{r}");
}
/// A flattened document is the picture that was painted, with 8 and with 16 bits, however transparent it is (Photoshop keeps its colours on white); its
/// layers can be had as items of their own.
#[test]
fn flattened_documents_equal_their_reference() {
    use pn_commands::difference::delta_e;
    use pn_image::psd::make::{L, psd};
    let d = dir("flattened");
    let (w, h) = (96u32, 64u32);
    // colours that run one way, from opaque to nothing the other
    let px: Vec<[f32; 4]> = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32 / (w - 1) as f32, (i / w) as f32 / (h - 1) as f32);
            [x, y, 1.0 - x * y, (1.25 - 1.5 * x).clamp(0.0, 1.0)]
        })
        .collect();
    let png = d.join("reference.png");
    pn_media::save_image(&png, &pn_media::Image { w, h, px: px.clone(), color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let composite = |f: &Path| {
        let a = empty();
        let m = media(&a, &call(&a, "media_import", json!({"paths": [f]})));
        call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [w, h]}));
        call(&a, "color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
        call(&a, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1", "params": {"color": [0.1, 0.35, 0.2, 1.0]}}, "mode": "append"}));
        call(&a, "place", json!({"source": {"media": format!("media:{m}"), "duration": "1"}, "mode": "on_top", "at": "0"}));
        assert_eq!(a.engine.doc.snapshot().media[&m].info.video[0].alpha, true);
        let out = d.join("out").join(format!("{}.png", pn_base::file_stem(&f.to_string_lossy())));
        std::fs::create_dir_all(out.parent().unwrap()).unwrap();
        render(&a, json!({"op": "add", "path": out, "overwrite": true, "settings": {"kind": "still", "image_format": "png16"}}));
        pn_media::load_image(&out).unwrap()
    };
    let want = composite(&png);
    for bits in [8u16, 16] {
        let code = |v: f32| if bits == 8 { (v * 255.0).round() as u16 * 257 } else { (v * 65535.0).round() as u16 };
        let flat: Vec<[u16; 4]> = px.iter().map(|p| [0, 1, 2, 3].map(|c| code(if c == 3 { p[3] } else { p[c] * p[3] + 1.0 - p[3] }))).collect();
        let one = |name, rect: [i32; 4], c: [u16; 4]| L { name, rect, opacity: 255, visible: true, blend: b"norm", section: 0, px: vec![c; ((rect[3] - rect[1]) * (rect[2] - rect[0])) as usize], packed: true };
        let layers = [one("ground", [0, 0, 64, 96], [0x4000, 0x8000, 0xc000, 0xffff]), one("title", [10, 20, 30, 50], [0xffff, 0, 0, 0x8000]), one("over", [0, 0, 8, 8], [0, 0xffff, 0, 0xffff])];
        let f = d.join(format!("painted{bits}.psd"));
        std::fs::write(&f, psd(w, h, bits, &layers, &flat)).unwrap();
        let got = composite(&f);
        let e = delta_e(&want, &got);
        println!("{bits} bits: mean {:.3}, largest {:.3}", e.mean, e.max);
        assert!(e.max < 1.0, "{bits} bits: {e:?}");
        // where nothing is, nothing of the white is left
        let nothing = want.px[(10 * w + 90) as usize];
        assert!((0..3).all(|c| (got.px[(10 * w + 90) as usize][c] - nothing[c]).abs() < 2e-3));
        // the thumbnail lies on black, not on the white
        let (tw, _, t) = pn_media::thumbnail(&f, 0, Time::ZERO, w, h, true).unwrap();
        assert!(t[((10 * tw + tw - 4) * 4) as usize..][..3].iter().all(|v| *v < 8), "{:?}", &t[((10 * tw + tw - 4) * 4) as usize..][..4]);
        let (i, th) = ((20 * tw + 40) as usize, px[(20 * w + 40) as usize]);
        assert!((0..3).all(|c| (t[i * 4 + 2 - c] as f32 / 255.0 - th[c] * th[3]).abs() < 0.015), "{:?} {th:?}", &t[i * 4..][..4]);
        // layers, each an item, from the lowest up
        let a = empty();
        let r = call(&a, "media_import", json!({"paths": [f], "parts": true}));
        let names: Vec<String> = r["imported"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["ground", "title", "over"].map(|n| format!("painted{bits}.psd · {n}")));
        let p = a.engine.doc.snapshot();
        let m = p.media.values().find(|m| m.name.ends_with("title")).unwrap().clone();
        let s = pn_media::open_video(Path::new(&m.path), 0, pn_media::OpenOptions { downscale: 0, decode: m.decode.source(), ..Default::default() }).unwrap();
        assert_eq!((m.info.video[0].width, m.info.video[0].height, m.info.video[0].alpha, s.get(0).unwrap().pb.width()), (96, 64, true, 96));
    }
}
/// Pages with a black frame around white.
fn pdf(pages: &[(u32, u32)]) -> Vec<u8> {
    let mut o = b"%PDF-1.4\n".to_vec();
    let mut at = vec![];
    let mut obj = |o: &mut Vec<u8>, body: String| {
        at.push(o.len());
        o.extend(format!("{} 0 obj\n{body}\nendobj\n", at.len()).bytes());
    };
    obj(&mut o, "<< /Type /Catalog /Pages 2 0 R >>".into());
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
    obj(&mut o, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()));
    for (i, (w, h)) in pages.iter().enumerate() {
        obj(&mut o, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R >>", 4 + i * 2));
        let s = format!("0 0 0 RG 4 w 2 2 {} {} re S", w - 4, h - 4);
        obj(&mut o, format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len()));
    }
    let x = o.len();
    o.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for a in &at {
        o.extend(format!("{a:010} 00000 n \n").bytes());
    }
    o.extend(format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n", at.len() + 1).bytes());
    o
}
/// Alpha that a file has, and what a person says about it.
#[test]
fn alpha_is_read_as_it_is_or_as_it_is_said() {
    let d = dir("alpha-in");
    let f = d.join("glass.png");
    // half transparent white, stored straight
    pn_media::save_image(&f, &pn_media::Image { w: 64, h: 36, px: vec![[1.0, 1.0, 1.0, 0.5]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let a = empty();
    let m = media(&a, &call(&a, "media_import", json!({"paths": [f]})));
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    call(&a, "color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
    call(&a, "place", json!({"source": {"media": format!("media:{m}"), "duration": "1"}, "mode": "append"}));
    let shot = |k: usize| {
        let out = d.join(format!("out{k}.png"));
        render(&a, json!({"op": "add", "path": out, "settings": {"kind": "still", "image_format": "png16"}}));
        mean(&pn_media::load_image(&out).unwrap())[1]
    };
    // over black: white at half
    let auto = shot(0);
    call(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"alpha": "ignore"}}));
    assert!((shot(1) - 1.0).abs() < 0.01);
    call(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"alpha": "premultiplied"}}));
    // white that was multiplied already is brighter than its alpha allows: all of it is there
    let pre = shot(2);
    call(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"attributes": {"alpha": "straight"}}}));
    let straight = shot(3);
    assert!((straight - auto).abs() < 1e-4 && pre > straight + 0.2, "{auto} {pre} {straight}");
    assert!((0.4..0.8).contains(&auto), "{auto}");
}
/// Pixels that are not square: a circle is one.
#[test]
fn anamorphic_pictures_are_desqueezed() {
    let d = dir("anamorphic");
    let f = d.join("squeezed.png");
    // a circle that a 2 x lens has squeezed
    let (w, h) = (200u32, 200u32);
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = (((i % w) as f32 - 99.5) * 2.0, (i / w) as f32 - 99.5);
            let v = if x.hypot(y) < 80.0 { 1.0 } else { 0.0 };
            [v, v, v, 1.0]
        })
        .collect();
    pn_media::save_image(&f, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let a = empty();
    let m = media(&a, &call(&a, "media_import", json!({"paths": [f]})));
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [400, 200]}));
    call(&a, "place", json!({"source": {"media": format!("media:{m}"), "duration": "1"}, "mode": "append"}));
    call(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"attributes": {"par": 2.0}}}));
    assert_eq!(a.engine.doc.snapshot().media[&m].info.video[0].width, 400);
    a.engine.doc.undo();
    assert_eq!(a.engine.doc.snapshot().media[&m].info.video[0].width, 200);
    a.engine.doc.redo();
    let out = d.join("out.png");
    render(&a, json!({"op": "add", "path": out, "settings": {"kind": "still", "image_format": "png8"}}));
    let i = pn_media::load_image(&out).unwrap();
    let run = |it: &mut dyn Iterator<Item = [f32; 4]>| it.filter(|p| p[1] > 0.5).count();
    let wide = run(&mut (0..400).map(|x| i.px[100 * 400 + x]));
    let high = run(&mut (0..200).map(|y| i.px[y * 400 + 200]));
    assert!((wide as i32 - high as i32).abs() <= 2 && (158..=162).contains(&high), "{wide} {high}");
    // 1.33 means four thirds
    call(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"par": 1.33}}));
    assert_eq!(a.engine.doc.snapshot().media[&m].decode.par, 13_333);
    call(&a, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"par": 0}}));
    assert_eq!(a.engine.doc.snapshot().media[&m].info.video[0].width, 200);
}

// ------------------------------------------------------------------ out
#[test]
fn animations_are_what_was_asked_for() {
    let d = dir("animation");
    let a = solid(320, 180);
    call(&a, "title", json!({"op": "add", "text": "Pounce", "dur": "1s"}));
    for (format, ext) in [("gif", "gif"), ("apng", "png"), ("webp", "webp")] {
        let out = d.join(format!("a.{ext}"));
        let r = render(&a, json!({"op": "add", "path": out, "settings": {"kind": "animation", "animation": format, "rate": "12", "loops": 3, "width": 160, "height": 90}}));
        assert_eq!((r["frames_done"].as_i64(), r["path"].as_str()), (Some(12), out.to_str()), "{r}");
        let size = std::fs::metadata(&out).unwrap().len();
        assert!(size > 500 && size < 160 * 90 * 4 * 12, "{size}");
        if format == "webp" {
            let Some(info) = tool("webpmux", &["-info", out.to_str().unwrap()]) else { continue };
            assert!(info.contains("Canvas size: 160 x 90") && info.contains("Number of frames: 12") && info.contains("Loop Count : 3"), "{info}");
            // 12 a second: 83 and 84 ms, a second in all
            let delays: u32 = info.lines().filter_map(|l| l.split_whitespace().nth(6)?.parse::<u32>().ok().filter(|_| l.trim_start().starts_with(|c: char| c.is_ascii_digit()))).sum();
            assert_eq!(delays, 1000, "{info}");
        } else if let Some(px) = decoded(&out) {
            assert_eq!(px.len(), 160 * 90 * 4 * 12, "{format}");
            let t = tool("ffprobe", &["-v", "error", "-show_entries", "packet=pts_time,duration_time", "-of", "csv=p=0", out.to_str().unwrap()]).unwrap();
            assert_eq!(t.lines().filter(|l| !l.trim().is_empty()).count(), 12, "{t}");
        }
    }
    // lossless ones are the same pictures; the sizes are as they were estimated, within a factor
    if let (Some(x), Some(y)) = (decoded(&d.join("a.png")), decoded(&d.join("a.gif"))) {
        let diff = x.iter().zip(&y).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>() / x.len() as f64;
        assert!(diff < 6.0, "{diff}");
    }
    let first = pn_media::load_image(&d.join("a.webp")).unwrap();
    let same = pn_media::load_image(&d.join("a.png")).unwrap();
    let off = first.px.iter().zip(&same.px).map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs())).fold(0.0, f32::max);
    assert!(off < 1.5 / 255.0, "{off}");
    // what cannot be is said before anything is written
    assert!(fails(&a, "render", json!({"op": "add", "path": d.join("b.gif"), "settings": {"kind": "animation", "animation": "gif", "rate": "60"}})).contains("at most 50"));
    assert!(fails(&a, "render", json!({"op": "add", "path": d.join("b.mp4"), "settings": {"kind": "animation", "animation": "gif"}})).contains("animations need"));
}
#[test]
fn transparent_places_stay_transparent() {
    let d = dir("alpha-out");
    let a = empty();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    // half transparent green on nothing
    let f = d.join("in.png");
    let px = (0..64 * 64).map(|i| if i % 64 < 32 { [0.2, 0.8, 0.4, 0.5] } else { [0.0; 4] }).collect();
    pn_media::save_image(&f, &pn_media::Image { w: 64, h: 64, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    call(&a, "color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
    let m = media(&a, &call(&a, "media_import", json!({"paths": [f]})));
    call(&a, "place", json!({"source": {"media": format!("media:{m}"), "duration": "1"}, "mode": "append"}));
    for (name, set) in [
        ("a.png", json!({"kind": "still", "image_format": "png16", "alpha": "straight"})),
        ("a.tif", json!({"kind": "still", "image_format": "tiff16", "alpha": "straight"})),
        ("a.exr", json!({"kind": "still", "image_format": "exr", "alpha": "premultiplied", "color_space": "srgb"})),
        ("a.gif", json!({"kind": "animation", "animation": "gif", "alpha": "straight", "rate": "5"})),
        ("a.webp", json!({"kind": "animation", "animation": "webp", "alpha": "straight", "rate": "5"})),
    ] {
        let out = d.join(name);
        render(&a, json!({"op": "add", "path": out, "settings": set}));
        let i = pn_media::load_image(&out).unwrap();
        let (l, r) = (i.px[20 * 64 + 10], i.px[20 * 64 + 50]);
        assert!(r[3] < 1e-3, "{name}: {r:?}");
        let tol = if name.ends_with("gif") { continue } else if name.ends_with("webp") { 0.012 } else { 0.004 };
        assert!((l[3] - 0.5).abs() < tol, "{name}: {l:?}");
        for (c, v) in [0.2f32, 0.8, 0.4].into_iter().enumerate() {
            assert!((l[c] - v).abs() < tol * 2.0, "{name}: {l:?}");
        }
    }
    // premultiplied on request; without alpha it lies on black, as ever
    render(&a, json!({"op": "add", "path": d.join("p.png"), "settings": {"kind": "still", "image_format": "png16", "alpha": "premultiplied"}}));
    let p = pn_media::load_image(&d.join("p.png")).unwrap().px[20 * 64 + 10];
    assert!((p[1] - 0.4).abs() < 0.004 && (p[3] - 0.5).abs() < 0.004, "{p:?}");
    render(&a, json!({"op": "add", "path": d.join("n.png"), "settings": {"kind": "still", "image_format": "png16"}}));
    assert!(pn_media::load_image(&d.join("n.png")).unwrap().px.iter().all(|p| p[3] == 1.0));
    assert!(fails(&a, "render", json!({"op": "add", "path": d.join("x.jpg"), "settings": {"kind": "still", "image_format": "jpeg", "alpha": "straight"}})).contains("no alpha channel"));
    assert!(fails(&a, "render", json!({"op": "add", "path": d.join("x.mov"), "settings": {"codec": "prores422_hq", "alpha": "straight"}})).contains("ProRes 4444"));
}
/// What is burned in can be read in the picture.
#[test]
fn burned_in_texts_say_the_frame() {
    let d = dir("burn");
    let a = solid(1280, 720);
    let out = d.join("f.png");
    render(&a, json!({"op": "add", "path": out, "from": 0.48, "to": 0.52, "settings": {"kind": "still", "image_format": "png8", "burn_timecode": true, "burn_top_left": "{timeline} F{frame}", "burn_bottom_right": "REVIEW", "watermark": "POUNCE", "watermark_position": "center", "watermark_size": 20}}));
    let i = pn_media::load_image(&out).unwrap();
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    let lines = pn_vision::apple::text(&pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb), &["en-US"], true, None).unwrap();
    let seen = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" | ");
    for want in ["00:00:00:12", "EP01", "F12", "REVIEW", "POUNCE"] {
        assert!(seen.replace(' ', "").contains(want), "{want} is not in: {seen}");
    }
    // a picture as watermark, in its corner, as large as asked for
    let logo = d.join("logo.png");
    pn_media::save_image(&logo, &pn_media::Image { w: 40, h: 20, px: vec![[1.0, 0.0, 0.0, 1.0]; 800], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let out = d.join("w.png");
    render(&a, json!({"op": "add", "path": out, "settings": {"kind": "still", "image_format": "png8", "watermark": logo, "watermark_position": "top_right", "watermark_size": 25, "watermark_opacity": 100}}));
    let i = pn_media::load_image(&out).unwrap();
    let red: Vec<(usize, usize)> = (0..i.px.len()).filter(|k| i.px[*k][0] > 0.7 && i.px[*k][1] < 0.3).map(|k| (k % 1280, k / 1280)).collect();
    let (x0, x1) = (red.iter().map(|p| p.0).min().unwrap(), red.iter().map(|p| p.0).max().unwrap() + 1);
    let (y0, y1) = (red.iter().map(|p| p.1).min().unwrap(), red.iter().map(|p| p.1).max().unwrap() + 1);
    assert!(((x1 - x0) as i32 - 320).abs() <= 2 && ((y1 - y0) as i32 - 160).abs() <= 2 && x1 > 1200 && y0 < 60, "{x0}..{x1} {y0}..{y1}");
    assert!(fails(&a, "render", json!({"op": "add", "path": d.join("x.png"), "settings": {"kind": "still", "image_format": "png8", "burn_top": "{nope}"}})).contains("{nope}"));
}
/// A file for every clip, named after its source, with the handles that the source has.
#[test]
fn individual_clips() {
    let d = dir("individual");
    let a = empty();
    for (n, frames) in [("A", 20u32), ("B", 30)] {
        for i in 0..frames {
            let v = i as f32 / 100.0 + if n == "B" { 0.5 } else { 0.0 };
            pn_media::save_image(&d.join(format!("{n}.{i:04}.exr")), &pn_media::Image { w: 64, h: 36, px: vec![[v, v, v, 1.0]; 64 * 36], color_space: "linear-rec709".into() }, pn_media::ImageFormat::Exr, 1.0).unwrap();
        }
    }
    let r = call(&a, "media_import", json!({"paths": [d], "rate": "25", "bins": false}));
    let ids: Vec<String> = r["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [128, 72]}));
    // A 3..13, B 5..15, A 0..5
    for (m, from, to) in [(0, 3, 13), (1, 5, 15), (0, 0, 5)] {
        call(&a, "place", json!({"source": {"media": ids[m], "in": from as f64 / 25.0, "out": to as f64 / 25.0}, "mode": "append"}));
    }
    let out = d.join("out");
    let r = render(&a, json!({"op": "add", "path": out.join("{source}.exr"), "settings": {"kind": "image_sequence", "image_format": "exr", "mode": "individual", "handles": 4, "source_size": true, "color_space": "linear-rec709", "bypass_grades": true}}));
    let files = |n: &str| {
        let mut v: Vec<String> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|f| f.starts_with(n)).collect();
        v.sort();
        v
    };
    // handles as far as the source reaches: 3 before and 4 after, 4 and 4, 0 and 4
    let a1 = files("A.0000-0019.");
    assert_eq!(a1.len(), 17, "{:?} {r}", std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
    assert_eq!((files("B.0000-0029.").len(), files("A.0000-0019 2.").len()), (18, 9));
    assert_eq!(r["frames_done"].as_i64(), Some(17 + 18 + 9), "{r}");
    // the first frame of A is frame 0 of its source, in the size of the source
    let v = |f: &str| pn_media::load_image(&out.join(f)).unwrap();
    let first = v(&a1[0]);
    assert_eq!((first.w, first.h), (64, 36));
    assert!(first.px[0][1] < 0.02, "{:?}", first.px[0]);
    assert!(v(&a1[3]).px[0][1] > first.px[0][1]);
}
/// The mix and every track as a file.
#[test]
fn stems() {
    let d = dir("stems");
    let a = empty();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    for (k, hz) in [(0usize, 400.0f32), (1, 900.0)] {
        let f = d.join(format!("tone{k}.wav"));
        let s: Vec<f32> = (0..48000).flat_map(|i| [(i as f32 * hz * std::f32::consts::TAU / 48000.0).sin() * 0.25; 2]).collect();
        pn_audio::offline::write_wav(&f, 48000, 2, 24, &s).unwrap();
        let m = media(&a, &call(&a, "media_import", json!({"paths": [f]})));
        call(&a, "place", json!({"source": {"media": format!("media:{m}")}, "mode": "overwrite", "audio_track": format!("A{}", k + 1), "at": 0}));
    }
    let n = a.engine.doc.snapshot().active().unwrap().audio.iter().filter(|t| !t.clips.is_empty()).count();
    assert_eq!(n, 2, "two tracks with sound");
    let out = d.join("mix.wav");
    render(&a, json!({"op": "add", "path": out, "settings": {"kind": "audio_only", "audio": "pcm24", "audio_tracks": "main_and_tracks"}}));
    let names: Vec<String> = a.engine.doc.snapshot().active().unwrap().audio.iter().filter(|t| !t.clips.is_empty()).enumerate().map(|(k, t)| if t.name.is_empty() { format!("A{}", k + 1) } else { t.name.clone() }).collect();
    let read = |f: PathBuf| {
        let x = pn_media::open_audio(&f, 0, 48000).unwrap_or_else(|e| panic!("{}: {e:#}", f.display()));
        x.wait_ready(x.frames()).unwrap();
        let mut v = vec![0f32; x.frames() as usize * 2];
        x.read(0, &mut v);
        v
    };
    let mix = read(out);
    let parts: Vec<Vec<f32>> = names.iter().map(|n| read(d.join(format!("mix - {n}.wav")))).collect();
    // what is taken apart sums to the mix
    let off = (0..mix.len()).map(|i| (mix[i] - parts.iter().map(|p| p[i]).sum::<f32>()).abs()).fold(0.0, f32::max);
    assert!(off < 1e-4, "{off}");
    let hz = |v: &[f32]| v.chunks(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    let mut found: Vec<usize> = parts.iter().map(|p| hz(p)).collect();
    found.sort();
    assert!((found[0] as i32 - 400).abs() < 3 && (found[1] as i32 - 900).abs() < 3, "{found:?}");
}
#[test]
fn names_folders_and_collisions() {
    let d = dir("names");
    let a = solid(320, 180);
    call(&a, "param_set", json!({"target": "job:0", "values": {"location": d, "file_name": "{project}/v1/{timeline}_{width}x{height}"}}));
    let add = |v: Value| {
        let mut j = json!({"op": "add", "values": {"kind": "still", "image_format": "png8", "size": [0, 0]}});
        j.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        render(&a, j)["path"].as_str().unwrap().trim_start_matches(&format!("{}/", d.display())).to_string()
    };
    assert_eq!(add(json!({})), "Untitled/v1/EP01_320x180.png");
    // a name that nobody asked for gets a number, in the same folder
    assert_eq!(add(json!({})), "Untitled/v1/EP01_320x180 2.png");
    // the chosen policy
    call(&a, "param_set", json!({"target": "job:0", "values": {"collision": "replace"}}));
    assert_eq!(add(json!({})), "Untitled/v1/EP01_320x180.png");
    call(&a, "param_set", json!({"target": "job:0", "values": {"collision": "number"}}));
    let third = add(json!({}));
    assert!(third.starts_with("Untitled/v1/EP01_320x180 ") && third != "Untitled/v1/EP01_320x180 2.png", "{third}");
    call(&a, "param_set", json!({"target": "job:0", "values": {"collision": "skip", "file_name": "once"}}));
    let one = call(&a, "render", json!({"op": "add", "start": false, "values": {"kind": "still", "image_format": "png8"}}))["job"].as_str().unwrap().to_string();
    std::fs::write(d.join("once.png"), b"mine").unwrap();
    assert!(fails(&a, "render", json!({"op": "start", "job": one})).contains("skipped"));
    assert_eq!(std::fs::read(d.join("once.png")).unwrap(), b"mine");
    // a word that stands for nothing is said
    call(&a, "param_set", json!({"target": "job:0", "values": {"file_name": "{timelin}"}}));
    let r = call(&a, "render", json!({"op": "check", "job": "job:0"}));
    assert!(r["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "name"), "{r}");
}
#[test]
fn presets_of_ones_own() {
    let d = dir("presets");
    let a = solid(320, 180);
    call(&a, "param_set", json!({"target": "job:0", "values": {"codec": "prores422", "burn_top_left": "{clip}", "size": [1280, 720]}}));
    let name = format!("Dailies {}", std::process::id());
    let r = call(&a, "render_preset", json!({"op": "save", "name": name, "icon": "film", "note": "for the director"}));
    let id = r["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("user:") && r["extension"] == "mov", "{r}");
    assert!(fails(&a, "render_preset", json!({"op": "save", "name": name})).contains("already"));
    // it is there for everybody who lists or uses presets
    assert!(call(&a, "render", json!({"op": "presets"}))["presets"].as_array().unwrap().iter().any(|p| p["id"] == json!(id)));
    let j = call(&a, "render", json!({"op": "add", "start": false, "preset": id, "path": d.join("x.mov")}))["job"].clone();
    let v = call(&a, "param_get", json!({"target": j, "params": ["codec", "burn_top_left", "size"]}));
    assert_eq!((param(&v, "codec"), param(&v, "burn_top_left")), (json!("prores422"), json!("{clip}")));
    // out, changed by a newer version, in again: what is not known here stays
    let f = d.join("out.pouncepreset");
    call(&a, "render_preset", json!({"op": "export", "id": id, "path": f}));
    let mut x: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    x["future"] = json!({"a": [1, 2]});
    x["values"]["holograms"] = json!(true);
    x["name"] = json!(format!("{name} B"));
    std::fs::write(&f, serde_json::to_vec(&x).unwrap()).unwrap();
    let b = call(&a, "render_preset", json!({"op": "import", "path": f}));
    assert_eq!(b["unknown_values"], json!(["holograms"]), "{b}");
    let bid = b["id"].as_str().unwrap().to_string();
    call(&a, "render_preset", json!({"op": "update", "id": bid, "name": "Renamed", "values": {"codec": "prores422_lt"}}));
    let g = d.join("again.pouncepreset");
    call(&a, "render_preset", json!({"op": "export", "id": bid, "path": g}));
    let y: Value = serde_json::from_slice(&std::fs::read(&g).unwrap()).unwrap();
    assert_eq!((&y["future"], &y["values"]["holograms"], &y["values"]["codec"], &y["name"]), (&x["future"], &json!(true), &json!("prores422_lt"), &json!("Renamed")));
    // off the list and back
    call(&a, "render_preset", json!({"op": "remove", "id": id}));
    assert!(fails(&a, "render_preset", json!({"op": "apply", "id": id})).contains("unknown preset"));
    call(&a, "render_preset", json!({"op": "restore", "id": id}));
    call(&a, "render_preset", json!({"op": "apply", "id": id}));
    assert_eq!(call(&a, "job", json!({"op": "get", "job": "job:0"}))["preset"], json!(id));
    // a file that is none is told, not swallowed
    let bad = pn_engine::render_presets::folder().join(format!("bad{}.pouncepreset", std::process::id()));
    std::fs::write(&bad, b"{}").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let l = call(&a, "render_preset", json!({"op": "list"}));
    assert!(l["broken"].as_array().unwrap().iter().any(|b| b["file"].as_str() == bad.to_str()), "{l}");
    std::fs::remove_file(&bad).unwrap();
    for i in [&id, &bid] {
        call(&a, "render_preset", json!({"op": "remove", "id": i}));
    }
}

/// Subtitles and chapters of a file on the timeline, at the place of its clip.
#[test]
fn words_in_media() {
    let d = dir("words");
    std::fs::write(d.join("s.srt"), "1\n00:00:00,400 --> 00:00:01,000\nHello\n\n2\n00:00:02,000 --> 00:00:03,000\n冰川\n\n").unwrap();
    std::fs::write(d.join("m.txt"), ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1500\ntitle=Intro\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=2000\nEND=4000\ntitle=Ice\n").unwrap();
    let f = d.join("w.mkv");
    let o = Command::new("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=4", "-i"]).arg(d.join("s.srt")).arg("-i").arg(d.join("m.txt")).args(["-map", "0:v", "-map", "1:s", "-map_chapters", "2", "-c:v", "libx264", "-preset", "ultrafast", "-threads", "2", "-c:s", "srt"]).arg(&f).output();
    if !o.is_ok_and(|o| o.status.success()) {
        pn_base::skips::missing("ffmpeg");
        return;
    }
    let a = empty();
    let m = media(&a, &call(&a, "media_import", json!({"paths": [f]})));
    let l = call(&a, "media_text", json!({"op": "list", "id": format!("media:{m}")}));
    assert_eq!((l["chapters"].as_array().unwrap().len(), l["subtitles"][0]["count"].as_u64()), (2, Some(2)), "{l}");
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [160, 90]}));
    // from 1 s of the media, at 2 s of the timeline
    call(&a, "place", json!({"source": {"media": format!("media:{m}"), "in": 1.0, "out": 4.0}, "mode": "overwrite", "track": "V1", "at": 2.0}));
    call(&a, "media_text", json!({"op": "subtitles", "id": format!("media:{m}")}));
    let s = call(&a, "subtitle", json!({"op": "list"}));
    let got: Vec<(f64, f64, &str)> = s["subtitles"].as_array().unwrap().iter().map(|x| (x["start"].as_f64().unwrap(), x["end"].as_f64().unwrap(), x["text"].as_str().unwrap())).collect();
    assert_eq!(got.len(), 1, "{s}");
    assert!((got[0].0 - 3.0).abs() < 0.03 && (got[0].1 - 4.0).abs() < 0.03 && got[0].2 == "冰川", "{s}");
    call(&a, "media_text", json!({"op": "markers", "id": format!("media:{m}"), "offset": 1.0}));
    let k: Vec<(f64, String)> = a.engine.doc.snapshot().active().unwrap().markers.iter().map(|m| (m.t.secs(), m.name.clone())).collect();
    assert_eq!(k, [(1.0, "Intro".to_string()), (3.0, "Ice".to_string())]);
    assert!(a.engine.doc.snapshot().active().unwrap().markers.iter().all(|m| m.chapter.is_some()), "chapters of the timeline");
    a.engine.doc.undo();
    assert!(a.engine.doc.snapshot().active().unwrap().markers.is_empty());
}

/// Light levels shot by shot: what a solid of a known level gives, in the answer and in the table.
#[test]
fn light_levels() {
    let d = dir("light");
    let a = empty();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    call(&a, "color_manage", json!({"op": "set", "values": {"output": "pq"}}));
    // two pictures of linear light: the second holds twice the first
    for (n, v) in [("dim", 0.18f32), ("bright", 0.36)] {
        let f = d.join(format!("{n}.exr"));
        pn_media::save_image(&f, &pn_media::Image { w: 320, h: 180, px: vec![[v, v, v, 1.0]; 320 * 180], color_space: "linear-rec709".into() }, pn_media::ImageFormat::Exr, 1.0).unwrap();
        let m = media(&a, &call(&a, "media_import", json!({"paths": [f], "as_sequence": false})));
        call(&a, "place", json!({"source": {"media": format!("media:{m}"), "duration": "1"}, "mode": "append"}));
    }
    let csv = d.join("light.csv");
    let r = call(&a, "light_report", json!({"step": 10, "path": csv}));
    let s = r["shots"].as_array().unwrap();
    assert_eq!((s.len(), s[0]["name"].as_str(), s[1]["name"].as_str()), (2, Some("dim.exr"), Some("bright.exr")), "{r}");
    let v = |i: usize, k: &str| s[i][k].as_f64().unwrap();
    // an even picture: its brightest pixel is its average
    assert!((v(0, "max_cll") - v(0, "max_fall")).abs() <= 1.0 && v(0, "max_cll") > 5.0, "{r}");
    assert!(v(1, "max_cll") > v(0, "max_cll") * 1.5 && (r["max_cll"].as_f64().unwrap() - v(1, "max_cll")).abs() < 1.0, "{r}");
    let t = std::fs::read_to_string(&csv).unwrap();
    assert!(t.lines().count() == 4 && t.lines().nth(2).unwrap().starts_with("2,00:00:01:00,00:00:02:00,25,bright.exr,") && t.lines().last().unwrap().starts_with("all,"), "{t}");
    assert!(fails(&a, "light_report", json!({"path": csv})).contains("exists"));
    // the same numbers as a list for people, in the other forms; a PDF is one
    let j = d.join("light.json");
    let r = call(&a, "light_report", json!({"step": 10, "path": j}));
    let t: Value = serde_json::from_slice(&std::fs::read(&j).unwrap()).unwrap();
    let rows = t["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{t}");
    for (s, row) in r["shots"].as_array().unwrap().iter().zip(rows) {
        let number = |k: &str| format!("{:.0}", s[k].as_f64().unwrap());
        assert_eq!((row["name"].as_str(), row["max_cll"].as_str(), row["max_fall"].as_str()), (s["name"].as_str(), Some(&*number("max_cll")), Some(&*number("max_fall"))), "{row}");
    }
    assert_eq!((rows[2]["shot"].as_str(), rows[2]["max_cll"].as_str()), (Some("all"), Some(&*format!("{:.0}", r["max_cll"].as_f64().unwrap()))), "{t}");
    let h = d.join("light.html");
    call(&a, "light_report", json!({"step": 10, "path": h}));
    let h = std::fs::read_to_string(&h).unwrap();
    assert!(["bright.exr", "dim.exr", "00:00:01:00", "MaxFALL"].iter().all(|w| h.contains(w)), "{h}");
    let f = d.join("light.pdf");
    call(&a, "light_report", json!({"step": 10, "path": f}));
    let b = std::fs::read(&f).unwrap();
    assert!(b.starts_with(b"%PDF-") && b.len() > 1500, "{}", b.len());
    let i = pn_media::load_image(&f).unwrap();
    let (low, high) = i.px.iter().fold((1.0f32, 0.0f32), |m, p| (m.0.min(p[0] + 1.0 - p[3]), m.1.max(p[0] + 1.0 - p[3])));
    assert!(low < 0.7 && high > 0.9, "a page with something on it: {low} to {high}");
    assert!(fails(&a, "light_report", json!({"path": d.join("light.docx")})).contains("csv"));
}
/// out-alpha: every step of a ramp of alpha comes back from a still as it was, to the code of 16 bits of a PNG and to a half float of an EXR, straight and
/// premultiplied, and the colour with it.
#[test]
fn alpha_of_stills_comes_back_exactly() {
    let d = dir("alpha-exact");
    let a = empty();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [256, 64]}));
    // 256 steps of alpha across, at codes of 16 bits that are none of 8
    let step = |x: usize| (x * 256 + 13 * (x % 7)) as f32 / 65535.0;
    let f = d.join("in.png");
    let px = (0..256 * 64).map(|i| [0.6, 0.3, 0.15, step(i % 256)]).collect();
    pn_media::save_image(&f, &pn_media::Image { w: 256, h: 64, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    call(&a, "color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
    let m = media(&a, &call(&a, "media_import", json!({"paths": [f]})));
    call(&a, "place", json!({"source": {"media": format!("media:{m}"), "duration": "1"}, "mode": "append"}));
    let read = |p: &Path| pn_media::load_image(p).unwrap();
    for (format, ext, tol) in [("png16", "png", 0.6 / 65535.0), ("exr", "exr", 3e-4)] {
        for alpha in ["straight", "premultiplied"] {
            let out = d.join(format!("{alpha}.{ext}"));
            render(&a, json!({"op": "add", "path": out, "settings": {"kind": "still", "image_format": format, "alpha": alpha, "color_space": "srgb"}}));
            let i = read(&out);
            let mut worst = (0.0f32, 0);
            for x in 0..256 {
                let off = (i.px[30 * 256 + x][3] - step(x)).abs();
                if off > worst.0 {
                    worst = (off, x);
                }
                // the colour: straight where there is enough of it to say one; multiplied by its alpha where it was asked for (EXR: light, so its code is not told here)
                if x > 25 && format == "png16" {
                    let k = if alpha == "premultiplied" { step(x) } else { 1.0 };
                    for (c, v) in [0.6f32, 0.3, 0.15].into_iter().enumerate() {
                        assert!((i.px[30 * 256 + x][c] - v * k).abs() < 0.003, "{alpha} {format}, alpha {x}/255: {:?}", i.px[30 * 256 + x]);
                    }
                }
            }
            println!("{format} {alpha}: alpha off by {:.6} at most ({})", worst.0, worst.1);
            assert!(worst.0 <= tol, "{alpha} {format}: step {} of alpha is off by {}", worst.1, worst.0);
        }
    }
}
