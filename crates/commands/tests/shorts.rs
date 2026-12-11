//! `variant op=shorts`: short films out of a long one.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// (from, to, words)
const SAID: &[(f64, f64, &str)] = &[
    (0.5, 3.0, "Welcome back everybody."),
    (3.2, 6.0, "And today we talk a little."),
    (8.0, 11.0, "Why does bread taste better on the second day?"),
    (11.2, 15.5, "When bread cools, the starch in the bread holds the aroma."),
    (15.7, 20.0, "A baker waits for a night, and the aroma has time to spread."),
    (20.2, 23.0, "So let the bread rest until morning."),
    (26.0, 28.0, "Okay, that was that."),
    (28.2, 31.0, "It was raining on the way."),
    (34.0, 38.0, "The biggest mistake with a camera is to buy three lenses."),
    (38.2, 43.0, "One lens teaches you where to stand, a second lens only to change the lens."),
    (43.2, 48.0, "Take the camera and one lens for a month and look at the pictures."),
    (48.2, 50.0, "You will know which lens the camera needs."),
    (53.0, 55.0, "And then we are done."),
];
fn talk(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [640, 360]}));
    k.ok("timeline", json!({"op": "create", "name": "Talk", "rate": "25", "size": [640, 360]}));
    let (w, h) = (640u32, 360u32);
    let px = (0..w * h).map(|i| [(i % w) as f32 / w as f32, (i / w) as f32 / h as f32, 0.4, 1.0]).collect();
    let pic = k.dir.join("face.png");
    std::fs::write(&pic, pn_media::encode_image(&pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let wav = k.dir.join("voice.wav");
    let x: Vec<f32> = (0..48_000 * 56).map(|i| (0.1 * (i as f64 / 48_000.0 * 190.0 * 6.283).sin()) as f32).collect();
    pn_audio::offline::write_wav(&wav, 48_000, 1, 16, &x).unwrap();
    let o = k.ok("media_import", json!({"paths": [pic, wav]}));
    let id = |n: &str| o["imported"].as_array().unwrap().iter().find(|m| m["name"].as_str().unwrap().starts_with(n)).unwrap()["id"].clone();
    k.ok("place", json!({"source": id("face"), "mode": "overwrite", "at": 0, "duration": "56s"}));
    k.ok("place", json!({"source": id("voice"), "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    let q = k.p().active().unwrap().clone();
    k.ok("edit", json!({"op": "link", "clips": [format!("clip:{}", q.video[0].clips[0].id), format!("clip:{}", q.audio[0].clips[0].id)]}));
    if !name.ends_with("silent") {
        let items: Vec<Value> = SAID.iter().map(|s| json!({"text": s.2, "start": s.0, "end": s.1})).collect();
        k.ok("transcript", json!({"op": "import", "id": id("voice"), "language": "en", "items": items}));
    }
    k
}
fn made(p: &Project, o: &Value) -> SequenceRef {
    p.seq(o["timeline"].as_str().unwrap().trim_start_matches("timeline:").parse().unwrap()).unwrap().clone()
}
#[test]
fn a_long_film_becomes_short_ones() {
    let k = talk("shorts");
    // a title that lies over the second of them, and a locked track
    k.ok("title", json!({"op": "add", "text": "Lenses", "at": "36s", "dur": "4s"}));
    k.ok("track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
    let was = k.p();
    let o = k.ok("variant", json!({"op": "shorts", "count": 2, "shortest": 10, "longest": 30, "dry_run": true}));
    assert!(k.p().sequences.len() == was.sequences.len() && o["shorts"].as_array().unwrap().len() == 2 && o["shorts"][0]["timeline"].is_null(), "{o}");
    let o = k.ok("variant", json!({"op": "shorts", "count": 2, "shortest": 10, "longest": 30}));
    println!("{o}");
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    assert_eq!((p.active_sequence, p.sequences.len()), (was.active_sequence, was.sequences.len() + 2));
    assert_eq!(p.active().unwrap(), was.active().unwrap());
    let list = o["shorts"].as_array().unwrap();
    for x in list {
        let s = made(&p, x);
        let (from, to) = (x["from"]["s"].as_f64().unwrap(), x["to"]["s"].as_f64().unwrap());
        assert_eq!(([s.width, s.height], s.name.as_str()), ([360, 640], x["name"].as_str().unwrap()));
        assert!((s.duration().secs() - (to - from)).abs() < 0.05, "{} of {from} to {to}", s.duration().secs());
        // what lies there is what lay there, from its beginning on
        let (v, a) = (&s.video[0].clips, &s.audio[0].clips);
        assert!(v.len() == 1 && a.len() == 1 && v[0].start == Time::ZERO && a[0].start == Time::ZERO, "{s:?}");
        assert!((a[0].source_time(Time::ZERO).secs() - from).abs() < 0.02);
        assert!(!p.story.variants.contains_key(&s.id));
        // captions of what is said in it, and of nothing else
        let said: String = s.subs.iter().flat_map(|t| &t.clips).map(|c| c.gen_params.text("text").replace('\n', " ") + " ").collect();
        let bread = said.contains("bread");
        assert!((bread || said.contains("camera")) && !said.contains("raining") && !said.contains("Welcome"), "{said}");
        let titles: Vec<&str> = s.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Title).map(|c| c.gen_params.text("text")).collect();
        assert_eq!(titles, if bread { vec![] } else { vec!["Lenses"] });
    }
    assert!(list.iter().any(|x| x["name"].as_str().unwrap().starts_with("Why does bread")) && list.iter().any(|x| x["name"].as_str().unwrap().starts_with("The biggest mistake")), "{o}");
    // one step of undo
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().sequences.len(), was.sequences.len());
}
#[test]
fn who_knows_better_says_which() {
    let k = talk("shorts-silent");
    let e = k.no("variant", json!({"op": "shorts"}));
    assert!(e.contains("transcribe(op=create)"), "{e}");
    let n = k.p().sequences.len();
    let o = k.ok("variant", json!({"op": "shorts", "parts": [{"from": "8s", "to": "20s", "name": "Bread"}, {"from": 34, "to": "00:00:50:00"}], "shape": "1:1", "captions": false}));
    let p = k.p();
    let v: Vec<(String, [u32; 2], f64)> = o["shorts"].as_array().unwrap().iter().map(|x| made(&p, x)).map(|s| (s.name.clone(), [s.width, s.height], s.duration().secs())).collect();
    assert!(v[0] == ("Bread".into(), [360, 360], 12.0) && v[1].0 == "Talk 2" && k.p().sequences.len() == n + 2, "{v:?}");
    // in the shape that it has
    let o = k.ok("variant", json!({"op": "shorts", "parts": [{"from": "8s", "to": "20s"}], "shape": "16:9", "captions": false}));
    let s = made(&k.p(), &o["shorts"][0]);
    assert_eq!(([s.width, s.height], s.duration().secs()), ([640, 360], 12.0));
    for (a, want) in [
        (json!({"parts": [{"from": "8s"}]}), "has no to"),
        (json!({"parts": [{"from": "20s", "to": "8s"}]}), "not in the timeline"),
        (json!({"parts": [{"from": "80s", "to": "90s"}]}), "not in the timeline"),
        (json!({"parts": [{"from": "x", "to": "8s"}]}), "parts[0].from"),
        (json!({"count": 0}), "count"),
        (json!({"shortest": 50, "longest": 20}), "longest"),
        (json!({"shape": "9:16", "size": [1080, 1080]}), "not both"),
    ] {
        let mut x = json!({"op": "shorts"});
        x.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        let e = k.no("variant", x);
        assert!(e.contains(want), "{want}: {e}");
    }
    assert_eq!(k.p().sequences.len(), n + 3);
}
