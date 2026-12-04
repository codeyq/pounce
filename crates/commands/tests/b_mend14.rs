//! Mends of what judge thirteen found on 233840f3 : what a stranger's package makes the compiler do, titles that take each other's place,
//! nodes that are kept by themselves, configurations of OpenColorIO without what is asked of them.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pn_gpu::shader_host!();

// ------------------------------------------------------------------ plug-ins
fn write(dir: &Path, id: &str, version: &str, kernels: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let m = json!({"pounce_plugin": 1, "id": id, "version": version, "kind": "effect", "light": "display", "name": {"en": "Paint", "zh": "涂色"}});
    std::fs::write(dir.join("plugin.json"), serde_json::to_vec_pretty(&m).unwrap()).unwrap();
    std::fs::write(dir.join("kernels.metal"), kernels).unwrap();
}
fn paint(rgb: &str) -> String {
    format!("float4 shade(Pixel at, Params p, Picture source) {{ return float4({rgb}, 1.0); }}\n")
}
/// Within every limit that can be counted: what the simplifier of the compiler goes through again and again, two and a half times as long for every line.
fn endless() -> String {
    let n = std::process::id() as f64 + sys::absolute_time() as f64 % 1000.0 / 1000.0;
    format!("float4 shade(Pixel at, Params p, Picture source) {{ float3x3 m = float3x3(at.uv.x); float4 v = float4(at.uv, {n:.3}, 0.7); {} return v + float4(m[0].x); }}\n", "m[int(v.y * 3.0)] = m[int(v.x * 3.0)];".repeat(36))
}
fn film(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 64]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64], "video_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4}, "mode": "append"}));
    k
}
fn by(k: &Kit, who: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| k.app.call(&pn_commands::Ctx { actor: who, ..pn_commands::Ctx::none() }, "fx", a)).map(|o| o.json)
}
fn one(k: &Kit, key: &str) -> Value {
    by(k, "person", json!({"op": "list", "type": key})).unwrap_or_else(|e| panic!("{e:#}"))
}
fn middle(k: &Kit) -> [f32; 3] {
    let p = k.p();
    let s = p.active().unwrap().clone();
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(5), &pn_render::RenderOpts::new(64, 64))).unwrap();
    let c = i.px[32 * 64 + 32];
    [c[0], c[1], c[2]]
}
fn green(c: [f32; 3]) -> bool {
    c[1] > 0.9 && c[0] < 0.1 && c[2] < 0.1
}
fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_mend14").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn until(what: &str, f: &dyn Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(150), "{what} was not seen");
        std::thread::sleep(Duration::from_millis(30));
    }
}
/// A kernel that would be compiled for hours is looked at, planned, installed, followed and changed in no time, by an agent too, and nothing is compiled: that is said. At
/// the review it is compiled, and ended: it is not reviewed, with the reason, which stays beside it; what is drawn is drawn without it, and the program goes on.
#[test]
fn nothing_is_compiled_before_a_person_has_reviewed_it() {
    let home = Home::new();
    let k = film("b14-before");
    let dir = scratch("endless").join("p.pounceplug");
    write(&dir, "b14.endless", "1.0.0", &endless());
    let key = "plug:b14.endless@1";
    let t = Instant::now();
    for who in ["agent:a", "person"] {
        let o = by(&k, who, json!({"op": "install", "path": dir, "dry_run": true})).unwrap();
        assert!(o["compiled"].as_str().is_some_and(|c| c.starts_with("not yet")) && o["work"].as_u64() > Some(0), "{o}");
        let o = by(&k, who, json!({"op": "install", "path": dir, "follow": who == "person"})).unwrap();
        assert!(o["reviewed"] == false && o["compiled"].as_str().is_some_and(|c| c.starts_with("not yet")) && o.get("problem").is_none(), "{o}");
        // what is changed there is read again
        write(&dir, "b14.endless", if who == "person" { "1.0.2" } else { "1.0.1" }, &endless());
        until("the change", &|| who != "person" || one(&k, key)["version"] == "1.0.2");
        assert!(one(&k, key)["compiled"].as_str().is_some_and(|c| c.starts_with("not yet")));
    }
    // a rehearsed review is none
    by(&k, "person", json!({"op": "review", "type": key, "dry_run": true})).unwrap();
    assert!(t.elapsed() < Duration::from_secs(12), "something was compiled: {:?}", t.elapsed());
    let clip = k.p().active().unwrap().video[0].clips[0].id;
    let before = middle(&k);
    let t = Instant::now();
    let e = by(&k, "person", json!({"op": "review", "type": key, "hash": one(&k, key)["hash"]})).unwrap_err();
    let e = format!("{e:#}");
    assert!(e.contains("is not reviewed") && e.contains("longer than 15 s"), "{e}");
    assert!(t.elapsed() < Duration::from_secs(150), "{:?}", t.elapsed());
    let o = one(&k, key);
    assert!(o["reviewed"] == false && o["drawn"] == false && o["problem"].as_str().is_some_and(|p| p.contains("longer than 15 s")), "{o}");
    // it is not asked twice
    let t = Instant::now();
    assert!(by(&k, "person", json!({"op": "review", "type": key})).is_err() && t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    let r = by(&k, "agent:a", json!({"op": "add", "target": format!("clip:{clip}"), "type": key}));
    assert!(r.as_ref().map_or_else(|e| format!("{e:#}"), |o| o.to_string()).contains("longer than 15 s"), "{r:?}");
    assert!(middle(&k) == before && !home.path().join("Plug-ins/Compiled.json").exists());
    // one that is sound is compiled and drawn, and known as that when the program is begun anew
    let good = scratch("good").join("p.pounceplug");
    write(&good, "b14.good", "1.0.0", &paint("0.0, 1.0, 0.0"));
    by(&k, "person", json!({"op": "install", "path": good})).unwrap();
    let o = by(&k, "person", json!({"op": "review", "type": "plug:b14.good@1"})).unwrap();
    assert!(o["reviewed"] == true && o["drawn"] == true && o.get("compiled").is_none(), "{o}");
    by(&k, "person", json!({"op": "add", "target": format!("clip:{clip}"), "type": "plug:b14.good@1"})).unwrap();
    assert!(green(middle(&k)), "{:?}", middle(&k));
    let known: Vec<String> = serde_json::from_slice(&std::fs::read(home.path().join("Plug-ins/Compiled.json")).unwrap()).unwrap();
    assert_eq!(known.len(), 1);
}
/// One that is followed and reviewed as it changes: a change is compiled apart before it is drawn; while the compiler does not take it, what was there is drawn on.
#[test]
fn what_is_followed_is_compiled_apart_as_it_changes() {
    let _home = Home::new();
    let k = film("b14-follow");
    let dir = scratch("follow").join("p.pounceplug");
    write(&dir, "b14.follow", "1.0.0", &paint("0.0, 1.0, 0.0"));
    let key = "plug:b14.follow@1";
    by(&k, "person", json!({"op": "install", "path": dir, "follow": true})).unwrap();
    by(&k, "person", json!({"op": "review", "type": key, "follow": true})).unwrap();
    let clip = k.p().active().unwrap().video[0].clips[0].id;
    by(&k, "person", json!({"op": "add", "target": format!("clip:{clip}"), "type": key})).unwrap();
    assert!(green(middle(&k)), "{:?}", middle(&k));
    write(&dir, "b14.follow", "1.0.0", &endless());
    let known = || pn_engine::plug::known(key).unwrap();
    until("the refusal", &|| known().problem.contains("longer than 15 s"));
    assert!(green(middle(&k)) && known().plugin.as_ref().is_some_and(|p| p.reviewed && p.runs()), "what was there is drawn on: {:?}", middle(&k));
    write(&dir, "b14.follow", "1.0.0", &paint("0.0, 1.0, 0.0").replace("return", "float q = 0.0; return"));
    until("the mend", &|| known().problem.is_empty());
    assert!(green(middle(&k)));
}

// ------------------------------------------------------------------ titles
fn timeline(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [160, 90]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [160, 90], "video_tracks": 3, "audio_tracks": 1}));
    k
}
fn table(k: &Kit, name: &str, t: &str) -> String {
    let f = k.dir.join(name);
    std::fs::write(&f, t).unwrap();
    f.to_string_lossy().into_owned()
}
/// (name, from, to, track) of every title or composition, in frames.
fn titles(k: &Kit) -> Vec<(String, i64, i64, usize)> {
    let p = k.p();
    let s = p.active().unwrap();
    let mut v: Vec<_> = s.video.iter().enumerate().flat_map(|(i, t)| t.clips.iter().filter(|c| matches!(c.kind, ClipKind::Title | ClipKind::Comp)).map(move |c| (c.name.clone(), s.rate.to_frame(c.start), s.rate.to_frame(c.end()), i + 1)).collect::<Vec<_>>()).collect();
    v.sort_by_key(|x| (x.1, x.3));
    v
}
/// Rows that have times of their own, of lengths of their own or of the usual one, as plain titles and as templates: without a track each has a place of its own and the
/// count is what is there; on a track that is named, what has no room there is refused with its rows before anything is made, and what has room is made there.
#[test]
fn rows_have_places_of_their_own() {
    let _home = Home::new();
    let k = timeline("b14-rows");
    let csv = table(&k, "a.csv", "Text,At,Dur\na,10s,2s\nb,11s,2s\nc,10.5,1\nd,20s,2s\ne,1f,24f\n");
    // a template that says how long it is
    let t = k.ok("title", json!({"op": "add", "text": "T", "at": 60, "dur": "3s"}))["clip"].clone();
    k.ok("title", json!({"op": "template_save", "clip": t, "name": "own"}));
    k.ok("history", json!({"op": "undo"}));
    let templates = [None, Some("own")];
    for template in &templates {
        for (lengths, usual) in [(true, 0), (false, if template.is_some() { 75 } else { 125 })] {
            let mut map = json!({"text": "Text", "at": "At"});
            if lengths {
                map["dur"] = json!("Dur")
            }
            let mut a = json!({"op": "from_csv", "path": csv, "mapping": map});
            if let Some(t) = template {
                a["template"] = json!(t)
            }
            let o = k.ok("title", a.clone());
            let v = titles(&k);
            assert!(o["count"] == 5 && v.len() == 5, "{a}: {o} {v:?}");
            assert!(v.iter().all(|x| if usual > 0 { x.2 - x.1 == usual } else { [50, 25, 24].contains(&(x.2 - x.1)) }), "{a}: {v:?}");
            for (i, x) in v.iter().enumerate() {
                assert!(v[..i].iter().all(|y| y.3 != x.3 || y.2 <= x.1 || y.1 >= x.2), "{a}: {v:?}");
            }
            k.ok("history", json!({"op": "undo"}));
            let rev = k.app.engine.doc.position().0;
            a["track"] = json!("V2");
            let e = format!("{:#}", k.run("title", a.clone()).unwrap_err());
            // (the first is there; those that lie over it have no room, and no other)
            assert!(e.contains("track V2 has no room for 2 of 5 titles") && e.contains("row 2 (00:00:11:00") && e.contains("row 3 (00:00:10:13") && !e.contains("row 4 ("), "{e}");
            assert!(titles(&k).is_empty() && k.app.engine.doc.position().0 == rev, "{a}: something is made");
            // those that have room
            a["rows"] = json!([1, 4, 5]);
            let o = k.ok("title", a.clone());
            assert!(o["count"] == 3 && titles(&k).len() == 3 && titles(&k).iter().all(|x| x.3 == 2), "{o} {:?}", titles(&k));
            // what lies there already is not taken its place either
            let e = format!("{:#}", k.run("title", a.clone()).unwrap_err());
            assert!(e.contains("no room for 3 of 3 titles") && titles(&k).len() == 3, "{e}");
            k.ok("history", json!({"op": "undo"}));
        }
    }
    // one after the other, on a track that has something in the way
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "10f"}, "mode": "overwrite", "at": "60f", "track": "V2"}));
    let e = format!("{:#}", k.run("title", json!({"op": "from_csv", "path": csv, "mapping": {"text": "Text"}, "at": 0, "dur": "1s", "track": "V2"})).unwrap_err());
    assert!(e.contains("no room for 1 of 5 titles") && e.contains("row 3 (00:00:02:00"), "{e}");
    let o = k.ok("title", json!({"op": "from_csv", "path": csv, "mapping": {"text": "Text"}, "at": 0, "dur": "1s", "gap": "0.3"}));
    assert!(o["count"] == 5 && titles(&k).len() == 5, "{o}");
}
/// Titles over clips that lie over each other: each as long as its clip; a named track that has not room for all of them is refused, also the track that the clips are on.
#[test]
fn titles_over_clips_have_places_of_their_own() {
    let Some(m) = movie() else { return };
    let k = timeline("b14-over");
    k.ok("media_import", json!({"paths": [m]}));
    for (t, at) in [("V1", "0f"), ("V2", "20f"), ("V1", "60f")] {
        k.ok("place", json!({"source": {"media": "a.mov", "in": 0.0, "out": 2.0}, "at": at, "mode": "overwrite", "track": t}));
    }
    let clips: Vec<String> = k.p().active().unwrap().video.iter().flat_map(|t| t.clips.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>()).collect();
    let a = |of: &[String], track: Option<&str>| {
        let mut a = json!({"op": "from_clips", "clips": of, "mapping": {"text": "{media} {index}"}});
        if let Some(t) = track {
            a["track"] = json!(t)
        }
        a
    };
    let o = k.ok("title", a(&clips, None));
    let v = titles(&k);
    assert!(o["count"] == 3 && v.len() == 3 && v.iter().all(|x| x.2 - x.1 == 50), "{v:?}");
    k.ok("history", json!({"op": "undo"}));
    for t in ["V3", "V1"] {
        let was = k.p();
        let e = format!("{:#}", k.run("title", a(&clips, Some(t))).unwrap_err());
        assert!(e.contains("has no room for") && e.contains("the one over clip:") && *k.p() == *was, "{t}: {e}");
    }
    // of the two that do not lie over each other
    let two: Vec<String> = k.p().active().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    let o = k.ok("title", a(&two, Some("V3")));
    assert!(o["count"] == 2 && titles(&k).iter().all(|x| x.3 == 3 && x.2 - x.1 == 50), "{o} {:?}", titles(&k));
}

