//! `privacy op=find` offers what `op=check` names: a page whose sides are not in the picture.
mod common;
#[path = "../../vision/tests/common/displays.rs"]
mod displays;
use common::*;
use serde_json::{Value, json};
use std::io::Write;

const W: usize = 1280;
const H: usize = 720;
/// Thirty pictures of one page, and what is found in them.
fn found(name: &str, size: [f32; 2], words: bool) -> Option<(Kit, Value, Value)> {
    let out = scratch(&format!("bs-privacy-film-{name}")).join("film.mp4");
    let page = |f: f32| {
        let s = displays::Screen { c: [0.5 * W as f32 + f, 0.5 * H as f32], size, frame: 12.0, turn: 0.0, away: 0.0, shows: displays::Shows::Page, light: 1.0 };
        displays::framed(W as u32, H as u32, displays::Room::Wall, &if words { vec![s] } else { vec![] }, f, displays::DARK)
    };
    let mut c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-timelimit", "120", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "14", "-pix_fmt", "yuv420p"])
        .arg(&out)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = c.stdin.take()?;
    (0..12).for_each(|f| pipe.write_all(&page(f as f32)).unwrap());
    drop(pipe);
    c.wait().ok()?.success().then_some(())?;
    let k = empty(&format!("bs-privacy-{name}"));
    let m = k.ok("media_import", json!({"paths": [out]}))["imported"][0]["id"].clone();
    k.ok("timeline", json!({"op": "from_media", "name": "T", "media": [m]}));
    let clip = json!(format!("clip:{}", k.p().active().unwrap().video[0].clips[0].id));
    let r = k.ok("privacy", json!({"op": "find", "clips": [clip], "kinds": ["screens"]}));
    Some((k, clip, r))
}
#[test]
fn a_page_that_fills_the_picture_is_offered() {
    let Some((k, clip, r)) = found("fills", [1700.0, 1000.0], true) else { return pn_base::skips::missing("ffmpeg") };
    let e = r["entries"].as_array().unwrap();
    assert!(!e.is_empty(), "check names it, and find offers nothing: {r}");
    // it is covered when it is named, and then no check finds it
    let ids: Vec<&str> = e.iter().map(|x| x["entry"].as_str().unwrap()).collect();
    assert!(ids.iter().all(|i| i.starts_with("maybe:")), "{ids:?}");
    k.ok("privacy", json!({"op": "apply", "review": r["review"], "only": ids}));
    let o = k.ok("privacy", json!({"op": "check", "clips": [clip], "kinds": ["screens"]}));
    assert_eq!(o["pass"], true, "{o}");
    // a wall with nothing on it is offered as nothing
    let Some((_k, _, r)) = found("wall", [1.0, 1.0], false) else { return };
    assert_eq!(r["entries"], json!([]), "{r}");
}
