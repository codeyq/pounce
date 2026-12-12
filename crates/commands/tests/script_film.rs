//! `assemble op=script`: a film out of a text; `generator op=chapters`: a bar with its chapters. (The voices of macOS are stand-ins; pictures of NASA, in the public domain.)
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_speech::apple::voices::{self, Said, Voice};
use serde_json::json;
use std::path::Path;

/// What a voice says is a tone, 60 ms a letter, with silence around it.
fn stand_in() {
    let v = |id: &str, l: &str| Voice { id: id.into(), name: id.into(), language: l.into(), quality: "default".into() };
    voices::pretend(Some(Box::new(move |q| {
        let all = vec![v("com.apple.eloquence.zh-CN.Eddy", "zh-CN"), v("com.apple.voice.compact.zh-CN.Ting", "zh-CN"), v("com.apple.voice.compact.en-US.Sam", "en-US")];
        let said = q.map(|(text, _, way)| {
            let n = (text.chars().count() as f64 * 0.06 / way.speed as f64 * 22050.0) as usize;
            let tone = (0..n).map(|i| 0.3 * (i as f32 * 0.085).sin());
            Said { rate: 22050, samples: vec![0.0; 6000].into_iter().chain(tone).chain(vec![0.0; 6000]).collect() }
        });
        Ok((all, said))
    })))
}
fn kit(name: &str) -> Kit {
    stand_in();
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [640, 360]}));
    k
}
fn photos(k: &Kit, names: &[&str]) {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vision/tests/people");
    k.ok("media_import", json!({"paths": names.iter().map(|n| d.join(n)).collect::<Vec<_>>()}));
}
const TEXT: &str = "空间站里的一天，从看地球开始。宇航员每天能看到十六次日出，也能看到十六次日落。\n\n他们穿上宇航服到舱外工作，这件衣服重达一百多公斤！你想去太空看看吗？";
#[test]
fn a_text_becomes_a_film() {
    let k = kit("script-film");
    let e = k.no("assemble", json!({"op": "script", "text": TEXT}));
    assert!(e.contains("there are no pictures"), "{e}");
    photos(&k, &["cupola_alneyadi.jpg", "suit.jpg", "cupola_two.jpg", "long.jpg"]);
    for (t, want) in [(" \n", "is empty"), (&"长".repeat(20_000), "at most")] {
        let e = k.no("assemble", json!({"op": "script", "text": t}));
        assert!(e.contains(want), "{e}");
    }
    let was = k.p();
    let o = k.ok("assemble", json!({"op": "script", "text": TEXT, "dry_run": true}));
    assert!(o["sentences"] == 4 && o["voice"] == "com.apple.voice.compact.zh-CN.Ting" && k.p().media.len() == was.media.len(), "{o}");
    // (a project without a timeline)
    let o = k.ok("assemble", json!({"op": "script", "text": TEXT, "style": "piano", "size": [360, 640]}));
    println!("{o}");
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    assert!(o["warnings"].is_null() && o["sentences"] == 4, "{o}");
    let s = p.active().unwrap();
    assert_eq!((format!("timeline:{}", s.id), [s.width, s.height], s.markers.len()), (o["timeline"].as_str().unwrap().to_string(), [360, 640], 0));
    // as long as it takes to say it, with pictures from the first frame to the last
    let secs = s.duration().secs();
    let letters = TEXT.chars().filter(|c| *c != '\n').count() as f64;
    assert!(secs > letters * 0.06 && secs < letters * 0.06 + 5.0, "{secs} s for {letters} letters");
    let v = &s.video[0].clips;
    assert!(v.len() >= 3 && v[0].start == Time::ZERO && v.windows(2).all(|w| w[0].end() == w[1].start) && (v[v.len() - 1].end().secs() - secs).abs() < 1.2, "{v:?}");
    // what is said is written where it is said
    let subs: Vec<(f64, String)> = s.subs.iter().flat_map(|t| &t.clips).map(|c| (c.start.secs(), c.gen_params.text("text").replace('\n', ""))).collect();
    let all: String = subs.iter().map(|x| x.1.clone()).collect();
    assert!(all.contains("空间站里的一天") && all.contains("你想去太空看看吗") && subs.windows(2).all(|w| w[0].0 < w[1].0), "{subs:?}");
    // a voice, and music that goes back while it speaks
    let heard: Vec<&Track> = s.audio.iter().filter(|t| !t.clips.is_empty()).map(|t| t.as_ref()).collect();
    assert!(heard.len() == 2 && p.media[&heard[0].clips[0].media].fields["speech_text"] == TEXT, "{heard:?}");
    assert!(heard[1].audio.to_view(schemas::track_audio(), None)["duck_on"] == true, "{:?}", heard[1].audio);
    // one step of undo
    k.ok("history", json!({"op": "undo"}));
    assert_eq!((k.p().sequences.len(), k.p().media.len()), (was.sequences.len(), was.media.len()));
    // in English, without music and captions
    let o = k.ok("assemble", json!({"op": "script", "text": "This is a day in space. They see the sun come up sixteen times!", "music": "none", "captions": false, "speed": 150}));
    let p = k.p();
    let s = p.active().unwrap();
    assert!(o["voice"] == "com.apple.voice.compact.en-US.Sam" && s.subs.iter().all(|t| t.clips.is_empty()) && s.audio.iter().filter(|t| !t.clips.is_empty()).count() == 1, "{o}");
}
#[test]
fn chapters_stand_in_a_bar() {
    let k = kit("chapter-bar");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    assert!(k.no("generator", json!({"op": "chapters"})).contains("nothing to measure"));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "20s", "params": {"color": "#808080"}}, "mode": "append"}));
    let picture = |t: f64| {
        let q = k.app.engine.active().unwrap();
        let o = pn_render::RenderOpts { output: Some("srgb".into()), ..pn_render::RenderOpts::new(640, 360) };
        let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(t), &o).unwrap());
        i.px.iter().map(|p| [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]).collect::<Vec<_>>()
    };
    // yellow as far as the film is, in the last row
    let far = |t: f64, y: usize| (0..640).filter(|x| { let c = picture(t)[y * 640 + x]; c[0] > 0.6 && c[2] < 0.3 }).count() as f64 / 640.0;
    let o = k.ok("generator", json!({"op": "chapters"}));
    assert!(o["chapters"] == 0 && o["note"].is_string(), "{o}");
    for t in [5.0, 10.0, 15.0] {
        assert!((far(t, 358) - t / 20.0).abs() < 0.02, "{t}: {}", far(t, 358));
    }
    for (t, n) in [("2s", "Begin"), ("8s", "The middle of it"), ("19.8s", "End")] {
        k.ok("marker", json!({"op": "add", "at": t, "name": n, "role": "chapter"}));
    }
    let was = k.p().active().unwrap().video.iter().map(|t| t.clips.len()).sum::<usize>();
    let o = k.ok("generator", json!({"op": "chapters"}));
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    // it took the place of the first
    assert_eq!((&o["chapters"], p.active().unwrap().video.iter().map(|t| t.clips.len()).sum::<usize>()), (&json!(3), was));
    let x = p.active().unwrap().clip(o["clip"].as_str().unwrap().trim_start_matches("clip:").parse().unwrap()).unwrap().clone();
    let names: Vec<String> = p.comp(x.comp).unwrap().nodes.iter().filter(|n| n.kind == "text").map(|n| n.params.text("text").to_string()).collect();
    // (what has no room has no name)
    assert_eq!(names, ["Begin", "The middle of it"]);
    // (beside the letters; a line where a chapter begins)
    assert!((far(10.0, 346) - 0.5).abs() < 0.03, "{}", far(10.0, 346));
    let white = (0..640).filter(|x| picture(19.0)[346 * 640 + x][2] > 0.45).collect::<Vec<_>>();
    assert!([64, 256].iter().all(|x| white.iter().any(|w| w.abs_diff(*x) <= 2)), "{white:?}");
    let o = k.ok("generator", json!({"op": "chapters", "edge": "top", "names": false}));
    assert!(o["chapters"] == 3 && (far(10.0, 1) - 0.5).abs() < 0.03 && far(10.0, 358) < 0.01);
}