// ------------------------------------------------------------------ OpenColorIO
/// The configuration is there and can be read, and has no longer the view, the look, the space or the file that is asked of it: both checks say which, with whom and what
/// the pictures are, in every place where it can be asked for; what it has is not told.
#[test]
fn what_a_configuration_has_no_longer_is_told() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../color/tests/ocio").canonicalize().unwrap();
    let mut bad = vec![];
    type Hurt = (&'static str, fn(&Path));
    let hurts: [Hurt; 2] = [
        ("view and look", |d| {
            let c = d.join("config.ocio");
            let t = std::fs::read_to_string(&c).unwrap();
            std::fs::write(&c, t.replace("ACES 1.0 warm", "ACES 1.0 cold").replace("name: Warm", "name: Cold").replace("name: \"Warm\"", "name: Cold")).unwrap()
        }),
        ("nothing", |_| {}),
    ];
    for (hurt, how) in hurts {
        for what in ["the rendering", "clip", "compound clip", "group", "track", "timeline", "node", "composition"] {
            let k = empty("b14-ocio");
            let c = k.dir.join("cfg");
            copy(&from, &c);
            k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 36]}));
            k.ok("timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [64, 36]}));
            k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 2}, "mode": "append"}));
            let s = k.p().active().unwrap().clone();
            let clip = s.video[0].clips[0].id;
            if what == "the rendering" {
                k.ok("color_manage", json!({"op": "ocio", "config": c, "display": "sRGB - Display", "view": "ACES 1.0 warm"}));
                k.ok("param_set", json!({"target": "timeline", "values": {"output": "srgb"}}));
            } else {
                k.ok("color_manage", json!({"op": "ocio", "config": c}));
                let set = |t: String| k.ok("param_set", json!({"target": t, "values": {"mode": "look", "looks": "Warm"}}));
                let on = |t: String| k.ok("fx", json!({"op": "add", "target": t, "type": "ocio"}))["fx"][0].as_str().unwrap().to_string();
                match what {
                    "node" => {
                        let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{clip}"), "kind": "fx", "fx": "ocio"}))["node"].as_u64().unwrap();
                        set(format!("node:{clip}/{n}"));
                    }
                    "composition" => {
                        let o = k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")], "name": "N"}));
                        let g = o["comp"].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
                        let n = k.ok("comp", json!({"op": "add", "comp": g, "kind": "fx.ocio", "values": {"mode": "look", "looks": "Warm"}}));
                        let n: u64 = n["node"].as_str().and_then(|s| s.rsplit('/').next()?.parse().ok()).unwrap_or_else(|| panic!("{n}"));
                        k.ok("comp", json!({"op": "connect", "comp": g, "from": n, "to": 0}));
                    }
                    "track" => drop(set(on(format!("track:{}", s.video[0].id)))),
                    "timeline" => drop(set(on(format!("timeline:{}", s.id)))),
                    "group" => {
                        k.ok("grade_group", json!({"op": "add", "name": "G", "clips": [format!("clip:{clip}")]}));
                        set(on(format!("group:{}", k.p().groups[0].id)));
                    }
                    _ => {
                        set(on(format!("clip:{clip}")));
                        if what == "compound clip" {
                            k.ok("compound", json!({"op": "create", "clips": [format!("clip:{clip}")], "name": "N"}));
                        }
                    }
                }
            }
            how(&c);
            pn_render::ocio::look_again();
            let v = k.ok("project", json!({"op": "validate"}));
            let j = k.ok("render", json!({"op": "add", "path": k.dir.join("c.png"), "from": "10f", "to": "11f", "settings": {"kind": "still", "image_format": "png16"}, "start": false}))["job"].clone();
            let r = k.ok("render", json!({"op": "check", "job": j}));
            for (who, v) in [("validate", &v), ("render", &r)] {
                let told: Vec<String> = found(v).into_iter().filter(|f| f["kind"] == "ocio").map(|f| f["message"].as_str().unwrap().to_string()).collect();
                let (why, so) = if what == "the rendering" { ("has no view 'ACES 1.0 warm'", "rendered by Pounce") } else { ("has no look 'Warm'", "shown without it") };
                let right = if hurt == "nothing" { told.is_empty() } else { !told.is_empty() && told.iter().all(|t| t.contains(why) && t.contains(so)) };
                if !right {
                    bad.push(format!("{hurt}, {what}, {who}: {told:?}"))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What is found, wherever it stands in an answer.
fn found(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(l) => l.iter().flat_map(found).collect(),
        Value::Object(o) if o.contains_key("kind") && o.contains_key("message") => vec![v.clone()],
        Value::Object(o) => o.values().flat_map(found).collect(),
        _ => vec![],
    }
}
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.path().is_dir() { copy(&e.path(), &t) } else { std::fs::copy(e.path(), t).map(|_| ()).unwrap() }
    }
}

