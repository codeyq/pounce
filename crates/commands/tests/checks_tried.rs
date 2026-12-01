//! (mcp-visual-check) The other checks of the program, tried: a fault is sown where a look at the middle, at the first or at some of it would miss it, and
//! what a check says that it looked at is what it looked at .
mod common;
use common::*;
use serde_json::{Value, json};

fn footage() -> Option<std::path::PathBuf> {
    let look = "geq=lum='110+50*sin((X+N*4)/18)+20*sin((Y-N*2)/11)':cb='128+10*sin((Y+N)/15)':cr='128+10*cos((X-N*2)/25)',format=yuv420p,setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv";
    fixture("check-every.mp4", &["-f", "lavfi", "-i", "nullsrc=size=320x180:rate=25,trim=end_frame=120", "-vf", look, "-c:v", "libx264", "-qp", "4", "-g", "10", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
}
fn timeline(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Check", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    k
}
fn shot(k: &Kit, file: &std::path::Path, frames: i64) -> String {
    let r = k.ok("media_import", json!({"paths": [file]}));
    let m = r["imported"][0]["id"].as_str().or(r["existing"][0].as_str()).unwrap().to_string();
    k.ok("place", json!({"source": {"media": m, "in": "0f", "duration": format!("{frames}f"), "audio": false}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()
}
/// A title that leaves the frame at its end, by its own place or by that of its clip; one that stands is looked at once.
#[test]
fn a_title_is_checked_where_it_goes() {
    let k = timeline("tried-title");
    let clip = k.ok("title", json!({"op": "add", "text": "Hello", "at": 0, "dur": "2s", "values": {"position": [0.5, 0.5], "size": 60}}))["clip"].as_str().unwrap().to_string();
    let check = || k.ok("title", json!({"op": "check"}));
    let o = check();
    assert!(o["count"] == 0 && o["looked_at"]["titles"] == 1 && o["looked_at"]["moments"] == 1, "{o}");
    let kinds = |o: &Value| o["problems"].as_array().unwrap().iter().map(|p| (p["kind"].as_str().unwrap().to_string(), p["at"]["f"].as_i64().unwrap(), p["frames"].as_i64().unwrap_or(0))).collect::<Vec<_>>();
    // by its own place: in its middle it is where it should be
    let title = clip.replace("clip:", "title:");
    for (t, x) in [("0f", 0.5), ("30f", 0.5), ("49f", 1.3)] {
        k.ok("keyframe", json!({"op": "add", "target": title, "param": "position", "at": t, "vec": [x, 0.5], "interp": "linear"}));
    }
    let o = check();
    let v = kinds(&o);
    assert!(o["looked_at"]["moments"] == 50, "{o}");
    let out = v.iter().find(|x| x.0 == "outside_frame").unwrap_or_else(|| panic!("{o}"));
    assert!(out.1 > 30 && out.1 < 49 && out.2 == 50 - out.1, "{v:?}");
    // (first it leaves the safe area)
    assert!(v.iter().any(|x| x.0 == "outside_safe_area" && x.1 > 30 && x.1 < out.1), "{v:?}");
    k.ok("history", json!({"op": "undo", "count": 3}));
    assert_eq!(check()["count"], 0);
    // by the place of its clip, which stands
    k.ok("param_set", json!({"target": clip, "values": {"position": [150.0, 0.0]}}));
    let o = check();
    assert!(kinds(&o).iter().any(|x| x.0 == "outside_frame" || x.0 == "outside_safe_area") && o["looked_at"]["moments"] == 1, "{o}");
    k.ok("history", json!({"op": "undo"}));
    // by its clip's size, in its first frames only
    for (t, x) in [("0f", 12.0), ("10f", 1.0)] {
        k.ok("keyframe", json!({"op": "add", "target": clip, "param": "zoom", "at": t, "vec": [x, x], "interp": "linear"}));
    }
    let v = kinds(&check());
    let out = v.iter().find(|x| x.0 == "outside_frame").unwrap_or_else(|| panic!("{v:?}"));
    assert!(out.1 == 0 && out.2 > 2 && out.2 < 10, "{v:?}");
}
/// Light is measured in every frame, or it says in how many: one bright frame is the maximum, wherever it is.
#[test]
fn one_bright_frame_is_the_maximum() {
    let Some(file) = footage() else { return pn_base::skips::missing("ffmpeg") };
    let k = timeline("tried-light");
    let clip = shot(&k, &file, 100);
    let node = format!("node:{}/1", &clip[5..]);
    let of = |step: i64| k.ok("light_report", json!({"step": step}));
    let plain = of(1);
    assert!(plain["measured_frames"] == 100 && plain["frames"] == 100, "{plain}");
    for (t, x) in [(0, 0.0), (37, 3.0), (38, 0.0)] {
        k.ok("keyframe", json!({"op": "add", "target": node, "param": "exposure", "at": format!("{t}f"), "value": x, "interp": "hold"}));
    }
    let one = of(1);
    assert!(one["max_cll"].as_f64().unwrap() > 1.2 * plain["max_cll"].as_f64().unwrap(), "{} {}", one["max_cll"], plain["max_cll"]);
    let some = of(10);
    assert!(some["measured_frames"].as_i64().unwrap() < 20 && some["frames"] == 100, "{some}");
}
/// What a film lacks is found wherever it is used: inside of a compound clip, in a LUT of a node, on a track that is hidden.
#[test]
fn what_is_missing_is_found_wherever_it_is() {
    let Some(file) = footage() else { return pn_base::skips::missing("ffmpeg") };
    let k = timeline("tried-missing");
    let (a, b) = (k.dir.join("a.mp4"), k.dir.join("b.mp4"));
    std::fs::copy(&file, &a).unwrap();
    std::fs::copy(&file, &b).unwrap();
    let one = shot(&k, &a, 50);
    let two = shot(&k, &b, 50);
    let lut = k.dir.join("look.cube");
    std::fs::write(&lut, "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
    k.ok("fx", json!({"op": "add", "target": one, "type": "lut", "values": {"path": lut}}));
    k.ok("compound", json!({"op": "create", "clips": [two], "name": "C"}));
    let out = k.dir.join("out.mov");
    let movie = || k.ok("render", json!({"op": "validate", "path": out, "preset": "master_prores"}));
    assert_eq!(movie()["ok"], true);
    let there = k.ok("media_location", json!({"op": "check"}));
    assert_eq!(there["missing"], json!([]), "{there}");
    std::fs::remove_file(&b).unwrap();
    std::fs::remove_file(&lut).unwrap();
    let o = movie();
    assert!(o["ok"] == false && o["offline_media"].to_string().contains("b.mp4"), "inside of a compound clip: {o}");
    let o = k.ok("media_location", json!({"op": "check"}));
    let gone = o["missing"].to_string();
    assert!(gone.contains("b.mp4") && gone.contains("look.cube"), "{o}");
    // and every shot of it
    let o = k.ok("qc", json!({"op": "visual", "images": false}));
    assert!(o["pass"] == false && o["findings"].to_string().contains("no_picture"), "{o}");
    let o = k.ok("qc", json!({"op": "scan", "rules": ["offline"]}));
    assert!(o["pass"] == false, "{o}");
}
/// A cut whose shots nobody has looked at is no pass.
#[test]
fn a_cut_of_unknown_shots_is_no_pass() {
    let Some(file) = footage() else { return pn_base::skips::missing("ffmpeg") };
    let k = timeline("tried-judge");
    shot(&k, &file, 60);
    let o = k.ok("assemble", json!({"op": "judge"}));
    assert!(o["pass"] == false && o["not_measured"].to_string().contains("1 clips were not looked at"), "{o}");
}
/// Sound is heard whole: one click of a sample is the peak, and a hole of a second is a hole.
#[test]
fn one_click_is_the_peak() {
    let k = timeline("tried-sound");
    let sr = 48000usize;
    let mut s: Vec<f32> = (0..sr * 8).map(|i| 0.1 * (i as f32 * 440.0 * std::f32::consts::TAU / sr as f32).sin()).collect();
    s[sr * 5 + 1234] = 0.98;
    let f = k.dir.join("click.wav");
    let mut b = vec![];
    let n = (s.len() * 2) as u32;
    b.extend(b"RIFF");
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    for v in [1u16, 1] {
        b.extend(v.to_le_bytes())
    }
    b.extend((sr as u32).to_le_bytes());
    b.extend((sr as u32 * 2).to_le_bytes());
    for v in [2u16, 16] {
        b.extend(v.to_le_bytes())
    }
    b.extend(b"data");
    b.extend(n.to_le_bytes());
    s.iter().for_each(|x| b.extend(((x * 32767.0) as i16).to_le_bytes()));
    std::fs::write(&f, b).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    k.ok("place", json!({"source": {"media": m}, "mode": "append"}));
    let o = k.ok("audio_measure", json!({"op": "loudness"}));
    assert!(o["true_peak_dbtp"].as_f64().unwrap() > -1.0, "{o}");
    let o = k.ok("audio_measure", json!({"op": "loudness", "from": "0s", "to": "4s"}));
    assert!(o["true_peak_dbtp"].as_f64().unwrap() < -15.0, "{o}");
}
/// Subtitles of every track are checked, also without naming one.
#[test]
fn subtitles_of_every_track_are_checked() {
    let k = timeline("tried-subtitles");
    k.ok("title", json!({"op": "add", "text": "x", "at": 0, "dur": "20s"}));
    let fine = json!([{"text": "All is well here.", "start": 1.0, "end": 4.0}]);
    let fast = json!([{"text": "All is well.", "start": 1.0, "end": 4.0}, {"text": "This is far too much to be read in the time that it is there for anybody who reads.", "start": 12.0, "end": 12.6}]);
    let one = k.ok("subtitle", json!({"op": "add_many", "items": fine}));
    let _ = one;
    let t = k.ok("track", json!({"op": "add", "kind": "subtitle"}))["track"].clone();
    k.ok("subtitle", json!({"op": "add_many", "items": fast, "track": t}));
    let o = k.ok("subtitle", json!({"op": "check"}));
    let l = o["tracks"].as_array().unwrap();
    assert!(l.len() == 2 && l[0]["count"] == 0 && l[1]["count"].as_i64().unwrap() > 0, "{o}");
}
