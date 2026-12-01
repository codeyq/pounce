//! Burn-ins (out-burnin): timecode, frame, clip, date and words of one's own in every place, a logo, of a render, of the project and of a clip, kept as
//! presets. What is in the picture is read by the system's text recognition and held against the data of the frame.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;

fn film(name: &str) -> (Kit, [String; 3]) {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "EP01", "rate": "25", "size": [1280, 720]}));
    let c = ["Alpha", "Bravo", "Charlie"].map(|n| {
        let c = k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1", "params": {"color": [0.1, 0.25, 0.35, 1.0]}}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
        k.ok("param_set", json!({"target": c, "values": {"name": n}}));
        c
    });
    (k, c)
}
/// Clips that burn-ins are read of are of media: pictures from files.
fn shots(k: &Kit) -> Vec<String> {
    k.ok("timeline", json!({"op": "create", "name": "EP01", "rate": "25", "size": [1280, 720]}));
    ["Alpha", "Bravo", "Charlie"]
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let f = k.dir.join(format!("{n}.png"));
            pn_media::save_image(&f, &pn_media::Image { w: 64, h: 36, px: vec![[0.1 + 0.1 * i as f32, 0.2, 0.3, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
            let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
            k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()
        })
        .collect()
}
fn still(k: &Kit, frame: i64, set: Value) -> pn_media::Image {
    let to = k.dir.join("f.png");
    let mut s = json!({"kind": "still", "image_format": "png8"});
    s.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
    let j = k.ok("render", json!({"op": "add", "path": to, "overwrite": true, "from": format!("{frame}f"), "to": format!("{}f", frame + 1), "settings": s}));
    let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert_eq!(r["state"], "done", "{r}");
    pn_media::load_image(&to).unwrap()
}
struct Line { text: String, x: f32, y: f32 }
fn lines(i: &pn_media::Image) -> Vec<Line> {
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    let l = pn_vision::apple::text(&pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb), &["en-US"], true, None).unwrap();
    l.iter().map(|l| Line { text: l.text.replace(' ', ""), x: l.bounds.x + l.bounds.w / 2.0, y: l.bounds.y + l.bounds.h / 2.0 }).collect()
}
fn all(i: &pn_media::Image) -> String {
    lines(i).iter().map(|l| l.text.clone()).collect::<Vec<_>>().join(" | ")
}
#[track_caller]
fn says(i: &pn_media::Image, yes: &[&str], no: &[&str]) {
    // (words that stand apart are lines of their own to the recogniser)
    let t = lines(i).iter().map(|l| l.text.clone()).collect::<String>();
    yes.iter().for_each(|w| assert!(t.contains(&w.replace(' ', "")), "{w} is not in: {t}"));
    no.iter().for_each(|w| assert!(!t.contains(&w.replace(' ', "")), "{w} is in: {t}"));
}
/// Every place has its text where it belongs, and every word what the frame is.
#[test]
fn every_place_and_word() {
    let (k, _) = film("b-burnin-places");
    let today = sys::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64)[..10].to_string();
    let i = still(&k, 37, json!({
        "burn_top_left": "TC {timecode}", "burn_top": "FRAME {frame}", "burn_top_right": "DAY {date}",
        "burn_bottom_left": "{timeline} CUT", "burn_bottom": "CUSTOM WORDS", "burn_bottom_right": "{project}",
    }));
    let l = lines(&i);
    for (text, x, y) in [("TC00:00:01:12", 0.0f32, 0.0f32), ("FRAME37", 0.5, 0.0), (&*format!("DAY{today}"), 1.0, 0.0), ("EP01CUT", 0.0, 1.0), ("CUSTOMWORDS", 0.5, 1.0), ("Untitled", 1.0, 1.0)] {
        let f = l.iter().find(|l| l.text.contains(text)).unwrap_or_else(|| panic!("{text} is not in: {}", all(&i)));
        assert!((f.x - (0.18 + 0.64 * x)).abs() < 0.2 && (f.y - (0.08 + 0.84 * y)).abs() < 0.08, "{text} lies at {} {}", f.x, f.y);
    }
    let side = |t: &str| l.iter().find(|l| l.text.contains(t)).unwrap().y;
    assert!((side("FRAME37") - side("TC00")).abs() < 0.03 && (side("CUSTOMWORDS") - side("EP01CUT")).abs() < 0.03, "in one line");
    // another frame says another number
    says(&still(&k, 62, json!({"burn_bottom": "{timecode} F{frame}"})), &["00:00:02:12", "F62"], &["F37"]);
}
/// What the project says is in renders that take it, a clip's before it, a render's own before both; an empty text keeps a place free.
#[test]
fn project_clip_and_render() {
    let k = empty("b-burnin-scope");
    let c = shots(&k);
    let steps = k.app.engine.doc.position().0;
    k.ok("title", json!({"op": "burnin", "values": {"top_left": "PROJECT {timecode}", "bottom_left": "{clip}", "size": 44}}));
    assert_eq!(k.app.engine.doc.position().0, steps + 1, "one step");
    k.ok("title", json!({"op": "burnin", "clips": [c[1]], "values": {"top_left": "SECOND SHOT", "bottom_left": ""}}));
    // not unless it is asked for; that it is left out is said
    says(&still(&k, 10, json!({})), &[], &["PROJECT", "Alpha"]);
    let f = k.ok("render", json!({"op": "check", "job": "job:0"}));
    assert!(f["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "burn" && f.to_string().contains("the project and 1 clips")), "{f}");
    let on = json!({"burn_project": true});
    says(&still(&k, 10, on.clone()), &["PROJECT 00:00:00:10", "Alpha"], &["SECOND"]);
    says(&still(&k, 30, on.clone()), &["SECOND SHOT"], &["PROJECT", "Bravo"]);
    says(&still(&k, 60, on.clone()), &["PROJECT 00:00:02:10", "Charlie"], &["SECOND"]);
    // a render's own goes before both, in its place alone
    let own = json!({"burn_project": true, "burn_top_left": "THIS RENDER"});
    says(&still(&k, 10, own.clone()), &["THIS RENDER", "Alpha"], &["PROJECT"]);
    says(&still(&k, 30, own), &["THIS RENDER"], &["SECOND", "Bravo"]);
    // through a file, with a copy, undone
    let text = serde_json::to_string(&*k.app.project()).unwrap();
    let back: Project = serde_json::from_str(&text).unwrap();
    assert_eq!((&back.burn, &back.active().unwrap().video[0].clips[1].burn), (&k.app.project().burn, &k.app.project().active().unwrap().video[0].clips[1].burn));
    assert!(!back.burn.is_empty() && back.active().unwrap().video[0].clips[1].burn.len() == 2);
    k.ok("edit", json!({"op": "duplicate", "clips": [c[1]], "dt": 5}));
    let n = k.app.project().active().unwrap().video[0].clips.iter().filter(|c| !c.burn.is_empty()).count();
    assert_eq!(n, 2, "a copy has it");
    k.ok("history", json!({"op": "undo"}));
    // (a render is a step too)
    k.ok("title", json!({"op": "burnin", "clips": [c[1]], "values": {"top_left": null}}));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.app.project().active().unwrap().video[0].clips[1].burn.len(), 2);
    k.ok("history", json!({"op": "redo"}));
    says(&still(&k, 30, on.clone()), &["PROJECT"], &["SECOND", "Bravo"]);
    k.ok("title", json!({"op": "burnin", "clips": [c[1]], "values": {"top_left": "SECOND SHOT"}}));
    says(&still(&k, 30, on.clone()), &["SECOND SHOT"], &[]);
    k.ok("title", json!({"op": "burnin", "reset": true}));
    says(&still(&k, 10, on.clone()), &[], &["PROJECT", "Alpha"]);
    says(&still(&k, 30, on), &["SECOND SHOT"], &[]);
    // what cannot be
    for (v, words) in [(json!({"middle": "x"}), "is no burn-in"), (json!({"size": 4}), "from 8 to 400"), (json!({"watermark_position": "nowhere"}), "must be one of"), (json!({"size": [1]}), "number")] {
        let e = k.no("title", json!({"op": "burnin", "values": v}));
        assert!(e.contains(words), "{e}");
    }
}
/// A logo of the project, another one of a clip, none over a third: in their corners, as large as they are to be.
#[test]
fn logos_have_their_scope() {
    let k = empty("b-burnin-logo");
    let c = shots(&k);
    let logo = |name: &str, c: [f32; 4]| -> PathBuf {
        let f = k.dir.join(name);
        pn_media::save_image(&f, &pn_media::Image { w: 40, h: 20, px: vec![c; 800], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        f
    };
    let (red, green) = (logo("red.png", [1.0, 0.0, 0.0, 1.0]), logo("green.png", [0.0, 1.0, 0.0, 1.0]));
    k.ok("title", json!({"op": "burnin", "values": {"watermark": red, "watermark_position": "top_right", "watermark_size": 25, "watermark_opacity": 100}}));
    k.ok("title", json!({"op": "burnin", "clips": [c[1]], "values": {"watermark": green, "watermark_position": "bottom_left", "watermark_size": 10, "watermark_opacity": 100}}));
    k.ok("title", json!({"op": "burnin", "clips": [c[2]], "values": {"watermark": ""}}));
    let on = json!({"burn_project": true});
    let at = |i: &pn_media::Image, of: fn(&[f32; 4]) -> bool| -> Option<[usize; 4]> {
        let p: Vec<(usize, usize)> = (0..i.px.len()).filter(|k| of(&i.px[*k])).map(|k| (k % 1280, k / 1280)).collect();
        Some([p.iter().map(|p| p.0).min()?, p.iter().map(|p| p.1).min()?, p.iter().map(|p| p.0).max()? + 1, p.iter().map(|p| p.1).max()? + 1])
    };
    let (is_red, is_green): (fn(&[f32; 4]) -> bool, fn(&[f32; 4]) -> bool) = (|p| p[0] > 0.8 && p[1] < 0.2, |p| p[1] > 0.8 && p[0] < 0.2);
    let i = still(&k, 10, on.clone());
    let b = at(&i, is_red).expect("the project's logo");
    assert!((b[2] - b[0]).abs_diff(320) <= 2 && (b[3] - b[1]).abs_diff(160) <= 2 && b[2] > 1200 && b[1] < 60 && at(&i, is_green).is_none(), "{b:?}");
    let i = still(&k, 30, on.clone());
    let b = at(&i, is_green).expect("the clip's logo");
    assert!((b[2] - b[0]).abs_diff(128) <= 2 && b[0] < 80 && b[3] > 660 && at(&i, is_red).is_none(), "{b:?}");
    let i = still(&k, 60, on.clone());
    assert!(at(&i, is_red).is_none() && at(&i, is_green).is_none(), "none over the third");
    // one that is not there is said
    k.ok("title", json!({"op": "burnin", "values": {"watermark": "/not/there.png"}}));
    k.ok("param_set", json!({"target": "job:0", "values": {"burn_project": true}}));
    let f = k.ok("render", json!({"op": "check", "job": "job:0"}));
    assert!(f["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "burn" && f.to_string().contains("is not there")), "{f}");
}
/// A logo that is there and cannot be opened (here: its rights are gone; a disk that does not answer, too many open files are the same): nothing is written
/// without it, of any kind of file, and the reason is said. Where it is not shown it does not matter, and when it can be read again the render goes.
#[test]
fn a_logo_that_cannot_be_opened_is_no_text() {
    use std::os::unix::fs::PermissionsExt;
    let k = empty("b-burnin-unread");
    let c = shots(&k);
    let logo = k.dir.join("logo.png");
    pn_media::save_image(&logo, &pn_media::Image { w: 40, h: 20, px: vec![[1.0, 0.0, 0.0, 1.0]; 800], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let rights = |mode: u32| std::fs::set_permissions(&logo, std::fs::Permissions::from_mode(mode)).unwrap();
    let run = |name: &str, from: i64, to: i64, set: Value| -> Value {
        let f = k.dir.join(name);
        let j = k.ok("render", json!({"op": "add", "path": f, "from": format!("{from}f"), "to": format!("{to}f"), "settings": set}));
        let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
        if r["state"] != "done" {
            assert!(!f.exists(), "{name}: a file that is none");
        }
        r
    };
    let kinds = [("a.png", json!({"kind": "still", "image_format": "png8"})), ("b.gif", json!({"kind": "animation", "animation": "gif", "audio": "none"})), ("c_0000.png", json!({"kind": "image_sequence", "image_format": "png8"}))];
    let with = |set: &Value, more: Value| -> Value {
        let mut s = set.clone();
        s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        s
    };
    rights(0o000);
    for (name, set) in &kinds {
        let r = run(name, 2, 4, with(set, json!({"watermark": logo, "watermark_opacity": 100})));
        assert_eq!(r["state"], "failed", "{name}: {r}");
        assert!(r["error"].as_str().unwrap().contains("the watermark") && r["error"].as_str().unwrap().contains("cannot be read") && r["error"].as_str().unwrap().contains("logo.png"), "{name}: {r}");
    }
    // of the project, and of one clip: the others are rendered
    k.ok("title", json!({"op": "burnin", "values": {"watermark": logo}}));
    assert_eq!(run("d.png", 2, 3, with(&kinds[0].1, json!({"burn_project": true})))["state"], "failed");
    assert_eq!(run("e.png", 2, 3, kinds[0].1.clone())["state"], "done", "burn-ins of the project are not asked for");
    assert_eq!(run("f.png", 2, 3, with(&kinds[0].1, json!({"burn_project": true, "watermark": "© words"})))["state"], "done", "the job has a mark of its own");
    k.ok("title", json!({"op": "burnin", "values": {"watermark": ""}}));
    k.ok("title", json!({"op": "burnin", "clips": [c[1]], "values": {"watermark": logo}}));
    let on = with(&kinds[0].1, json!({"burn_project": true}));
    assert_eq!(run("g.png", 2, 3, on.clone())["state"], "done", "it lies over another clip");
    assert_eq!(run("h.png", 30, 31, on.clone())["state"], "failed");
    // readable again
    rights(0o644);
    assert_eq!(run("i.png", 30, 31, on)["state"], "done");
    let i = pn_media::load_image(&k.dir.join("i.png")).unwrap();
    assert!(i.px.iter().any(|p| p[0] > 0.5 && p[1] < 0.3), "the logo is in the picture");
    // one that is gone stops a job before it starts
    std::fs::remove_file(&logo).unwrap();
    k.ok("param_set", json!({"target": "job:0", "values": {"burn_project": true}}));
    let f = k.ok("render", json!({"op": "check", "job": "job:0"}));
    assert!(f["ok"] == false && f["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "burn" && f["level"] == "error" && f.to_string().contains("is not there")), "{f}");
}
/// Presets: burn-ins alone, put over a job that keeps everything else, and taken by a project.
#[test]
fn burn_ins_are_kept_as_presets() {
    let (k, _) = film("b-burnin-presets");
    let name = format!("Dailies {}", std::process::id());
    k.ok("param_set", json!({"target": "job:0", "values": {"burn_top_left": "DAILIES {frame}", "burn_size": 50, "codec": "prores422", "quality": 33}}));
    let id = k.ok("render_preset", json!({"op": "save", "name": name, "only": "burn"}))["id"].as_str().unwrap().to_string();
    // another job: its codec and quality stay, the texts are the preset's
    k.ok("param_set", json!({"target": "job:0", "values": {"burn_top_left": "", "burn_bottom": "OLD", "codec": "h264", "quality": 71}}));
    k.ok("render_preset", json!({"op": "apply", "id": id}));
    let v = k.ok("param_get", json!({"target": "job:0", "params": ["codec", "quality", "burn_top_left", "burn_bottom", "burn_size"]}));
    let of = |id: &str| v["params"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["value"].clone();
    assert_eq!((of("codec"), of("quality"), of("burn_top_left"), of("burn_bottom"), of("burn_size")), (json!("h264"), json!(71), json!("DAILIES {frame}"), json!(""), json!(50)), "{v}");
    k.ok("title", json!({"op": "burnin", "preset": id}));
    says(&still(&k, 12, json!({"burn_project": true})), &["DAILIES 12"], &[]);
    // a preset without any is none to take
    assert!(k.no("title", json!({"op": "burnin", "preset": "youtube_4k"})).contains("no burn-ins"));
    assert!(k.no("render_preset", json!({"op": "save", "name": format!("{name} x"), "only": "sound"})).contains("only"));
    k.ok("render_preset", json!({"op": "remove", "id": id}));
}
