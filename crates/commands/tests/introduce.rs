//! `title op=introduce`: the picture stands still, and who is in it is introduced.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn picture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../vision/tests/people").join(name)
}
/// Four seconds of a picture of somebody, with a tone.
fn recording(name: &str, size: &str) -> Option<PathBuf> {
    let p = picture(&format!("{name}.jpg"));
    let cover = format!("scale={size}:force_original_aspect_ratio=increase,crop={size},fps=25");
    fixture(&format!("introduce-{name}-{}.mov", size.replace(':', "x")), &["-loop", "1", "-t", "4", "-i", p.to_str()?, "-f", "lavfi", "-i", "sine=440:d=4:r=48000", "-vf", &cover, "-c:v", "prores_ks", "-profile:v", "1", "-c:a", "pcm_s16le", "-shortest"])
}
fn film(name: &str, of: &Path, size: [u32; 2]) -> (Kit, String) {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": size}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": size}));
    let m = k.ok("media_import", json!({"paths": [of]}))["imported"][0]["id"].clone();
    let c = k.ok("place", json!({"source": m, "mode": "append", "duration": "4s"}))["video"][0].as_str().unwrap().to_string();
    (k, c)
}
fn clip(k: &Kit, v: &Value) -> Clip {
    let p = k.p();
    (**p.active().unwrap().clip(v.as_str().unwrap().trim_start_matches("clip:").parse().unwrap()).unwrap()).clone()
}
fn seen(k: &Kit, t: f64, w: u32, h: u32) -> pn_media::Image {
    let q = k.app.engine.active().unwrap();
    pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(t), &pn_render::RenderOpts::new(w, h)).unwrap())
}
#[test]
fn somebody_is_introduced() {
    let Some(f) = recording("cupola_alneyadi", "640:360") else { return };
    let (k, c) = film("introduce", &f, [640, 360]);
    let was = k.p();
    let o = k.ok("title", json!({"op": "introduce", "text": "Sultan\nAstronaut", "at": "2s", "dur": "2s"}));
    println!("{o}");
    assert_eq!(o["found"], true);
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let (y, t) = (clip(&k, &o["picture"]), clip(&k, &o["title"]));
    assert_eq!((y.freeze, y.start.secs(), y.dur.secs()), (true, 2.0, 2.0));
    assert_eq!((t.kind, t.gen_params.text("text"), t.end().secs()), (ClipKind::Title, "Sultan\nAstronaut", 4.0));
    assert!(t.start.secs() > 2.0 && t.start.secs() < 2.5);
    assert_eq!(p.active().unwrap().duration().secs(), 6.0);
    // what is behind has no colour then, who is there has
    let (a, b) = (seen(&k, 1.0, 640, 360), seen(&k, 3.5, 640, 360));
    let colour = |i: &pn_media::Image| i.px.iter().map(|p| (p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])) as f64).sum::<f64>() / i.px.len() as f64;
    assert!(colour(&b) < colour(&a) * 0.7 && colour(&b) > colour(&a) * 0.1, "{} {}", colour(&a), colour(&b));
    // it comes closer
    let z = |t: f64| y.video.value(schemas::clip_video(), "zoom", y.local_time(Time::from_secs(t)))[0];
    assert!((z(2.0) - 1.0).abs() < 1e-3 && z(3.0) > 1.01 && z(4.0) > z(3.0), "{} {} {}", z(2.0), z(3.0), z(4.0));
    // the sound of a shutter; one step takes all of it back
    assert!(clip(&k, &o["sound"]).start.secs() == 2.0);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().active().unwrap().video.iter().map(|t| t.clips.len()).sum::<usize>(), was.active().unwrap().video.iter().map(|t| t.clips.len()).sum::<usize>());
    let o = k.ok("title", json!({"op": "introduce", "text": "A", "clip": c, "at": "0s", "sound": false}));
    assert!(o["sound"].is_null() && clip(&k, &o["picture"]).start.secs() == 0.0, "{o}");
    for (a, words) in [(json!({"at": "20s", "text": "A"}), "20"), (json!({"at": "1s", "text": "  "}), "who it is"), (json!({"at": "1s", "text": "A", "dur": "90s"}), "from 0.5 to 30")] {
        let mut v = json!({"op": "introduce"});
        a.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        let e = k.no("title", v);
        assert!(e.contains(words), "{e}");
    }
}
#[test]
fn a_photo_stands_still_by_itself() {
    let (k, c) = film("introduce-photo", &picture("cupola_two.jpg"), [640, 360]);
    let o = k.ok("title", json!({"op": "introduce", "text": "Two", "at": "1s", "dur": "2s", "sound": false}));
    let (y, q) = (clip(&k, &o["picture"]), k.p());
    assert_eq!((y.start.secs(), y.dur.secs(), q.active().unwrap().duration().secs()), (1.0, 2.0, 4.0));
    assert_eq!(q.active().unwrap().video[0].clips.len(), 3);
    assert_eq!(clip(&k, &json!(c)).grade.as_ref().map_or(1, |g| g.nodes.len()), 1);
    // where nobody is
    let (k, _) = film("introduce-nobody", &Path::new(env!("CARGO_MANIFEST_DIR")).join("../vision/tests/land/h46756.jpg"), [640, 360]);
    let o = k.ok("title", json!({"op": "introduce", "text": "Land", "at": "1s", "sound": false}));
    assert!(o["title"].is_string(), "{o}");
}
/// To look at: INTRODUCE_PICTURES=folder.
#[test]
fn pictures_of_introductions() {
    let Some(to) = std::env::var_os("INTRODUCE_PICTURES") else { return };
    for (name, size) in [("cupola_alneyadi", [1920u32, 1080u32]), ("cupola_two", [1920, 1080]), ("curls", [1920, 1080]), ("long", [1080, 1920]), ("neck", [1080, 1920])] {
        let Some(f) = recording(name, &format!("{}:{}", size[0], size[1])) else { continue };
        let (k, _) = film(&format!("introduce-pictures-{name}"), &f, size);
        println!("{name} {}", k.ok("title", json!({"op": "introduce", "text": "林小满\n户外摄影师", "at": "2s"})));
        for (i, t) in [2.0, 2.3, 4.2].iter().enumerate() {
            pn_media::save_image(&Path::new(&to).join(format!("{name}_{i}.jpg")), &seen(&k, *t, size[0] / 2, size[1] / 2), pn_media::ImageFormat::Jpeg, 0.9).unwrap()
        }
    }
}
