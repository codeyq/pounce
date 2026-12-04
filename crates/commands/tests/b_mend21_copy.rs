//! b-mend21 (out-smart-copy): open groups of H.265 behind a head that is cut, through the render; a group that does not begin anew right behind pictures of the
//! same coding. No encoder is used: what is not taken over whole ends with ".parts-".
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const OPEN265: &[&str] = &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "keyint=10:min-keyint=10:scenecut=0:open-gop=1:bframes=3:log-level=none:qp=14", "-tag:v", "hvc1", "-pix_fmt", "yuv420p10le", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"];
fn film(name: &str) -> Option<(Kit, PathBuf, String)> {
    let k = empty(name);
    let f = k.dir.join("0.mov");
    let src = "testsrc2=size=320x180:rate=25,trim=end_frame=100,format=yuv422p10le,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709";
    if !Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", src]).args(OPEN265).args(["-threads", "4"]).arg(&f).status().is_ok_and(|s| s.success()) {
        pn_base::skips::missing("ffmpeg");
        return None;
    }
    let id = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    Some((k, f, id))
}
fn place(k: &Kit, m: &str, a: usize, b: usize) {
    k.ok("place", json!({"source": {"media": m, "in": a as f64 / 25.0, "out": b as f64 / 25.0}, "mode": "append"}));
}
fn render(k: &Kit, f: &Path) -> Value {
    let o = k.ok("render", json!({"op": "add", "path": f, "settings": {"codec": "hevc10", "passthrough": true, "audio": "none"}}));
    k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 60}))
}
/// What another program sees, decoding strictly: a hash of every picture. None: it complains.
fn seen(f: &Path) -> Option<Vec<String>> {
    let o = Command::new("ffmpeg").args(["-v", "warning", "-threads", "1", "-xerror", "-err_detect", "explode", "-i"]).arg(f).args(["-map", "0:v:0", "-f", "framemd5", "-"]).output().unwrap();
    (o.status.success() && String::from_utf8_lossy(&o.stderr).trim().is_empty()).then(|| String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect())
}
/// "Copy untouched GOPs": a head cut where an open group of H.265 begins (a CRA): everything is taken over, and seen as the recording.
#[test]
fn open_groups_of_hevc_behind_a_cut_head() {
    let mut bad = vec![];
    for a in [10usize, 20, 50] {
        let Some((k, f, m)) = film(&format!("b21-head-{a}")) else { return };
        place(&k, &m, a, 100);
        let out = k.dir.join("out.mov");
        let r = render(&k, &out);
        if r["state"] != "done" || r["copied_frames"] != 100 - a {
            bad.push(format!("from {a}: {} {} copied: {} {}", r["state"], r["copied_frames"], r["error"], r["warnings"]));
            continue;
        }
        if seen(&out).as_deref() != seen(&f).as_ref().map(|s| &s[a..]) {
            bad.push(format!("from {a}: another program sees other pictures, or complains"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Two pieces of one recording, the second beginning at a CRA right behind the first, which ends where a group does: the second is not taken over (in one coded
/// stream its pictures are counted on the first: of 50..69 and then 20..39 another program saw 17 of 38 pictures as they were, media b_mend21), and that is said.
#[test]
fn no_clean_random_access_right_behind_the_same_coding() {
    let Some((k, _f, m)) = film("b21-behind") else { return };
    place(&k, &m, 50, 69);
    place(&k, &m, 20, 39);
    let r = render(&k, &k.dir.join("out.mov"));
    let said = r["warnings"].to_string();
    println!("{} {} {} {said}", r["state"], r["copied_frames"], r["error"]);
    assert!(r["state"] != "done" && r["error"].as_str().unwrap_or("").contains(".parts-"), "the second piece is taken over: {r}");
    assert!(said.contains("does not begin anew, and pictures of the same coding lie right before it"), "{said}");
}
