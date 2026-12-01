//! (mcp-visual-check) A check says pass of what it looked at, and says what that was: a picture of one frame that is black, white or dark is found wherever it
//! lies, by the visual check as by the scan.
mod common;
use common::*;
use serde_json::{Value, json};

fn footage() -> Option<std::path::PathBuf> {
    let look = "geq=lum='110+50*sin((X+N*4)/18)+20*sin((Y-N*2)/11)':cb='128+10*sin((Y+N)/15)':cr='128+10*cos((X-N*2)/25)',format=yuv420p,setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv";
    fixture("check-every.mp4", &["-f", "lavfi", "-i", "nullsrc=size=320x180:rate=25,trim=end_frame=120", "-vf", look, "-c:v", "libx264", "-qp", "4", "-g", "10", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
}
#[test]
fn a_fault_of_one_frame_is_found_wherever_it_lies() {
    let Some(file) = footage() else { return pn_base::skips::missing("ffmpeg") };
    let k = empty("check-every");
    k.ok("project", json!({"op": "new", "name": "Check", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let m = k.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
    let clip = k.ok("place", json!({"source": {"media": m, "in": "0f", "duration": "100f", "audio": false}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let look = || k.ok("qc", json!({"op": "visual", "images": false}));
    let clean = look();
    assert!(clean["pass"] == true && clean["findings"] == json!([]), "{clean}");
    // what it looked at
    let l = &clean["looked_at"];
    assert_eq!((&l["frames"], &l["of"], &l["every_frame"]), (&json!(100), &json!(100), &json!(["black", "flash", "frozen"])), "{l}");
    assert_eq!((&l["pictures"]["looked_at"], &l["pictures"]["of"], &l["pictures"]["frames"]), (&json!(5), &json!(100), &json!([0, 25, 50, 75, 99])), "{l}");
    assert!(!l["pictures"]["for"].as_array().unwrap().iter().any(|x| l["every_frame"].as_array().unwrap().contains(x)) && clean["pass_means"].as_str().unwrap().contains("5 pictures"), "{clean}");
    // a part of it: as many as there are
    let part = k.ok("qc", json!({"op": "visual", "images": false, "from": "20f", "to": "50f"}));
    assert!(part["looked_at"]["frames"] == 30 && part["looked_at"]["of"] == 30, "{part}");
    let node = format!("node:{}/1", &clip[5..]);
    let mut bad = vec![];
    let mut n = 0;
    for (what, target, param, base, v) in [("black", clip.as_str(), "opacity", 100.0, 0.0), ("flash", node.as_str(), "exposure", 0.0, 6.0), ("dark", node.as_str(), "exposure", 0.0, -8.0)] {
        for frames in [1i64, 2, 5] {
            for at in [7i64, 19, 30, 41, 55, 64, 77, 88] {
                for (t, x) in [(0, base), (at, v), (at + frames, base)] {
                    k.ok("keyframe", json!({"op": "add", "target": target, "param": param, "at": format!("{t}f"), "value": x, "interp": "hold"}));
                }
                let o = look();
                n += 1;
                let hit = o["findings"].as_array().unwrap().iter().any(|f| (at - 1..at + frames + 1).contains(&f["frame"].as_i64().unwrap()) && f["clips"] == json!([clip]));
                let scan = k.ok("qc", json!({"op": "scan", "rules": ["black", "flash", "frozen", "gap"]}));
                if o["pass"] != false || !hit || scan["pass"] != false {
                    bad.push(format!("{what} of {frames} at {at}: visual pass {} {}, scan pass {}", o["pass"], o["findings"], scan["pass"]))
                }
                k.ok("history", json!({"op": "undo", "count": 3}));
            }
        }
    }
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
    assert!(look()["pass"] == true);
    // only a shot that was changed: every frame of that one
    let rev = k.app.engine.doc.revision();
    k.ok("place", json!({"source": {"media": m, "in": "0f", "duration": "60f", "audio": false}, "mode": "append"}));
    let o = k.ok("qc", json!({"op": "visual", "images": false, "since_rev": rev}));
    assert!(o["shots"] == 1 && o["looked_at"]["frames"] == 60 && o["looked_at"]["of"] == 160, "{o}");
}
/// The recipe before a delivery looks at every frame, and says so when one is black.
#[test]
fn the_recipe_before_a_delivery_scans() {
    let Some(file) = footage() else { return pn_base::skips::missing("ffmpeg") };
    let k = empty("check-recipe");
    k.ok("project", json!({"op": "new", "name": "Check", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let m = k.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
    let clip = k.ok("place", json!({"source": {"media": m, "in": "0f", "duration": "100f", "audio": false}, "mode": "append"}))["video"][0].clone();
    let checks = || -> Vec<(bool, String)> {
        let o = k.ok("recipe", json!({"op": "run", "id": "check_before_delivery"}));
        let l = o["checks"].as_array().unwrap_or_else(|| panic!("{o}"));
        l.iter().map(|c| c.as_str().map(String::from).unwrap_or_else(|| c.to_string())).filter(|t| t.contains("every frame") || t.contains("pictures")).map(|t| (t.starts_with("ok"), t)).collect()
    };
    let clean = checks();
    assert!(clean.len() == 2, "{clean:?}");
    for (t, x) in [(0, 100.0), (41, 0.0), (42, 100.0)] {
        k.ok("keyframe", json!({"op": "add", "target": clip, "param": "opacity", "at": format!("{t}f"), "value": x, "interp": "hold"}));
    }
    let dark = checks();
    assert!(dark.len() == 2 && dark.iter().all(|c| !c.0), "{dark:?}");
}
/// The check before a render says which pictures it decoded.
#[test]
fn a_check_of_a_render_says_what_it_looked_at() {
    let Some(file) = footage() else { return pn_base::skips::missing("ffmpeg") };
    let k = empty("check-render");
    k.ok("project", json!({"op": "new", "name": "Check", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let m = k.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
    k.ok("place", json!({"source": {"media": m, "in": "0f", "duration": "100f", "audio": false}, "mode": "append"}));
    let o = k.ok("render", json!({"op": "check"}));
    assert!(o["looked_at"]["pictures"] == 0 && o["looked_at"]["for"].as_str().unwrap().contains("deep=true"), "{o}");
    let o = k.ok("render", json!({"op": "check", "deep": true}));
    assert_eq!((&o["looked_at"]["pictures"], &o["looked_at"]["of"], &o["looked_at"]["frames"]), (&json!(5), &json!(100), &json!([12, 37, 50, 62, 87])), "{o}");
}
