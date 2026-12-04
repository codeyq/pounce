//! Mends of b-mend17 through the commands: a render is of one state of what it reads by path and holds (a picture in a title, pictures on a model, a still that is a
//! matte), whoever looks meanwhile sees what is there now, and what cannot be held is told at the end.
mod common;
use common::*;
use pn_media::Image as Img;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const W: usize = 320;
const H: usize = 180;
fn png(path: &Path, c: [f32; 4]) {
    let img = Img { w: W as u32 / 4, h: H as u32 / 4, px: vec![c; W * H / 16], color_space: "srgb".into() };
    let tmp = path.with_extension("tmp.png");
    std::fs::write(&tmp, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    // (another file in its place at once, as programs that save do)
    std::fs::rename(&tmp, path).unwrap()
}
/// Renders the active timeline, does `change` when a fifth of it is done; how it ended, what it said, and the pictures.
fn render_while(k: &Kit, change: impl FnOnce()) -> (Value, Vec<Vec<u8>>) {
    let out = k.dir.join(format!("film-{}.mp4", std::process::id()));
    let j = k.ok("render", json!({"op": "add", "path": out, "settings": {"codec": "av1", "audio": "none"}, "start": true}));
    let (t, mut change, mut r) = (Instant::now(), Some(change), Value::Null);
    while t.elapsed() < Duration::from_secs(300) {
        r = k.ok("job", json!({"op": "get", "job": j["job"]}));
        if r["progress"].as_f64().unwrap_or(0.0) > 0.2
            && let Some(c) = change.take()
        {
            c()
        }
        if matches!(r["state"].as_str(), Some("done" | "failed")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(change.is_none(), "it ended before anything changed: {r}");
    let p = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&out).args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap().stdout;
    (r, p.chunks_exact(W * H * 3).map(<[u8]>::to_vec).collect())
}
fn timeline(k: &Kit, still: &Path, secs: u32) -> u64 {
    k.ok("media_import", json!({"paths": [still]}));
    let id = format!("media:{}", k.p().media.keys().next().unwrap());
    k.ok("timeline", json!({"op": "create", "name": "T", "size": [W, H], "rate": "24"}));
    k.ok("place", json!({"source": {"media": id, "duration": format!("{secs}s")}, "mode": "append"}));
    k.p().active().unwrap().video[0].clips[0].id
}
/// How many frames have red at a place, and how many blue.
fn count(frames: &[Vec<u8>], x: usize, y: usize) -> (usize, usize) {
    let at = |f: &Vec<u8>| [f[(y * W + x) * 3], f[(y * W + x) * 3 + 1], f[(y * W + x) * 3 + 2]];
    (frames.iter().filter(|f| at(f)[0] > 150 && at(f)[2] < 100).count(), frames.iter().filter(|f| at(f)[2] > 150 && at(f)[0] < 100).count())
}
/// A picture between the letters of a title, which another program saves anew while the film is made: it is the first one in all of the film; whoever looks meanwhile
/// sees the new one.
#[test]
fn a_film_is_of_one_picture_in_a_title() {
    let k = empty("m17-title");
    let bg = k.dir.join("bg.png");
    png(&bg, [0.0, 0.0, 0.0, 1.0]);
    timeline(&k, &bg, 12);
    let logo = k.dir.join("logo.png");
    png(&logo, [1.0, 0.0, 0.0, 1.0]);
    k.ok("title", json!({"op": "add", "text": "\u{25A0}", "at": "0", "dur": "12", "values": {"size": 400, "shadow": false}, "runs": [{"from": 0, "to": 1, "image": logo}]}));
    let seen_before = k.pictures(&[5]);
    let (r, frames) = render_while(&k, || {
        png(&logo, [0.0, 0.0, 1.0, 1.0]);
        // (somebody who looks meanwhile)
        let now = k.pictures(&[5]);
        assert!(now != seen_before, "the viewer still shows the old picture")
    });
    assert_eq!(r["state"], "done", "{r}");
    let (red, blue) = count(&frames, W / 2, H / 2);
    println!("{red} red, {blue} blue of {}; {}", frames.len(), r["warnings"]);
    assert!(blue == 0 && red == frames.len(), "{red} red, {blue} blue");
}
/// The picture on a model, saved anew meanwhile.
#[test]
fn a_film_is_of_one_picture_on_a_model() {
    let k = empty("m17-model");
    let bg = k.dir.join("bg.png");
    png(&bg, [0.0, 0.0, 0.0, 1.0]);
    timeline(&k, &bg, 12);
    let clip = k.p().active().unwrap().video[0].clips[0].id;
    let c = k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")]}));
    let comp: u64 = c["comp"].as_str().unwrap()[5..].parse().unwrap();
    let tex = k.dir.join("skin.png");
    png(&tex, [1.0, 0.0, 0.0, 1.0]);
    std::fs::write(k.dir.join("m.mtl"), "newmtl a\nKd 1 1 1\nmap_Kd skin.png\n").unwrap();
    std::fs::write(k.dir.join("m.obj"), "mtllib m.mtl\nusemtl a\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n").unwrap();
    let o = k.ok("comp", json!({"op": "import_3d", "comp": comp, "path": k.dir.join("m.obj"), "values": {"fit": 0, "unit": 300}}));
    k.ok("param_set", json!({"target": o["drawn_by"], "values": {"samples": 64}}));
    let (r, frames) = render_while(&k, || png(&tex, [0.0, 0.0, 1.0, 1.0]));
    assert_eq!(r["state"], "done", "{r}");
    let (red, blue) = count(&frames, W / 2, H / 2);
    println!("{red} red, {blue} blue of {}", frames.len());
    assert!(blue == 0 && red > frames.len() * 9 / 10, "{red} red, {blue} blue");
}
/// A recording that becomes another one while the film is made cannot be held: the film is not done without a word.
#[test]
fn a_recording_that_becomes_another_is_told() {
    let k = empty("m17-recording");
    let make = |name: &str, color: &str| -> PathBuf {
        let p = k.dir.join(name);
        let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color={color}:size=320x180:rate=24:duration=12"), "-c:v", "libx264", "-preset", "ultrafast", "-threads", "4"]).arg(&p).status().is_ok_and(|s| s.success());
        assert!(ok, "ffmpeg");
        p
    };
    let (a, b) = (make("a.mp4", "red"), make("b.mp4", "blue"));
    timeline(&k, &a, 12);
    let (r, _) = render_while(&k, || std::fs::rename(&b, &a).unwrap());
    println!("{r}");
    assert_eq!(r["state"], "done", "{r}");
    assert!(r["warnings"].to_string().contains("became another file while this was rendered"), "{r}");
}