// ------------------------------------------------------------------ parts that are kept
const W: u32 = 160;
const H: u32 = 90;
fn kept(name: &str) -> Option<(Kit, pn_base::Home)> {
    let home = pn_base::Home::new();
    let k = empty(name);
    std::fs::create_dir_all(k.dir.join("cache")).unwrap();
    k.app.engine.cache.pretend(|s| {
        s.mode = pn_engine::cache::Mode::Manual;
        s.scale = pn_engine::cache::Scale::Full;
        s.folder = k.dir.join("cache").to_string_lossy().into_owned();
    });
    let src = format!("testsrc2=size={W}x{H}:rate=25,trim=end_frame=80,format=gbrp10le,scale=out_color_matrix=bt709:out_range=tv,format=yuv422p10le,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709");
    if !std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-c:v", "prores_ks", "-profile:v", "3", "-threads", "4"]).arg(k.dir.join("a.mov")).status().is_ok_and(|s| s.success()) {
        pn_base::skips::missing("ffmpeg");
        return None;
    }
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [W, H]}));
    k.ok("media_import", json!({"paths": [k.dir.join("a.mov")]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H], "video_tracks": 3}));
    k.ok("place", json!({"source": {"media": "a.mov", "in": 0.2, "out": 2.2}, "at": "0", "mode": "overwrite", "track": "V1"}));
    std::thread::sleep(Duration::from_millis(2500));
    Some((k, home))
}
fn plan(k: &Kit, f: i64) -> pn_render::Plan {
    let p = k.p();
    let s = p.active().unwrap().clone();
    pn_render::Plan::build(&p, &s, s.rate.from_frame(f), &pn_render::RenderOpts { quality: pn_render::Quality::High, exact: true, ..pn_render::RenderOpts::new(W, H) })
}
fn draw(k: &Kit, p: &pn_render::Plan) -> pn_media::Image {
    let mut q = p.clone();
    q.opts.exact = true;
    pn_gpu::autorelease(|| k.app.engine.picture(&q).unwrap().image)
}
/// How far what is drawn on kept parts is from what is drawn, in steps of 8 bits. None: nothing is kept that could be drawn on.
fn beside(k: &Kit, f: i64) -> Option<f32> {
    let pl = plan(k, f);
    let view = pn_engine::playback::ViewSettings { w: W, h: H, quality: pn_render::Quality::High, ..Default::default() };
    let q = k.app.engine.cache.with_parts(&pl, &view)?;
    let of = |v: f32| v.clamp(0.0, 1.0);
    Some(draw(k, &pl).px.iter().zip(&draw(k, &q).px).flat_map(|(x, y)| (0..3).map(|i| (of(x[i]) - of(y[i])).abs() * 255.0)).fold(0.0, f32::max))
}
/// An effect of a clip that is kept with others behind it, on an HDR display: an effect that gives tones new ones sees the picture of an SDR timeline there, which the kept one
/// is not. Clips beside a cut are in the transition of it: an adjustment that comes in sees what lies below it as one that is there.
#[test]
fn what_lies_behind_and_beside_what_is_kept() {
    let Some((k, _home)) = kept("b14-kept") else { return };
    let s = k.p().active().unwrap().clone();
    let a = s.video[0].clips[0].id;
    let add = |t: &str, kind: &str| k.ok("fx", json!({"op": "add", "target": t, "type": kind}))["fx"][0].as_str().unwrap().to_string();
    let (mut bad, mut asked) = (vec![], 0);
    for output in ["pq", "hlg", "rec709"] {
        k.ok("param_set", json!({"target": "timeline", "values": {"output": output}}));
        for first in ["tint", "posterize", "vignette"] {
            let one = add(&format!("clip:{a}"), first);
            for behind in ["tint", "invert", "posterize", "threshold", "halftone", "edge_detect", "split_tone", "vignette", "gaussian_blur"] {
                let two = add(&format!("clip:{a}"), behind);
                k.ok("cache", json!({"op": "keep", "of": [one], "timeout": 25}));
                for f in [3, 9, 27] {
                    if let Some(d) = beside(&k, f) {
                        asked += 1;
                        if d > 1.0 {
                            bad.push(format!("{output}: {behind} behind {first}, frame {f}: {d:.1} steps"))
                        }
                    }
                }
                k.ok("cache", json!({"op": "let_go", "of": [one]}));
                k.ok("fx", json!({"op": "remove", "fx": two}));
            }
            k.ok("fx", json!({"op": "remove", "fx": one}));
        }
        // two adjustments, one of which gives tones new ones, and a transition between them
        let mut ids = vec![];
        for at in ["0f", "25f"] {
            k.ok("place", json!({"source": {"kind": "adjustment", "duration": "25f"}, "mode": "overwrite", "at": at, "track": "V3"}));
            let v = k.p().active().unwrap().video[2].clone();
            ids.push(v.clips.last().unwrap().id);
        }
        for (n, side) in ids.iter().enumerate() {
            let fx = add(&format!("clip:{side}"), "invert");
            k.ok("transition", json!({"op": "set", "edits": [format!("{}.head", ids[1])], "type": "cross_dissolve", "dur": "10f"}));
            for of in [format!("clip:{a}"), "track:V1".to_string()] {
                k.ok("cache", json!({"op": "keep", "of": [of], "timeout": 25}));
                for f in [5, 19, 21, 23, 24, 25, 26, 28, 31, 45] {
                    if let Some(d) = beside(&k, f) {
                        asked += 1;
                        if d > 1.0 {
                            bad.push(format!("{output}: {of} below the {n}. of two adjustments, frame {f}: {d:.1} steps"))
                        }
                    }
                }
                k.ok("cache", json!({"op": "let_go", "of": [of]}));
            }
            k.ok("fx", json!({"op": "remove", "fx": fx}));
        }
        k.ok("edit", json!({"op": "delete", "clips": ids.iter().map(|i| format!("clip:{i}")).collect::<Vec<_>>()}));
    }
    println!("{asked} asked");
    assert!(bad.is_empty() && asked > 100, "{asked} {bad:#?}");
}
/// A node with an effect of its clip behind it is not kept by itself, in the command and when the effect comes later, and why is said; without effects, and with those that
/// paint on the finished picture, it is kept, and what is drawn on it is what is drawn.
#[test]
fn nodes_are_kept_where_nothing_works_behind_them() {
    let Some((k, _home)) = kept("b14-nodes") else { return };
    let s = k.p().active().unwrap().clone();
    let a = s.video[0].clips[0].id;
    let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{a}")}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{a}/{n}"), "values": {"exposure": 0.6}}));
    k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{a}")}));
    let node = format!("node:{a}/{n}");
    let add = |kind: &str| k.ok("fx", json!({"op": "add", "target": format!("clip:{a}"), "type": kind}))["fx"][0].as_str().unwrap().to_string();
    let keep = || k.run("cache", json!({"op": "keep", "of": [node], "timeout": 25}));
    let status = || k.ok("cache", json!({"op": "status"}))["parts"][0].clone();
    keep().unwrap();
    let there = |what: &str| for f in [1, 9, 27, 40] { assert!(beside(&k, f).unwrap_or_else(|| panic!("{what}: it is not kept")) <= 1.0, "{what}") };
    there("nothing behind it");
    assert!(status()["kept"].as_i64() > Some(0), "{}", status());
    // an effect comes: it is not drawn on any more, and that is said
    let blur = add("gaussian_blur");
    assert!([1, 9, 27, 40].iter().all(|f| beside(&k, *f).is_none()) && status()["why"].as_str().is_some_and(|w| w.contains("effects of the clip come behind it")), "{}", status());
    let e = format!("{:#}", keep().unwrap_err());
    assert!(e.contains(&node) && e.contains("cannot be kept by itself") && e.contains("Keep the effect, or the clip"), "{e}");
    // the effect itself is kept, and is right
    k.ok("cache", json!({"op": "keep", "of": [blur], "timeout": 25}));
    there("the effect");
    k.ok("cache", json!({"op": "let_go", "of": [blur]}));
    k.ok("fx", json!({"op": "disable", "fx": blur}));
    there("an effect that is off");
    k.ok("fx", json!({"op": "remove", "fx": blur}));
    let tint = add("tint");
    keep().unwrap();
    there("one that paints on the finished picture");
    k.ok("fx", json!({"op": "remove", "fx": tint}));
}
