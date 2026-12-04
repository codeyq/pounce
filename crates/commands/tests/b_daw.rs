//! A turnover to an audio workstation (xchg-daw): what is imported from it sounds, at the place of every event, as the timeline does; tracks by their names;
//! handles; sound inside and beside; notes of the session; a reference.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
const RATE: u32 = 48_000;
fn f(n: i64) -> Time {
    R.from_frame(n)
}
/// Sound that is nowhere like itself, so that a slip of one sample is heard.
fn wave(path: &Path, rate: u32, channels: u32, secs: u32, seed: u32) {
    let mut x = seed | 1;
    let mut low = vec![0f32; channels as usize];
    let mut v = Vec::with_capacity((rate * secs * channels) as usize);
    for _ in 0..rate * secs {
        for l in low.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *l += ((x as f32 / u32::MAX as f32) * 2.0 - 1.0 - *l) * 0.3;
            v.push(*l * 0.5);
        }
    }
    pn_audio::offline::write_wav(path, rate, channels, 24, &v).unwrap();
}
struct Film {
    k: Kit,
    seq: Id,
    /// (track, name, at, length) of every event, frames.
    events: Vec<(usize, String, i64, i64)>,
}
fn film(name: &str) -> Film {
    let k = empty(name);
    let src = k.dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let files = [("boom.wav", 48_000, 1, 1u32), ("stereo.wav", 48_000, 2, 2), ("old.wav", 44_100, 2, 3)];
    let ids: Vec<Id> = files
        .iter()
        .map(|(n, rate, ch, seed)| {
            let p = src.join(n);
            wave(&p, *rate, *ch, 16, *seed);
            k.ok("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().and_then(|s| s.split(':').nth(1)).and_then(|s| s.parse().ok()).unwrap()
        })
        .collect();
    let mut p = Project::clone(&k.p());
    let mut events = vec![];
    let mut clip = |p: &mut Project, tr: usize, m: usize, at: i64, len: i64, from: i64| {
        let c = Clip { id: p.new_id(), media: ids[m], name: files[m].0.into(), start: f(at), dur: f(len), src_in: f(from), ..Default::default() };
        events.push((tr, files[m].0.to_string(), at, len));
        c
    };
    let s = schemas::clip_audio();
    let mut a = vec![clip(&mut p, 0, 0, 0, 50, 100), clip(&mut p, 0, 0, 50, 40, 20), clip(&mut p, 0, 1, 120, 50, 10)];
    a[0].audio.set_f(s, "volume", -6.0).unwrap();
    a[1].audio.set_f(s, "volume", 3.5).unwrap();
    let mut b = vec![clip(&mut p, 1, 1, 10, 60, 200), clip(&mut p, 1, 2, 80, 60, 50)];
    b[1].audio.set_keys(s, "volume", vec![Keyframe::new(f(0), 0.0), Keyframe::new(f(30), -18.0), Keyframe::new(f(60), -2.0)]).unwrap();
    let mut c = vec![clip(&mut p, 2, 1, 20, 40, 0), clip(&mut p, 2, 0, 70, 50, 60), clip(&mut p, 2, 1, 140, 40, 100)];
    c[0].speed = 2.0;
    c[1].reverse = true;
    (c[2].fade_in, c[2].fade_out) = (f(10), f(15));
    let mut tracks = vec![];
    for (n, v) in [("Dialogue", a), ("Music & more", b), ("FX", c)] {
        let mut t = Track { id: p.new_id(), name: n.into(), kind: TrackKind::Audio, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() };
        if n == "FX" {
            t.audio.set_f(schemas::track_audio(), "volume", -4.0).unwrap();
        }
        tracks.push(Arc::new(t))
    }
    let m = Marker { id: p.new_id(), t: f(60), name: "Hit".into(), note: "louder".into(), ..Default::default() };
    let seq = p.add_sequence(Sequence { name: "Reel 1".into(), rate: R, width: 320, height: 180, sample_rate: RATE, start_tc: f(25 * 3600), audio: tracks, markers: vec![m], ..Default::default() });
    k.app.engine.doc.reset(p);
    Film { k, seq, events }
}
/// The mix of a timeline, interleaved stereo.
fn mix(k: &Kit, seq: Id, frames: i64) -> Vec<f32> {
    let p = k.p();
    let s = p.seq(seq).unwrap().clone();
    let mut m = pn_audio::OfflineMix::new(&p, &s, RATE, k.app.engine.sound.assets.clone());
    let mut out = vec![0f32; (f(frames).to_scale(RATE as i64) * 2) as usize];
    for (i, b) in out.chunks_mut(8192 * 2).enumerate() {
        m.render(i as i64 * 8192, b).unwrap();
    }
    out
}
fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}
/// How loud what is left is when one is taken from the other, against how loud it is, in decibels.
fn left(a: &[f32], b: &[f32], from: i64, to: i64) -> f64 {
    let r = (f(from).to_scale(RATE as i64) * 2) as usize..(f(to).to_scale(RATE as i64) * 2) as usize;
    let rms = |v: &mut dyn Iterator<Item = f32>| {
        let (mut s, mut n) = (0f64, 0);
        for x in v {
            s += (x as f64).powi(2);
            n += 1
        }
        (s / n.max(1) as f64).sqrt()
    };
    db(rms(&mut a[r.clone()].iter().zip(&b[r.clone()]).map(|(x, y)| x - y))) - db(rms(&mut a[r].iter().copied()))
}
fn back(name: &str, aaf: &Path, extract: bool) -> (Kit, Id) {
    let k = empty(name);
    let mut a = json!({"op": "import", "path": aaf});
    if extract {
        a["extract"] = json!(k.dir.join("out"));
    }
    let o = k.ok("interchange", a);
    assert_eq!(o["offline"], json!([]), "{o}");
    let id = o["timelines"][0].as_str().unwrap().split(':').nth(1).unwrap().parse().unwrap();
    (k, id)
}
#[test]
fn what_is_imported_nulls_at_every_event() {
    let a = film("b-daw");
    let want = mix(&a.k, a.seq, 200);
    for (embed, name) in [(true, "inside"), (false, "beside")] {
        let path = a.k.dir.join(format!("{name}/Reel 1.aaf"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let o = a.k.ok("interchange", json!({"op": "export", "format": "daw", "path": path, "embed": embed, "handles": "1s", "notes": "Dialogue first, é."}));
        assert_eq!((o["clips"].as_i64(), o["played"].as_i64()), (Some(8), Some(2)), "{o}");
        // beside it lie whole files, or none
        let media = path.parent().unwrap().join("Reel 1 Media");
        assert_eq!(media.exists(), !embed);
        if !embed {
            assert_eq!(std::fs::read_dir(&media).unwrap().count(), 8);
        }
        let (k, id) = back(&format!("b-daw-{name}"), &path, embed);
        let p = k.p();
        let s = p.seq(id).unwrap();
        assert_eq!(s.audio.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Dialogue", "Music & more", "FX"]);
        assert_eq!((s.start_tc, s.rate), (f(25 * 3600), R));
        // every event is where it was
        for (t, n, at, len) in &a.events {
            assert!(s.audio[*t].clips.iter().any(|c| (c.start, c.dur) == (f(*at), f(*len))), "{n} at {at}");
        }
        let got = mix(&k, id, 200);
        for (t, n, at, len) in &a.events {
            let moves = *t == 1 && *at == 80;
            let fades = *t == 2 && *at == 140;
            for (lo, hi) in [(*at, at + len), (*at, at + 1), (at + len - 1, at + len), (at + len / 2, at + len / 2 + 1)] {
                let x = left(&want, &got, lo, hi);
                println!("{name} {n} {lo}..{hi}: {x:.1} dB");
                // a level that moves goes in straight pieces of gain: within a twentieth of a decibel. Fades have the shape of the format
                let most = if fades || [(140, 170)].iter().any(|r| *r == (lo, hi)) { 0.0 } else if moves || (80..140).contains(&lo) || (80..=140).contains(&hi) { -35.0 } else { -80.0 };
                assert!(x < most, "{name} {n} {lo}..{hi}: {x:.1} dB is left, at most {most}");
            }
        }
        // handles: a second before and behind, as far as there is one
        for c in &s.audio[0].clips {
            let m = &p.media[&c.media];
            assert!(c.src_in >= f(10).min(f(25)) && m.info.duration >= c.src_in + c.dur + f(24), "{:?} {:?} {:?}", c.src_in, c.dur, m.info.duration);
        }
        let notes = std::fs::read_to_string(path.parent().unwrap().join("Reel 1 Session Notes.txt")).unwrap();
        for w in ["Reel 1", "Dialogue first, é.", "Track Dialogue", "Track FX", "boom.wav", "01:00:00:00", "01:00:02:00", "Hit: louder", "Handles: 1 s", "48000"] {
            assert!(notes.contains(w), "{w}: {notes}");
        }
        assert!(notes.contains(if embed { "inside of the AAF" } else { "beside the AAF" }));
    }
}
/// The mix to work against, a part of the timeline, and what a turnover refuses.
#[test]
fn reference_range_and_refusals() {
    let a = film("b-daw-more");
    let path = a.k.dir.join("Part.aaf");
    let o = a.k.ok("interchange", json!({"op": "export", "format": "daw", "path": path, "reference": "sound", "from": "20f", "to": "100f"}));
    let files: Vec<&str> = o["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert!(files.iter().any(|f| f.ends_with("Part Reference.wav")) && files.iter().any(|f| f.ends_with("Part Session Notes.txt")), "{o}");
    let want = mix(&a.k, a.seq, 200);
    let wav = a.k.dir.join("Part Reference.wav");
    let info = pn_media::probe(&wav).unwrap();
    assert!((info.duration - f(80)).abs() < f(1), "{:?}", info.duration);
    let asset = pn_media::open_audio(&wav, 0, RATE).unwrap();
    asset.wait_ready(asset.frames()).unwrap();
    let mut got = vec![0f32; asset.frames() as usize * 2];
    asset.read(0, &mut got);
    let cut = &want[(f(20).to_scale(RATE as i64) * 2) as usize..];
    let x = left(cut, &got, 5, 75);
    assert!(x < -80.0, "{x}");
    let (k, id) = back("b-daw-part", &path, true);
    let s = k.p().seq(id).unwrap().clone();
    assert_eq!(s.start_tc, f(25 * 3600 + 20));
    assert!(s.audio[0].clips[0].start == f(0) && s.audio[0].clips[0].dur == f(30));
    // it is not replaced unasked; whole or not at all
    let e = a.k.no("interchange", json!({"op": "export", "format": "daw", "path": path}));
    assert!(e.contains("overwrite"), "{e}");
    for (more, why) in [(json!({"depth": "32f"}), "embed=false"), (json!({"path": a.k.dir.join("x.wav")}), ".aaf"), (json!({"from": "900f", "to": "950f"}), ""), (json!({"track": "A1"}), "does not take"), (json!({"reference": "film"}), "film")] {
        let mut x = json!({"op": "export", "format": "daw", "path": a.k.dir.join("no.aaf")});
        x.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let e = a.k.no("interchange", x);
        assert!(e.contains(why), "{more}: {e}");
        assert!(!a.k.dir.join("no.aaf").exists());
    }
    // a rehearsal writes nothing and says what it would
    let o = a.k.ok("interchange", json!({"op": "export", "format": "daw", "path": a.k.dir.join("dry.aaf"), "dry_run": true, "reference": "queue"}));
    assert!(o["files"].as_array().unwrap().len() == 3 && !a.k.dir.join("dry.aaf").exists(), "{o}");
    // a movie to work against: a job with the timecode in its pictures, and a track of it in the AAF
    let with = a.k.dir.join("With.aaf");
    let o = a.k.ok("interchange", json!({"op": "export", "format": "daw", "path": with, "reference": "queue", "embed": false, "depth": "32f"}));
    let job = k_job(&a.k);
    assert!(o["job"].as_str().is_some() && job.1 && job.0.ends_with("With Reference"), "{o} {job:?}");
    let mut q = Project::default();
    let r = pn_interchange::import(&mut q, &std::fs::read(&with).unwrap(), "aaf", &pn_interchange::ImportOptions::default()).unwrap();
    let s = q.seq(r.sequences[0]).unwrap();
    assert!(s.video.len() == 1 && q.media[&s.video[0].clips[0].media].path.ends_with("With Reference.mov"), "{:?}", s.video);
    // sound that is away
    std::fs::remove_file(a.k.dir.join("src/boom.wav")).unwrap();
    let e = a.k.no("interchange", json!({"op": "export", "format": "daw", "path": a.k.dir.join("gone.aaf")}));
    assert!(e.contains("not there") && e.contains("boom"), "{e}");
}
/// The name of the only job, and whether the timecode is in its pictures.
fn k_job(k: &Kit) -> (String, bool) {
    let p = k.p();
    let j = p.queue.last().unwrap();
    let set = pn_engine::export::ExportSettings::from_params(&j.params).unwrap();
    let s = pn_engine::job::sequence(&p, j).unwrap();
    (pn_engine::job::file_stem_of(j, &p, s), set.burn_timecode)
}
/// Run by hand, one at a time (`tools/qa/encoder.py`): the movie is made.
#[test]
#[ignore]
fn the_movie_is_made() {
    let a = film("b-daw-movie");
    let path = a.k.dir.join("M.aaf");
    let o = a.k.ok("interchange", json!({"op": "export", "format": "daw", "path": path, "reference": "movie"}));
    let job = o["job"].as_str().unwrap().to_string();
    for _ in 0..60 {
        let r = a.k.ok("job", json!({"op": "wait", "job": job, "timeout": 10}));
        if ["done", "failed", "cancelled"].iter().any(|s| r["state"] == *s) {
            assert_eq!(r["state"], "done", "{r}");
            break;
        }
    }
    let m = pn_media::probe(&a.k.dir.join("M Reference.mov")).unwrap();
    assert!(m.has_video() && (m.duration - f(180)).abs() <= f(1), "{:?}", m.duration);
    let _: Value = o;
}
