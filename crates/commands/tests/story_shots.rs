//! What is measured about shots, on footage with planted defects; and the highlights of a long recording with planted moments.
#[path = "../../vision/tests/common/displays.rs"]
mod displays;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_vision::geom::*;
use pn_vision::synth::{Layer, Scene, Texture, shake};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

fn dir() -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap().join("target/scratch/story-tests");
    std::fs::create_dir_all(&d).unwrap();
    d
}
const W: usize = 640;
const H: usize = 360;
const N: usize = 50;
/// A textured scene with a slow pan and one defect, as a small movie. None without ffmpeg.
fn movie(seed: u64, defect: &str) -> Option<PathBuf> {
    movie_of(seed, defect, N)
}
fn movie_of(seed: u64, defect: &str, frames: usize) -> Option<PathBuf> {
    // (tests that want the same film make it one after the other: at once they spoiled each other's, and three were skipped in a tree without films)
    static MADE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let out = dir().join(if frames == N { format!("shot-{seed}-{defect}-3.mp4") } else { format!("shot-{seed}-{defect}-{frames}.mp4") });
    if out.is_file() {
        return Some(out);
    }
    let tmp = dir().join(format!("tmp-{seed}-{defect}-{}.mp4", std::process::id()));
    let mut c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "12", "-pix_fmt", "yuv420p"])
        .arg(&tmp)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = c.stdin.take()?;
    let tex = Texture::new(40 + seed);
    let (sx, sy) = (shake(3 + seed, 0.06, 0.25), shake(9 + seed, 0.06, 0.25));
    let k = if defect == "shaky" { 9.0 } else { 0.0 };
    let scene = Scene::new(W, H, vec![Layer::new(&tex, move |t| translation([-0.5 * t + k * sx(t), k * sy(t)]))]).noise(0.003);
    for i in 0..frames {
        let mut g = scene.frame(i as f64);
        if defect == "blurred" {
            // far out of focus
            let mut s = g.clone();
            for _ in 0..4 {
                s = s.half();
            }
            g = pn_vision::image::Gray::from_fn(W, H, |x, y| {
                let (u, v) = (x / 16.0 - 0.5, y / 16.0 - 0.5);
                let (x0, y0) = (u.floor() as i64, v.floor() as i64);
                let (fx, fy) = (u - u.floor(), v - v.floor());
                let p = |a: i64, b: i64| s.at(x0 + a, y0 + b) as f64;
                (p(0, 0) * (1.0 - fx) + p(1, 0) * fx) * (1.0 - fy) + (p(0, 1) * (1.0 - fx) + p(1, 1) * fx) * fy
            });
        }
        let px: Vec<u8> = g
            .px
            .iter()
            .map(|v| {
                let x = *v as f32 / 65535.0;
                let y = match defect {
                    "underexposed" => x * 0.06,
                    "overexposed" => (x * 2.6 + 0.35).min(1.0),
                    _ => 0.15 + 0.6 * x,
                };
                (y * 255.0).round() as u8
            })
            .collect();
        pipe.write_all(&px).ok()?;
    }
    drop(pipe);
    c.wait().ok()?.success().then_some(())?;
    std::fs::rename(&tmp, &out).ok()?;
    Some(out)
}
fn call(app: &Arc<App>, tool: &str, a: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
#[test]
fn planted_defects_are_found_and_clean_shots_are_not_blamed() {
    set_cache_dir(Some(dir().join("cache")));
    let defects = ["blurred", "underexposed", "overexposed", "shaky"];
    let mut files = vec![];
    for seed in 0..5 {
        for d in defects.iter().chain(&["clean"]) {
            let Some(f) = movie(seed, d) else {
                skips::missing("ffmpeg");
                return;
            };
            files.push((f, *d));
        }
    }
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": files.iter().map(|f| &f.0).collect::<Vec<_>>()}));
    let o = call(&app, "assemble", json!({"op": "shots"}));
    let line = |f: &PathBuf| {
        let n = f.file_name().unwrap().to_string_lossy().into_owned();
        o["media"].as_array().unwrap().iter().find(|m| m["name"] == n.as_str()).unwrap_or_else(|| panic!("{n}: {}", o["skipped"]))["shots"][0].as_str().unwrap().to_string()
    };
    let (mut hit, mut all, mut blamed) = (0, 0, 0);
    for (f, d) in &files {
        let l = line(f);
        let flaws = l.split("flaws: ").nth(1).unwrap_or("").split(" |").next().unwrap_or("").to_string();
        if *d == "clean" {
            blamed += !flaws.is_empty() as usize;
            continue;
        }
        all += 1;
        let ok = flaws.contains(d) || *d == "blurred" && flaws.contains("empty");
        if !ok {
            println!("missed {d}: {l}");
        }
        hit += ok as usize;
    }
    println!("{hit} of {all} defects found, {blamed} of 5 clean shots blamed");
    assert!(hit as f64 >= 0.95 * all as f64 && blamed == 0);
    // and they are left out of a cut, with the reason
    let p = call(&app, "assemble", json!({"op": "montage", "secs": 4, "shortest": 0.5, "dry_run": true, "images": false, "flawed": false, "repeat": true}));
    assert!(p["left_out"].to_string().contains("blurred") || p["left_out"].to_string().contains("useful"), "{p}");
}
#[test]
fn planted_moments_of_a_long_recording_are_found() {
    let planted = [14.0, 37.0, 61.0, 88.0, 107.0, 131.0];
    let f = dir().join("long-2.mp4");
    if !f.is_file() {
        let on = planted.iter().map(|t| format!("between(t,{t},{})", t + 2.5)).collect::<Vec<_>>().join("+");
        let tmp = dir().join(format!("long-{}.mp4", std::process::id()));
        let s = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", "gradients=s=320x180:r=12:d=150:c0=0x305040:c1=0x608060:x0=0:y0=0:x1=320:y1=180:speed=0.00001", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=12:d=150"])
            .args(["-f", "lavfi", "-i", &format!("aevalsrc='(0.012+0.35*({on}))*(2*random(0)-1)':s=48000:d=150")])
            .args(["-filter_complex", &format!("[0][1]overlay=enable='{on}',format=yuv420p[v]"), "-map", "[v]", "-map", "2:a", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "20", "-c:a", "aac", "-b:a", "128k"])
            .arg(&tmp)
            .status();
        if !s.is_ok_and(|s| s.success()) {
            skips::missing("ffmpeg");
            return;
        }
        std::fs::rename(&tmp, &f).unwrap();
    }
    set_cache_dir(Some(dir().join("cache")));
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [f]}));
    let o = call(&app, "assemble", json!({"op": "highlights", "secs": 30, "longest": 6, "name": "Best of"}));
    let s = app.project().active().unwrap().clone();
    let secs = s.duration().secs();
    let hit = planted.iter().filter(|t| s.video[0].clips.iter().any(|c| c.src_in.secs() <= **t + 1.0 && (c.src_in + c.dur).secs() >= **t + 1.0)).count();
    println!("{hit} of {} planted moments in {secs:.2} s (30 asked for): {}", planted.len(), o["cuts"]);
    assert!(hit as f64 >= 0.9 * planted.len() as f64 && (secs - 30.0).abs() <= 0.02 * 30.0, "{o}");
    assert!(s.markers.len() == s.video[0].clips.len() && s.markers.iter().all(|m| m.note.contains("louder") || m.note.contains("movement") || m.note.contains("peaks")));
    assert!(s.video[0].clips.windows(2).all(|w| w[0].src_in < w[1].src_in), "in the order they happened");
    // what is said counts as well: sentences of the transcript in which a wanted word stands, where nothing else happens
    let id = *app.project().media.keys().next().unwrap();
    let said = [(20.0, "Nothing much is going on here."), (72.0, "And that is the goal of the season!"), (119.0, "What a goal, unbelievable."), (140.0, "See you next week.")];
    app.engine
        .doc
        .edit("heard", "", |p| {
            let mut t = Transcript { language: "en".into(), source: "script".into(), speakers: vec![Speaker { id: 1, name: "Ada".into(), ..Default::default() }], ..Default::default() };
            for (at, text) in said {
                for (i, w) in text.split(' ').enumerate() {
                    t.words.push(Word { speaker: 1, confidence: 0.9, ..Word::new(Time::from_secs(at + i as f64 * 0.4), Time::from_secs(at + i as f64 * 0.4 + 0.35), w) });
                }
            }
            p.media_mut(id)?.transcripts = vec![Arc::new(t)];
            Ok(())
        })
        .unwrap();
    let o = call(&app, "assemble", json!({"op": "highlights", "secs": 40, "longest": 6, "name": "Goals", "words": ["goal"]}));
    let s = app.project().active().unwrap().clone();
    let covers = |t: f64| {
        let end = t + said.iter().find(|x| x.0 == t).unwrap().1.split(' ').count() as f64 * 0.4 - 0.05;
        s.video[0].clips.iter().position(|c| c.src_in.secs() <= t && (c.src_in + c.dur).secs() >= end)
    };
    for at in [72.0, 119.0] {
        let i = covers(at).unwrap_or_else(|| panic!("the sentence at {at} s is not in it: {o}"));
        let why = s.markers[i].note.clone() + &s.video[0].clips[i].note;
        assert!(why.contains("goal"), "{why}");
    }
    assert!(covers(20.0).is_none() && covers(140.0).is_none(), "other sentences are no highlights: {o}");
    let secs = s.duration().secs();
    assert!((secs - 40.0).abs() <= 0.02 * 40.0, "{secs}");
    // and the search finds them
    let h = call(&app, "media_search", json!({"mode": "transcript", "query": "goal"}));
    let hits = h["hits"].as_array().unwrap();
    assert!(hits.len() == 2 && hits.iter().all(|x| x["speaker"] == "Ada" && x["text"].as_str().unwrap().contains("goal")) && h["without_transcript"] == 0, "{h}");
}
/// Sentences of somebody who has a name, as `transcribe` leaves them: words with their times.
fn transcript(said: &[(f64, &str)]) -> Transcript {
    let mut t = Transcript { language: "en".into(), source: "script".into(), speakers: vec![Speaker { id: 1, name: "Ada".into(), ..Default::default() }], ..Default::default() };
    for (at, text) in said {
        for (i, w) in text.split(' ').enumerate() {
            let s = at + i as f64 * 0.35;
            t.words.push(Word { speaker: 1, confidence: 0.9, ..Word::new(Time::from_secs(s), Time::from_secs(s + 0.3), w) });
        }
    }
    t
}
/// (ai-rough-cut) An interview with its transcript, and footage beside it: one call makes a timeline that is whole. The sentences that were asked for are in
/// it, of two takes the better one with the other as its alternative, nothing that says nothing; as long as was asked for; footage lies over the joints of one
/// shot, the name is shown once, and a marker says of every sentence why it is there. All of it is one step.
#[test]
fn an_interview_is_cut_by_what_is_said() {
    let f = dir().join("interview-1.mp4");
    if !f.is_file() {
        let tmp = dir().join(format!("interview-{}.mp4", std::process::id()));
        let s = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", "gradients=s=320x180:r=25:d=60:c0=0x604030:c1=0x8090a0:x0=0:y0=0:x1=320:y1=180:speed=0.002", "-f", "lavfi", "-i", "aevalsrc='0.2*(2*random(0)-1)*(0.5+0.5*sin(2*PI*3*t))':s=48000:d=60"])
            .args(["-map", "0:v", "-map", "1:a", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-g", "25", "-c:a", "aac"])
            .arg(&tmp)
            .status();
        if !s.is_ok_and(|s| s.success()) {
            return skips::missing("ffmpeg");
        }
        std::fs::rename(&tmp, &f).unwrap();
    }
    let rolls: Vec<PathBuf> = (0..6).filter_map(|i| movie_of(i, "clean", 150)).collect();
    if rolls.len() < 6 {
        return skips::missing("ffmpeg");
    }
    set_cache_dir(Some(dir().join("cache")));
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [f]}));
    let id = *app.project().media.keys().next().unwrap();
    call(&app, "media_import", json!({"paths": rolls}));
    let said: [(f64, &str); 9] = [
        (1.0, "We left before the sun came up that day."),
        (6.0, "Um, so"),
        (8.0, "The mountain was covered with sno"),
        (14.0, "The mountain was covered with snow and ice."),
        (20.0, "I had not eaten anything, which was a mistake."),
        (26.0, "Then the ocean opened in front of us, and nobody spoke."),
        (34.0, "My bag is blue, by the way."),
        (42.0, "That is why I go back every single year."),
        (50.0, "And the weather was fine."),
    ];
    app.engine.doc.edit("heard", "", |p| Ok(p.media_mut(id)?.transcripts = vec![Arc::new(transcript(&said))])).unwrap();
    let rev = app.engine.doc.revision();
    let a = json!({"op": "rough_cut", "secs": 14, "brief": "the mountain and the ocean; \"why I go back\" \"nobody spoke\"", "name": "Interview"});
    let mut dry = a.clone();
    dry["dry_run"] = json!(true);
    let o = call(&app, "assemble", dry);
    assert_eq!(app.engine.doc.revision(), rev, "a rehearsal changes nothing");
    let full = call(&app, "assemble", json!({"op": "plan", "plan": o["plan"]}))["full"].clone();
    let o = call(&app, "assemble", a);
    let p = app.project();
    let s = p.active().unwrap().clone();
    assert!(s.name == "Interview" && validate::validate(&p).is_empty());
    let secs = s.duration().secs();
    assert!((secs - 14.0).abs() <= 0.03 * 14.0, "{secs}: {o}");
    // what is heard of the interview, by the sentences that lie in it
    let bites: Vec<&ClipRef> = s.video[0].clips.iter().filter(|c| c.media == id).collect();
    let covers = |c: &ClipRef, i: usize| {
        let (from, to) = (said[i].0, said[i].0 + said[i].1.split(' ').count() as f64 * 0.35 - 0.05);
        c.src_in.secs() <= from + 0.05 && (c.src_in + c.dur).secs() >= to - 0.05
    };
    let kept: Vec<usize> = (0..said.len()).filter(|i| bites.iter().any(|c| covers(c, *i))).collect();
    for i in [3, 5, 7] {
        assert!(kept.contains(&i), "'{}' is not in it: {kept:?} {o}", said[i].1);
    }
    for i in [1, 2] {
        assert!(!kept.contains(&i), "'{}' is in it: {kept:?}", said[i].1);
    }
    assert!(kept.windows(2).all(|w| w[0] < w[1]) && bites.windows(2).all(|w| w[0].src_in < w[1].src_in), "in the order in which it was said");
    // the take that was not used is the alternative of the one that was
    let cut = full["cuts"].as_array().unwrap().iter().find(|c| c["text"].as_str().is_some_and(|t| t.contains("snow and"))).unwrap_or_else(|| panic!("{full}"));
    assert!(cut["others"].as_array().is_some_and(|l| l.len() == 1 && l[0]["text"].as_str().is_some_and(|t| t.contains("another take"))), "{cut}");
    // and it stands in the timeline as another take of the same place, with its sound: shown, the place keeps its length, and back
    let of = bites.iter().find(|c| covers(c, 3)).copied().unwrap().clone();
    let sound = s.audio.iter().flat_map(|t| &t.clips).find(|c| c.media == id && c.start == of.start).unwrap().clone();
    assert!(of.takes.len() == 2 && of.take == 0 && sound.takes.len() == 2, "{:?}", of.takes);
    assert!((of.takes[1].src_in.secs() - 8.0).abs() < 0.5 && of.takes[1].dur.secs() < of.takes[0].dur.secs() && of.takes[1].note.contains("another take"), "{:?}", of.takes[1]);
    assert!(bites.iter().filter(|c| c.id != of.id).all(|c| c.takes.is_empty()), "what was said once has one");
    let tl = format!("clip:{}", of.id);
    call(&app, "take", json!({"op": "next", "clips": [tl]}));
    let now = app.project().active().unwrap().clone();
    let (pic, snd) = (now.clip(of.id).unwrap().clone(), now.clip(sound.id).unwrap().clone());
    assert!(pic.take == 1 && snd.take == 1 && (pic.start, pic.dur) == (of.start, of.dur) && (pic.src_in - of.takes[1].src_in).abs() < Time::from_secs(0.05) && snd.src_in == pic.src_in, "{pic:?}");
    assert!(validate::validate(&app.project()).is_empty());
    assert!(app.engine.doc.undo());
    // joints of one shot lie under footage
    let over: Vec<&ClipRef> = s.video[1].clips.iter().filter(|c| c.kind == ClipKind::Media).collect();
    for w in bites.windows(2) {
        assert!(over.iter().any(|c| c.start < w[0].end() && c.end() > w[0].end() && c.media != id), "the joint at {:.2} s is seen: {o}", w[0].end().secs());
    }
    // what lies over a joint has the next best shots as takes: in the same place, as long, and back
    for c in &over {
        assert!(c.takes.len() == 3 && c.take == 0, "{:?}", c.takes);
        assert!(c.takes.iter().all(|t| t.dur >= c.dur - s.rate.frame_dur()) && c.takes[1..].iter().all(|t| t.media != id && t.note.contains("another shot")), "{:?}", c.takes);
    }
    let one = over[0];
    call(&app, "take", json!({"op": "next", "clips": [format!("clip:{}", one.id)]}));
    let now = app.project().active().unwrap().clip(one.id).unwrap().clone();
    assert!(now.take == 1 && (now.start, now.dur) == (one.start, one.dur) && now.media == one.takes[1].media && now.media != one.media, "{now:?}");
    assert!(validate::validate(&app.project()).is_empty());
    assert!(app.engine.doc.undo());
    // the name, once, when she is first seen; and why each sentence is there
    let titles: Vec<String> = s.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Title).map(|c| format!("{} {}", c.name, serde_json::to_string(&c.gen_params).unwrap())).collect();
    assert!(titles.len() == 1 && titles[0].contains("Ada"), "{titles:?}");
    assert!(s.markers.len() == bites.len() && s.markers.iter().all(|m| !m.note.is_empty()), "{:?}", s.markers);
    assert!(s.markers.iter().any(|m| (m.note.clone() + &m.name).contains("why I go back")), "{:?}", s.markers);
    assert!(bites.iter().all(|c| !c.note.is_empty()));
    // sound goes with its picture
    assert!(bites.iter().all(|c| s.audio.iter().flat_map(|t| &t.clips).any(|a| a.media == id && a.start == c.start && a.dur == c.dur)), "{o}");
    assert!(app.engine.doc.undo());
    assert!(app.project().sequences.is_empty(), "one step");
}
/// A piece at 120 beats a minute of which one part is quiet, one full, one quiet again: kicks on the beats, a chord that swells.
fn piece(parts: &[(f64, f64)]) -> PathBuf {
    let f = dir().join(format!("piece-{}.wav", parts.iter().map(|p| format!("{:.0}x{:.0}", p.0, p.1 * 100.0)).collect::<Vec<_>>().join("-")));
    let rate = 48_000.0;
    let mut v: Vec<i16> = vec![];
    let mut noise = 0x2545_f491_4f6c_dd1du64;
    let mut t0 = 0.0;
    for (secs, full) in parts {
        for i in 0..(secs * rate) as usize {
            let t = t0 + i as f64 / rate;
            let beat = (t * 2.0).fract() / 2.0;
            let kick = (-beat * 30.0).exp() * (2.0 * std::f64::consts::PI * 60.0 * beat).sin();
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            let hat = (-((t * 4.0).fract() / 4.0) * 60.0).exp() * ((noise >> 40) as f64 / (1 << 23) as f64 - 1.0) * 0.3;
            let chord: f64 = [220.0, 277.2, 329.6].iter().map(|f| (2.0 * std::f64::consts::PI * f * t).sin()).sum::<f64>() / 3.0;
            let x = (0.25 + 0.75 * full) * 0.55 * kick + full * (0.35 * chord + hat) + 0.02 * chord;
            v.push((x.clamp(-1.0, 1.0) * 30_000.0) as i16);
        }
        t0 += secs;
    }
    let data: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    let mut b = vec![];
    b.extend(b"RIFF");
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    for x in [1u16, 1] {
        b.extend(x.to_le_bytes());
    }
    b.extend(48_000u32.to_le_bytes());
    b.extend(96_000u32.to_le_bytes());
    for x in [2u16, 16] {
        b.extend(x.to_le_bytes());
    }
    b.extend(b"data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    std::fs::write(&f, b).unwrap();
    f
}
/// (ai-montage) The pace is that of every part of the music: where it is full there are more cuts than where it is quiet, every part opens with a cut, every
/// cut is within a frame of a beat; pace makes all of it faster or slower. The best moments, none of them twice; and what comes out is a timeline like any other.
#[test]
fn a_montage_goes_at_the_pace_of_each_part() {
    let shots: Vec<PathBuf> = (0..28).filter_map(|i| movie_of(i, "clean", 150)).collect();
    if shots.len() < 28 {
        return skips::missing("ffmpeg");
    }
    set_cache_dir(Some(dir().join("cache")));
    let parts = [(12.0, 0.05), (12.0, 1.0), (12.0, 0.05)];
    let app = App::new(Engine::new());
    call(&app, "project_settings", json!({"op": "set", "values": {"rate": "25", "size": [640, 360]}}));
    call(&app, "media_import", json!({"paths": shots}));
    call(&app, "media_import", json!({"paths": [piece(&parts)]}));
    let p = app.project();
    let music = p.media.values().find(|m| !m.info.has_video()).unwrap().id;
    let heard = call(&app, "assemble", json!({"op": "music", "ids": [format!("media:{music}")]}));
    // the parts are heard where they were written, to a bar
    let opens: Vec<f64> = heard["sections"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().split('-').next().unwrap().parse().unwrap()).collect();
    assert!(opens.len() == 3 && (opens[1] - 12.0).abs() <= 2.0 && (opens[2] - 24.0).abs() <= 2.0, "{heard}");
    let mut counts = vec![];
    for pace in [0.5, 1.0, 2.6] {
        let o = call(&app, "assemble", json!({"op": "montage", "music": format!("media:{music}"), "secs": 36, "from": 0, "pace": pace, "shortest": 1, "longest": 6, "repeat": true, "images": false, "name": format!("At {pace}")}));
        let s = app.project().active().unwrap().clone();
        let bed = s.audio.iter().flat_map(|t| &t.clips).find(|c| c.media == music).unwrap();
        // seconds of the music at which something is cut
        let cuts: Vec<f64> = s.video[0].clips.iter().map(|c| c.start.secs() - bed.start.secs() + bed.src_in.secs()).collect();
        let off = cuts.iter().skip(1).filter(|t| (*t * 2.0 - (*t * 2.0).round()).abs() / 2.0 > 1.0 / 25.0 + 1e-6).count();
        assert!(off * 50 <= cuts.len(), "{pace}: {off} of {} cuts are on no beat: {cuts:?} {heard}", cuts.len());
        let within = |a: f64, b: f64| cuts.iter().filter(|t| **t >= a - 0.05 && **t < b - 0.05).count();
        let (quiet, full) = (within(0.0, 12.0).max(within(24.0, 36.0)), within(12.0, 24.0));
        assert!(full > quiet + quiet / 3, "{pace}: {quiet} cuts where it is quiet, {full} where it is full: {cuts:?} {heard}");
        for at in &opens {
            assert!(cuts.iter().any(|t| (t - at).abs() <= 1.0 / 25.0 + 1e-6), "{pace}: the part at {at} s opens without a cut: {cuts:?} {heard}");
        }
        // no moment of a recording twice
        let mut used: Vec<(Id, f64, f64)> = s.video[0].clips.iter().map(|c| (c.media, c.src_in.secs(), (c.src_in + c.dur).secs())).collect();
        used.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert!(used.windows(2).all(|w| w[0].0 != w[1].0 || w[1].1 >= w[0].2 - 0.04), "{pace}: {used:?}");
        counts.push(cuts.len());
        // a timeline like any other
        assert!(validate::validate(&app.project()).is_empty() && s.video[0].clips.iter().all(|c| !c.note.is_empty()), "{o}");
        let c = format!("clip:{}", s.video[0].clips[1].id);
        call(&app, "trim", json!({"op": "roll", "clip": c, "edge": "head", "delta": "2f"}));
        call(&app, "param_set", json!({"target": c, "values": {"opacity": 50}}));
    }
    assert!(counts[0] < counts[1] && counts[1] < counts[2], "{counts:?}");
}
/// The same shot as another view: of another colour, with something else in it at another place.
fn view_of(i: u64) -> Option<PathBuf> {
    let from = movie_of(i, "clean", 150)?;
    let out = dir().join(format!("view-{i}.mp4"));
    if out.is_file() {
        return Some(out);
    }
    let tmp = dir().join(format!("tmp-view-{i}-{}.mp4", std::process::id()));
    let hue = i as f64 / 12.0 * std::f64::consts::TAU;
    let [r, g, b] = [0.0, 2.1, 4.2].map(|p| 0.55 + 0.45 * (hue + p).cos());
    let (x, y) = ((i * 137) % 440, (i * 71) % 220);
    let vf = format!("format=rgb24,colorchannelmixer=rr={r:.2}:gg={g:.2}:bb={b:.2},drawbox=x={x}:y={y}:w=190:h=130:color=0x{:02X}{:02X}{:02X}:t=fill", (b * 200.0) as u8, (r * 200.0) as u8, (g * 200.0) as u8);
    let s = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(&from)
        .args(["-vf", &vf, "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "14", "-g", "25", "-pix_fmt", "yuv420p"])
        .arg(&tmp)
        .status();
    s.is_ok_and(|s| s.success()).then_some(())?;
    std::fs::rename(&tmp, &out).ok()?;
    Some(out)
}
/// (mcp-recipes) Every workflow that comes with Pounce goes step by step on footage that is made here: it stops behind every step, names the next one, says
/// where somebody is to look, holds what each step expects, and at the end what it promises. (On camera footage: story_kit.rs.)
#[test]
fn every_bundled_recipe_goes_step_by_step() {
    let shots: Vec<PathBuf> = (0..12).filter_map(view_of).collect();
    if shots.len() < 12 {
        return skips::missing("ffmpeg");
    }
    set_cache_dir(Some(dir().join("cache")));
    let app = App::new(Engine::new());
    call(&app, "project_settings", json!({"op": "set", "values": {"rate": "25", "size": [640, 360]}}));
    call(&app, "media_import", json!({"paths": shots}));
    call(&app, "media_import", json!({"paths": [piece(&[(8.0, 0.1), (8.0, 1.0), (8.0, 0.1)])]}));
    let p = app.project();
    let of = |video: bool| p.media.values().filter(|m| m.info.has_video() == video).map(|m| format!("media:{}", m.id)).collect::<Vec<_>>();
    let (footage, music) = (of(true), of(false)[0].clone());
    let lines = json!([{"media": music, "start": 0.5, "end": 3.5, "text": "Before sunrise the valley is silent."}, {"media": music, "start": 9.0, "end": 12.0, "text": "Then the light comes."}]);
    let mut voice = footage.clone();
    voice.push(music.clone());
    // in an order in which each finds what it works on
    let said: Vec<Value> = lines.as_array().unwrap().iter().map(|l| json!({"text": l["text"], "start": l["start"], "end": l["end"]})).collect();
    call(&app, "transcript", json!({"op": "import", "id": music, "language": "en", "items": said}));
    let runs: [(&str, Value); 11] = [
        ("organise_footage", json!({"footage": footage, "kinds": ["rate", "quality", "unused"]})),
        ("beat_montage", json!({"music": music, "secs": 12, "footage": footage, "size": [640, 360]})),
        ("balance_and_match", json!({"strength": 0.5})),
        ("social_versions", json!({"shapes": ["9:16"], "reframe": false})),
        ("check_before_delivery", json!({})),
        ("short_video", json!({"music": music, "footage": footage, "secs": 8, "title": "Three days in the hills", "size": [360, 640]})),
        ("highlight_reel", json!({"footage": footage[..2], "secs": 5, "size": [640, 360]})),
        ("narrated_film", json!({"voice": voice, "lines": lines, "size": [640, 360]})),
        ("talking_head", json!({"listen": false})),
        ("rough_cut", json!({"media": voice, "lines": lines, "brief": "\"the light comes\"", "target_dur": 6.4})),
        ("privacy", json!({"clips": ["track:V1 and first"], "kinds": ["screens"]})),
    ];
    // a screen in a room, for the one that covers it
    let screen = dir().join("screen-2.mp4");
    if !screen.is_file() {
        let tmp = dir().join(format!("screen-{}.mp4", std::process::id()));
        let c = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "640x360", "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "14", "-pix_fmt", "yuv420p"])
            .arg(&tmp)
            .stdin(std::process::Stdio::piped())
            .spawn();
        let Ok(mut c) = c else { return skips::missing("ffmpeg") };
        let s = displays::Screen { c: [320.0, 170.0], size: [260.0, 150.0], frame: 8.0, turn: 0.0, away: 0.0, shows: displays::Shows::Page, light: 1.0 };
        let px = displays::drawn(640, 360, displays::Room::Wall, &[s], 0.0);
        for _ in 0..25 {
            std::io::Write::write_all(c.stdin.as_mut().unwrap(), &px).unwrap();
        }
        drop(c.stdin.take());
        assert!(c.wait().unwrap().success());
        std::fs::rename(&tmp, &screen).unwrap();
    }
    let list = call(&app, "recipe", json!({"op": "list"}));
    let mut bundled: Vec<String> = list["recipes"].as_array().unwrap().iter().filter(|r| r["in"] == "pounce" || r["bundled"] == true || r["author"] == "Pounce").map(|r| r["id"].as_str().unwrap().to_string()).collect();
    bundled.sort();
    let mut here: Vec<&str> = runs.iter().map(|r| r.0).collect();
    here.sort();
    assert_eq!(bundled, here, "{list}");
    let mut looks = 0;
    for (id, params) in runs {
        if id == "privacy" {
            let m = call(&app, "media_import", json!({"paths": [screen]}))["imported"][0]["id"].clone();
            call(&app, "timeline", json!({"op": "from_media", "media": [m], "name": "Screen"}));
        }
        let r = call(&app, "recipe", json!({"op": "get", "id": id}))["recipe"].clone();
        let steps: Vec<String> = r["steps"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()).collect();
        // rehearsed as a whole: it changes nothing
        let rev = app.engine.doc.revision();
        let dry = call(&app, "recipe", json!({"op": "run", "id": id, "params": params, "dry_run": true}));
        assert!(app.engine.doc.revision() == rev && dry["checks"].as_array().is_some_and(|c| !c.is_empty()), "{id}: {dry}");
        let s = call(&app, "recipe", json!({"op": "start", "id": id, "params": params}));
        assert_eq!((s["next"]["step"].as_str(), s["steps"].as_u64()), (Some(steps[0].as_str()), Some(steps.len() as u64)), "{id}: {s}");
        let mut went: Vec<String> = vec![];
        for _ in 0..steps.len() * 4 {
            let o = call(&app, "recipe", json!({"op": "next", "run": s["run"]}));
            if o["done"] == true {
                let checks = o["checks"].as_array().unwrap();
                assert_eq!(checks.len(), r["checks"].as_array().unwrap().len(), "{id}: {o}");
                assert!(checks.iter().all(|c| !c.as_str().unwrap().contains("FAIL")), "{id}: {o}");
                went.push("end".into());
                break;
            }
            let at = o["step"].as_str().unwrap().to_string();
            let step = r["steps"].as_array().unwrap().iter().find(|x| x["id"] == json!(at)).unwrap();
            // where it is to be looked at, and what it expected
            assert_eq!(o["look"] == true, step["look"] == true, "{id} {at}: {o}");
            looks += (o["look"] == true) as usize;
            let expects = step["expect"].as_array().map_or(0, Vec::len);
            let held = o["checks"].as_array().map_or(0, |c| c.iter().filter(|c| c.as_str().unwrap().starts_with(&format!("{at}: ok"))).count());
            assert!(held >= expects.min(1), "{id} {at}: {o}");
            if went.last() != Some(&at) {
                went.push(at);
            }
        }
        assert_eq!(went.last().map(String::as_str), Some("end"), "{id}: {went:?}");
        // (a step that is for something that was not given is none)
        let met = |x: &&Value| {
            let Some(w) = x["when"].as_str() else { return true };
            let k = w.trim_start_matches('!').trim_start_matches("${").trim_end_matches('}');
            // (what a step before found: here each finds something)
            if k.contains('.') {
                return true;
            }
            let given = params.get(k).cloned().or_else(|| r["params"].as_array().unwrap().iter().find(|p| p["id"] == json!(k)).map(|p| p["default"].clone())).unwrap_or_default();
            let set = !(given.is_null() || given == json!("") || given == json!(false) || given == json!([]));
            set != w.starts_with('!')
        };
        let want: Vec<String> = r["steps"].as_array().unwrap().iter().filter(met).map(|x| x["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(went[..went.len() - 1], want[..], "{id}: every step, in order");
        assert!(validate::validate(&app.project()).is_empty(), "{id}");
    }
    assert!(looks >= 5, "{looks}");
}
