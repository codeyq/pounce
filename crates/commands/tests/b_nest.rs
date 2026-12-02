//! multi-nest: a timeline as a clip. What it shows follows what is changed inside, it keeps the settings that are its own, none can contain itself, and
//! it can be taken apart where it is placed: then it looks as it did as one clip.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// "Scene": 25 fps, 640 x 360, 4 s: a plane that gets brighter, behind it a red one that begins at 1 s, a tone; on A2 another. "Film": 24 fps, 1280 x 720,
/// active. Both empty otherwise.
fn kit(name: &str) -> (Kit, String, String) {
    kit_of(name, "25", [640, 360])
}
fn kit_of(name: &str, rate: &str, size: [u32; 2]) -> (Kit, String, String) {
    let k = empty(name);
    k.app.engine.doc.reset(Project::default());
    let make = |n: &str, rate: &str, size: Value| k.ok("timeline", json!({"op": "create", "name": n, "rate": rate, "size": size, "video_tracks": 2, "audio_tracks": 2}))["timeline"].as_str().unwrap().to_string();
    let scene = make("Scene", rate, json!(size));
    let film = make("Film", "24", json!([1280, 720]));
    let put = |generator: &str, track: &str, at: &str, long: &str| -> String {
        let sound = generator == "tone";
        let mut a = json!({"source": {"kind": "generator", "generator": generator, "duration": long}, "mode": "overwrite", "at": at, "timeline": scene});
        a[if sound { "audio_track" } else { "track" }] = json!(track);
        let o = k.ok("place", a);
        o[if sound { "audio" } else { "video" }][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string()
    };
    let back = put("solid", "V1", "0", "4s");
    k.ok("param_set", json!({"target": back.replace("clip:", "generator:"), "timeline": scene, "values": {"color": {"keys": [{"t": 0, "v": [0.1, 0.1, 0.1, 1.0]}, {"t": 4, "v": [0.9, 0.9, 0.9, 1.0]}]}}}));
    let top = put("solid", "V2", "1s", "2s");
    k.ok("param_set", json!({"target": top.replace("clip:", "generator:"), "timeline": scene, "values": {"color": [0.8, 0.1, 0.1, 1.0]}}));
    k.ok("param_set", json!({"target": top, "timeline": scene, "values": {"zoom": [0.4, 0.4], "position": [60, 30]}}));
    k.ok("timeline", json!({"op": "activate", "timeline": film}));
    (k, scene, film)
}
fn seq(k: &Kit, t: &str) -> SequenceRef {
    k.p().seq(t[9..].parse().unwrap()).unwrap().clone()
}
fn picture(k: &Kit, t: &str, frame: i64, w: u32) -> Vec<[f32; 4]> {
    let q = seq(k, t);
    let o = pn_render::RenderOpts::new(w, w * q.height / q.width);
    pn_gpu::autorelease(|| k.app.engine.render_frame(&q, q.rate.from_frame(frame), &o).unwrap()).px
}
fn key(k: &Kit, t: &str, frame: i64) -> pn_render::identity::Key {
    let q = seq(k, t);
    let p = pn_render::Plan::build(&k.p(), &q, q.rate.from_frame(frame), &pn_render::RenderOpts::new(128, 72));
    p.identity().unwrap_or_else(|e| panic!("{e:?}")).key
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().flatten().zip(b.iter().flatten()).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}
/// How far two pictures are from each other where the second one is flat, and at the edges of what is in it (five points around them), which scaling
/// softens: something that lies a point beside its place differs there by the whole step (0.4 and more).
fn apart(a: &[[f32; 4]], b: &[[f32; 4]], w: usize) -> (f32, f32) {
    assert_eq!(a.len(), b.len());
    let (h, mut flat, mut edge, mut plain) = (b.len() / w, 0f32, 0f32, 0);
    for (i, p) in b.iter().enumerate() {
        let (x, y) = (i % w, i / w);
        let near = (y.saturating_sub(5)..(y + 6).min(h)).all(|v| (x.saturating_sub(5)..(x + 6).min(w)).all(|u| (0..3).all(|c| (b[v * w + u][c] - p[c]).abs() < 0.01)));
        let d = (0..3).map(|c| (a[i][c] - p[c]).abs()).fold(0.0, f32::max);
        if near {
            plain += 1;
            flat = flat.max(d)
        } else {
            edge = edge.max(d)
        }
    }
    assert!(plain * 10 > b.len() * 7, "most of the picture is flat: {plain}");
    (flat, edge)
}
fn clips(k: &Kit, t: &str) -> Vec<(String, i64, i64, ClipKind)> {
    let q = seq(k, t);
    q.tracks().flat_map(|x| x.clips.iter().map(|c| (q.track_label(x.id), q.rate.to_frame_round(c.start), q.rate.to_frame_round(c.end()), c.kind)).collect::<Vec<_>>()).collect()
}
/// It is a clip like any other; a change inside is seen outside at once, in every place where it stands, also a level further out.
#[test]
fn what_changes_inside_is_seen() {
    let (k, scene, film) = kit("nest-live");
    k.ok("place", json!({"source": {"kind": "compound", "timeline": scene}}));
    k.ok("place", json!({"source": {"kind": "compound", "timeline": scene, "in": "1s", "out": "2s"}}));
    let reel = k.ok("timeline", json!({"op": "create", "name": "Reel", "rate": "24", "size": [1280, 720]}))["timeline"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"kind": "compound", "timeline": film}, "timeline": reel}));
    let look = || [picture(&k, &film, 24, 128), picture(&k, &film, 24 * 4 + 6, 128), picture(&k, &reel, 24, 128)];
    // what the pictures are kept under in every cache
    let keys = || [(&film, 24i64), (&film, 24 * 4 + 6), (&reel, 24)].map(|(t, n)| key(&k, t, n));
    let (was, kept) = (look(), keys());
    assert!(far(&was[0], &was[2]) < 2e-3, "two levels down it is the same picture: {}", far(&was[0], &was[2]));
    let inner = seq(&k, &scene).video[1].clips[0].id;
    k.ok("param_set", json!({"target": format!("clip:{inner}"), "timeline": scene, "values": {"position": [-120, 0]}}));
    for (i, (a, b)) in was.iter().zip(look()).enumerate() {
        assert!(far(a, &b) > 0.2, "picture {i} did not change");
    }
    assert!(kept.iter().zip(keys()).all(|(a, b)| *a != b), "a picture that was kept would be shown on");
    k.ok("history", json!({"op": "undo"}));
    for (a, b) in was.iter().zip(look()) {
        assert!(far(a, &b) == 0.0);
    }
    // longer inside: there is more of it to show
    let more = |k: &Kit| pn_model::edit::handle_tail(&k.p(), &seq(k, &film).video[0].clips[0]);
    assert_eq!(more(&k), Time::ZERO);
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1s"}, "mode": "append", "timeline": scene, "track": "V1"}));
    assert_eq!(more(&k), Time::SECOND);
}
/// What is set of it is its own: the timeline around it changes nothing there, and is not changed by it. Its frames are those of its own rate.
#[test]
fn it_keeps_its_own_settings() {
    let (k, scene, film) = kit("nest-own");
    k.ok("timeline", json!({"op": "settings", "timeline": scene, "values": {"start_timecode": "10:00:00:00", "scaling": "fill", "output": "rec709-g24", "peak_nits": 100, "sample_rate": "44100"}}));
    let own = |t: &str| k.ok("timeline", json!({"op": "settings", "timeline": t}))["settings"].clone();
    let before = (own(&scene), own(&film));
    let c = k.ok("place", json!({"source": {"kind": "compound", "timeline": scene}}))["video"][0].as_str().unwrap().to_string();
    assert_eq!((own(&scene), own(&film)), before, "placed: neither changed");
    k.ok("timeline", json!({"op": "settings", "timeline": film, "values": {"rate": "30", "size": [1920, 1080], "start_timecode": "01:00:00:00"}}));
    assert_eq!(own(&scene), before.0, "the one around it is set: it stays");
    k.ok("history", json!({"op": "undo"}));
    // frame by frame it is the picture of its own rate and shape, scaled to the frame
    for n in [0i64, 11, 23, 24, 40, 71] {
        let inside = (n * 25).div_euclid(24);
        let (flat, edge) = apart(&picture(&k, &film, n, 640), &picture(&k, &scene, inside, 640), 640);
        assert!(flat < 0.002 && edge < 0.25, "frame {n} is not frame {inside} inside: {flat}, at edges {edge}");
        // (it would be seen: the next one is another)
        let next = apart(&picture(&k, &film, n, 640), &picture(&k, &scene, inside + 1, 640), 640).0;
        assert!(next > 0.004, "frame {n}: {next}");
    }
    assert_eq!(seq(&k, &film).clip(c[5..].parse().unwrap()).unwrap().dur, Time::from_secs(4.0));
}
/// A timeline that contains itself, at any depth and by any way, is refused, and nothing is done.
#[test]
fn none_contains_itself() {
    let (k, scene, film) = kit("nest-cycle");
    k.ok("place", json!({"source": {"kind": "compound", "timeline": scene}}));
    let c = seq(&k, &film).video[0].clips[0].id;
    k.ok("edit", json!({"op": "copy", "clips": [format!("clip:{c}")]}));
    let held = k.p();
    for (what, tool, a) in [
        ("itself", "place", json!({"source": {"kind": "compound", "timeline": film}})),
        ("through another", "place", json!({"source": {"kind": "compound", "timeline": film}, "timeline": scene})),
        ("as its clips", "place", json!({"source": {"kind": "compound", "timeline": film, "decompose": true}, "timeline": scene})),
        ("pasted", "edit", json!({"op": "paste", "at": "0", "timeline": scene})),
        ("on top", "place", json!({"source": {"kind": "compound", "timeline": film}, "mode": "on_top", "at": "0", "timeline": scene})),
    ] {
        let e = k.no(tool, a);
        assert!(e.contains("contain itself"), "{what}: {e}");
        assert_eq!(*k.p(), *held, "{what}: something was done");
    }
}
/// Decompose on edit: what is placed are its clips, on tracks as they lie inside, as by placing it and taking it apart; they look like it as one clip.
/// Asked for with the source, or a setting of the timeline that the source may overrule; one step, and refused whole where something would be lost.
#[test]
fn it_is_placed_as_its_clips() {
    // of the same format the same pixels; of another rate and size the same but for the edges
    placed_apart("nest-apart", "24", [1280, 720], (0.0, 0.0));
    placed_apart("nest-apart25", "25", [640, 360], (0.012, 0.3));
}
fn placed_apart(name: &str, rate: &str, size: [u32; 2], most: (f32, f32)) {
    let (k, scene, film) = kit_of(name, rate, size);
    let place = |more: Value| {
        let mut s = json!({"kind": "compound", "timeline": scene, "in": "0.5s", "out": "3.5s"});
        for (k, v) in more.as_object().unwrap() {
            s[k] = v.clone()
        }
        s
    };
    let held = k.p();
    // one clip, as ever
    k.ok("place", json!({"source": place(json!({})), "mode": "overwrite", "at": "1s"}));
    let frames = [24i64, 30, 36, 50, 71, 80, 95];
    let nested: Vec<_> = frames.iter().map(|n| picture(&k, &film, *n, 320)).collect();
    let o = k.ok("compound", json!({"op": "decompose", "clip": format!("clip:{}", seq(&k, &film).video[0].clips[0].id)}));
    let two_steps = clips(&k, &film);
    assert!(o["error"].is_null());
    k.ok("history", json!({"op": "undo", "count": 2}));
    assert_eq!(*k.p(), *held);
    // asked for
    let step = k.app.engine.doc.position().0;
    let o = k.ok("place", json!({"source": place(json!({"decompose": true})), "mode": "overwrite", "at": "1s"}));
    assert_eq!(k.app.engine.doc.position().0, step + 1, "one step");
    let now = clips(&k, &film);
    assert_eq!(now, two_steps);
    assert_eq!(now.iter().map(|c| (c.0.as_str(), c.1, c.2, c.3)).collect::<Vec<_>>(), [("V1", 24, 96, ClipKind::Generator), ("V2", 36, 84, ClipKind::Generator)]);
    let told: Vec<&str> = o["video"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    let there: Vec<String> = seq(&k, &film).video.iter().flat_map(|t| &t.clips).map(|c| format!("clip:{}", c.id)).collect();
    assert_eq!(told, there, "the answer names the clips");
    for (n, was) in frames.iter().zip(&nested) {
        let d = apart(&picture(&k, &film, *n, 320), was, 320);
        assert!(d.0 <= most.0 && d.1 <= most.1, "{name}: frame {n} looks different from the nested one: {d:?}");
    }
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*k.p(), *held, "undone byte for byte");
    // a setting of the timeline, seen in what can be read of it; the source overrules it
    k.ok("param_set", json!({"target": scene, "values": {"decompose": true}}));
    let g = k.ok("param_get", json!({"target": scene, "params": ["decompose"]}));
    assert!(g.to_string().contains("\"value\":true"), "{g}");
    for mode in ["append", "insert", "overwrite", "on_top"] {
        let mut a = json!({"source": place(json!({})), "mode": mode});
        if mode != "append" {
            a["at"] = json!("1s");
        }
        k.ok("place", a);
        assert!(clips(&k, &film).iter().all(|c| c.3 == ClipKind::Generator) && clips(&k, &film).len() == 2, "{mode}: {:?}", clips(&k, &film));
        k.ok("history", json!({"op": "undo"}));
    }
    k.ok("place", json!({"source": place(json!({"decompose": false}))}));
    assert_eq!(clips(&k, &film).iter().map(|c| c.3).collect::<Vec<_>>(), [ClipKind::Compound]);
    k.ok("history", json!({"op": "undo"}));
    // three points
    k.ok("place", json!({"source": {"kind": "compound", "timeline": scene, "in": "0.5s"}, "mode": "overwrite", "range": {"in": "2s", "out": "4s"}}));
    assert_eq!(clips(&k, &film).iter().map(|c| (c.1, c.2)).collect::<Vec<_>>(), [(48, 96), (60, 96)]);
    k.ok("history", json!({"op": "undo"}));
}
/// What cannot be taken apart without losing something is refused, and nothing is placed.
#[test]
fn what_would_be_lost_is_said() {
    let (k, scene, film) = kit("nest-lost");
    let id: Id = scene[9..].parse().unwrap();
    let mut p = (*k.p()).clone();
    p.seq_mut(id).unwrap().grade = Some(std::sync::Arc::new(Grade::default()));
    k.app.engine.doc.reset(p);
    k.ok("timeline", json!({"op": "activate", "timeline": film}));
    let held = k.p();
    let e = k.no("place", json!({"source": {"kind": "compound", "timeline": scene, "decompose": true}}));
    assert!(e.contains("a timeline grade inside") && e.contains("would be lost"), "{e}");
    assert_eq!(*k.p(), *held);
    let e = k.no("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1s", "decompose": true}}));
    assert!(e.contains("decompose"), "{e}");
}
