//! Cuts by rule, search, checks and recipes on the camera kit (media/kit), measured against what its generator wrote down. Skipped without it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
fn kit() -> Option<PathBuf> {
    let d = root().join("media/kit");
    if d.join("manifest.json").is_file() {
        return Some(d);
    }
    pn_base::skips::missing("media/kit");
    None
}
struct Rig {
    app: Arc<App>,
    by: BTreeMap<String, Id>,
    manifest: Value,
}
/// All camera clips and the music in one project; facts are kept between runs.
fn rig() -> Option<Rig> {
    let dir = kit()?;
    set_cache_dir(Some(root().join("target/scratch/story-tests/cache")));
    let app = App::new(Engine::new());
    let call = |tool: &str, a: Value| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    call("project_settings", json!({"op": "set", "values": {"rate": "29.97", "size": [1920, 1080]}}));
    let folders = ["NIKON Z f", "SONY ILCE-7RM5", "DJI Osmo Pocket 4", "DJI Mini 4 Pro", "iPhone 17 Pro", "HD", "Audio/music-travel-104bpm.wav", "Audio/music-calm-72bpm.wav", "Audio/narration-en.wav"];
    call("media_import", json!({"paths": folders.iter().map(|f| dir.join(f)).collect::<Vec<_>>()}));
    call("project_settings", json!({"op": "set", "values": {"rate": "29.97", "size": [1920, 1080]}}));
    let by = app.project().media.values().map(|m| (m.name.clone(), m.id)).collect();
    Some(Rig { app, by, manifest: serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap() })
}
impl Rig {
    fn out(&self, tool: &str, a: Value) -> pn_commands::Out {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.out(tool, a).json
    }
    fn no(&self, tool: &str, a: Value) -> String {
        match self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was accepted: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn id(&self, name: &str) -> String {
        format!("media:{}", self.by[name])
    }
    /// Scene of a media item, as it was generated.
    fn scene(&self, media: &str) -> String {
        let id: Id = media.trim_start_matches("media:").parse().unwrap();
        let name = &self.app.project().media[&id].name;
        self.manifest["clips"].as_array().unwrap().iter().find(|c| c["file"].as_str().unwrap().ends_with(name.as_str())).map_or(String::new(), |c| c["scene"].as_str().unwrap().to_string())
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
}
#[test]
fn a_montage_is_on_the_beat_explained_and_one_step() {
    let Some(r) = rig() else { return };
    let before = r.app.engine.doc.revision();
    let music = r.id("music-travel-104bpm.wav");
    let o = r.out("assemble", json!({"op": "montage", "music": music, "secs": 30, "seed": 4, "dry_run": true}));
    assert_eq!((r.app.engine.doc.revision(), o.images.len()), (before, 1), "a rehearsal changes nothing and shows the cuts");
    let plan = o.json["plan"].as_str().unwrap().to_string();
    let full = r.call("assemble", json!({"op": "plan", "plan": plan}));
    let cuts = full["full"]["cuts"].as_array().unwrap().clone();
    assert!(cuts.len() >= 5 && cuts.iter().all(|c| c["why"].as_array().unwrap().len() >= 4), "{full}");
    assert!((o.json["secs"].as_f64().unwrap() - 30.0).abs() <= 1.5, "{}", o.json["secs"]);
    // an alternative in place of the second shot
    let other = cuts[1]["others"][0]["media"].as_u64().unwrap();
    let made = r.call("assemble", json!({"op": "apply", "plan": plan, "swap": [{"cut": 2, "to": 1}], "name": "Film"}));
    let s = r.seq();
    assert_eq!((s.name.as_str(), s.video[0].clips.len(), s.video[0].clips[1].media), ("Film", cuts.len(), other), "{made}");
    assert!(s.video[0].clips.iter().all(|c| !c.note.is_empty()) && s.video[0].clips[1].note.contains("put in place of"));
    assert!(s.audio[1].clips.len() == 1 && validate::validate(&r.app.project()).is_empty());
    // the beats that were written, not the ones that were heard
    let info = &r.manifest["audio"].as_array().unwrap().iter().find(|a| a["id"] == "music-travel").unwrap()["info"];
    let beat = info["beat_seconds"].as_f64().unwrap();
    let bed = &s.audio[1].clips[0];
    let on = s.video[0].clips.iter().skip(1).filter(|c| {
        let t = c.start.secs() - bed.start.secs() + bed.src_in.secs();
        (t / beat - (t / beat).round()).abs() * beat <= 1.0 / s.rate.fps() + 1e-6
    });
    let (n, all) = (on.count(), s.video[0].clips.len() - 1);
    println!("{n} of {all} cuts within a frame of a written beat");
    assert!(n as f64 >= 0.98 * all as f64);
    let j = r.call("assemble", json!({"op": "judge"}));
    println!("{}", j["criteria"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect::<Vec<_>>().join("\n"));
    assert!(j["score"].as_f64().unwrap() >= 85.0 && j["results"]["cuts_on_beat"]["pass"] == true && j["results"]["no_repeats"]["pass"] == true && j["results"]["look_alike"]["pass"] == true, "{j}");
    // the kit's charts are no place to go to
    assert!(s.video[0].clips.iter().all(|c| r.scene(&format!("media:{}", c.media)) != "chart"));
    // one step
    assert!(r.app.engine.doc.undo());
    assert!(r.app.project().sequences.is_empty());
    // the same question, the same answer; another seed, another film. (The numbers of the clips are not the same: after an undo they go on behind those that
    // were given, 1a1cbfe09)
    let again = r.call("assemble", json!({"op": "montage", "music": music, "secs": 30, "seed": 4, "dry_run": true, "images": false}));
    let unnumbered = |v: &Value| -> Vec<String> {
        v.as_array().unwrap().iter().map(|l| l.as_str().unwrap().split(' ').filter(|w| !w.starts_with("clip:")).collect::<Vec<_>>().join(" ")).collect()
    };
    assert_eq!(unnumbered(&again["cuts"]), unnumbered(&o.json["cuts"]));
    let else_ = (5..9).any(|k| r.call("assemble", json!({"op": "montage", "music": music, "secs": 30, "seed": k, "dry_run": true, "images": false}))["cuts"] != o.json["cuts"]);
    assert!(else_);
    assert!(r.no("assemble", json!({"op": "montage", "music": "media:9999"})).contains("media_get"));
    assert!(r.no("assemble", json!({"op": "apply", "plan": "plan:9999"})).contains("There are plan:"));
    assert!(r.no("assemble", json!({"op": "montage", "music": music, "secs": 0.2})).contains("1 to 36000"));
}
#[test]
fn a_narration_is_covered_with_what_it_says() {
    let Some(r) = rig() else { return };
    let voice = r.id("narration-en.wav");
    let told = r.manifest["audio"].as_array().unwrap().iter().find(|a| a["id"] == "narration-en").unwrap()["lines"].as_array().unwrap().clone();
    let lines: Vec<Value> = told.iter().map(|l| json!({"media": voice, "start": l["start"], "end": l["end"], "text": l["text"]})).collect();
    let ids: Vec<String> = r.by.iter().filter(|x| !x.0.starts_with("music")).map(|x| format!("media:{}", x.1)).collect();
    let o = r.call("assemble", json!({"op": "rough_cut", "ids": ids, "lines": lines, "music": r.id("music-calm-72bpm.wav"), "name": "Narrated"}));
    let s = r.seq();
    // every line is heard whole, in order
    assert_eq!(s.audio[0].clips.len(), told.len(), "{o}");
    for (c, l) in s.audio[0].clips.iter().zip(&told) {
        assert!(c.src_in.secs() <= l["start"].as_f64().unwrap() && (c.src_in + c.dur).secs() >= l["end"].as_f64().unwrap() - 0.02, "{}", c.name);
    }
    assert!(s.audio[1].clips.len() == 1 && s.markers.len() == told.len());
    // what is seen while a line is spoken
    let seen = |i: usize| -> Vec<String> {
        let a = &s.audio[0].clips[i];
        s.video[0].clips.iter().filter(|c| c.start < a.end() && c.end() > a.start).map(|c| r.scene(&format!("media:{}", c.media))).collect()
    };
    let wanted: [(usize, &[&str]); 4] = [(1, &["cloud_ridge", "alpine_lake"]), (2, &["desert_road", "highway_dusk", "milky_way", "city_neon"]), (3, &["ocean_golden"]), (4, &["dunes", "desert_road", "city_neon"])];
    let hits = wanted.iter().filter(|(i, w)| seen(*i).iter().any(|s| w.contains(&s.as_str()))).count();
    println!("{:?}", (0..told.len()).map(|i| (told[i]["text"].as_str().unwrap(), seen(i))).collect::<Vec<_>>());
    assert!(hits >= 3, "{hits} of 4 lines show what they say");
    // a length within three per cent, and the line that has to be in it
    let wish = "\"We had driven all night\"";
    let o = r.call("assemble", json!({"op": "rough_cut", "ids": ids, "lines": lines, "secs": 13, "brief": wish, "dry_run": true, "images": false}));
    let secs = o["secs"].as_f64().unwrap();
    assert!((secs - 13.0).abs() <= 0.03 * 13.0 || o["notes"].to_string().contains("asked for"), "{o}");
    assert!(o["sound"].to_string().matches("voice").count() >= 2, "{o}");
    let full = r.call("assemble", json!({"op": "plan", "plan": o["plan"]}));
    assert!(full["full"]["markers"].to_string().contains("driven all night"), "{full}");
    // the voice alone is named, at a rate at which one of its lines begins at half a frame: what there is of footage lies over it, from end to end
    let voice = r.id("narration-en.wav");
    let said = [(0.5, 3.46, "日出之前，山谷里一片寂静。"), (4.86, 10.21, "第一缕光落在山顶，短短几分钟，一切都变成了金色。"), (11.61, 14.62, "为了这一刻，我们开了一整夜的车。"), (16.02, 20.36, "在开阔的海面上，风从来不会真正停下来。"), (21.76, 23.0, "在沙漠与城市之间，我们渐渐忘记了日期。")];
    let lines: Vec<Value> = said.iter().map(|l| json!({"media": voice, "start": l.0, "end": l.1, "text": l.2})).collect();
    let o = r.call("recipe", json!({"op": "run", "id": "narrated_film", "params": {"voice": voice, "lines": lines, "size": [1280, 720]}}));
    let s = r.seq();
    assert!((s.width, s.audio[0].clips.len()) == (1280, 5) && s.video[0].clips.len() >= 5 && s.video[0].clips.windows(2).all(|w| w[0].end() == w[1].start), "{o}");
    let o = r.call("assemble", json!({"op": "rough_cut", "ids": [voice], "lines": lines, "rate": "25"}));
    let s = r.seq();
    assert!(s.rate.fps() == 25.0 && s.video[0].clips.len() >= 5 && s.video[0].clips.windows(2).all(|w| w[0].end() == w[1].start), "{o}");
}
#[test]
fn footage_is_found_by_words_and_by_example() {
    let Some(r) = rig() else { return };
    r.call("assemble", json!({"op": "shots"}));
    let truth = |scenes: &[&str]| -> usize { r.manifest["clips"].as_array().unwrap().iter().filter(|c| scenes.contains(&c["scene"].as_str().unwrap())).count() };
    let queries: [(&str, &[&str]); 12] = [
        ("mountain lake", &["alpine_lake"]),
        ("desert dunes", &["dunes"]),
        ("沙漠 沙丘", &["dunes"]),
        ("ocean sunset", &["ocean_golden"]),
        ("海面", &["ocean_golden"]),
        ("snow mountain", &["cloud_ridge", "alpine_lake"]),
        ("night sky", &["milky_way", "aurora"]),
        ("星空", &["milky_way", "aurora"]),
        ("aurora", &["aurora"]),
        ("极光", &["aurora"]),
        ("road", &["desert_road", "highway_dusk"]),
        ("mountain", &["alpine_lake", "cloud_ridge", "milky_way", "aurora"]),
    ];
    let (mut sum, mut first) = (0.0, 0);
    for (q, scenes) in queries {
        let o = r.call("media_search", json!({"query": q, "count": 10, "least": 0.05, "images": false}));
        let got: Vec<String> = o["hits"].as_array().unwrap().iter().map(|h| r.scene(h["media"].as_str().unwrap())).collect();
        // media items, each once
        let mut seen: Vec<&str> = o["hits"].as_array().unwrap().iter().map(|h| h["media"].as_str().unwrap()).collect();
        seen.dedup();
        let hit = o["hits"].as_array().unwrap().iter().filter(|h| scenes.contains(&r.scene(h["media"].as_str().unwrap()).as_str())).map(|h| h["media"].as_str().unwrap()).collect::<std::collections::BTreeSet<_>>().len();
        let recall = hit as f64 / truth(scenes) as f64;
        println!("{q}: recall@10 {recall:.2} {got:?}");
        sum += recall;
        first += got.first().is_some_and(|g| scenes.contains(&g.as_str())) as usize;
    }
    let mean = sum / queries.len() as f64;
    println!("mean recall@10 {mean:.3}, first hit right {first} of {}", queries.len());
    assert!(mean >= 0.8 && first >= 9, "{mean} {first}");
    // by example: other cameras at the same place
    for (file, scene) in [("DSC_2101.MOV", "dunes"), ("C0011.MP4", "alpine_lake"), ("DSC_2102.MOV", "ocean_golden"), ("IMG_4102.MOV", "desert_road")] {
        let o = r.call("media_search", json!({"like": format!("{}@2", r.id(file)), "count": truth(&[scene]), "images": false}));
        let right = o["hits"].as_array().unwrap().iter().filter(|h| r.scene(h["media"].as_str().unwrap()) == scene).count();
        assert_eq!(right, truth(&[scene]), "{file}: {o}");
    }
    let o = r.call("media_search", json!({"query": "zebra crossing", "images": false}));
    assert!(o["hits"].as_array().unwrap().is_empty() && o["unknown_words"][0] == "zebra", "{o}");
    assert!(r.no("media_search", json!({})).contains("query"));
    // and the bins that follow from it
    let b = r.call("media_set", json!({"op": "bin_auto"}));
    let bins = |k: &str| b["bins"].as_array().unwrap().iter().filter(|x| x["kind"] == k).map(|x| x["query"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let count = |q: &str| r.call("media_get", json!({"text": q, "limit": 1}))["total"].as_u64().unwrap();
    assert!(bins("camera").len() >= 5 && bins("rate").len() >= 4 && bins("space").len() >= 5 && bins("unused").len() == 1, "{b}");
    assert_eq!(bins("camera").iter().map(|q| count(q)).sum::<u64>(), r.app.project().media.values().filter(|m| m.info.has_video() && !m.info.camera().is_empty()).count() as u64);
    assert!(bins("content").iter().any(|q| q.contains("mountain")) && bins("content").iter().all(|q| count(q) >= 2), "{:?}", bins("content"));
    assert_eq!(count("\"utility footage\""), 4, "the charts");
    let again = r.call("media_set", json!({"op": "bin_auto"}));
    assert!(again["made"].as_array().unwrap().is_empty(), "only what is new: {again}");
}
#[test]
fn seeded_faults_are_flagged_and_a_clean_cut_passes() {
    let Some(r) = rig() else { return };
    let names = ["C0011.MP4", "DSC_2101.MOV", "IMG_4102.MOV", "DSC_2102.MOV", "DJI_20260903070301_0004_D.MP4"];
    let sources: Vec<Value> = names.iter().map(|n| json!({"media": r.id(n), "in": 0.5, "duration": "40f", "audio": false})).collect();
    r.call("timeline", json!({"op": "create", "name": "T"}));
    let placed = r.call("place", json!({"sources": sources, "mode": "append", "track": "V1"}));
    let clip = |i: usize| placed["placed"][i]["video"][0].as_str().unwrap().to_string();
    let kinds = |v: &Value| v["findings"].as_array().unwrap().iter().map(|f| (f["what"].as_str().unwrap().to_string(), f["clips"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect::<Vec<_>>())).collect::<Vec<_>>();
    let clean = r.call("qc", json!({"op": "visual", "images": false}));
    assert!(clean["pass"] == true, "{clean}");
    let faults: Vec<(&str, usize, Value)> = vec![
        ("clipped", 0, json!({"target": "node", "values": {"exposure": 4}})),
        ("crushed", 1, json!({"target": "node", "values": {"exposure": -6}})),
        ("cast", 2, json!({"target": "node", "values": {"tint": 90}})),
        ("black", 3, json!({"target": "clip", "values": {"opacity": 0}})),
        ("cast", 4, json!({"target": "node", "values": {"temp": -90}})),
    ];
    let (mut found, n) = (0, faults.len() + 1);
    for (what, i, f) in &faults {
        let target = if f["target"] == "node" { format!("node:{}/1", clip(*i).trim_start_matches("clip:")) } else { clip(*i) };
        let rev = r.app.engine.doc.revision();
        r.call("param_set", json!({"target": target, "values": f["values"]}));
        let o = r.call("qc", json!({"op": "visual", "images": false, "since_rev": rev}));
        let k = kinds(&o);
        assert!(o["shots"].as_u64().unwrap() <= 1, "only what was changed is looked at: {o}");
        let hit = k.iter().any(|x| x.0 == *what && x.1.contains(&clip(*i)));
        println!("{what} on clip {i}: {k:?}");
        found += hit as usize;
        r.call("history", json!({"op": "undo"}));
    }
    // a hole
    r.call("edit", json!({"op": "delete", "clips": [clip(2)]}));
    let o = r.out("qc", json!({"op": "visual"}));
    found += kinds(&o.json).iter().any(|x| x.0 == "black" && x.1.is_empty()) as usize;
    assert!(o.images.len() == 1 && o.json["pass"] == false);
    r.call("history", json!({"op": "undo"}));
    println!("{found} of {n} seeded faults found");
    assert_eq!(found, n);
    assert!(r.no("qc", json!({"op": "visual", "limits": {"nonsense": 1}})).contains("limits: unknown argument 'nonsense'"));
}
#[test]
fn every_bundled_recipe_passes_on_the_kit() {
    let Some(r) = rig() else { return };
    let run = |id: &str, params: Value| -> Value {
        let o = r.call("recipe", json!({"op": "run", "id": id, "params": params}));
        println!("{id}: {:?}", o["checks"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>());
        assert!(o["checks"].as_array().unwrap().iter().all(|c| !c.as_str().unwrap().starts_with("FAIL")), "{o}");
        o
    };
    let list = r.call("recipe", json!({"op": "list"}));
    // (those that come with Pounce: the library here may hold what another test has not cleared away)
    let ids: Vec<String> = list["recipes"].as_array().unwrap().iter().filter(|x| x["in"] == "pounce").map(|x| x["id"].as_str().unwrap().to_string()).collect();
    assert!(list["recipes"].as_array().unwrap().iter().all(|x| x["damaged"].is_null()), "{list}");
    let problems: Vec<Value> = ids.iter().map(|i| r.call("recipe", json!({"op": "get", "id": i}))["problems"].clone()).collect();
    assert!(problems.iter().all(|p| p.as_array().unwrap().is_empty()), "{problems:?}");
    let three: Vec<String> = ["C0011.MP4", "DSC_2101.MOV", "IMG_4102.MOV", "DSC_2102.MOV", "C0013.MP4"].iter().map(|n| r.id(n)).collect();
    let before = r.app.engine.doc.history().len();
    run("beat_montage", json!({"music": r.id("music-travel-104bpm.wav"), "secs": 14, "footage": three}));
    assert_eq!(r.app.engine.doc.history().len(), before + 1, "one step");
    let v = run("social_versions", json!({"shapes": ["9:16"], "reframe": false}));
    assert!(v["steps"][0]["result"][0]["timeline"].is_string(), "{v}");
    run("balance_and_match", json!({"strength": 0.5}));
    run("check_before_delivery", json!({}));
    run("organise_footage", json!({"footage": three}));
    run("highlight_reel", json!({"footage": [r.id("DSC_2102.MOV"), r.id("C0011.MP4")], "secs": 5}));
    let voice = r.id("narration-en.wav");
    let lines = json!([{"media": voice, "start": 0.5, "end": 3.5, "text": "Before sunrise, the valley is completely silent."}, {"media": voice, "start": 13.68, "end": 16.6, "text": "Out on the open sea, the wind never really stops."}]);
    let mut all = three.clone();
    all.push(voice.clone());
    run("narrated_film", json!({"voice": all, "lines": lines}));
    let v = run("rough_cut", json!({"media": all, "lines": lines, "brief": "the valley and the open sea", "target_dur": 6.6}));
    assert!(v["steps"][0]["result"]["timeline"].is_string() || v["steps"][0]["result"][0]["timeline"].is_string(), "{v}");
    run("privacy", json!({"clips": ["track:V1 and first"]}));
    let v = run("short_video", json!({"music": r.id("music-travel-104bpm.wav"), "secs": 12, "footage": three, "title": "Morning light"}));
    // (the track of sound effects has holes, and may)
    let held = |v: &Value| v["checks"].as_array().unwrap().iter().all(|c| !c.as_str().unwrap().starts_with("note"));
    assert!(held(&v), "{v}");
    let q = r.seq();
    assert_eq!((q.width, q.height), (1080, 1920));
    // without music: it is made
    let v = run("short_video", json!({"secs": 10, "footage": three, "style": "travel"}));
    assert!(held(&v), "{v}");
    let q = r.seq();
    assert!(q.audio.iter().flat_map(|t| &t.clips).any(|c| r.app.project().media[&c.media].name.starts_with("Travel")), "{v}");
    // somebody who speaks, with a picture of it
    r.call("timeline", json!({"op": "create", "name": "Talk", "rate": "29.97", "size": [1920, 1080]}));
    r.call("place", json!({"source": {"media": r.id("C0011.MP4"), "in": "0s", "out": "4s"}, "mode": "append"}));
    r.call("place", json!({"source": {"media": voice, "in": "0s", "out": "4s"}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    r.call("transcript", json!({"op": "import", "id": voice, "language": "en", "items": [{"text": "Before sunrise, the valley", "start": 0.5, "end": 1.9}, {"text": "is completely silent.", "start": 2.0, "end": 3.5}]}));
    let v = run("talking_head", json!({"listen": false}));
    assert!(held(&v), "{v}");
    assert_eq!(ids.len(), 11, "a new recipe is tested here: {ids:?}");
    // a check that does not hold leaves nothing behind
    let n = r.app.engine.doc.history().len();
    let e = r.no("recipe", json!({"op": "run", "id": "beat_montage", "params": {"music": r.id("music-travel-104bpm.wav"), "secs": 14, "pace": 99}}));
    assert!(e.contains("outside 0.25 to 4"), "{e}");
    assert_eq!(r.app.engine.doc.history().len(), n);
}
struct Casts {
    seen: usize,
    all: usize,
    wrong: usize,
    fine: usize,
    balanced: usize,
    clips: usize,
}
/// Casts of several strengths on every clip. A fault is what the scopes say is one: the mean of Cb and Cr goes clearly further from neutral
/// (by more than 0.015). Corrections of at most 12 are none. The rest counts for neither side: on night scenes that mean hardly moves.
fn casts(names: &[&str]) -> Option<Casts> {
    let r = rig()?;
    let sources: Vec<Value> = names.iter().map(|n| json!({"media": r.id(n), "in": 0.5, "duration": "40f", "audio": false})).collect();
    r.call("timeline", json!({"op": "create", "name": "T"}));
    let placed = r.call("place", json!({"sources": sources, "mode": "append", "track": "V1"}));
    let clip = |i: usize| placed["placed"][i]["video"][0].as_str().unwrap().to_string();
    let blamed = |v: &Value| v["findings"].as_array().unwrap().iter().filter(|f| f["what"] == "cast").count();
    let scope = |i: usize| -> (f64, f64) {
        let o = r.call("scope_read", json!({"clips": [clip(i)]}));
        let s = &o["frames"][0]["stats"];
        (s["cast_cb"].as_f64().unwrap(), s["cast_cr"].as_f64().unwrap())
    };
    let mut c = Casts { seen: 0, all: 0, wrong: 0, fine: 0, balanced: 0, clips: names.len() };
    for i in 0..names.len() {
        let b = scope(i);
        for v in [json!({"temp": -90}), json!({"temp": 90}), json!({"tint": 90}), json!({"tint": -90}), json!({"temp": 70, "tint": 50}), json!({"temp": 12}), json!({"tint": -10})] {
            let small = v.as_object().unwrap().values().all(|x| x.as_f64().unwrap().abs() <= 12.0);
            let rev = r.app.engine.doc.revision();
            r.call("param_set", json!({"target": format!("node:{}/1", clip(i).trim_start_matches("clip:")), "values": v}));
            let a = scope(i);
            let further = a.0.hypot(a.1) - b.0.hypot(b.1);
            let moved = (a.0 - b.0).hypot(a.1 - b.1);
            let hit = blamed(&r.call("qc", json!({"op": "visual", "images": false, "since_rev": rev}))) > 0;
            if further > 0.015 {
                c.all += 1;
                c.seen += hit as usize;
                if !hit {
                    println!("missed {v} on {} ({}): the scopes moved by {moved:.3}", names[i], r.scene(&r.id(names[i])));
                }
            } else if small {
                c.fine += 1;
                c.wrong += hit as usize;
            } else if hit {
                // strong moves on night scenes: the mean over a mostly black picture says nothing either way
                println!("unlabelled, flagged: {v} on {} ({}), the scopes moved by {moved:.4}", names[i], r.scene(&r.id(names[i])));
            }
            r.call("history", json!({"op": "undo"}));
        }
    }
    // a balance is no cast: the same clips, corrected
    let rev = r.app.engine.doc.revision();
    r.call("grade", json!({"op": "auto", "clips": ["track:V1"]}));
    c.balanced = blamed(&r.call("qc", json!({"op": "visual", "images": false, "since_rev": rev})));
    println!("{} of {} casts found; {} of {} small corrections and {} of {} balanced clips blamed", c.seen, c.all, c.wrong, c.fine, c.balanced, c.clips);
    Some(c)
}
/// The clips the limit was chosen on: says little about others.
#[test]
fn casts_are_flagged_on_the_clips_the_limit_was_chosen_on() {
    let Some(c) = casts(&["C0011.MP4", "DSC_2101.MOV", "IMG_4102.MOV", "DSC_2102.MOV", "DJI_20260903070301_0004_D.MP4"]) else { return };
    assert!(c.seen == c.all && c.wrong == 0 && c.balanced == 0);
}
/// Clips that had no part in choosing it: this is the number to quote.
#[test]
fn casts_are_flagged_on_clips_the_limit_never_saw() {
    let Some(c) = casts(&["DSC_2103.MOV", "C0012.MP4", "C0013.MP4", "DJI_20260903064512_0001_D.MP4", "DJI_20260903065230_0002_D.MP4", "DJI_20260903211740_0003_D.MP4", "DJI_20260903071544_0005_D.MP4", "DJI_20260903072010_0006_D.MP4", "IMG_4101.MOV", "IMG_4103.MOV", "CLIP0001.MP4", "CLIP0002.MP4"]) else { return };
    assert!(c.seen as f64 >= 0.75 * c.all as f64 && c.wrong == 0, "{} of {}, {} blamed", c.seen, c.all, c.wrong);
}
