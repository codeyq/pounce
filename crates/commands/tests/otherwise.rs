//! What somebody who knows editing, and not Pounce, writes at the first go is done: tools, operations, arguments and values by the names that other programs have for them.
mod common;
use common::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};

struct Cut {
    k: Kit,
    /// Four pictures that touch, then a piece of sound.
    clips: Vec<String>,
}
fn cut(name: &str) -> Cut {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [640, 360]}));
    k.ok("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360], "video_tracks": 2, "audio_tracks": 2}));
    let mut clips: Vec<String> = ["gradient", "smpte_bars", "solid", "gradient"].iter().map(|g| k.ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": "3"}, "mode": "append", "track": "V1"}))["video"][0].as_str().unwrap().to_string()).collect();
    let f = k.dir.join("tone.wav");
    pn_media::write_wav(&f, 48000, 1, 16, &(0..48000 * 12).map(|i| (i as f32 * 0.05).sin() * 0.2).collect::<Vec<_>>()).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    clips.push(k.ok("place", json!({"source": m, "mode": "overwrite", "at": 0, "audio_track": "A2"}))["audio"][0].as_str().unwrap().to_string());
    Cut { k, clips }
}
impl Cut {
    fn say(&self, tool: &str, text: &str) -> Result<Value, String> {
        let mut t = text.to_string();
        for (i, c) in self.clips.iter().enumerate() {
            t = t.replace(&format!("\"C{i}\""), &format!("\"{c}\""));
        }
        let m = format!("\"media:{}\"", self.k.p().media.keys().next().unwrap());
        let v: Value = serde_json::from_str(&t.replace("\"M0\"", &m)).unwrap();
        self.k.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    fn clip(&self, i: usize) -> ClipRef {
        let id = pn_commands::id_of(&json!(self.clips[i])).unwrap();
        self.k.p().active().unwrap().clip(id).unwrap().clone()
    }
}
/// Each in a film of its own, as it would be the first thing that is said. The second number: how many clips there are then, where that says whether it was done.
#[test]
fn what_is_said_at_the_first_go_is_done() {
    let x = cut("otherwise");
    let n = |x: &Cut| x.k.p().active().unwrap().tracks().map(|t| t.clips.len()).sum::<usize>();
    let start = n(&x);
    let mut bad = vec![];
    for (tool, text, more) in [
        ("split", r#"{"at": "1.5s", "tracks": ["V1"]}"#, 1i64),
        ("edit", r#"{"op": "delete", "clip": "C3"}"#, -1),
        ("edit", r#"{"op": "remove", "clips": ["C3"]}"#, -1),
        ("edit", r#"{"op": "rename", "clip": "C0", "name": "Open"}"#, 0),
        ("edit", r#"{"op": "mute", "clips": ["C4"]}"#, 0),
        ("edit", r#"{"op": "label", "clips": ["C0"], "color": "red"}"#, 0),
        ("edit", r#"{"op": "duplicate", "clips": ["C0"], "at": "20s"}"#, 1),
        ("trim", r#"{"op": "ripple", "clip": "C0", "edge": "end", "delta": -0.4}"#, 0),
        ("trim", r#"{"op": "ripple", "clip": "C0", "side": "end", "amount": -0.4}"#, 0),
        ("duration", r#"{"op": "set", "clips": ["C0"], "duration": 2}"#, 0),
        ("place", r#"{"media": "M0", "start": 20, "audio_track": "A1"}"#, 1),
        ("title", r#"{"text": "Hello", "start": 0, "end": 3}"#, 1),
        ("title", r#"{"op": "create", "text": "Hi", "at": 1}"#, 1),
        ("title", r##"{"op": "add", "text": "Hi", "style": "lower_third", "font_size": 60, "color": "#ffcc00"}"##, 1),
        ("title", r#"{"op": "add", "content": "Hi", "position": "bottom", "duration": 2}"#, 1),
        ("subtitle", r#"{"op": "add", "text": "A", "start": "1s", "end": "3s"}"#, 1),
        ("subtitle", r#"{"op": "add", "lines": [{"start": 1, "end": 2, "text": "a"}, {"start": 2, "end": 3, "text": "b"}]}"#, 2),
        ("transition", r#"{"op": "add", "between": ["C0", "C1"], "type": "dissolve", "duration": 0.4}"#, 0),
        ("transition", r#"{"op": "apply", "clips": ["C0", "C1"], "type": "Cross Dissolve"}"#, 0),
        ("transition", r#"{"op": "add", "at": "3s", "type": "wipe", "dur": 0.4}"#, 0),
        ("title", r#"{"op": "add", "text": "A", "animation": "fade", "at": 1}"#, 1),
        ("grade_node", r#"{"op": "add", "clips": ["C0"], "type": "serial"}"#, 0),
        ("grade", r#"{"op": "curve", "clip": "C0", "points": [[0, 0], [0.5, 0.55], [1, 1]]}"#, 0),
        ("edit", r#"{"op": "flip", "clip": "C0", "direction": "horizontal"}"#, 0),
        ("generator", r##"{"op": "add", "type": "solid", "color": "#ff0000", "at": 14, "dur": 2}"##, 1),
        ("project_settings", r#"{"fps": 30}"#, 0),
        ("transition", r#"{"op": "add", "clip": "C3", "edge": "end", "type": "fade_to_black", "dur": 1}"#, 0),
        ("fx", r#"{"op": "apply", "clips": ["C0"], "effect": "blur", "params": {"radius": 20}}"#, 0),
        ("fx", r#"{"op": "add", "clip": "C0", "fx": "Film Grain"}"#, 0),
        ("fx", r#"{"op": "add", "clips": ["C0"], "type": "letterbox"}"#, 0),
        ("param_set", r#"{"target": "C0", "values": {"scale": 0.5, "rotate": 10}}"#, 0),
        ("param_set", r#"{"clip": "C0", "zoom": 1.2}"#, 0),
        ("param_set", r#"{"target": "C0", "param": "zoom", "value": 1.2}"#, 0),
        ("param_set", r#"{"target": "C0", "values": {"exposure": 0.3, "zoom": 1.1}}"#, 0),
        ("param_set", r#"{"target": "C0", "values": {"x": 100, "y": 50}}"#, 0),
        ("pan_zoom", r#"{"clip": "C0", "type": "zoom_in"}"#, 0),
        ("crop", r#"{"clips": ["C0"], "left": 10, "right": 10}"#, 0),
        ("crop", r#"{"op": "letterbox", "ratio": "2.39:1"}"#, 0),
        ("keyframe", r#"{"op": "set", "clip": "C0", "param": "opacity", "keys": [{"time": 0, "value": 0}, {"time": 1, "value": 100}]}"#, 0),
        ("keyframe", r#"{"op": "add", "clip": "C0", "property": "zoom", "at": "1s", "value": 1.2}"#, 0),
        ("lut", r#"{"clips": ["C0"], "name": "Teal & Orange"}"#, 0),
        ("grade", r#"{"op": "set", "clips": ["C0"], "values": {"exposure": 0.3}}"#, 0),
        ("fade", r#"{"clip": "C4", "fade_out": 2}"#, 0),
        ("audio_process", r#"{"op": "fade_out", "clip": "C4", "duration": 2}"#, 0),
        ("audio_process", r#"{"op": "duck", "track": "A2"}"#, 0),
        ("track", r#"{"op": "mute", "track": "A2"}"#, 0),
        ("track", r#"{"op": "set", "track": "A2", "volume": -10}"#, 0),
        ("track", r#"{"op": "create", "type": "audio", "name": "SFX"}"#, 0),
        ("marker", r#"{"at": 2, "text": "x", "color": "red", "comment": "y"}"#, 0),
    ] {
        let (rev, steps) = (x.k.app.engine.doc.revision(), x.k.app.engine.doc.position().0);
        match x.say(tool, text) {
            Err(e) => bad.push(format!("{tool} {text}: {e}")),
            Ok(o) => {
                let now = n(&x) as i64 - start as i64;
                if x.k.app.engine.doc.revision() == rev || now != more {
                    bad.push(format!("{tool} {text}: {now} clips more, {more} were to be: {o}"))
                }
            }
        }
        while x.k.app.engine.doc.position().0 > steps {
            assert!(x.k.app.engine.doc.undo())
        }
    }
    assert!(bad.is_empty(), "{} of them: {bad:#?}", bad.len());
}
/// Photos.
#[test]
fn of_photos_too() {
    let k = empty("otherwise-photos");
    let files: Vec<_> = (0..3)
        .map(|n| {
            let px: Vec<[f32; 4]> = (0..96 * 64).map(|i| [(i % 96) as f32 / 96.0, (i / 96) as f32 / 64.0, n as f32 * 0.3, 1.0]).collect();
            let f = k.dir.join(format!("p{n}.png"));
            pn_media::save_image(&f, &pn_media::Image { w: 96, h: 64, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
            f
        })
        .collect();
    let ids: Vec<String> = k.ok("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect();
    let say = |text: &str| {
        let t = ids.iter().enumerate().fold(text.to_string(), |t, (i, m)| t.replace(&format!("\"P{i}\""), &format!("\"{m}\"")));
        let mut v: Value = serde_json::from_str(&t).unwrap();
        if v.get("path").is_some() {
            v["path"] = json!(k.dir.join("out"))
        }
        k.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "photo", v).map(|o| o.json).map_err(|e| format!("{text}: {e:#}"))
    };
    let bad: Vec<String> = [
        r#"{"op": "album", "name": "A", "ids": "all"}"#,
        r#"{"op": "rate", "ids": ["P0"], "rating": 5}"#,
        r#"{"op": "tag", "photos": ["P0"], "stars": 4}"#,
        r#"{"op": "edit", "id": "P0", "values": {"crop": "1:1"}}"#,
        r#"{"op": "edit", "ids": ["P0"], "exposure": 0.3}"#,
        r#"{"op": "rotate", "ids": ["P1"], "degrees": 90}"#,
        r#"{"op": "edit", "ids": ["P1"], "values": {"black_and_white": true}}"#,
        r#"{"op": "crop", "ids": ["P1"], "ratio": "1:1"}"#,
        r#"{"op": "adjust", "ids": ["P0"], "values": {"highlights": -30, "sharpness": 20}}"#,
        r#"{"op": "copy", "from": "P0", "to": ["P2"]}"#,
        r#"{"op": "auto_tone", "album": "A"}"#,
        r#"{"op": "filter", "text": "rating:>=4"}"#,
        r#"{"op": "export", "ids": ["P0"], "path": "", "format": "jpg", "quality": 90, "long_edge": 48}"#,
        r#"{"op": "undo"}"#,
    ]
    .iter()
    .filter_map(|t| say(t).err())
    .collect();
    assert!(bad.is_empty(), "{bad:#?}");
    let p = k.p();
    let m = &p.media[&pn_commands::id_of(&json!(ids[0])).unwrap()];
    assert_eq!(m.rating, 4);
    let i = pn_media::load_image(&std::fs::read_dir(k.dir.join("out")).unwrap().next().unwrap().unwrap().path()).unwrap();
    assert_eq!((i.w, i.h), (48, 48), "cut to a square, 48 wide");
}
/// And it is what was meant.
#[test]
fn it_is_what_was_meant() {
    let x = cut("otherwise-meant");
    let sc = schemas::clip_video();
    let o = x.say("param_set", r#"{"target": "C0", "values": {"scale": 0.5, "exposure": 0.3}}"#).unwrap();
    let c = x.clip(0);
    assert_eq!(c.video.get(sc, schemas::cv::ZOOM, c.key_origin)[..2], [0.5, 0.5], "{o}");
    let node = c.grade.as_ref().unwrap().nodes.iter().find(|n| n.kind == NodeType::Corrector).unwrap().clone();
    assert!((node.params.float(schemas::node(), "exposure", pn_base::Time::ZERO) - 0.3).abs() < 1e-6);
    x.k.ok("history", json!({"op": "undo"}));
    assert!(x.clip(0).grade.is_none() && x.clip(0).video.is_default("zoom"), "one step");
    // at the end of the clip, over black
    x.say("transition", r#"{"op": "add", "clip": "C3", "edge": "end", "type": "fade_to_black", "dur": 1}"#).unwrap();
    assert!(x.clip(3).tail.as_ref().is_some_and(|t| t.kind == "dip_to_color") && x.clip(3).head.is_none());
    // as long as from its beginning to its end
    let o = x.say("title", r#"{"text": "Hello", "start": 1, "end": 3.4}"#).unwrap();
    let t = x.k.p().active().unwrap().tracks().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title).cloned().unwrap();
    assert_eq!((t.start.secs(), t.dur.secs()), (1.0, 2.4), "{o}");
    assert!(o["warnings"].to_string().contains("read as title(op=add"), "{o}");
    // placed above what is there, not over it
    let o = x.say("place", r#"{"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "at": 1}"#).unwrap();
    assert!(x.k.p().active().unwrap().video[0].clips.len() == 4 && x.clip(0).dur.secs() == 3.0, "{o}");
    // a measure that is another one is told
    let o = x.say("param_set", r#"{"target": "C1", "values": {"zoom": 120}}"#).unwrap();
    assert!(o["warnings"].to_string().contains("zoom is a factor"), "{o}");
    // what can be meant in two ways is not done
    let rev = x.k.app.engine.doc.revision();
    for (tool, text) in [("trim", r#"{"clip": "C0", "out": "2s"}"#), ("edit", r#"{"op": "trim", "clip": "C0", "end": "2s"}"#), ("speed", r#"{"op": "ramp", "clips": ["C0"], "from": 100, "to": 30}"#), ("grade", r#"{"op": "auto"}"#)] {
        x.say(tool, text).expect_err(text);
    }
    assert_eq!(x.k.app.engine.doc.revision(), rev);
    // the window says everything by its own name
    let v = json!({"op": "delete", "clip": x.clips[0]});
    assert!(x.k.app.call(&Ctx { actor: "person", ..Ctx::none() }, "undo", json!({})).is_err(), "{v}");
}
/// Pictures that are put at a time are on the lowest track where it is free, and above what is there otherwise.
#[test]
fn pictures_go_below_where_it_is_free() {
    let x = cut("otherwise-place");
    let f = x.k.dir.join("p.png");
    pn_media::save_image(&f, &pn_media::Image { w: 64, h: 36, px: vec![[0.5, 0.2, 0.1, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let id = x.k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let on = |at: u32| {
        let o = x.say("place", &json!({"source": id, "at": at}).to_string()).unwrap();
        let c = pn_commands::id_of(&o["video"][0]).unwrap();
        let p = x.k.p();
        let q = p.active().unwrap();
        (q.video.iter().position(|t| t.clips.iter().any(|k| k.id == c)).unwrap(), q.clip(c).unwrap().start.secs())
    };
    assert_eq!(on(30), (0, 30.0));
    assert_eq!(on(1), (1, 1.0));
}
