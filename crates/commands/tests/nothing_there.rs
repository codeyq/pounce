//! What is asked for and is not there is refused with what was asked and what there is (Z6): a selector that matches nothing, an empty list, a time or a
//! range outside, an object that does not exist. Never the frame at the playhead instead, never another time without a word: a time that is brought
//! into its range is listed under `clamped`.
//!
//! The sweep: every tool with such an argument has calls that work, for its operations that take one; each argument in turn is given what is not there.
//! A tool or an argument that is in no call fails the last test, so that a new one is looked at.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[path = "reads/there.rs"]
mod read;
fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
struct Stage {
    p: ProjectRef,
    names: BTreeMap<&'static str, String>,
    dir: PathBuf,
    /// There is footage that moves (the kit).
    moving: bool,
}
fn scratch() -> PathBuf {
    let all = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/nothing-there");
    for d in std::fs::read_dir(&all).into_iter().flatten().flatten() {
        if !d.file_name().to_str().and_then(|p| p.parse().ok()).is_some_and(sys::process_alive) {
            let _ = std::fs::remove_dir_all(d.path());
        }
    }
    let d = all.join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("out")).unwrap();
    d.canonicalize().unwrap()
}
fn stage() -> Stage {
    let dir = scratch();
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let app = App::new(Engine::new());
    // (what is asked here is not whether the person lets an agent record: b_listen)
    app.allow("record").unwrap();
    let ok = |t: &str, a: Value| run(&app, t, a.clone()).unwrap_or_else(|e| panic!("stage: {t} {a}: {e:#}"));
    let mut n: BTreeMap<&'static str, String> = BTreeMap::new();
    let px = (0..64 * 36).map(|i| [(i % 64) as f32 / 64.0, 0.4, 0.5, 1.0]).collect();
    let still = dir.join("still.png");
    pn_media::save_image(&still, &pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0)
        .unwrap();
    let wav = dir.join("voice.wav");
    let s: Vec<f32> = (0..48000 * 6).flat_map(|i| [0.2 * (i as f32 * 0.03).sin(); 2]).collect();
    pn_media::write_wav(&wav, 48000, 2, 24, &s).unwrap();
    ok("project", json!({"op": "new", "name": "Stage", "rate": "25", "size": [64, 36], "discard": true}));
    let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/HD/CLIP0002.MP4");
    let moving = kit.is_file();
    if !moving {
        pn_base::skips::missing("media/kit (what reads moving pictures)")
    }
    let mut paths = vec![still, wav];
    if moving {
        paths.push(kit.canonicalize().unwrap())
    }
    let o = ok("media_import", json!({"paths": paths}));
    for (k, m) in ["still_media", "sound", "movie"].into_iter().zip(o["imported"].as_array().unwrap()) {
        n.insert(k, m["id"].as_str().unwrap().into());
    }
    ok("project_settings", json!({"op": "set", "values": {"rate": "25", "size": [64, 36]}}));
    ok("timeline", json!({"op": "create", "name": "Other", "rate": "25", "size": [64, 36]}));
    n.insert("other", format!("timeline:{}", app.project().active_sequence));
    ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 2}));
    n.insert("timeline", format!("timeline:{}", app.project().active_sequence));
    let place = |source: Value, track: &str, at: &str| {
        let o = ok("place", json!({"source": source, "mode": "overwrite", "at": at, "track": track, "audio_track": "A1"}));
        o["video"][0].as_str().or(o["audio"][0].as_str()).unwrap().to_string()
    };
    let solid = |d: &str| json!({"kind": "generator", "generator": "solid", "duration": d});
    n.insert("clip", place(solid("2"), "V1", "0"));
    n.insert("clip2", place(json!({"kind": "generator", "generator": "smpte_bars", "duration": "2"}), "V1", "2"));
    n.insert("pic", place(json!({"media": n["still_media"], "duration": "2"}), "V1", "4"));
    n.insert(
        "shot",
        if moving {
            place(json!({"media": n["movie"], "in": "1s", "duration": "2", "audio": false}), "V1", "6")
        } else {
            place(solid("2"), "V1", "6")
        },
    );
    n.insert("above", place(solid("1"), "V2", "0.5"));
    n.insert("sound_clip", place(json!({"media": n["sound"], "in": "1s", "duration": "3"}), "A1", "0"));
    let c = n["clip"].clone();
    n.insert("title", ok("title", json!({"op": "add", "text": "Hello", "at": "2.5s", "dur": "1s"}))["clip"].as_str().unwrap().into());
    let num = |s: &str| s.rsplit([':', '/']).next().unwrap().to_string();
    let first = ok("grade_node", json!({"op": "add", "clip": c}))["node"].to_string();
    let second = ok("grade_node", json!({"op": "add", "clip": c, "after": first}))["node"].to_string();
    n.insert("node", format!("node:{}/{first}", num(&c)));
    n.insert("node_id", first.clone());
    n.insert("node2_id", second);
    let w = ok("grade_node", json!({"op": "window_add", "clip": c, "node": first, "shape": "circle"}));
    n.insert("window", num(w["window"].as_str().unwrap_or(&w["window"].to_string())));
    ok("param_set", json!({"target": n["node"], "values": {"exposure": 0.4}}));
    ok("grade_version", json!({"op": "add", "clips": [c], "name": "two"}));
    ok("fx", json!({"op": "add", "clips": [c], "type": "gaussian_blur"}));
    ok("fx", json!({"op": "add", "clips": [c], "type": "sharpen"}));
    ok("fx", json!({"op": "add", "clips": [c], "type": "chroma_key"}));
    ok("fx", json!({"op": "add", "clips": [c], "type": "sky"}));
    let s = app.project().active().unwrap().clone();
    n.insert("fx", format!("fx:{}", s.clip(pn_commands::parse_id(&c).unwrap()).unwrap().fx[0].id));
    n.insert("key_fx", format!("fx:{}", s.clip(pn_commands::parse_id(&c).unwrap()).unwrap().fx[2].id));
    n.insert("sky_fx", format!("fx:{}", s.clip(pn_commands::parse_id(&c).unwrap()).unwrap().fx[3].id));
    ok("transition", json!({"op": "set", "clips": [n["clip2"]], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
    for (t, v) in [("10f", 20), ("40f", 80)] {
        ok("keyframe", json!({"op": "add", "target": c, "param": "opacity", "at": t, "value": v}));
    }
    ok("marker", json!({"op": "add", "at": "30f", "name": "mark"}));
    n.insert("marker", app.project().active().unwrap().markers[0].id.to_string());
    ok("still", json!({"op": "grab", "clip": c, "name": "s"}));
    n.insert("still", app.project().stills[0].id.to_string());
    ok("grade_group", json!({"op": "add", "clips": [n["clip2"]], "name": "G"}));
    n.insert("group", app.project().groups[0].id.to_string());
    ok("media_set", json!({"op": "bin_create", "name": "Bin"}));
    n.insert("bin", format!("bin:{}", app.project().bins.last().unwrap().id));
    ok("bin_file", json!({"op": "export", "bin": n["bin"], "path": dir.join("bin.pouncebin"), "overwrite": true}));
    ok("subtitle", json!({"op": "add_many", "items": [{"text": "one", "start": 0.5, "end": 1.5}]}));
    n.insert("sub", format!("clip:{}", app.project().active().unwrap().subs[0].clips[0].id));
    ok("render", json!({"op": "add", "path": dir.join("r.mov"), "start": false}));
    n.insert("job", format!("job:{}", app.project().queue[0].id));
    ok("compound", json!({"op": "create", "clips": [n["above"]], "name": "Nest"}));
    let nest = app.project().active().unwrap().tracks().flat_map(|t| t.clips.clone()).find(|c| c.kind == ClipKind::Compound).unwrap().id;
    n.insert("nest", format!("clip:{nest}"));
    n.insert("comment", ok("review", json!({"op": "add", "at": "1s", "text": "note"}))["id"].as_str().unwrap().into());
    ok("snapshot", json!({"op": "add", "name": "before"}));
    n.insert("own_preset", ok("render_preset", json!({"op": "save", "name": "nothing there", "job": "job:0", "replace": true}))["id"].as_str().unwrap().into());
    // another picture that can stand for the first
    let px = (0..64 * 36).map(|i| [0.2, (i % 36) as f32 / 36.0, 0.5, 1.0]).collect();
    let other = dir.join("other.png");
    pn_media::save_image(&other, &pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let o = ok("media_import", json!({"paths": [other]}));
    n.insert("other_still", o["imported"][0]["id"].as_str().unwrap().into());
    // a window and a node on footage, and a clip with angles
    let shot = n["shot"].clone();
    let on = ok("grade_node", json!({"op": "add", "clip": shot}))["node"].to_string();
    n.insert("shot_node", format!("node:{}/{on}", num(&shot)));
    let w = ok("grade_node", json!({"op": "window_add", "clip": shot, "node": on, "shape": "circle"}));
    n.insert("shot_window", format!("window:{}", num(w["window"].as_str().unwrap_or(&w["window"].to_string()))));
    let cams = ok("compound", json!({"op": "multicam", "media": [n["still_media"], n["still_media"]], "offsets": [0, 0], "name": "Cams"}));
    n.insert("cams", place(json!({"kind": "multicam", "timeline": cams["timeline"], "duration": "1"}), "V2", "5"));
    read::stage(&app, &mut n);
    Stage { p: app.project(), names: n, dir, moving }
}
impl Stage {
    fn app(&self) -> Arc<App> {
        let app = App::new(Engine::with(Document::new((*self.p).clone())));
        // (what is asked here is not whether the person lets an agent record: b_listen)
        app.allow("record").unwrap();
        // (a call that is taken by mistake renders nothing)
        app.engine.exporter.close();
        app.engine.playback.set_sequence(self.p.active_sequence);
        // (some thousand of them: each of their pictures takes memory of the GPU)
        app.engine.playback.set_view(pn_engine::playback::ViewSettings { w: 64, h: 36, ..Default::default() });
        // what would be shown by mistake
        app.engine.playback.seek(Time::from_secs(1.0), false);
        app
    }
    fn n(&self, k: &str) -> String {
        self.names.get(k).cloned().unwrap_or_else(|| panic!("nothing is called {k}"))
    }
}
/// Calls that work, by tool: every operation with its arguments that name something or somewhere.
fn calls(s: &Stage) -> Vec<(&'static str, Value)> {
    let g = |k: &str| s.n(k);
    let (c, c2, pic, shot, node, snd) = (g("clip"), g("clip2"), g("pic"), g("shot"), g("node"), g("sound_clip"));
    let mut v: Vec<(&'static str, Value)> = vec![];
    let mut add = |t: &'static str, l: Vec<Value>| v.extend(l.into_iter().map(|a| (t, a)));
    let out = s.dir.join("out");
    let png = out.join("out.png");
    add("immersive", vec![json!({"op": "get", "clips": [pic]}), json!({"op": "view", "at": "1s", "width": 64})]);
    add("photo", vec![json!({"op": "album", "name": "An album", "ids": [g("still_media")]}), json!({"op": "list"}), json!({"op": "tag", "ids": [g("still_media")], "rating": 3, "add": ["word"]})]);
    add(
        "frame_get",
        vec![
            json!({"op": "frame", "at": ["1s"]}),
            json!({"op": "frame", "clip": c}),
            json!({"op": "frame", "clip": c, "key": node}),
            json!({"op": "grid", "at": ["1s", "2s"]}),
            json!({"op": "grid", "clips": [c, c2]}),
            json!({"op": "before_after", "at": ["1s"]}),
            json!({"op": "before_after", "clip": c}),
            json!({"op": "before_after", "clip": c, "node": node}),
            json!({"op": "contact_sheet", "count": 3, "from": "1s", "to": "3s"}),
            json!({"op": "contact_sheet", "count": 3, "from": "1s"}),
            json!({"op": "media", "ids": [g("still_media")]}),
        ],
    );
    add(
        "frame_save",
        vec![
            json!({"op": "frame", "at": ["1s"], "path": png}),
            json!({"op": "frame", "clip": c, "path": png}),
            json!({"op": "frame", "clip": c, "key": node, "path": png}),
            json!({"op": "grid", "clips": [c, c2], "path": png}),
            json!({"op": "before_after", "clip": c, "path": png}),
            json!({"op": "before_after", "clip": c, "node": node, "path": png}),
            json!({"op": "compare", "clip": c, "with": "reference", "reference": c2, "path": png}),
            json!({"op": "contact_sheet", "count": 3, "from": "1s", "to": "3s", "path": png}),
        ],
    );
    let still = format!("still:{}", g("still"));
    add(
        "frame_sheet",
        vec![
            json!({"op": "compare", "clip": c, "at": ["1s"]}),
            json!({"op": "compare", "clip": c, "key": node}),
            json!({"op": "compare", "clip": c, "with": "stills", "ids": [still]}),
            json!({"op": "compare", "clip": c, "with": "clips", "clips": [c2]}),
            json!({"op": "compare", "clip": c, "with": "reference", "reference": c2}),
            json!({"op": "lightbox", "filter": "all", "key": node}),
        ],
    );
    add("scope_read", vec![json!({"at": ["1s"]}), json!({"clips": [c]}), json!({"at": ["1s"], "clips": [c]})]);
    add("frame_compare", vec![json!({"a": "1s", "b": "3s"}), json!({"a": c, "b": c2})]);
    add(
        "timeline_get",
        vec![
            json!({"from": "1s", "to": "3s"}),
            json!({"from": "1s"}),
            json!({"clips": [c]}),
            json!({"tracks": ["V1"]}),
            json!({"tracks": ["V1"], "events": "gaps"}),
        ],
    );
    add("select", vec![json!({"from": "1s", "to": "3s", "tracks": ["V1"]}), json!({"clips": [c]}), json!({"nearest": "edit", "at": "1s"}), json!({"nearest": "clip", "at": "1s", "dir": "right"}), json!({"edits": [{"clip": c, "edge": "head"}], "dir": "right"})]);
    add(
        "edit",
        vec![
            json!({"op": "split", "at": "1s"}),
            json!({"op": "split", "at": "1s", "clips": [c]}),
            json!({"op": "split", "at": "1s", "tracks": ["V1"]}),
            json!({"op": "split", "from": "1s", "to": "3s", "tracks": ["V1"]}),
            json!({"op": "delete", "from": "1s", "to": "3s", "tracks": ["V1"]}),
            json!({"op": "copy", "from": "1s", "to": "3s", "tracks": ["V1"]}),
            json!({"op": "delete", "clips": [c]}),
            json!({"op": "ripple_delete", "clips": [c]}),
            json!({"op": "lift", "from": "1s", "to": "3s", "tracks": ["V1"]}),
            json!({"op": "extract", "from": "1s", "to": "3s"}),
            json!({"op": "move", "clips": [g("nest")], "to": "3s"}),
            json!({"op": "copy", "clips": [c]}),
            json!({"op": "cut", "clips": [c]}),
            json!({"op": "duplicate", "clips": [g("nest")], "dt": "3s"}),
            json!({"op": "disable", "clips": [c]}),
            json!({"op": "enable", "clips": [c]}),
            json!({"op": "link", "clips": [c, snd]}),
            json!({"op": "unlink", "clips": [c]}),
            json!({"op": "rename", "clips": [c], "name": "n"}),
            json!({"op": "label", "clips": [c], "value": "orange"}),
            json!({"op": "close_gap", "track": "V2", "at": "0.2s"}),
            json!({"op": "close_all_gaps", "track": "V2"}),
            json!({"op": "insert_gap", "at": "1s", "dur": "1s"}),
            json!({"op": "swap", "clips": [pic, shot]}),
            json!({"op": "nudge", "clips": [g("nest")], "dt": "2f"}),
            json!({"op": "align_frame", "clips": [c], "anchor": "left", "reference": c2, "at": "1s"}),
            json!({"op": "connect", "clips": [snd.clone()], "clip": c}),
        ],
    );
    add(
        "trim",
        vec![
            json!({"op": "resize", "clip": pic, "edge": "tail", "delta": "-5f"}),
            json!({"op": "resize", "clip": pic, "edge": "tail", "to": "5s"}),
            json!({"op": "ripple", "clip": pic, "edge": "tail", "delta": "-5f"}),
            json!({"op": "roll", "clip": shot, "delta": "-5f"}),
            json!({"op": "resize", "edits": [{"clip": pic, "edge": "tail"}, {"clip": snd, "edge": "tail"}], "delta": "-5f"}),
            json!({"op": "ripple", "edits": [{"clip": pic, "edge": "tail"}], "delta": "-5f"}),
            json!({"op": "roll", "edits": [{"clip": shot, "edge": "head"}], "delta": "-5f"}),
            json!({"op": "slip", "clip": snd, "delta": "5f"}),
            json!({"op": "slide", "clip": pic, "delta": "-3f"}),
            json!({"op": "to_playhead", "clips": [pic], "edge": "tail", "at": "5s"}),
            json!({"op": "extend", "clip": snd, "edge": "tail", "to": "3.5s"}),
            json!({"op": "set_source", "clip": snd, "in": "1s", "out": "2s"}),
        ],
    );
    add(
        "place",
        vec![
            json!({"source": {"media": g("still_media"), "duration": "1s"}, "mode": "overwrite", "at": "1s", "track": "V1"}),
            json!({"source": {"media": g("sound"), "in": "1s", "out": "2s"}, "mode": "overwrite", "at": "1s", "audio_track": "A2"}),
            json!({"source": {"media": g("still_media"), "duration": "1s"}, "mode": "insert", "at": "1s"}),
            json!({"source": {"media": g("still_media"), "duration": "1s"}, "mode": "replace", "at": "1s", "track": "V1"}),
            json!({"mode": "close_up", "clip": c, "at": "1s", "point": [0.5, 0.5]}),
        ],
    );
    add(
        "track",
        vec![
            json!({"op": "remove", "track": "V2"}),
            json!({"op": "move", "track": "V2", "index": 0}),
            json!({"op": "duplicate", "track": "V2"}),
            json!({"op": "duplicate", "tracks": ["V1", "V2"]}),
            json!({"op": "set", "track": "V1", "values": {"muted": true}}),
            json!({"op": "add", "kind": "video", "index": 1}),
            json!({"op": "target", "track": "V2", "source": "V1"}),
        ],
    );
    add(
        "marker",
        vec![
            json!({"op": "add", "at": "1s", "name": "x"}),
            json!({"op": "add", "at": "0.5s", "clip": g("clip")}),
            json!({"op": "list", "clip": g("clip")}),
            json!({"op": "set", "id": g("marker"), "at": "2s"}),
            json!({"op": "remove", "id": g("marker")}),
            json!({"op": "chapters", "from": "1s", "to": "3s"}),
        ],
    );
    add(
        "speed",
        vec![
            json!({"op": "freeze", "clip": shot, "at": "7s"}),
            json!({"op": "reset", "clips": [shot]}),
            json!({"op": "quality", "clips": [shot], "mode": "blend"}),
            json!({"op": "set", "clips": [shot], "speed": 2}),
        ],
    );
    add(
        "compound",
        vec![
            json!({"op": "switch", "clip": g("cams"), "at": "5.4s", "angle": 1}),
            json!({"op": "multicam", "media": [g("still_media")], "offsets": [0], "name": "M"}),
            json!({"op": "create", "clips": [c2], "name": "N2"}),
            json!({"op": "decompose", "clip": g("nest")}),
        ],
    );
    add(
        "timeline",
        vec![
            json!({"op": "set_range", "in": "1s", "out": "3s"}),
            json!({"op": "from_media", "media": [g("still_media")], "name": "F"}),
            json!({"op": "activate", "timeline": g("other")}),
            json!({"op": "rename", "timeline": g("other"), "name": "R"}),
            json!({"op": "duplicate", "timeline": g("other")}),
            json!({"op": "delete", "timeline": g("other")}),
            json!({"op": "cleanup", "arrange": "lowest", "clips": [c]}),
        ],
    );
    add(
        "param_get",
        vec![
            json!({"target": c, "at": "1s", "params": ["opacity"]}),
            json!({"target": node}),
            json!({"target": g("fx")}),
            json!({"target": format!("marker:{}", g("marker"))}),
        ],
    );
    add(
        "param_set",
        vec![
            json!({"target": c, "at": "1s", "values": {"opacity": 40}}),
            json!({"targets": [c, c2], "values": {"rotation": 4}}),
            json!({"target": node, "values": {"exposure": 1}}),
            json!({"target": g("fx"), "values": {"radius": 3}}),
        ],
    );
    add(
        "keyframe",
        vec![
            json!({"op": "add", "target": c, "param": "opacity", "at": "20f", "value": 50}),
            json!({"op": "remove", "target": c, "param": "opacity", "at": "10f"}),
            json!({"op": "move", "target": c, "param": "opacity", "at": "10f", "to": "12f"}),
            json!({"op": "ease", "target": c, "param": "opacity", "at": "10f", "interp": "bezier"}),
            json!({"op": "ease", "target": c, "param": "opacity", "at": "10f", "preset": "bounce_out"}),
            json!({"op": "loop", "target": c, "param": "opacity", "mode": "loop", "side": "after"}),
            json!({"op": "reverse", "target": c, "param": "opacity"}),
            json!({"op": "sheet", "targets": [c], "from": "0s", "to": "20f"}),
            json!({"op": "list", "target": c, "param": "opacity"}),
            json!({"op": "clear", "target": c, "param": "opacity"}),
        ],
    );
    add(
        "fx",
        vec![
            json!({"op": "add", "clips": [c2], "type": "sharpen"}),
            json!({"op": "add", "target": c2, "type": "sharpen"}),
            json!({"op": "remove", "fx": g("fx")}),
            json!({"op": "disable", "fx": g("fx")}),
            json!({"op": "reorder", "fx": g("fx"), "index": 1}),
            json!({"op": "copy", "fx": g("fx"), "target": c2}),
            json!({"op": "move", "fx": g("fx"), "target": c2}),
            json!({"op": "reset", "fx": g("fx")}),
            json!({"op": "sample", "fx": g("key_fx"), "at": "1s", "points": [[0.5, 0.5]]}),
            json!({"op": "graphic", "fx": g("sky_fx"), "source": g("still_media")}),
            json!({"op": "list", "target": c}),
            json!({"op": "clear", "target": c}),
            json!({"op": "remove", "fxs": [g("fx")]}),
        ],
    );
    add(
        "transition",
        vec![
            json!({"op": "set", "clips": [pic], "edge": "head", "type": "cross_dissolve", "dur": "8f"}),
            json!({"op": "remove", "clips": [c2], "edge": "head"}),
            json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "4f"}),
        ],
    );
    add(
        "title",
        vec![
            json!({"op": "add", "text": "t", "at": "4s", "dur": "1s", "track": "V2"}),
            json!({"op": "set", "clips": [g("title")], "text": "x"}),
        ],
    );
    add(
        "subtitle",
        vec![
            json!({"op": "add", "text": "t", "at": "4s", "dur": "1s", "track": "S1"}),
            json!({"op": "set", "clips": [g("sub")], "text": "x"}),
            json!({"op": "list", "track": "S1"}),
            json!({"op": "style", "track": "S1", "values": {"size": 50}}),
            json!({"op": "clear", "track": "S1"}),
        ],
    );
    add(
        "grade",
        vec![
            json!({"op": "get", "clips": [c]}),
            json!({"op": "set_curve", "clip": c, "node": g("node_id"), "curve": "rgb", "points": [[0, 0], [0.4, 0.6], [1, 1]]}),
            json!({"op": "set_curve", "targets": [node], "curve": "rgb", "points": [[0, 0], [0.4, 0.6], [1, 1]]}),
            json!({"op": "apply", "from": c, "clips": [c2]}),
            json!({"op": "copy", "clip": c}),
            json!({"op": "reset", "clips": [c]}),
            json!({"op": "reset", "clips": [c], "node": g("node_id")}),
            json!({"op": "disable", "clips": [c]}),
            json!({"op": "look", "clips": [c], "lut": "builtin:teal_orange", "mix": 0.5}),
            json!({"op": "cdl_set", "clip": c, "slope": [1.1, 1, 1], "offset": [0, 0, 0], "power": [1, 1, 1], "sat": 1.1}),
            json!({"op": "pipeline", "clips": [pic], "mode": "bypass"}),
            json!({"op": "auto", "clips": [pic]}),
            json!({"op": "pick", "clip": pic, "xy": [0.5, 0.5], "at": "5s"}),
            json!({"op": "pick", "node": node, "targets": [node], "patch": [0.2, 0.2, 0.4, 0.4], "mode": "add"}),
            json!({"op": "ripple", "from": c, "clips": [c2], "mode": "append"}),
            json!({"op": "ripple", "node": node, "clips": [c2], "mode": "append"}),
            json!({"op": "ripple", "from": c, "group": g("group"), "mode": "append"}),
            json!({"op": "match", "clips": [pic], "reference": c2, "at": "3s"}),
            json!({"op": "match", "clips": [pic], "reference": c2}),
        ],
    );
    add(
        "grade_node",
        vec![
            json!({"op": "add", "clip": c, "after": g("node_id")}),
            json!({"op": "add", "clip": c, "before": g("node_id")}),
            json!({"op": "remove", "clip": c, "node": g("node2_id")}),
            json!({"op": "set", "clip": c, "node": g("node_id"), "values": {"label": "x"}}),
            json!({"op": "copy", "clip": c, "nodes": [g("node_id")]}),
            json!({"op": "duplicate", "clip": c, "nodes": [g("node_id")]}),
            json!({"op": "copy_to", "from": node, "targets": [format!("node:{}/{}", c.trim_start_matches("clip:"), g("node2_id"))]}),
            json!({"op": "copy_to", "from": node, "targets": [format!("node:{}/{}", c.trim_start_matches("clip:"), g("node2_id"))], "params": ["gain"], "keyframes": "with"}),
            json!({"op": "extract", "clip": c, "nodes": [g("node2_id")]}),
            json!({"op": "swap", "clip": c, "nodes": [g("node_id"), g("node2_id")]}),
            json!({"op": "swap_channels", "clip": c, "node": g("node_id"), "channels": "rg"}),
            json!({"op": "window_add", "clip": c, "node": g("node_id"), "shape": "linear"}),
            json!({"op": "connect", "clip": c, "from": g("node_id"), "to": g("node2_id")}),
            json!({"op": "disconnect", "clip": c, "to": g("node2_id")}),
            json!({"op": "copy_to", "from": node, "targets": [format!("node:{}/{}", c.trim_start_matches("clip:"), g("node2_id"))]}),
            json!({"op": "window_set", "window": g("window"), "index": 0}),
            json!({"op": "window_set", "window": g("window"), "values": {"opacity": 50}}),
            json!({"op": "window_remove", "window": g("window")}),
            json!({"op": "window_duplicate", "window": g("window")}),
            json!({"op": "window_convert", "window": g("window"), "at": "1s"}),
            json!({"op": "paste", "clip": c2, "still": g("still")}),
            json!({"op": "share", "clip": c, "node": g("node_id"), "name": "swept", "clips": [c2]}),
            json!({"op": "share", "node": node, "name": "swept too"}),
            json!({"op": "preset_save", "node": node, "name": "swept", "params": ["hdr"], "overwrite": true}),
            json!({"op": "preset_apply", "targets": [node], "name": "Vignette"}),
            json!({"op": "preset_apply", "clip": c, "node": g("node_id"), "name": "Vignette"}),
            json!({"op": "add", "clip": c, "kind": "matte", "media": g("still_media")}),
            json!({"op": "matte", "clip": c, "node": g("node_id"), "media": g("still_media")}),
            json!({"op": "compound", "clip": c, "nodes": [g("node2_id")]}),
            json!({"op": "layer", "clip": c, "index": 2}),
        ],
    );
    add(
        "sizing",
        vec![
            json!({"op": "get", "clip": c, "at": "1s"}),
            json!({"op": "apply", "target": c, "place": "input", "name": "125 %"}),
            json!({"op": "apply", "targets": [c, c2], "name": "Mirrored"}),
            json!({"op": "apply", "target": node, "name": "150 %"}),
            json!({"op": "reset", "targets": [c]}),
        ],
    );
    add(
        "grade_version",
        vec![
            json!({"op": "add", "clips": [c]}),
            json!({"op": "list", "clip": c}),
            json!({"op": "select", "clips": [c], "index": 0}),
            json!({"op": "remove", "clip": c, "index": 0}),
            json!({"op": "rename", "clip": c, "index": 0, "name": "x"}),
            json!({"op": "move", "clip": c, "index": 0, "to": 1}),
        ],
    );
    add(
        "grade_group",
        vec![
            json!({"op": "add", "clips": [c], "group": g("group")}),
            json!({"op": "remove", "clips": [c2]}),
            json!({"op": "rename", "group": g("group"), "name": "x"}),
            json!({"op": "grade", "group": g("group"), "side": "after"}),
            json!({"op": "collapse", "group": g("group")}),
            json!({"op": "collapse", "clips": [c2]}),
        ],
    );
    add(
        "still",
        vec![
            json!({"op": "grab", "clip": c}),
            json!({"op": "grab", "at": "3s"}),
            json!({"op": "grab", "clip": c, "at": "0.5s"}),
            json!({"op": "apply", "id": g("still"), "clips": [c2]}),
            json!({"op": "set", "id": g("still"), "name": "x"}),
            json!({"op": "remove", "id": g("still")}),
        ],
    );
    add(
        "lut",
        vec![
            json!({"op": "apply", "clips": [c], "lut": "builtin:teal_orange"}),
            json!({"op": "apply", "clips": [c], "lut": "builtin:teal_orange", "node": g("node_id")}),
            json!({"op": "apply", "targets": [node], "lut": "builtin:teal_orange"}),
            json!({"op": "look", "clips": [c], "lut": "builtin:teal_orange"}),
            json!({"op": "preview", "clip": c, "lut": "builtin:teal_orange", "node": g("node_id"), "at": "1s", "width": 64}),
            json!({"op": "clear", "clips": [c]}),
            json!({"op": "export", "clip": pic, "path": out.join("x.cube"), "size": 5}),
            json!({"op": "convert", "lut": "builtin:teal_orange", "path": out.join("x.clf")}),
        ],
    );
    add(
        "color_manage",
        vec![
            json!({"op": "input", "ids": [g("still_media")], "space": "display-p3"}),
            json!({"op": "input", "clips": [pic], "space": "display-p3"}),
            json!({"op": "input_lut", "clips": [pic], "lut": "builtin:teal_orange"}),
        ],
    );
    add("media_analyze", vec![json!({"op": "sound", "ids": [g("sound")], "from": 0.5, "to": 2}), json!({"op": "sound", "clips": [snd]})]);
    add("qc", vec![json!({"op": "scan", "media": g("sound")})]);
    add(
        "audio_measure",
        vec![
            json!({"op": "loudness", "from": "1s", "to": "3s"}),
            json!({"op": "loudness", "target": "track:A1"}),
            json!({"op": "loudness", "target": g("sound"), "from": 1, "to": 3}),
            json!({"op": "clips", "clips": [snd]}),
            json!({"op": "spectrum", "from": "1s", "to": "3s"}),
            json!({"op": "silence", "from": "0.5s", "to": "2.5s"}),
            json!({"op": "silence", "target": g("sound"), "from": 0.5, "to": 2.5}),
        ],
    );
    add(
        "audio_process",
        vec![json!({"op": "normalize", "clips": [snd]}), json!({"op": "normalize", "target": "master", "from": "1s", "to": "3s"}), json!({"op": "renew", "ids": [g("sound")]})],
    );
    add(
        "media_set",
        vec![
            json!({"op": "set", "ids": [g("sound")], "values": {"rating": 2}}),
            json!({"op": "mark", "ids": [g("sound")], "in": "1s", "out": "2s"}),
            json!({"op": "transform", "ids": [g("still_media")], "mode": "bypass"}),
            json!({"op": "trash", "ids": [g("sound")]}),
            json!({"op": "remove", "ids": [g("sound")], "force": true}),
            json!({"op": "duplicate", "ids": [g("sound")]}),
            json!({"op": "order", "ids": [g("sound")], "before": g("still_media")}),
            json!({"op": "order", "ids": [g("still_media")], "after": g("sound")}),
            json!({"op": "bin_move", "ids": [g("sound")], "bin": g("bin")}),
            json!({"op": "bin_rename", "bin": g("bin"), "name": "x"}),
            json!({"op": "bin_set", "bin": g("bin"), "enabled": false}),
            json!({"op": "bin_remove", "bin": g("bin")}),
        ],
    );
    add("media_get", vec![json!({"ids": [g("sound")]}), json!({"bin": g("bin")})]);
    add("media_import", vec![json!({"paths": [s.dir.join("still.png")], "bin": g("bin")})]);
    add("media_ingest", vec![json!({"paths": [s.dir.join("still.png")], "to": out, "bin": g("bin")})]);
    add("media_release", vec![json!({"ids": [g("still_media")]}), json!({"bin": g("bin"), "ids": [g("still_media")]})]);
    add("media_browse", vec![json!({"op": "suggest", "ids": [g("still_media")]})]);
    add(
        "media_relink",
        vec![
            json!({"op": "list"}),
            json!({"op": "suggest", "ids": [g("still_media")], "folders": [s.dir]}),
            json!({"op": "set", "id": g("still_media"), "path": s.dir.join("still.png")}),
        ],
    );
    add(
        "render",
        vec![
            json!({"op": "add", "path": out.join("q.mov"), "start": false, "from": "1s", "to": "3s"}),
            json!({"op": "set", "job": g("job"), "from": "1s", "to": "3s"}),
            json!({"op": "remove", "job": g("job")}),
            json!({"op": "move", "job": g("job"), "index": 0}),
            json!({"op": "duplicate", "job": g("job")}),
            json!({"op": "check", "job": g("job")}),
        ],
    );
    add("job", vec![json!({"op": "get", "job": g("job")})]);
    add("ui_control", vec![json!({"op": "seek", "at": "3s"})]);
    add(
        "interchange",
        vec![
            json!({"op": "export", "path": out.join("x.edl"), "track": "V1", "overwrite": true}),
            json!({"op": "export", "path": out.join("x.srt"), "from": "0.6s", "to": "1.4s", "overwrite": true}),
        ],
    );
    if s.moving {
        add(
            "media_analyze",
            vec![
                json!({"op": "scene_cuts", "ids": [g("movie")]}),
                json!({"op": "subclips", "ids": [g("movie")], "cuts": [0.2], "bin": g("bin")}),
                json!({"op": "quality", "ids": [g("movie")], "from": 1, "to": 2, "step": 10}),
                json!({"op": "quality", "clips": [shot], "step": 25}),
                json!({"op": "split_at_cuts", "clips": [shot]}),
            ],
        );
        add("mask", vec![json!({"op": "list", "clip": shot})]);
        add(
            "motion_track",
            vec![
                json!({"op": "point", "clip": shot, "points": [[0.5, 0.5]], "at": "7s", "from": "6.8s", "to": "7.2s"}),
                json!({"op": "clear", "target": format!("window:{}", g("window"))}),
            ],
        );
        add("stabilize", vec![json!({"op": "remove", "clips": [shot]})]);
        add("frame_get", vec![json!({"op": "media", "ids": [g("movie")], "at": ["2"]})]);
    }
    v.extend(calls_of_edits(s));
    v
}
/// The same of the tools that edit, read and build.
fn calls_of_edits(s: &Stage) -> Vec<(&'static str, Value)> {
    let g = |k: &str| s.n(k);
    let (c, c2, pic, snd) = (g("clip"), g("clip2"), g("pic"), g("sound_clip"));
    let mut v: Vec<(&'static str, Value)> = vec![];
    let mut add = |t: &'static str, l: Vec<Value>| v.extend(l.into_iter().map(|a| (t, a)));
    let still = json!({"media": g("still_media"), "duration": "1s"});
    add(
        "crop",
        vec![
            json!({"op": "set", "clips": [c], "left": 4, "at": "1s"}),
            json!({"op": "aspect", "clips": [c], "ratio": "1:1", "at": "1s"}),
            json!({"op": "reset", "clips": [c]}),
            json!({"op": "get", "clips": [c], "at": "1s"}),
        ],
    );
    add("duration", vec![json!({"op": "set", "clips": [c2], "by": "-5f"}), json!({"op": "get", "clips": [c, c2]})]);
    add(
        "fade",
        vec![
            json!({"op": "set", "clips": [c], "in": "5f"}),
            json!({"op": "to_playhead", "clips": [c], "edge": "in", "at": "1s"}),
            json!({"op": "clear", "clips": [c]}),
            json!({"op": "get", "clips": [c]}),
        ],
    );
    add(
        "flag",
        vec![
            json!({"op": "add", "clips": [c], "colors": ["pink"]}),
            json!({"op": "set", "ids": [g("still_media")], "colors": ["pink"]}),
            json!({"op": "remove", "ids": [g("still_media")], "colors": ["pink"]}),
            json!({"op": "clear", "clips": [c]}),
            json!({"op": "list"}),
        ],
    );
    add(
        "gap",
        vec![
            json!({"op": "list", "tracks": ["V2"], "from": "0.1s", "to": "3s"}),
            json!({"op": "trim", "gaps": ["V2@0.2s"], "edge": "tail", "delta": "-2f"}),
            json!({"op": "set", "gaps": ["V2@0.2s"], "length": "5f"}),
            json!({"op": "fill", "gaps": ["V2@0.2s"], "source": still}),
            json!({"op": "copy", "gaps": ["V2@0.2s"]}),
            json!({"op": "close", "gaps": ["V2@0.2s"]}),
        ],
    );
    add(
        "match_frame",
        vec![
            json!({"op": "source", "clip": pic, "at": "4.5s"}),
            json!({"op": "source", "track": "V1", "at": "4.5s"}),
            json!({"op": "source", "at": "4.5s"}),
            json!({"op": "elsewhere", "clip": pic, "at": "4.5s"}),
            json!({"op": "timeline", "media": g("still_media"), "timeline": g("timeline")}),
            json!({"op": "uses", "media": g("still_media")}),
            json!({"op": "uses", "clip": pic}),
        ],
    );
    add("media_analyze", vec![json!({"op": "palette", "at": "1s"})]);
    add("media_table", vec![json!({"op": "rows", "bin": g("bin")}), json!({"op": "rows", "ids": [g("still_media")]})]);
    add("nudge", vec![json!({"op": "clips", "clips": [g("nest")], "by": "2f"}), json!({"op": "sound", "clips": [snd], "by": "0.1f"})]);
    add(
        "pan_zoom",
        vec![json!({"op": "set", "clips": [pic], "preset": "zoom_in"}), json!({"op": "clear", "clips": [pic]}), json!({"op": "get", "clips": [pic]})],
    );
    add("playback", vec![json!({"op": "range", "from": "1s", "to": "3s"}), json!({"op": "around", "at": "2s"})]);
    add(
        "replace",
        vec![
            json!({"op": "clip", "clip": pic, "source": {"media": g("still_media")}}),
            json!({"op": "clip", "clip": pic, "source": {"media": g("still_media")}, "align": "playhead", "at": "5s", "source_at": 0}),
            json!({"op": "media", "media": g("still_media"), "with": g("other_still")}),
        ],
    );
    add("speed", vec![json!({"op": "fit", "clips": [snd], "to": "2s"}), json!({"op": "ramp", "clip": snd, "preset": "hero"})]);
    add(
        "still_export",
        vec![
            json!({"op": "plan", "as": "markers", "from": "1s", "to": "3s"}),
            json!({"op": "plan", "as": "clips", "clips": [c]}),
            json!({"op": "plan", "as": "times", "at": ["1s"]}),
        ],
    );
    add(
        "timeline_build",
        vec![
            json!({"op": "media", "media": [g("still_media")]}),
            json!({"op": "handles", "handles": "5f", "tracks": ["V1"]}),
        ],
    );
    let cams = g("cams");
    add("cache", vec![json!({"op": "mark", "from": "1s", "to": "3s"}), json!({"op": "unmark", "clips": [c]}), json!({"op": "keep", "of": [c]}), json!({"op": "let_go", "of": [c]}), json!({"op": "clear", "what": "range", "from": "1s", "to": "3s"})]);
    add(
        "media_sync",
        vec![json!({"op": "find", "ids": [g("still_media"), g("sound")], "method": "start", "reference": g("sound")}), json!({"op": "list", "ids": [g("sound")]})],
    );
    add(
        "multicam",
        vec![
            json!({"op": "create", "media": [g("still_media"), g("other_still")], "method": "start", "reference": g("other_still"), "bin": g("bin")}),
            json!({"op": "info", "clip": cams}),
            json!({"op": "set", "clip": cams, "angle": 0, "to": 1}),
            json!({"op": "switch", "clip": cams, "at": "5.4s", "angle": 1}),
            json!({"op": "flatten", "clips": [cams]}),
            json!({"op": "audio", "clips": [cams], "mode": "follow"}),
        ],
    );
    add("take", vec![json!({"op": "add", "clip": pic, "media": [g("other_still")]}), json!({"op": "list", "clips": [pic]})]);
    add(
        "trim",
        vec![json!({"op": "dynamic", "clip": pic, "edge": "tail", "delta": "-2f"}), json!({"op": "dynamic", "clip": pic, "edge": "tail", "to": "5s"})],
    );
    add("conform", vec![json!({"op": "report", "bin": g("bin")}), json!({"op": "report", "which": "all"}), json!({"op": "conflicts", "clips": [pic]})]);
    add("vfx", vec![json!({"op": "list", "clips": [pic]})]);
    add("help", vec![json!({"op": "get", "id": "command:trim"})]);
    add("keywords", vec![json!({"op": "apply", "ids": [g("still_media")], "names": ["sea"]}), json!({"op": "rate", "ids": [g("still_media")], "rating": 3})]);
    add("light_report", vec![json!({"from": "1s", "to": "3s", "step": 25})]);
    add("media_manage", vec![json!({"op": "plan", "ids": [g("still_media")]})]);
    add("media_subclip", vec![json!({"op": "create", "id": g("sound"), "in": "1s", "out": "2s", "bin": g("bin")}), json!({"op": "create", "clip": snd}), json!({"op": "create", "clip": snd, "from": "2.5s", "to": "3s"})]);
    add("media_usage", vec![json!({"op": "list", "ids": [g("still_media")]}), json!({"op": "remove", "ids": [g("sound")]})]);
    if s.moving {
        add("media_get", vec![json!({"ids": [g("movie")], "as": "tape", "at": 1}), json!({"ids": [g("movie")], "as": "tape", "from": 1, "to": 2})]);
    }
    add("assistants", vec![json!({"op": "show", "id": "cursor"})]);
    add("render_preset", vec![json!({"op": "get", "id": "hevc_4k"}), json!({"op": "apply", "id": "hevc_4k", "job": g("job")})]);
    add("report", vec![json!({"op": "write", "list": "events", "path": s.dir.join("out/l.csv"), "tracks": ["V1"], "from": "1s", "to": "3s"})]);
    add(
        "review",
        vec![
            json!({"op": "add", "at": "1s", "text": "t"}),
            json!({"op": "set", "id": g("comment"), "at": "2s"}),
            json!({"op": "remove", "id": g("comment")}),
            json!({"op": "to_markers", "ids": [g("comment")]}),
        ],
    );
    add("snapshot", vec![json!({"op": "compare", "id": "before"}), json!({"op": "set", "id": "before", "note": "n"})]);
    add(
        "timeline_index",
        vec![json!({"op": "events", "tracks": ["V1"], "from": "1s", "to": "3s"}), json!({"op": "markers", "from": "1s", "to": "3s"}), json!({"op": "find", "text": "x"})],
    );
    add(
        "variables",
        vec![
            json!({"op": "expand", "template": "{index}", "clips": [c]}),
            json!({"op": "expand", "template": "{index}", "ids": [g("still_media")]}),
            json!({"op": "list", "clip": c}),
            json!({"op": "fields", "ids": [g("still_media")], "values": {"scene": "1"}}),
        ],
    );
    add("diff", vec![json!({"op": "compare", "a": g("other"), "b": g("timeline")})]);
    add("timeline_compare", vec![json!({"a": g("other"), "b": g("timeline"), "tracks": ["V1"]})]);
    v
}
/// Calls that only their stage keeps from working, or that would encode: only what is not there is asked for.
fn only_wrong(s: &Stage) -> Vec<(&'static str, Value)> {
    let g = |k: &str| s.n(k);
    let mut v: Vec<(&'static str, Value)> = vec![];
    let mut add = |t: &'static str, l: Vec<Value>| v.extend(l.into_iter().map(|a| (t, a)));
    add("qc", vec![json!({"op": "verify", "job": g("job")})]);
    add("edit", vec![json!({"op": "split_layers", "clip": g("pic")})]);
    add("render", ["start", "cancel", "pause", "resume"].map(|op| json!({"op": op, "job": g("job")})).to_vec());
    add("render", vec![json!({"op": "remove", "jobs": [g("job")]})]);
    add("library", vec![json!({"op": "save", "from": g("fx"), "name": "p"}), json!({"op": "apply", "keys": ["own:1"], "clips": [g("clip")]})]);
    add("lens", vec![json!({"op": "save", "clip": g("clip")}), json!({"op": "apply", "clips": [g("clip")]})]);
    // the clipboard holds none; the bin holds nothing
    add("gap", vec![json!({"op": "paste", "at": "1s", "tracks": ["V1"]})]);
    add("timeline_build", vec![json!({"op": "media", "bin": g("bin")})]);
    add("conform", vec![json!({"op": "link", "clip": g("pic"), "media": g("other_still")}), json!({"op": "compare", "media": g("sound"), "from": "1s"})]);
    add("media_text", vec![json!({"op": "list", "id": g("still_media")}), json!({"op": "subtitles", "id": g("still_media"), "clip": g("pic")})]);
    add("media_subclip", vec![json!({"op": "lift", "ids": [g("still_media")]})]);
    add("render_preset", vec![json!({"op": "export", "ids": [g("own_preset")], "folder": s.dir})]);
    add("bin_file", vec![json!({"op": "export", "bin": g("bin"), "path": s.dir.join("again.pouncebin"), "overwrite": true}), json!({"op": "contents", "path": s.dir.join("bin.pouncebin")})]);
    add("shared_bin", vec![json!({"op": "list", "bin": "x"}), json!({"op": "add", "bin": "x", "ids": [g("still_media")]})]);
    add("cache", ["render", "measure", "verify"].map(|op| json!({"op": op, "from": "1s", "to": "1.2s"})).to_vec());
    add("render_in_place", vec![json!({"op": "start", "clips": [g("clip")]}), json!({"op": "revert", "clips": [g("clip")]})]);
    add("tasks", vec![json!({"op": "cancel", "id": "task:1"}), json!({"op": "pause", "id": "task:1"})]);
    add("media_proxy", vec![json!({"op": "relink", "folder": s.dir, "ids": [g("sound")]}), json!({"op": "optimize", "ids": [g("sound")]})]);
    add("media_sync", vec![json!({"op": "align", "clips": [g("sound_clip")], "reference": g("sound_clip")}), json!({"op": "detach", "ids": [g("sound")]})]);
    add("multicam", vec![json!({"op": "auto_switch", "clip": g("cams"), "from": "5.2s"})]);
    add("take", vec![json!({"op": "next", "clips": [g("pic")]}), json!({"op": "select", "clip": g("pic"), "take": 0})]);
    add("edit", vec![json!({"op": "join", "clips": [g("clip")]}), json!({"op": "freeze", "clips": [g("shot")], "at": "7s", "dur": "1s"})]);
    if s.moving {
        // what is to be found takes long
        add(
            "mask",
            vec![
                json!({"op": "object", "clip": g("shot"), "at": "7s", "from": "6.8s", "to": "7.2s", "target": g("shot_node")}),
                json!({"op": "make", "clip": g("shot")}),
            ],
        );
        add(
            "motion_track",
            vec![
                json!({"op": "run", "target": g("shot_window"), "at": "7s", "from": "6.8s", "to": "7.2s"}),
                json!({"op": "planar", "clip": g("shot"), "points": [[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]], "at": "7s"}),
            ],
        );
        add("lens", vec![json!({"op": "analyze", "clips": [g("shot")], "at": "7s"})]);
        add(
            "stabilize",
            vec![
                json!({"op": "analyze", "clips": [g("shot")]}),
                json!({"op": "get", "clips": [g("shot")]}),
                json!({"op": "reframe", "clips": [g("shot")]}),
            ],
        );
        add(
            "media_analyze",
            vec![
                json!({"op": "best_frames", "ids": [g("movie")], "from": 1, "to": 2}),
                json!({"op": "ocr", "ids": [g("movie")], "from": 1, "to": 2}),
                json!({"op": "reframe", "clips": [g("shot")]}),
            ],
        );
    }
    add("job", vec![json!({"op": "wait", "job": g("job"), "timeout": 0})]);
    add("history", vec![json!({"op": "jump", "index": 0})]);
    add(
        "media_proxy",
        vec![
            json!({"op": "generate", "ids": [g("sound")]}),
            json!({"op": "attach", "ids": [g("sound")], "path": s.dir.join("still.png")}),
            json!({"op": "remove", "ids": [g("sound")]}),
        ],
    );
    add("media_transcode", vec![json!({"op": "start", "ids": [g("sound")]})]);
    v
}
/// What is not there, for an argument of a call: (value, what the refusal names).
fn absent(s: &Stage, tool: &str, a: &Value, key: &str) -> Vec<(Value, &'static str)> {
    if let Some(l) = read::absent(tool, a, key) {
        return l;
    }
    let v = &a[key];
    let text = v.as_str().unwrap_or("").to_string();
    let list = v.is_array();
    let one = |x: &str| if list { json!([x]) } else { json!(x) };
    match key {
        "clips" => vec![
            (json!(["name:nix"]), "nix"),
            (json!([]), "clips"),
            (json!("name:nix"), "nix"),
            (json!(["clip:99999"]), "99999"),
            (json!(["track:V99"]), "V99"),
            (json!([v[0], "name:nix"]), "nix"),
        ],
        "reference" if text.starts_with("media:") => vec![(json!("media:99999"), "99999")],
        "clip" | "reference" => vec![(json!("clip:99999"), "99999"), (json!("name:nix"), "nix")],
        "a" | "b" if tool == "frame_compare" && text.starts_with("clip:") => vec![(json!("clip:99999"), "99999")],
        "a" | "b" if tool == "frame_compare" => vec![(json!("9999"), "9999"), (json!("marker:nix"), "nix")],
        "ids" if a["op"] == "attach" => vec![(json!(["media:99999"]), "99999"), (json!([]), "ids")],
        "ids" if tool == "frame_sheet" => vec![(json!(["still:99999"]), "99999"), (json!([v[0], "still:99999"]), "99999"), (json!(["media:1"]), "media:1"), (json!([]), "ids")],
        "ids" => vec![(json!(["media:99999"]), "99999"), (json!([v[0], "media:99999"]), "99999"), (json!([]), "ids")],
        "media" if list => vec![(json!(["media:99999"]), "99999"), (json!([]), "media")],
        "media" | "with" if text.starts_with("media:") => vec![(json!("media:99999"), "99999")],
        "gaps" => vec![(json!(["V2@9999"]), "9999"), (json!(["V99@1s"]), "V99"), (json!([v[0], "V1@1s"]), "V1")],
        "a" | "b" if tool == "diff" => vec![(json!("timeline:99999"), "99999"), (json!("nix"), "nix")],
        "a" | "b" if tool == "timeline_compare" => vec![(json!("timeline:99999"), "99999"), (json!("nix"), "nix")],
        "targets" => vec![(json!(["node:99999/1"]), "99999"), (json!([v[0], "node:99999/1"]), "99999"), (json!([]), "targets")],
        // `start` begins those that are there and lists the others
        "jobs" => vec![(json!(["job:99999"]), "99999"), (json!([v[0], "job:99999"]), "99999"), (json!([]), "jobs")],
        "fxs" => vec![(json!(["fx:99999"]), "99999"), (json!([v[0], "fx:99999"]), "99999"), (json!([]), "fxs")],
        "target" if tool == "audio_process" => vec![(json!("track:V99"), "V99")],
        "target" if tool == "mask" => vec![(json!("node:99999/1"), "99999")],
        "from" | "to" if tool == "grade_node" && !text.starts_with("node:") => vec![(json!("99999"), "99999")],
        "target" => {
            let mut l = vec![(json!("clip:99999"), "99999"), (json!("track:V99"), "V99"), (json!("media:99999"), "99999")];
            if text.starts_with("node:") {
                l.push((json!(format!("{}/99999", text.split('/').next().unwrap())), "99999"))
            }
            if text.starts_with("window:") {
                l = vec![(json!("window:99999"), "99999")]
            }
            l
        }
        "from" if text.starts_with("clip:") => vec![(json!("clip:99999"), "99999")],
        "from" if text.starts_with("node:") => vec![(json!("node:99999/1"), "99999")],
        // media have seconds of their own
        "at" | "from" | "to"
            if tool == "media_get"
                || tool == "frame_get" && a["op"] == "media"
                || tool == "audio_measure" && a["target"].as_str().is_some_and(|t| t.starts_with("media:"))
                || tool == "media_analyze" =>
        {
            let mut l = vec![(one("99"), "99"), (one("-5"), "-5"), (one("soon"), "soon")];
            if list {
                l.push((json!([]), "at"))
            }
            l
        }
        "in" | "out" if matches!(tool, "trim" | "media_set" | "media_subclip") => vec![(json!("99"), "99"), (json!("-5"), "-5")],
        // an angle
        "to" if tool == "multicam" && v.is_number() => vec![(json!(99), "99"), (json!("nix"), "nix")],
        "to" if tool == "media_ingest" => vec![],
        "at" | "from" | "to" | "in" | "out" if tool != "grade_version" => {
            let mut l = vec![
                (one("9999"), "9999"),
                (one("marker:nix"), "nix"),
                (one("clip:99999.mid"), "99999"),
                (one("-5"), "-5"),
                (one("-9999s"), "-9999s"),
                (one("soon"), "soon"),
            ];
            if list {
                l.push((json!([]), "at"));
                l.push((json!([v[0], "9999"]), "9999"))
            }
            l
        }
        "key" => vec![(json!("node:99999/1"), "99999"), (json!(format!("{}/99999", text.split('/').next().unwrap())), "99999")],
        "node" | "after" if tool != "media_set" => vec![(json!("99999"), "99999")],
        "before" if tool == "grade_node" => vec![(json!("99999"), "99999")],
        "after" | "before" => vec![(json!("media:99999"), "99999")],
        "nodes" => vec![(json!(["99999"]), "99999"), (json!([v[0], "99999"]), "99999"), (json!([]), "nodes")],
        "window" | "still" | "group" | "id" => vec![(json!("99999"), "99999")],
        "fx" => vec![(json!("fx:99999"), "99999")],
        "track" | "audio_track" => vec![(json!("V99"), "V99")],
        "source" if tool == "fx" => vec![(json!("media:99999"), "99999"), (json!("comp:99999"), "99999"), (json!("nix"), "nix")],
        "source" if tool == "track" => vec![(json!("V99"), "V99"), (json!("A1"), "A1")],
        "tracks" => vec![(json!(["V99"]), "V99"), (json!([v[0], "V99"]), "V99"), (json!([]), "tracks")],
        "bin" => vec![(json!("bin:99999"), "99999")],
        "job" => vec![(json!("job:99999"), "99999")],
        "index" | "to" => vec![(json!(99), "99")],
        "timeline" => vec![(json!("timeline:99999"), "99999"), (json!("nix"), "nix")],
        "source" => {
            let mut l = vec![];
            for (k, x, w) in [("media", "media:99999", "99999"), ("in", "99", "99"), ("out", "99", "99")] {
                if !v[k].is_null() {
                    let mut y = v.clone();
                    y[k] = json!(x);
                    l.push((y, w))
                }
            }
            l
        }
        _ => {
            let _ = s;
            vec![]
        }
    }
}
/// What is outside of everything is what is meant: something is put or marked there, and lies there. (tool, operation, argument)
const MEANT: &[(&str, &str, &str)] = &[
    ("place", "", "at"),
    ("marker", "add", "at"),
    ("marker", "set", "at"),
    ("title", "add", "at"),
    ("subtitle", "add", "at"),
    ("edit", "move", "to"),
    ("timeline", "set_range", "out"),
    // the list is filled anew, and it may be with nothing
    ("ui_control", "select", "clips"),
];
/// Done as asked, with a warning that says what it comes to.
const TOLD: &[(&str, &str, &str)] = &[
    ("keyframe", "add", "at"),
    ("keyframe", "move", "to"),
    ("param_set", "", "at"),
    ("edit", "insert_gap", "at"),
    ("select", "", "clips"),
];
fn stage_of() -> &'static Stage {
    static S: std::sync::OnceLock<Stage> = std::sync::OnceLock::new();
    S.get_or_init(stage)
}
/// The refusal names what was asked: as it was written, as the timecode it is, or as what it is.
fn names_it(e: &str, asked: &str, k: &str) -> bool {
    let as_ = match asked {
        "9999" => "02:46:39:00",
        "-5" if e.contains("-0:00:05") => "-0:00:05",
        "-5" => "negative",
        // seconds of media
        "99" => "0:01:39",
        _ => asked,
    };
    e.contains(asked) && asked != "at"
        || e.contains(as_) && asked != "at"
        || e.contains(&format!("'{k}'")) && ["at", "clips", "ids", "media", "nodes", "targets", "tracks"].contains(&asked)
}
fn sweep(tool: &str) {
    let s = stage_of();
    let mut wrong: Vec<String> = vec![];
    let mut n = 0;
    let works = calls(s).into_iter().chain(read::calls(s)).map(|c| (c, true));
    for ((_, a), works) in works.chain(only_wrong(s).into_iter().chain(read::only_wrong(s)).map(|c| (c, false))).filter(|((t, _), _)| *t == tool) {
        let fresh = || {
            // what a call before this one wrote would be a reason of its own
            let out = s.dir.join("out").join(format!("{:?}", std::thread::current().id()).replace(['(', ')'], ""));
            let _ = std::fs::remove_dir_all(&out);
            std::fs::create_dir_all(&out).unwrap();
            let mut a = a.clone();
            if let Some(p) = a["path"].as_str().filter(|p| p.contains("/out/")) {
                a["path"] = json!(out.join(file_name(p)));
            }
            a
        };
        if works && let Err(e) = run(&s.app(), tool, fresh()) {
            wrong.push(format!("the call itself does not work: {tool} {a}: {e:#}"));
            continue;
        }
        let mut keys: Vec<String> = a.as_object().unwrap().keys().cloned().collect();
        let schema = pn_commands::find(tool).unwrap().input_schema();
        if works && !schema["properties"]["timeline"].is_null() && !keys.iter().any(|k| k == "timeline") {
            keys.push("timeline".into())
        }
        for k in keys {
            for (bad, names) in absent(s, tool, &a, &k) {
                let mut b = fresh();
                b[k.as_str()] = bad.clone();
                let op = a["op"].as_str().unwrap_or("");
                let on = |l: &[(&str, &str, &str)]| l.contains(&(tool, op, k.as_str()));
                if (on(MEANT) || on(read::MEANT)) && names == "9999" {
                    continue;
                }
                n += 1;
                let app = s.app();
                let before = app.engine.doc.now();
                match run(&app, tool, b.clone()) {
                    Err(e) => {
                        let e = format!("{e:#}");
                        if e.len() < 12 || !names_it(&e, names, &k) {
                            wrong.push(format!("{tool} {b}: refused without what was asked: {e}"))
                        }
                        if app.engine.doc.now().1 != before.1 {
                            wrong.push(format!("{tool} {b}: refused, and the project was changed"))
                        }
                    }
                    // brought into its range, and that is said
                    Ok(o)
                        if (o["clamped"].as_array().is_some_and(|l| !l.is_empty()) || o["clamped"] == true)
                            && ["9999", "99"].contains(&names) => {}
                    Ok(o)
                        if (on(TOLD) || on(read::TOLD))
                            && (o["warnings"].as_array().is_some_and(|w| !w.is_empty())
                                || o["matched_nothing"].to_string().contains(names)) => {}
                    Ok(o) => wrong.push(format!("{tool} {b}: accepted: {}", o.to_string().chars().take(160).collect::<String>())),
                }
            }
        }
    }
    println!("{tool}: {n} calls for what is not there, {} of them wrong", wrong.len());
    assert!(wrong.is_empty(), "{} of {n}:\n{}", wrong.len(), wrong.join("\n"));
    assert!(n > 0, "{tool} has no call");
}
macro_rules! swept {
    ($($tool:ident),* $(,)?) => {
        $(#[test] fn $tool() { sweep(stringify!($tool)) })*
        const SWEPT: &[&str] = &[$(stringify!($tool)),*];
    };
}
swept!(
    assemble,
    assistants,
    audio_automation,
    audio_bus,
    audio_measure,
    audio_process,
    audio_record,
    audio_units,
    cache,
    color_manage,
    comp,
    compound,
    conform,
    crop,
    duration,
    edit,
    fade,
    flag,
    frame_compare,
    frame_get,
    frame_save,
    frame_sheet,
    fx,
    gap,
    generator,
    grade,
    grade_group,
    grade_node,
    grade_version,
    help,
    history,
    immersive,
    interchange,
    job,
    keyframe,
    keywords,
    lens,
    library,
    light_report,
    link,
    lut,
    marker,
    mask,
    match_frame,
    media_analyze,
    media_browse,
    media_get,
    media_import,
    media_ingest,
    media_manage,
    media_proxy,
    media_release,
    media_relink,
    media_search,
    media_set,
    media_subclip,
    media_sync,
    media_table,
    media_text,
    media_transcode,
    media_usage,
    motion_track,
    multicam,
    nudge,
    pan_zoom,
    param_get,
    param_set,
    photo,
    place,
    playback,
    privacy,
    qc,
    recipe,
    render,
    render_in_place,
    render_preset,
    replace,
    report,
    review,
    scope_read,
    select,
    shared_bin,
    snapshot,
    bin_file,
    sound_library,
    sizing,
    speed,
    stabilize,
    still,
    still_export,
    subtitle,
    take,
    tasks,
    timeline,
    timeline_build,
    diff,
    timeline_compare,
    timeline_get,
    timeline_index,
    title,
    track,
    transcribe,
    transcript,
    transition,
    trim,
    variables,
    vfx,
    ui_control,
);
/// Arguments that name something or somewhere.
const NAMES: &[&str] = &[
    "a",
    "after",
    "at",
    "audio_track",
    "b",
    "before",
    "bin",
    "clip",
    "clips",
    "from",
    "fx",
    "fxs",
    "group",
    "id",
    "ids",
    "index",
    "job",
    "jobs",
    "key",
    "media",
    "node",
    "nodes",
    "reference",
    "source",
    "still",
    "target",
    "targets",
    "to",
    "track",
    "tracks",
    "window",
];
/// (tool, argument, why it is in no call here). "*": every argument of the tool.
const ELSEWHERE: &[(&str, &str, &str)] = &[
    ("model", "id", "a network of this Mac: b_models.rs a_package_is_installed_used_and_missed"),
    ("openfx", "id", "a plug-in of OpenFX, built by the tests of its own: b_ofx.rs what_cannot_be_is_said"),
    ("openfx", "fx", "an effect of a plug-in of OpenFX, built by the tests of its own: b_ofx.rs what_cannot_be_is_said"),
    ("media_sync", "at", "a moment where nothing lies has no angles: b_edit what_was_recorded_at_a_moment_is_an_angle"),
    ("place", "angle", "a recording of the moment: b_edit what_was_recorded_at_a_moment_is_an_angle"),
    ("timeline", "from", "a timeline or a state of it: b_edit changes_are_taken_over"),
    ("schema_get", "id", "a name of the schemas"),
    ("conform", "to", "of a movie that has pictures: b_conform.rs"),
    ("command_run", "id", "a command of the interface"),
    ("ui_control", "id", "a command of the interface"),
    ("ui_control", "clips", "needs the window"),
    ("project", "media", "a switch"),
    ("project", "id", "a project that is open: b_collab.rs"),
    ("project", "ids", "onto the clipboard: b_collab.rs"),
    ("project", "bin", "from the clipboard: b_collab.rs"),
    ("project", "a", "a file: b_collab.rs"),
    ("project", "b", "a file: b_collab.rs"),
    ("audio_monitor", "reference", "a level"),
    ("audio_monitor", "to", "a choice of sides"),
    ("audio_monitor", "source", "a bus of the open timeline: room.rs in pn-views"),
    ("audio_bus", "media", "of a file with beds and objects: b_mix.rs"),
    ("audio_bus", "from", "a range of a programme: b_mix.rs"),
    ("audio_record", "from", "a range of a layer, which has to be one: b_sound_layers.rs"),
    ("audio_record", "to", "a range of a layer, which has to be one: b_sound_layers.rs"),
    ("grade_node", "fx", "a kind of effect"),
    ("grade_node", "key", "a switch"),
    ("comp", "key", "a switch"),
    ("assemble", "from", "a second of the music, which needs a pulse: story_kit.rs"),
    ("recipe", "to", "a choice"),
    ("comp", "id", "a published parameter, in reads_comp.rs"),
    ("mask", "key", "a switch"),
    ("media_analyze", "window", "a length"),
    ("media_ingest", "to", "a folder"),
    ("media_transcode", "to", "a folder"),
    ("render_in_place", "to", "a folder"),
    ("keywords", "to", "a new name"),
    ("macro", "to", "a new name"),
    ("media_location", "from", "a path"),
    ("media_location", "to", "a path"),
    ("media_manage", "to", "a folder"),
    ("media_manage", "bin", "names of bins, made where they are not there: b_ingest.rs"),
    ("project_manager", "to", "a folder"),
    ("project_package", "to", "a folder"),
    ("project_package", "media", "a switch"),
    ("project_template", "clips", "a switch"),
    ("collab", "after", "the number of an event: sa_core.rs"),
    ("keyframe", "index", "the place of a modifier: b_formulas.rs"),
    ("title", "key", "a column of a table: b_title_data.rs"),
    ("color_manage", "target", "a deliverable, which has to be one: b_trims.rs"),
    ("color_manage", "media", "a recording of HEVC with dynamic metadata: b_hdr.rs what_a_movie_carries_is_read_and_written"),
    ("color_manage", "to", "the file that is written: b_hdr.rs"),
    ("interchange", "reference", "a choice"),
    ("photo", "source", "a place in a photo: photo_parts.rs"),
    ("diff", "to", "the clip that gets the grade of a patch: sa_core.rs"),
    ("fx", "to", "a folder"),
    ("fx", "media", "of the loaders of a template: b_comp_template.rs"),
    ("transition", "media", "of the loaders of a template: b_comp_template.rs"),
    ("capture", "to", "a choice"),
    ("capture", "clip", "a multicam clip, which has to be one: b_others_replay.rs what_cannot_be_done_is_said"),
    ("capture", "before", "seconds before a moment"),
    ("render", "at", "a picture that becomes a Live Photo, for which a movie is made: live_photo.rs"),
    ("generator", "target", "a sound that is heard, which has to be there: spectrum.rs"),
    ("generator", "from", "a part of a sound, which has to be there: spectrum.rs"),
    ("generator", "to", "a part of a sound, which has to be there: spectrum.rs"),
    ("generator", "clips", "recordings of a drone, which have to be there: flight.rs"),
    ("grade", "before", "a choice, as recorded or not graded: before_after.rs"),
    ("capture", "after", "seconds after it"),
    ("model", "clip", "a clip that a provider makes more of: b_others_providers.rs what_is_not_there"),
    ("model", "track", "where what was made goes, looked at before anything is: b_others_providers.rs what_is_not_there"),
    ("model", "at", "where what was made goes, also after the end of the timeline: b_others_providers.rs pictures_films_and_sounds_from_words"),
    ("model", "key", "the key of a provider, a secret of the person's: b_others_providers.rs"),
    ("cover", "at", "a moment of the film, which has to be one: cover.rs nothing_is_written_before_it_is_made"),
    ("cover", "from", "a range of the film: cover.rs moments_are_found"),
    ("cover", "to", "a range of the film: cover.rs moments_are_found"),
    ("capture", "at", "recording is off in a test until the person begins it: b_capture.rs"),
    ("capture", "source", "a camera that is not there: live_grading.rs `a_snapshot_is_the_live_grade`"),
    ("audio_record", "group", "a choke group of the sampler, a number: b_midi.rs"),
    ("device", "source", "a choice"),
    ("capture", "id", "a plug-in of a capture card: b_probe_cards.rs a_plug_in_is_run_when_the_person_allowed_exactly_that_file"),
    ("device", "id", "an output of a video card, or a plug-in for one: b_raw7_video_out.rs a_device_that_fails_takes_nothing_with_it"),
    ("photo", "from", "a photo of an album: photo_library.rs"),
    ("photo", "to", "a photo or a set, which has to be one; a folder: photo_choose.rs"),
    ("photo", "node", "a colour of a photo: photo_develop.rs"),
    ("photo", "at", "a place on the earth, which is no thing that is there or not: photo_places.rs a_track_that_is_not_there_is_said"),
    ("photo", "track", "GPX files, which have to be there: photo_places.rs a_track_that_is_not_there_is_said"),
    ("deliver", "job", "a job that is rendered: b_masters.rs a_platform_gets_nothing_and_the_person_has_everything_in_hand"),
    ("deliver", "id", "a job that waits for other Macs: b_masters.rs what_another_mac_does_not_do"),
    ("deliver", "to", "the file that is written: b_masters.rs"),
    ("deliver", "window", "the days of a key: b_masters.rs"),
    ("audio_process", "clip", "a clip that was said from a text, which has to be one: voices_made.rs a_text_is_said_at_the_playhead_and_again"),
    ("audio_process", "track", "a track where speech goes: voices_made.rs a_text_is_said_at_the_playhead_and_again"),
    ("audio_process", "at", "where speech goes, also after the end of the timeline: voices_made.rs a_text_is_said_at_the_playhead_and_again"),
    ("chat", "id", "a conversation, the person's alone: b_chat.rs nobody_but_the_person_talks_to_the_assistant"),
    ("audio_process", "id", "a record of consent: voices_made.rs a_real_persons_voice_needs_their_word"),
    ("capture", "clips", "pictures of a scan, which have to be there: film_scan.rs a_scan_is_held_by_its_holes_and_its_track_is_heard_under_it"),
    ("capture", "track", "where the optical track of a scan lies, in shares of its width: no thing that is there or not"),
];
/// Of commands that were made beside the sweep: not in it yet, with the branch that they are from. This list only gets shorter.
const NOT_YET: &[(&str, &str, &str)] = &[
];
#[test]
fn every_argument_that_names_something_is_swept() {
    let s = stage_of();
    let all: Vec<(&str, Value)> = calls(s).into_iter().chain(only_wrong(s)).chain(read::calls(s)).chain(read::only_wrong(s)).collect();
    let mut left = vec![];
    for t in pn_commands::tools::all() {
        let schema = t.input_schema();
        for k in schema["properties"].as_object().into_iter().flatten().map(|x| x.0.as_str()).filter(|k| NAMES.contains(k)) {
            let in_a_call =
                SWEPT.contains(&t.name) && all.iter().any(|(n, a)| *n == t.name && !a[k].is_null() && !absent(s, t.name, a, k).is_empty());
            let not_yet = NOT_YET.iter().any(|e| e.0 == t.name && (e.1 == "*" || e.1.split(' ').any(|x| x == k)));
            assert!(!(in_a_call && not_yet) || NOT_YET.iter().any(|e| e.0 == t.name && e.1 == "*"), "{}.{k} is in the sweep: take it out of NOT_YET", t.name);
            if !in_a_call && !not_yet && !ELSEWHERE.iter().any(|e| e.0 == t.name && (e.1 == k || e.1 == "*")) {
                left.push(format!("{}.{k}", t.name))
            }
        }
    }
    assert!(left.is_empty(), "not swept: {}", left.join(", "));
}
// ------------------------------------------------------------------ what a change says of itself: the calls that work, of every tool
/// Every call that works, on a project of its own; `f` gets them by several threads.
fn each_call(f: impl Fn(&Stage, &'static str, Value) + Sync) {
    let s = stage_of();
    let all: Vec<(&'static str, Value)> = calls(s).into_iter().chain(read::calls(s)).chain(changes(s)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|t| {
        for _ in 0..6 {
            t.spawn(|| {
                while let Some((tool, a)) = all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    f(s, tool, a.clone())
                }
            });
        }
    });
}
/// Changes of tools that the calls above only read with, or that name nothing.
fn changes(s: &Stage) -> Vec<(&'static str, Value)> {
    let (clip, media) = (s.n("clip"), s.n("still_media"));
    vec![
        ("batch", json!({"ops": [{"tool": "param_set", "args": {"target": clip, "values": {"rotation": 7}}}, {"tool": "marker", "args": {"op": "add", "at": "1s"}}]})),
        ("command_run", json!({"id": "param_set", "args": {"target": clip, "values": {"rotation": 7}}})),
        ("project_settings", json!({"op": "set", "values": {"notes": "of the test"}})),
        ("media_table", json!({"op": "set", "cells": [{"id": media, "column": "notes", "value": "of the test"}]})),
        ("keywords", json!({"op": "apply", "ids": [media], "names": ["sea"]})),
    ]
}
/// Tools that change the project and are in none of those calls. They need footage that moves, speech, files of other programs, or what another call
/// answered; each has tests of its own with it.
const WITH_FOOTAGE: &[&str] = &[
    "assemble", "conform", "diff", "interchange", "lens", "media_analyze", "media_location", "media_manage", "media_proxy", "media_relink", "media_sync", "media_text", "motion_track", "privacy", "project_check", "project_package", "vfx",
    "immersive", "recipe", "render_in_place", "shared_bin", "stabilize", "timeline_backup", "transcribe", "variant", "cover", "macro", "audio_units", "openfx", "model", "audio_monitor", "media_release", "still_export", "bin_file", "audio_record",
];
/// Tools that change no project, or work outside of the history.
const NO_STEP: &[&str] = &[
    "assistants", "chat", "cache", "collab", "diagnostics", "frame_save", "help", "history", "library", "light_report", "media_import", "media_ingest", "media_transcode", "playback", "prefs", "project", "project_manager",
    "project_template", "report", "tasks", "ui_control", "device", "hook", "script", "remote", "capture", "deliver",
];
/// What a call writes goes into a folder that is empty.
fn apart(s: &Stage, a: &Value) -> Value {
    let out = s.dir.join("out").join(format!("{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let mut a = a.clone();
    if let Some(p) = a["path"].as_str().filter(|p| p.contains("/out/")) {
        a["path"] = json!(out.join(file_name(p)));
    }
    a
}
/// (mcp-registry, core-undo) Every step of the history has a name, whichever command made it. A label that is empty is none: the command's own stays.
#[test]
fn every_step_has_a_name() {
    let (bad, tools, steps) = (parking_lot::Mutex::new(vec![]), parking_lot::Mutex::new(std::collections::BTreeSet::new()), std::sync::atomic::AtomicUsize::new(0));
    each_call(|s, tool, a| {
        let mut own: Option<Vec<String>> = None;
        for label in [None, Some(""), Some("  "), Some("Mine")] {
            let takes = !pn_commands::find(tool).unwrap().input_schema()["properties"]["label"].is_null();
            // (a label that is an argument of its own, as the name of a set, is another thing)
            if label.is_some() && (!takes || a.get("label").is_some() || pn_commands::find(tool).unwrap().input_schema()["properties"]["label"]["description"] != "Undo label.") {
                continue;
            }
            let app = s.app();
            let n = app.engine.doc.position().0;
            let mut a = apart(s, &a);
            if let Some(l) = label {
                a["label"] = json!(l)
            }
            if let Err(e) = run(&app, tool, a.clone()) {
                bad.lock().push(format!("{tool} {a}: {e:#}"));
                continue;
            }
            let names: Vec<String> = app.engine.doc.history().iter().skip(n + 1).map(|h| h.label.clone()).collect();
            if names.is_empty() {
                // (it made no step: what is called label there is something else)
                return;
            }
            steps.fetch_add(names.len(), std::sync::atomic::Ordering::Relaxed);
            tools.lock().insert(tool);
            let want = match label {
                None => names.iter().all(|l| !l.trim().is_empty()),
                Some("Mine") => names.iter().any(|l| l == "Mine"),
                Some(_) => own.as_ref() == Some(&names),
            };
            if !want {
                bad.lock().push(format!("{tool} {a}: its steps are named {names:?}{}", own.as_ref().map_or(String::new(), |o| format!(", without a label {o:?}"))));
            }
            own.get_or_insert(names);
        }
    });
    let (bad, tools, steps) = (bad.into_inner(), tools.into_inner(), steps.into_inner());
    println!("{steps} steps of {} tools", tools.len());
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(40).map(|b| b.chars().take(300).collect::<String>()).collect::<Vec<_>>().join("\n"));
    assert!(tools.len() >= 54 && steps > 1000, "{steps} steps of {} tools: {tools:?}", tools.len());
}
/// (mcp-dry-run) Any call that changes the project can be rehearsed: it says the difference that the call then makes, word for word, and changes nothing.
/// What works outside of the history tells what it would do, and does nothing.
#[test]
fn a_rehearsal_says_what_will_be() {
    let (bad, tools, outside) = (parking_lot::Mutex::new(vec![]), parking_lot::Mutex::new(std::collections::BTreeSet::new()), parking_lot::Mutex::new(std::collections::BTreeSet::new()));
    each_call(|s, tool, a| {
        let app = s.app();
        let before = app.engine.doc.now().1;
        let Ok(real) = run(&app, tool, apart(s, &a)) else { return };
        if app.engine.doc.now().1 == before {
            return;
        }
        let op = a["op"].as_str().unwrap_or("").to_string();
        let app = s.app();
        let (p, rev, n) = (app.project(), app.engine.doc.revision(), app.engine.doc.history().len());
        let mut d = apart(s, &a);
        d["dry_run"] = json!(true);
        match run(&app, tool, d.clone()) {
            Ok(o) => {
                // (a comment is known by a number that is drawn when it is made)
                let words = |v: &Value| {
                    let t = v.to_string();
                    let mut parts = t.split("comment:");
                    parts.next().unwrap_or("").to_string() + &parts.map(|p| format!("comment{}", p.trim_start_matches(|c: char| c.is_ascii_hexdigit()))).collect::<String>()
                };
                // (files, renders, another project)
                if o["done"] == false && o["would"].as_str().is_some_and(|w| w.len() > 10) {
                    outside.lock().insert(format!("{tool} {op}"));
                } else if o["dry_run"] != true || words(&o["diff"]) != words(&real["diff"]) || real["diff"].is_null() {
                    bad.lock().push(format!("{tool} {a}: rehearsed {}, done {}", o["diff"], real["diff"]));
                }
                tools.lock().insert(tool);
            }
            Err(e) => bad.lock().push(format!("{tool} {a}: {e:#}")),
        }
        if app.project() != p || app.engine.doc.revision() != rev || app.engine.doc.history().len() != n {
            bad.lock().push(format!("{tool} {a}: the rehearsal changed something"));
        }
    });
    let (bad, tools, outside) = (bad.into_inner(), tools.into_inner(), outside.into_inner());
    println!("{} tools; outside of the history: {outside:?}", tools.len());
    // a new tool is looked at
    let others: Vec<&str> = pn_commands::tools::all().iter().filter(|t| !t.read_only && !tools.contains(t.name) && !WITH_FOOTAGE.contains(&t.name) && !NO_STEP.contains(&t.name)).map(|t| t.name).collect();
    assert!(others.is_empty(), "no call of these changes the project here: {others:?}");
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(40).map(|b| b.chars().take(600).collect::<String>()).collect::<Vec<_>>().join("\n"));
    assert!(tools.len() >= 54, "{}: {tools:?}", tools.len());
}

/// (mcp-dry-run) Every operation of every tool that can change something, with the arguments of its examples and of the calls above and, where there are
/// none, with none: rehearsed it says a difference or what it would do, or that something is missing; never that it cannot be rehearsed, and neither the
/// project, nor a file, nor the queue is another one afterwards.
#[test]
fn every_operation_rehearses_or_tells() {
    let s = stage_of();
    let mut all: Vec<(&'static str, Value)> = calls(s).into_iter().chain(read::calls(s)).chain(changes(s)).collect();
    for t in pn_commands::tools::all().iter().filter(|t| !t.read_only) {
        let o = run(&s.app(), "schema_get", json!({"kind": "tool", "id": t.name})).unwrap();
        for x in o["examples"].as_array().into_iter().flatten() {
            let tool = pn_commands::find(x["tool"].as_str().unwrap()).unwrap();
            all.push((tool.name, here(s, &x["args"])));
        }
        for op in t.ops {
            all.push((t.name, json!({"op": op})));
        }
        if t.ops.is_empty() {
            all.push((t.name, json!({})));
        }
    }
    all.retain(|(t, _)| pn_commands::find(t).is_some_and(|t| !t.read_only));
    // (other tests write into these folders at the same time)
    let (out, shown, mine) = (s.dir.join("out"), s.dir.join("shown"), s.dir.join("rehearsed"));
    std::fs::create_dir_all(&mine).unwrap();
    for (_, a) in &mut all {
        *a = serde_json::from_str(&a.to_string().replace(&*out.to_string_lossy(), &mine.to_string_lossy()).replace(&*shown.to_string_lossy(), &mine.to_string_lossy())).unwrap();
    }
    // what lies on the disk there, by name, length and age
    fn disk(d: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if matches!(e.file_name().to_str(), Some("out" | "shown")) {
                continue;
            }
            out.push(format!("{} {} {:?}", e.path().display(), m.len(), m.modified().ok().filter(|_| m.is_file())));
            if m.is_dir() {
                disk(&e.path(), out)
            }
        }
    }
    let look = || {
        let mut v = vec![];
        disk(&s.dir, &mut v);
        v.sort();
        v
    };
    let _home = Home::new();
    let app = s.app();
    app.engine.exporter.close();
    let (files, p, rev, n) = (look(), app.project(), app.engine.doc.revision(), app.engine.doc.history().len());
    let jobs = |a: &App| serde_json::to_string(&a.engine.exporter.list()).unwrap();
    let queue = jobs(&app);
    let (mut bad, mut said): (Vec<String>, std::collections::BTreeMap<&str, [usize; 3]>) = (vec![], Default::default());
    for (tool, a) in &all {
        let mut d = a.clone();
        d["dry_run"] = json!(true);
        // (the hand in the window, and what only speaks to the system)
        if matches!((*tool, d["op"].as_str().unwrap_or("")), ("ui_control", _)) {
            continue;
        }
        let k = said.entry(tool).or_default();
        match run(&app, tool, d.clone()) {
            Ok(o) if o["done"] == false => {
                k[1] += 1;
                if !o["would"].is_string() {
                    bad.push(format!("{tool} {a}: it does not say what it would do: {o}"));
                }
            }
            Ok(_) => k[0] += 1,
            Err(e) => {
                k[2] += 1;
                let e = format!("{e:#}");
                if e.contains("cannot be rehearsed") || e.contains("outside of the project's history") && !e.contains("inside a batch") {
                    bad.push(format!("{tool} {a}: {e}"));
                }
            }
        }
        if app.project() != p || app.engine.doc.revision() != rev || app.engine.doc.history().len() != n || jobs(&app) != queue {
            bad.push(format!("{tool} {a}: the rehearsal changed something"));
            break;
        }
    }
    let now = look();
    let new: Vec<&String> = now.iter().filter(|f| !files.contains(f)).chain(files.iter().filter(|f| !now.contains(f))).collect();
    assert!(new.is_empty(), "on the disk: {new:?}");
    assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), all.len(), bad.iter().take(40).map(|b| b.chars().take(300).collect::<String>()).collect::<Vec<_>>().join("\n"));
    // every tool was heard
    let mute: Vec<&str> = said.iter().filter(|x| x.1[0] + x.1[1] == 0).map(|x| *x.0).collect();
    println!("{} calls of {} tools; only refusals from {mute:?}", all.len(), said.len());
    assert!(mute.len() <= MUTE.len() && mute.iter().all(|m| MUTE.contains(m)), "only refusals from {mute:?}");
}
/// Tools of which no call here gets as far as a rehearsal: speech is recognised where a person has allowed it, and no file on this stage has chapters.
const MUTE: &[&str] = &["transcribe", "media_text"];
// ------------------------------------------------------------------ mcp-introspect: examples
/// The addresses of the examples, as they are here.
fn here(s: &Stage, v: &Value) -> Value {
    let n = |k: &str| s.n(k);
    let map = [
        ("clip:12", n("clip")), ("clip:13", n("clip2")), ("clip:14", n("pic")), ("clip:15", n("shot")), ("clip:17", n("nest")), ("clip:21", n("sound_clip")), ("clip:31", n("title")), ("clip:41", n("sub")),
        ("media:7", n("still_media")), ("media:8", n("sound")), ("media:10", n("other_still")), ("timeline:3", n("timeline")), ("timeline:4", n("other")), ("node:12/1", n("node")), ("comp:3", n("comp")),
        ("window:9", format!("window:{}", n("window"))), ("job:2", n("job")), ("bin:4", n("bin")),
    ];
    match v {
        Value::String(x) => {
            let x = match map.iter().find(|m| x == m.0 || x.starts_with(&format!("{}.", m.0))) {
                Some(m) => x.replacen(m.0, &m.1, 1),
                None => x.replace("/Volumes/Work/out", &s.dir.join("shown").to_string_lossy()).replace("/Volumes/Work", &s.dir.to_string_lossy()),
            };
            json!(x)
        }
        Value::Array(l) => l.iter().map(|x| here(s, x)).collect(),
        Value::Object(m) => m.iter().map(|(k, x)| (k.clone(), here(s, x))).collect::<serde_json::Map<_, _>>().into(),
        v => v.clone(),
    }
}
/// A network for the age of faces that changes nothing (`pn_vision::forms::Form`), as a package in this library.
fn ages(home: &Home) -> PathBuf {
    use pn_vision::nets::{For, Manifest, Package, Words, sha256};
    let numbers = pn_vision::forms::halves(&vec![0.0; 4 * 4 * 9 + 4]);
    let licence = "Anybody may use it for anything.".to_string();
    let form = pn_vision::forms::Form { side: 16, steps: vec![[4, 4]], ..Default::default() };
    let manifest = Manifest {
        pounce_network: 1, id: "somebody.ages".into(), name: Words { en: "Ages".into(), zh: String::new() }, version: "1".into(), is_for: For::FaceAge.id().into(), by: "Somebody".into(),
        made_of: String::new(), licence: "Free".into(), licence_sha256: sha256(licence.as_bytes()), bytes: numbers.len() as u64, sha256: sha256(&numbers), needs: Default::default(), form,
    };
    let f = home.path().join("ages.pouncenet");
    std::fs::write(&f, Package { manifest, is_for: For::FaceAge, numbers, licence }.write().unwrap()).unwrap();
    f
}
#[path = "common/style_model.rs"]
mod style_model;
/// Every tool, effect, transition and generator has an example, and it works as it stands; what a test cannot run takes its arguments.
#[test]
fn every_example_works() {
    use pn_commands::examples;
    let s = stage_of();
    let (mut bad, mut n) = (vec![], 0);
    let mut go = |what: &str, x: &Value| {
        let (tool, args) = (x["tool"].as_str().unwrap(), here(s, &x["args"]));
        let _home = Home::new();
        // (the age of faces is changed by a network that somebody gave: this library has one)
        if args["type"] == "face_age" {
            run(&s.app(), "model", json!({"op": "install", "path": ages(&_home)})).unwrap();
        }
        if args["type"] == "style_transfer" {
            run(&s.app(), "model", json!({"op": "install", "path": style_model::file(_home.path())})).unwrap();
        }
        n += 1;
        let out = s.dir.join("shown");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let _ = std::fs::remove_file(s.dir.join("film copy.pounce"));
        if let Err(e) = run(&s.app(), tool, args.clone()) {
            bad.push(format!("{what}: {tool} {args}: {e:#}"))
        }
    };
    for t in pn_commands::tools::all() {
        let o = run(&s.app(), "schema_get", json!({"kind": "tool", "id": t.name})).unwrap();
        let l = o["examples"].as_array().cloned().unwrap_or_default();
        assert!(!l.is_empty(), "{} has no example", t.name);
        for x in l {
            match examples::NOT_RUN.iter().any(|k| k.0 == t.name) {
                false => go(t.name, &x),
                true => {
                    // the operation is one, and takes these
                    let schema = t.input_schema();
                    for (k, v) in x["args"].as_object().unwrap() {
                        let p = &schema["properties"][k];
                        assert!(!p.is_null(), "{}: {k}", t.name);
                        assert!(p["enum"].as_array().is_none_or(|e| e.contains(v)), "{}: {k} = {v}", t.name);
                        let op = x["args"]["op"].as_str().unwrap_or("");
                        assert!(k == "op" || pn_commands::empties::takes(t.name, op, k), "{} {op} does not take {k}", t.name);
                    }
                }
            }
        }
    }
    for (kind, l) in [("effect", schemas::VIDEO_FX), ("effect", schemas::AUDIO_FX), ("transition", schemas::TRANSITIONS), ("generator", schemas::GENERATORS)] {
        for d in l {
            let o = run(&s.app(), "schema_get", json!({"kind": kind, "id": d.id})).unwrap();
            let own = if o["domains"].is_object() { o["domains"].as_object().unwrap().values().flat_map(|x| x["examples"].as_array().cloned().unwrap_or_default()).collect() } else { o["examples"].as_array().cloned().unwrap_or_default() };
            assert!(!own.is_empty(), "{kind} {} has no example", d.id);
            own.iter().for_each(|x| go(d.id, x));
        }
    }
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
    assert!(n > 230, "{n}");
}
// ------------------------------------------------------------------ mcp-errors
/// Every refusal has a code that is one of the list, its sentence and what to do in both languages, and a call that helps; where an argument is the
/// matter it is named, with what it may be.
#[test]
fn every_refusal_has_a_code() {
    use pn_commands::errors;
    let (seen, bad) = (parking_lot::Mutex::new(BTreeMap::<(&str, String), (usize, String)>::new()), parking_lot::Mutex::new(vec![]));
    each_call(|s, tool, a| {
        let mut wrong: Vec<(Value, &str, Option<&str>)> = vec![];
        let with = |k: &str, v: Value| {
            let mut b = apart(s, &a);
            b[k] = v;
            b
        };
        let t = pn_commands::find(tool).unwrap();
        wrong.push((with("no_such_argument", json!(1)), "unknown_argument", Some("no_such_argument")));
        if !t.ops.is_empty() {
            wrong.push((with("op", json!("no_such_op")), "invalid_value", Some("op")));
        }
        for k in a.as_object().unwrap().keys() {
            for (v, _) in absent(s, tool, &a, k) {
                wrong.push((with(k, v), "", Some(k)));
            }
            if t.input_schema()["properties"][k]["type"] == "number" || t.input_schema()["properties"][k]["type"] == "integer" {
                wrong.push((with(k, json!("many")), "invalid_value", Some(k)));
            }
            if t.input_schema()["properties"][k]["type"] == "array" {
                // (a pair of numbers that is empty is no pair)
                let numbers = t.input_schema()["properties"][k]["items"]["type"] == "number" || t.input_schema()["properties"][k]["prefixItems"].is_array();
                wrong.push((with(k, json!([])), if numbers { "" } else { "empty" }, Some(k)));
            }
        }
        if !t.input_schema()["properties"]["expect_rev"].is_null() {
            wrong.push((with("expect_rev", json!(999_999)), "stale?", None));
        }
        for (b, want, field) in wrong {
            let Err(e) = run(&s.app(), tool, b.clone()) else { continue };
            let text = format!("{e:#}");
            let o = errors::told(tool, &text);
            let id = o["code"].as_str().unwrap_or("").to_string();
            let c = errors::CODES.iter().find(|c| c.id == id);
            let han = |v: &Value| v.as_str().is_some_and(|x| x.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)));
            let whole = c.is_some() && o["message"] == json!(text) && !o["en"].as_str().unwrap_or("").is_empty() && han(&o["zh"]) && !o["hint"].as_str().unwrap_or("").is_empty() && han(&o["hint_zh"]);
            let call = o["call"]["tool"].as_str().and_then(pn_commands::find).is_some_and(|t| o["call"]["args"].as_object().is_some_and(|a| a.keys().all(|k| !t.input_schema()["properties"][k].is_null())));
            if !whole || !call {
                bad.lock().push(format!("{tool} {b}: {o}"));
            }
            // (what only reads does not look at the revision)
            if want == "stale?" {
                if text.contains("revision") && id != "stale" {
                    bad.lock().push(format!("{tool}: {id}: {text}"));
                }
            } else if !want.is_empty() && id != want {
                bad.lock().push(format!("{tool}: {want} is called {id}: {text}"));
            }
            if let Some(f) = field.filter(|f| !want.is_empty() && want != "stale?" && *f != "no_such_argument")
                && o["field"] != json!(f)
            {
                bad.lock().push(format!("{tool}: {f} is the matter, not {}: {text}", o["field"]));
            }
            let mut l = seen.lock();
            let n = l.entry((tool, id)).or_insert((0, text));
            n.0 += 1;
        }
    });
    let (seen, bad) = (seen.into_inner(), bad.into_inner());
    let all: usize = seen.values().map(|x| x.0).sum();
    let mut by: BTreeMap<&str, usize> = BTreeMap::new();
    seen.iter().for_each(|((_, c), n)| *by.entry(c).or_default() += n.0);
    println!("{all} refusals: {by:?}");
    for ((t, c), (n, text)) in seen.iter().filter(|x| ["not_possible"].contains(&&*x.0.1)) {
        println!("REST {c} {n} {t}: {text}");
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(40).map(|b| b.chars().take(400).collect::<String>()).collect::<Vec<_>>().join("\n"));
    assert!(all > 3000 && by.len() >= 8 && by.get("not_possible").copied().unwrap_or(0) * 20 < all, "{all}: {by:?}");
}
/// (mcp-permissions) The scopes that a call needs are those of what it does: what changes the project needs edit, what writes a file needs files (or
/// render), what only reads leaves everything as it is.
#[test]
fn a_call_needs_the_scopes_of_what_it_does() {
    use pn_commands::scopes::{Scope, needed};
    // what there is of each kind, by its number
    let things = |p: &Project| -> [std::collections::BTreeSet<String>; 8] {
        let q = || p.sequences.values();
        let s = |i: &Id| i.to_string();
        [
            p.media.keys().map(s).collect(),
            p.sequences.keys().map(s).collect(),
            p.bins.iter().map(|b| s(&b.id)).collect(),
            q().flat_map(|q| q.tracks()).map(|t| s(&t.id)).collect(),
            q().flat_map(|q| q.markers.iter().map(|m| s(&m.id))).collect(),
            p.stills.iter().map(|x| s(&x.id)).collect(),
            p.snapshots.iter().map(|x| x.uid.clone()).collect(),
            p.queue.iter().map(|j| s(&j.id)).collect(),
        ]
    };
    // (an older state is taken up; what was there is a step away. What another project takes the place of is in its file)
    let older = |tool: &str, a: &Value| matches!((tool, a["op"].as_str().unwrap_or("")), ("history" | "snapshot" | "project" | "workflow" | "macro" | "batch" | "command_run", _));
    let (bad, n) = (parking_lot::Mutex::new(vec![]), std::sync::atomic::AtomicUsize::new(0));
    each_call(|s, tool, a| {
        let app = s.app();
        let a = apart(s, &a);
        let out = s.dir.join("out").join(format!("{:?}", std::thread::current().id()).replace(['(', ')'], ""));
        let need: Vec<Scope> = needed(&app, tool, &a).into_keys().collect();
        let (had, before) = (app.project(), app.engine.doc.now().1);
        if run(&app, tool, a.clone()).is_err() {
            return;
        }
        n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let changed = app.engine.doc.now().1 != before;
        // something is there no more, and nothing of its kind came
        let (was, is) = (things(&had), things(&app.project()));
        if !older(tool, &a) && !need.contains(&Scope::Delete) && was.iter().zip(&is).any(|(w, i)| i.len() < w.len() && i.is_subset(w)) {
            bad.lock().push(format!("{tool} {a}: something is gone, and it needs {need:?}"));
        }
        let wrote = std::fs::read_dir(&out).is_ok_and(|d| d.count() > 0);
        if need.is_empty() || changed && !need.contains(&Scope::Edit) || wrote && !need.contains(&Scope::Files) && !need.contains(&Scope::Render) {
            bad.lock().push(format!("{tool} {a}: changed {changed}, wrote {wrote}, and needs {need:?}"));
        }
    });
    let (bad, n) = (bad.into_inner(), n.into_inner());
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(40).map(|b| b.chars().take(260).collect::<String>()).collect::<Vec<_>>().join("\n"));
    assert!(n > 400, "{n}");
}
