//! out-verify: a finished file is decoded again and compared with what it was to be. The file as it should be passes; each injected fault is detected, by the
//! check that is about it.
mod films;
use films::*;
use pn_base::{FrameRate, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    d: Dir,
    frames: Vec<Frame>,
    sound: Vec<f32>,
    _home: pn_base::Home,
}
const N: usize = 250;
impl Kit {
    /// A timeline of ten seconds that shows a recording, in two parts.
    fn new(name: &str) -> Kit {
        Kit::of(name, scene(31, N))
    }
    fn of(name: &str, frames: Vec<Frame>) -> Kit {
        let _home = pn_base::Home::new();
        let d = Dir::new(name);
        let sound = music(6, 10.0);
        write(&d.0.join("take.mov"), &frames, Some(&sound), &[]);
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        let m = p.add_media(pn_engine::import::item(&d.0.join("take.mov")).unwrap());
        let r = FrameRate::new(FPS as i32, 1);
        let mut track = |kind| {
            let clips = [(0, 100), (100, 150)].map(|(a, n)| Arc::new(Clip { id: p.new_id(), media: m, start: r.from_frame(a), src_in: r.from_frame(a), dur: r.from_frame(n), ..Default::default() }));
            Arc::new(Track { id: p.new_id(), kind, clips: clips.to_vec(), ..Default::default() })
        };
        let (video, audio) = (vec![track(TrackKind::Video)], vec![track(TrackKind::Audio)]);
        let id = p.add_sequence(Sequence { name: "V".into(), rate: r, width: W as u32, height: H as u32, start_tc: Time::SECOND * 3600, video, audio, ..Default::default() });
        p.active_sequence = id;
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        Kit { app: App::new(e), d, frames, sound, _home }
    }
    fn call(&self, tool: &str, v: Value) -> Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    fn path(&self, n: &str) -> PathBuf {
        self.d.0.join(n)
    }
    /// A job that would write a movie like the take.
    fn job(&self, set: Value) -> Value {
        let mut s = json!({"codec": "h264", "audio": "pcm24"});
        for (k, v) in set.as_object().unwrap() {
            s[k] = v.clone()
        }
        let n = self.app.project().queue.len();
        self.run("render", json!({"op": "add", "path": self.path(&format!("job{n}.{}", if s["kind"] == "audio_only" { "wav" } else { "mov" })), "settings": s, "start": false}))["job"].clone()
    }
    /// A movie with these pictures and this sound.
    fn movie(&self, n: &str, frames: &[Frame], sound: Option<&[f32]>, extra: &[&str]) -> PathBuf {
        let f = self.path(n);
        write(&f, frames, sound, &[&["-timecode", "01:00:00:00", "-c:a", "pcm_s24le", "-movflags", "+faststart"], extra].concat());
        f
    }
}
/// Checks that failed, and faults that the timeline has not.
fn bad(o: &Value) -> (Vec<String>, Vec<String>) {
    let s = |v: &Value| v.as_str().unwrap().to_string();
    let c = o["checks"].as_array().unwrap().iter().filter(|c| c["ok"] == false).map(|c| s(&c["check"])).collect();
    let f = o["faults"].as_array().unwrap().iter().filter(|f| f["meant"] != true).map(|f| s(&f["rule"])).collect();
    (c, f)
}
#[track_caller]
fn passes(o: &Value) {
    assert!(o["pass"] == true && bad(o) == (vec![], vec![]), "{o:#}");
}
/// The checks that are about the fault say it, and nothing that has nothing to do with it.
#[track_caller]
fn fails(o: &Value, checks: &[&str], faults: &[&str], may: &[&str]) {
    let (c, f) = bad(o);
    assert_eq!(o["pass"], json!(false), "{o:#}");
    for x in checks {
        assert!(c.iter().any(|y| y == x), "'{x}' says nothing: {c:?} {f:?}\n{o:#}");
    }
    for x in faults {
        assert!(f.iter().any(|y| y == x), "'{x}' says nothing: {c:?} {f:?}\n{o:#}");
    }
    let odd: Vec<&String> = c.iter().chain(&f).filter(|x| ![checks, faults, may].concat().contains(&x.as_str())).collect();
    assert!(odd.is_empty(), "{odd:?} have nothing to do with it\n{o:#}");
}
#[test]
fn the_file_as_it_should_be_passes() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("good");
    let good = k.movie("good.mov", &k.frames, Some(&k.sound), &[]);
    let job = k.job(json!({}));
    let before = k.app.project();
    // by itself, against the timeline, against the job
    for v in [json!({"path": good}), json!({"path": good, "timeline": "V"}), json!({"path": good, "job": job})] {
        let mut v = v;
        v["op"] = json!("verify");
        passes(&k.run("qc", v));
    }
    let o = k.run("qc", json!({"op": "verify", "path": good, "job": job}));
    let ids: Vec<&str> = o["checks"].as_array().unwrap().iter().map(|c| c["check"].as_str().unwrap()).collect();
    assert_eq!(ids, ["opens", "picture", "sound", "codec", "size", "tags", "timecode", "rate", "container", "fast_start", "sound_codec", "sound_format", "decodes", "frames", "duration", "lengths", "starts", "content", "same_sound", "loudness", "av_offset"], "{o:#}");
    let f = &o["file"];
    assert_eq!((f["video"]["frames"].as_i64(), f["video"]["size"].clone(), f["audio"]["channels"].as_i64()), (Some(250), json!([W, H]), Some(2)));
    assert_eq!(f["bytes"].as_u64().unwrap(), std::fs::metadata(&good).unwrap().len());
    // the checksum is that of other programs, and says whether the file is the one that was written
    let md5 = std::process::Command::new("/sbin/md5").arg("-q").arg(&good).output().unwrap();
    assert_eq!(f["md5"].as_str().unwrap(), String::from_utf8(md5.stdout).unwrap().trim());
    for c in [&f["md5"], &f["xxh64"]] {
        passes(&k.run("qc", json!({"op": "verify", "path": good, "checksum": c})));
    }
    let mut other = std::fs::read(&good).unwrap();
    let mid = other.len() / 2;
    other[mid] ^= 1;
    std::fs::write(k.path("other.mov"), &other).unwrap();
    let o = k.run("qc", json!({"op": "verify", "path": k.path("other.mov"), "checksum": f["md5"]}));
    fails(&o, &["checksum"], &[], &["decodes", "offline"]);
    // a file that a coder of sound made a little longer passes; so does a part of the timeline
    let aac = k.movie("aac.mov", &k.frames, Some(&k.sound), &["-c:a", "aac", "-b:a", "256k"]);
    passes(&k.run("qc", json!({"op": "verify", "path": aac, "timeline": "V"})));
    let part = k.movie("part.mov", &k.frames[50..150], Some(&k.sound[SR * 2 * 2..SR * 2 * 6]), &[]);
    passes(&k.run("qc", json!({"op": "verify", "path": part, "timeline": "V", "from": "2s", "to": "6s"})));
    // sound alone
    let x = k.sound.clone();
    pn_audio::offline::write_wav(&k.path("mix.wav"), SR as u32, 2, 24, &x).unwrap();
    passes(&k.run("qc", json!({"op": "verify", "path": k.path("mix.wav"), "job": k.job(json!({"kind": "audio_only", "audio": "pcm24"}))})));
    // nothing is changed by looking
    assert_eq!(k.app.project().queue.len(), before.queue.len() + 1);
    for (v, why) in [
        (json!({}), "path or job is required"),
        (json!({"path": "/nowhere/a.mov"}), "is not there"),
        (json!({"job": "job:999"}), "no job:999"),
        (json!({"job": job}), "is not there"),
        (json!({"path": good, "checksum": "abc"}), "16 hex digits"),
        (json!({"path": good, "rules": ["black"]}), "rules"),
        (json!({"path": good, "limits": {"cast": 1}}), "there is no 'cast'"),
    ] {
        let mut v = v;
        v["op"] = json!("verify");
        let e = k.call("qc", v.clone()).err().unwrap_or_else(|| panic!("{v} went through"));
        assert!(e.contains(why), "{v}: {e}");
    }
}
#[test]
fn faults_of_pictures_are_detected() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("pictures");
    let job = k.job(json!({}));
    let check = |n: &str, frames: &[Frame], extra: &[&str]| -> Value { k.run("qc", json!({"op": "verify", "path": k.movie(n, frames, Some(&k.sound), extra), "job": job})) };
    // black, frozen and white pictures that the timeline has not
    let with = |at: usize, v: Vec<Frame>| { let mut f = k.frames.clone(); v.into_iter().enumerate().for_each(|(i, x)| f[at + i] = x); f };
    fails(&check("black.mov", &with(80, vec![flat(16); 5]), &[]), &[], &["black"], &["content"]);
    fails(&check("frozen.mov", &with(120, vec![k.frames[119].clone(); 30]), &[]), &[], &["frozen"], &["content"]);
    fails(&check("flash.mov", &with(60, vec![flat(235)]), &[]), &[], &["flash"], &["content"]);
    let mut wild = k.frames.clone();
    for f in &mut wild[30..40] {
        f[..W * H / 4].fill(255)
    }
    fails(&check("levels.mov", &wild, &[]), &[], &["levels"], &["content"]);
    // ten pictures are missing in the middle; ten are too many
    let gone: Vec<Frame> = k.frames[..100].iter().chain(&k.frames[110..]).cloned().collect();
    let o = check("gone.mov", &gone, &[]);
    fails(&o, &["frames", "duration", "content", "av_offset"], &[], &["lengths"]);
    let t = o["checks"].as_array().unwrap().iter().find(|c| c["check"] == "content").unwrap()["text"].as_str().unwrap().to_string();
    assert!(t.contains("10 frames early"), "{t}");
    let more: Vec<Frame> = k.frames[..100].iter().chain(&k.frames[90..]).cloned().collect();
    fails(&check("more.mov", &more, &[]), &["frames", "duration", "content", "av_offset"], &[], &["lengths"]);
    // as many as there should be, but three late: the first one four times
    let late: Vec<Frame> = vec![k.frames[0].clone(); 3].iter().chain(&k.frames[..N - 3]).cloned().collect();
    let o = check("late.mov", &late, &[]);
    fails(&o, &["content", "av_offset"], &[], &[]);
    assert!(o.to_string().contains("3 frames late"), "{o:#}");
    // another programme
    fails(&check("other.mov", &scene(77, N), &[]), &["content"], &[], &["av_offset"]);
    // how it is coded, where it lies, what it says
    fails(&check("ten.mov", &k.frames, &["-pix_fmt", "yuv420p10le"]), &["codec"], &[], &["content"]);
    fails(&check("wide.mov", &k.frames, &["-pix_fmt", "yuv422p"]), &["codec"], &[], &["content"]);
    fails(&check("prores.mov", &k.frames, &["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"]), &["codec"], &[], &["content"]);
    let intra = k.job(json!({"all_intra": true}));
    let on = |n: &str, job: &Value| k.run("qc", json!({"op": "verify", "path": k.path(n), "job": job}));
    fails(&on("wide.mov", &intra), &["codec"], &[], &[]);
    k.movie("intra.mov", &k.frames, Some(&k.sound), &["-g", "1"]);
    passes(&on("intra.mov", &intra));
    k.movie("plain.mov", &k.frames, Some(&k.sound), &[]);
    fails(&on("plain.mov", &intra), &["codec"], &[], &[]);
    fails(&on("plain.mov", &k.job(json!({"bitrate_mbps": 1}))), &["bit_rate"], &[], &[]);
    passes(&on("plain.mov", &k.job(json!({"bitrate_mbps": 50}))));
    fails(&check("slow.mov", &k.frames, &["-movflags", "-faststart"]), &["fast_start"], &[], &[]);
    passes(&on("slow.mov", &k.job(json!({"faststart": false}))));
    fails(&check("inside.mov", &k.frames, &["-f", "mp4", "-c:a", "aac"]), &["container", "sound_codec"], &[], &["timecode", "lengths"]);
    let titled = k.job(json!({"metadata": [["title", "A Name"], ["author", "Somebody"]]}));
    fails(&on("plain.mov", &titled), &["texts"], &[], &[]);
    k.movie("titled.mov", &k.frames, Some(&k.sound), &["-metadata", "title=A Name", "-metadata", "author=Somebody"]);
    passes(&on("titled.mov", &titled));
    // what the stream says of itself
    fails(&check("small.mov", &k.frames, &["-vf", "scale=160:90"]), &["size"], &[], &["content"]);
    fails(&check("fast.mov", &k.frames, &["-r", "30"]), &["rate"], &[], &["frames", "duration", "lengths", "content", "timecode"]);
    // every tag alone
    for (n, p, t, m) in [("p", "bt2020", "bt709", "bt709"), ("t", "bt709", "smpte2084", "bt709"), ("m", "bt709", "bt709", "bt2020nc")] {
        let vf = format!("setparams=color_primaries={p}:color_trc={t}:colorspace={m}");
        fails(&check(&format!("tags-{n}.mov"), &k.frames, &["-vf", &vf]), &["tags"], &[], &["content", "levels"]);
    }
    fails(&check("full.mov", &k.frames, &["-vf", "setparams=range=pc:color_primaries=bt709:color_trc=bt709:colorspace=bt709"]), &["tags"], &[], &["content", "levels"]);
    // a picture that comes again, and one that is lost behind it: as many as there should be, between the places that are compared
    let again: Vec<Frame> = k.frames[..64].iter().chain([&k.frames[63]]).chain([&k.frames[64]]).chain(&k.frames[66..]).cloned().collect();
    assert_eq!(again.len(), N);
    fails(&check("again.mov", &again, &[]), &[], &["duplicate"], &["content"]);
    // the cut is a frame late: of the pictures beside it one is another one
    let cut = scene(32, 2);
    let mut late = k.frames.clone();
    late[100] = cut[0].clone();
    fails(&check("cut.mov", &late, &[]), &["content"], &[], &["flash"]);
    fails(&check("tc.mov", &k.frames, &["-timecode", "01:00:00:01"]), &["timecode"], &[], &[]);
    // cut off: its end cannot be read; the index at its beginning still says that it is whole
    let whole = k.movie("whole.mov", &k.frames, Some(&k.sound), &[]);
    let b = std::fs::read(&whole).unwrap();
    std::fs::write(k.path("cut.mov"), &b[..b.len() * 6 / 10]).unwrap();
    let o = k.run("qc", json!({"op": "verify", "path": k.path("cut.mov"), "job": job}));
    assert_eq!(o["pass"], json!(false));
    let (c, f) = bad(&o);
    assert!(c.iter().any(|c| ["opens", "decodes", "frames", "decodes_sound"].contains(&c.as_str())), "{c:?} {f:?}");
    // the other way round nothing can be opened at all: it is told, not refused
    let tail = k.movie("tail.mov", &k.frames, Some(&k.sound), &["-movflags", "-faststart"]);
    let b = std::fs::read(&tail).unwrap();
    std::fs::write(k.path("cut2.mov"), &b[..b.len() * 6 / 10]).unwrap();
    let o = k.run("qc", json!({"op": "verify", "path": k.path("cut2.mov"), "job": job}));
    fails(&o, &["opens"], &[], &[]);
    // data in the middle that says nothing
    let mut b = std::fs::read(&tail).unwrap();
    let (from, to) = (b.len() / 4, b.len() / 4 + b.len() / 8);
    b[from..to].iter_mut().enumerate().for_each(|(i, x)| *x = (i * 37 % 251) as u8);
    std::fs::write(k.path("hole.mov"), &b).unwrap();
    let o = k.run("qc", json!({"op": "verify", "path": k.path("hole.mov"), "job": job}));
    assert_eq!(o["pass"], json!(false), "{o:#}");
}
#[test]
fn faults_of_sound_are_detected() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("sound");
    let job = k.job(json!({}));
    let check = |n: &str, x: Option<&[f32]>, extra: &[&str]| -> Value { k.run("qc", json!({"op": "verify", "path": k.movie(n, &k.frames, x, extra), "job": job})) };
    // a tenth of a second late, and early
    let late: Vec<f32> = vec![0.0; 9600].into_iter().chain(k.sound[..k.sound.len() - 9600].iter().copied()).collect();
    let o = check("late.mov", Some(&late), &[]);
    fails(&o, &["av_offset"], &[], &[]);
    let c = o["checks"].as_array().unwrap().iter().find(|c| c["check"] == "av_offset").unwrap().clone();
    assert!((c["found"].as_f64().unwrap() - 0.1).abs() < 0.002, "{c}");
    let early: Vec<f32> = k.sound[7200..].iter().copied().chain(vec![0.0; 7200]).collect();
    let o = check("early.mov", Some(&early), &[]);
    fails(&o, &["av_offset"], &[], &["loudness"]);
    // ten milliseconds are nothing that anybody notices
    let near: Vec<f32> = vec![0.0; 960].into_iter().chain(k.sound[..k.sound.len() - 960].iter().copied()).collect();
    passes(&check("near.mov", Some(&near), &[]));
    // too short, too quiet, another one, none, one channel, another rate
    fails(&check("short.mov", Some(&k.sound[..SR * 2 * 8]), &[]), &["lengths"], &[], &["loudness"]);
    let quiet: Vec<f32> = k.sound.iter().map(|v| v * 0.7).collect();
    fails(&check("quiet.mov", Some(&quiet), &[]), &["loudness", "same_sound"], &[], &[]);
    fails(&check("other.mov", Some(&music(99, 10.0)), &[]), &["same_sound"], &[], &["loudness", "av_offset"]);
    fails(&check("none.mov", None, &[]), &["sound"], &[], &[]);
    fails(&check("mono.mov", Some(&k.sound), &["-ac", "1"]), &["sound_format"], &[], &["loudness"]);
    fails(&check("rate.mov", Some(&k.sound), &["-ar", "44100"]), &["sound_format"], &[], &[]);
    fails(&check("sixteen.mov", Some(&k.sound), &["-c:a", "pcm_s16le"]), &["sound_codec"], &[], &[]);
    let loud: Vec<f32> = k.sound.iter().map(|v| v * 1.5).collect();
    fails(&check("loud.mov", Some(&loud), &[]), &["loudness", "same_sound"], &[], &[]);
    // it is there, but the container says that it begins later
    let (whole, moved) = (k.path("rate.mov"), k.path("moved.mov"));
    k.movie("rate.mov", &k.frames, Some(&k.sound), &[]);
    let (w, m) = (whole.to_string_lossy().to_string(), moved.to_string_lossy().to_string());
    assert!(ffmpeg(&["-i", &w, "-itsoffset", "0.15", "-i", &w, "-map", "0:v", "-map", "1:a", "-c", "copy", "-movflags", "+faststart", "-timecode", "01:00:00:00", &m]));
    fails(&k.run("qc", json!({"op": "verify", "path": moved, "job": job})), &["starts"], &[], &["av_offset", "lengths", "timecode", "loudness"]);
    // clipped, with a hole, against itself
    let mut x = k.sound.clone();
    x[SR * 2 * 3..SR * 2 * 3 + 9600].iter_mut().for_each(|v| *v = (*v * 40.0).clamp(-1.0, 1.0));
    fails(&check("full.mov", Some(&x), &[]), &["same_sound"], &["clipping"], &["loudness"]);
    let mut x = k.sound.clone();
    x[SR * 2 * 4..SR * 2 * 7].fill(0.0);
    fails(&check("hole.mov", Some(&x), &[]), &["same_sound"], &["silence"], &["loudness"]);
    let mut x = k.sound.clone();
    x[SR * 2 * 4..SR * 2 * 6].chunks_mut(2).for_each(|f| f[1] = -f[0]);
    fails(&check("phase.mov", Some(&x), &[]), &["same_sound"], &["phase"], &["loudness"]);
    // what the timeline has too is meant: the same hole in both
    let mut p = k.sound.clone();
    p[SR * 2 * 4..SR * 2 * 7].fill(0.0);
    // (a cut in the middle of a recording has a ramp of a millisecond on both sides)
    for i in 0..SR / 1000 {
        let g = 0.5 - 0.5 * ((i as f32 + 0.5) / (SR / 1000) as f32 * std::f32::consts::PI).cos();
        for c in 0..2 {
            p[(SR * 4 - 1 - i) * 2 + c] *= g;
            p[(SR * 7 + i) * 2 + c] *= g;
        }
    }
    k.app.engine.doc.edit("hole", "", |q| {
        let s = q.active_sequence;
        let t = q.seq(s).unwrap().audio[0].id;
        let t = q.track_mut(s, t)?;
        let r = FrameRate::new(FPS as i32, 1);
        let c = t.clips[0].clone();
        // 0..100 of it stay, then 175..250
        let l = Arc::make_mut(&mut t.clips[1]);
        (l.start, l.src_in, l.dur) = (r.from_frame(175), r.from_frame(175), r.from_frame(75));
        let _ = c;
        Ok(())
    }).unwrap();
    let o = check("meant.mov", Some(&p), &[]);
    assert!(o["pass"] == true && o["faults"][0]["rule"] == "silence" && o["faults"][0]["meant"] == true, "{o:#}");
    // the loudness that was asked for
    let i = o["file"]["lufs"].as_f64().unwrap();
    let t = (i.round() as i64).clamp(-40, -5);
    let o = k.run("qc", json!({"op": "verify", "path": k.path("meant.mov"), "job": k.job(json!({"loudness_lufs": t, "true_peak": -1.0}))}));
    passes(&o);
    let o = k.run("qc", json!({"op": "verify", "path": k.path("meant.mov"), "job": k.job(json!({"loudness_lufs": t + 3, "true_peak": -1.0}))}));
    fails(&o, &["loudness", "same_sound"], &[], &[]);
    // loud enough and above its peak: the ceiling is a part of it
    let top = o["file"]["true_peak"].as_f64().unwrap();
    let o = k.run("qc", json!({"op": "verify", "path": k.path("meant.mov"), "job": k.job(json!({"loudness_lufs": t, "true_peak": (top - 2.0).round()}))}));
    fails(&o, &["loudness", "same_sound"], &[], &[]);
}
fn check_of<'a>(o: &'a Value, id: &str) -> &'a Value {
    o["checks"].as_array().unwrap().iter().find(|c| c["check"] == id).unwrap_or_else(|| panic!("{id}: {o:#}"))
}
/// Seventeen files of one timeline: two that are as they should be, and fifteen with one fault each that somebody would see or hear (QA, 2026-11-30). Each is
/// told by the check that is about it, against the job and against the timeline alone, and at its place.
#[test]
fn seventeen_files_of_a_timeline() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("seventeen");
    let job = k.job(json!({}));
    let at = |s: f64| (s * SR as f64) as usize * 2;
    let sound = |f: &dyn Fn(&mut Vec<f32>)| {
        let mut x = k.sound.clone();
        f(&mut x);
        x
    };
    let other = scene(32, 2);
    let pictures = |f: &dyn Fn(&mut Vec<Frame>)| {
        let mut v = k.frames.clone();
        f(&mut v);
        v
    };
    let (p, s) = (&k.frames, &k.sound);
    let late = |n: usize| -> Vec<f32> { vec![0.0; n].into_iter().chain(s[..s.len() - n].iter().copied()).collect() };
    let mut short = |x: &mut Vec<f32>| x.truncate(at(8.0));
    let cut = { let mut x = s.clone(); short(&mut x); x };
    type Case<'a> = (&'a str, Vec<Frame>, Vec<f32>, &'a [&'a str], &'a [&'a str], &'a [&'a str], &'a [&'a str]);
    let cases: Vec<Case> = vec![
        ("good", p.clone(), s.clone(), &[], &[], &[], &[]),
        ("near", p.clone(), late(960), &[], &[], &[], &[]),
        ("exchanged", p.clone(), sound(&|x| x.as_chunks_mut::<2>().0.iter_mut().for_each(|f| f.swap(0, 1))), &[], &["same_sound"], &[], &[]),
        ("tenth", p.clone(), sound(&|x| x[at(3.2)..at(3.3)].fill(0.0)), &[], &["same_sound"], &[], &[]),
        ("pop", p.clone(), sound(&|x| x[at(3.21)] = 0.9), &[], &["same_sound"], &[], &[]),
        ("gap", p.clone(), sound(&|x| x[at(3.2)..at(3.21)].iter_mut().step_by(2).for_each(|v| *v = 0.0)), &[], &["same_sound"], &[], &[]),
        ("one_silent", p.clone(), sound(&|x| x.iter_mut().skip(1).step_by(2).for_each(|v| *v = 0.0)), &[], &["same_sound"], &[], &["loudness"]),
        ("one_turned", p.clone(), sound(&|x| x.iter_mut().skip(1).step_by(2).for_each(|v| *v = -*v)), &[], &["same_sound"], &[], &["phase"]),
        ("volume", p.clone(), sound(&|x| x.iter_mut().for_each(|v| *v *= 0.9)), &[], &["same_sound", "loudness"], &[], &[]),
        ("late", p.clone(), late(9600), &[], &["av_offset"], &[], &[]),
        ("silent", p.clone(), vec![0.0; s.len()], &[], &["same_sound", "loudness"], &["silence"], &[]),
        ("lost", pictures(&|v| { v.remove(60); }), s.clone(), &[], &["frames", "content"], &[], &["duration", "av_offset"]),
        ("repeated", pictures(&|v| { let f = v[60].clone(); v.insert(60, f); v.remove(140); }), s.clone(), &[], &[], &["duplicate"], &["content", "av_offset"]),
        ("changed", pictures(&|v| v[100] = other[0].clone()), s.clone(), &[], &["content"], &[], &["flash"]),
        ("shift", pictures(&|v| { let f = v[0].clone(); v.insert(0, f); v.pop(); }), s.clone(), &[], &["content", "av_offset"], &[], &["duplicate"]),
        ("shorter", p[..200].to_vec(), cut, &[], &["frames", "duration"], &[], &["loudness"]),
        ("rate", p.clone(), s.clone(), &["-r", "30"], &["rate"], &[], &["frames", "duration", "lengths", "content", "timecode"]),
    ];
    assert_eq!(cases.len(), 17);
    for (n, frames, x, extra, checks, faults, may) in &cases {
        let f = k.movie(&format!("{n}.mov"), frames, Some(x), extra);
        for v in [json!({"op": "verify", "path": f, "job": job}), json!({"op": "verify", "path": f, "timeline": "V"})] {
            let o = k.run("qc", v);
            if checks.is_empty() && faults.is_empty() {
                passes(&o);
                continue;
            }
            fails(&o, checks, faults, may);
            if !checks.contains(&"same_sound") {
                continue;
            }
            // what it is, in which channel, where and how long
            let l = check_of(&o, "same_sound")["places"].as_array().unwrap().clone();
            let has = |what: &str, channel: Option<&str>, at: f64, secs: f64| l.iter().any(|p| p["what"] == what && p["channel"].as_str() == channel && (p["at"].as_f64().unwrap() - at).abs() < 0.06 && (p["seconds"].as_f64().unwrap() - secs).abs() < 0.06);
            let is = match *n {
                "exchanged" => l.iter().all(|p| p["what"] == "exchanged"),
                "tenth" => has("gone", Some("left"), 3.2, 0.1) && has("gone", Some("right"), 3.2, 0.1) && l.len() == 2,
                "pop" => has("pop", Some("left"), 3.2, 0.05) && l.len() == 1,
                "gap" => has("gap", Some("left"), 3.2, 0.05) && l.len() == 1,
                "one_silent" => l.iter().all(|p| p["what"] == "gone" && p["channel"] == "right"),
                "one_turned" => l.iter().all(|p| p["what"] == "turned" && p["channel"] == "right"),
                "volume" => l.iter().all(|p| p["what"] == "level" && (p["by"].as_f64().unwrap() + 0.915).abs() < 0.05),
                _ => l.iter().all(|p| p["what"] == "gone"),
            };
            assert!(is, "{n}: {l:#?}");
        }
    }
    // what was looked at, and what was not
    let o = k.run("qc", json!({"op": "verify", "path": k.path("good.mov"), "job": job}));
    let l = &o["looked_at"];
    assert_eq!(l["sounds"], json!([{"sound": "the mix", "channels": 2, "windows": 200, "window_ms": 50, "silent": 0, "every_sample": true}]), "{l:#}");
    assert!(l["pictures"]["decoded"] == 250 && l["pictures"]["compared"].as_i64().unwrap() >= 48 && l["not"] == json!([]), "{l:#}");
    let o = k.run("qc", json!({"op": "verify", "path": k.path("good.mov"), "timeline": "V"}));
    assert!(o["looked_at"]["not"].to_string().contains("its size and its colour tags"), "{o:#}");
    let o = k.run("qc", json!({"op": "verify", "path": k.path("good.mov")}));
    assert!(o["looked_at"]["not"].to_string().contains("neither a job nor a timeline") && o["looked_at"]["sounds"] == json!([]), "{o:#}");
    let o = k.run("qc", json!({"op": "verify", "path": k.path("rate.mov"), "job": job}));
    assert!(o["looked_at"]["not"].to_string().contains("its pictures against those of the timeline"), "{o:#}");
    // through a coder that leaves something out the sound is the same, and what is wrong is told
    let aac = |n: &str, x: &[f32]| k.run("qc", json!({"op": "verify", "path": k.movie(n, &k.frames, Some(x), &["-c:a", "aac", "-b:a", "192k"]), "timeline": "V"}));
    let o = aac("aac.mov", s);
    passes(&o);
    assert!(o["looked_at"]["sounds"][0]["every_sample"] == false && o["looked_at"]["not"].to_string().contains("pops below"), "{o:#}");
    for (n, what) in [("exchanged", "exchanged"), ("tenth", "gone"), ("pop", "pop"), ("one_silent", "gone"), ("one_turned", "turned")] {
        let o = aac(&format!("aac-{n}.mov"), &cases.iter().find(|c| c.0 == n).unwrap().2);
        fails(&o, &["same_sound"], &[], &["loudness", "phase"]);
        assert!(check_of(&o, "same_sound")["places"].as_array().unwrap().iter().any(|p| p["what"] == what), "{n}: {o:#}");
    }
}
/// A still passage in a file of a low rate, whose coder makes the same picture now better and now worse: no frame of it is said to be somewhere else (the check
/// after a delivery did, on the encoder, on f228500a). A shift that is there is told all the same, also in a film of stills, where only its cuts can tell.
#[test]
fn what_stands_still_is_in_its_place() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let still = |seed: u64, n: usize| vec![scene(seed, 1).remove(0); n];
    let film: Vec<Frame> = scene(31, 50).into_iter().chain(still(5, 100)).chain(scene(33, 60)).chain(still(8, 40)).collect();
    assert_eq!(film.len(), N);
    let k = Kit::of("still", film.clone());
    let content = |k: &Kit, n: &str, frames: &[Frame], extra: &[&str]| -> Value {
        let o = k.run("qc", json!({"op": "verify", "path": k.movie(n, frames, Some(&k.sound), extra), "timeline": "V"}));
        check_of(&o, "content").clone()
    };
    let (mut n, mut bad) = (0, vec![]);
    for rate in ["60k", "250k"] {
        for group in ["18", "250"] {
            let low = ["-qp", "-1", "-b:v", rate, "-maxrate", rate, "-bufsize", rate, "-preset", "medium", "-threads", "1", "-g", group];
            let c = content(&k, "low.mov", &film, &low);
            if c["ok"] != true {
                bad.push(format!("{rate} {group}: {c}"))
            }
            // three late: the first one four times
            let late: Vec<Frame> = vec![film[0].clone(); 3].iter().chain(&film[..N - 3]).cloned().collect();
            let c = content(&k, "late.mov", &late, &low);
            if c["ok"] != false || !c["text"].as_str().unwrap().contains("3 frames late") {
                bad.push(format!("{rate} {group}, late: {c}"))
            }
            n += 1;
        }
    }
    assert!(n == 4 && bad.is_empty(), "{n}\n{}", bad.join("\n"));
    // drawn pictures that stand (lines, shades), with and without a number that counts in a corner, as a review copy has one
    let drawn = |kind: usize, i: usize, counts: bool| -> Frame {
        let mut f = vec![128u8; W * H * 3 / 2];
        for y in 0..H {
            for x in 0..W {
                f[y * W + x] = match kind {
                    0 => (40 + x * 150 / W) as u8,
                    1 => if x % 40 < 2 || y % 30 < 2 { 210 } else { 50 },
                    _ => (30 + (x / 32) * 18 + (y * 20) / H) as u8,
                };
            }
        }
        if counts {
            for bit in (0..8).filter(|b| i >> b & 1 == 1) {
                for y in H - 16..H - 8 {
                    f[y * W + 20 + bit * 8..y * W + 26 + bit * 8].fill(230);
                }
            }
        }
        f
    };
    let mut bad = vec![];
    for counts in [false, true] {
        let film: Vec<Frame> = (0..N).map(|i| drawn([0, 1, 2, 1, 0][i / 50], i, counts)).collect();
        let k = Kit::of(if counts { "drawn-counts" } else { "drawn" }, film.clone());
        for rate in if counts { &["20k", "40k", "80k", "160k"][..] } else { &["40k"] } {
            for group in ["7", "18", "250"] {
                let low = ["-qp", "-1", "-b:v", rate, "-maxrate", rate, "-bufsize", rate, "-preset", "medium", "-threads", "1", "-g", group];
                let c = content(&k, "low.mov", &film, &low);
                if c["ok"] != true {
                    bad.push(format!("{counts} {rate} {group}: {c}"))
                }
            }
            // six late is told
            let low = ["-qp", "-1", "-b:v", rate, "-maxrate", rate, "-bufsize", rate, "-preset", "medium", "-threads", "1", "-g", "18"];
            let late: Vec<Frame> = (0..N).map(|i| film[i.saturating_sub(6)].clone()).collect();
            let c = content(&k, "late.mov", &late, &low);
            if c["ok"] != false || !c["text"].as_str().unwrap().contains("6 frames late") {
                bad.push(format!("{counts} {rate}, late: {c}"))
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // a coder whose every fifth picture is a good one (the places that are compared are five apart): the good one beside a place is more like it than what is
    // there, everywhere by the same two frames, and nothing is shifted
    let film: Vec<Frame> = (0..N).map(|i| drawn([0, 1, 2, 1, 0][i / 50], i, false)).collect();
    let coarse: Vec<Frame> = film.iter().enumerate().map(|(i, f)| {
        let mut f = f.clone();
        if i % 5 != 0 {
            for (j, v) in f[..W * H].iter_mut().enumerate() {
                let block = (j / W / 12) * 31 + (j % W) / 20 + i * 7;
                *v = (*v as i32 + [0, 14, -9, 5, -16, 11, -3][block * 2654435761 % 7]).clamp(16, 235) as u8
            }
        }
        f
    }).collect();
    let k = Kit::of("coarse", film.clone());
    let c = content(&k, "coarse.mov", &coarse, &[]);
    assert!(c["ok"] == true, "{c}");
    // a number that comes two frames late for a moment, as of a coder that has no bits for it, is no shift; from there on it is one
    let film: Vec<Frame> = (0..N).map(|i| drawn([0, 1, 2, 1, 0][i / 50], i, true)).collect();
    let k = Kit::of("number", film.clone());
    let with = |of: std::ops::Range<usize>| (0..N).map(|i| if of.contains(&i) { drawn([0, 1, 2, 1, 0][i / 50], i - 2, true) } else { film[i].clone() }).collect::<Vec<_>>();
    let c = content(&k, "one.mov", &with(107..111), &[]);
    assert!(c["ok"] == true, "{c}");
    let c = content(&k, "on.mov", &with(107..N), &[]);
    assert!(c["ok"] == false && c["text"].as_str().unwrap().contains("2 frames late"), "{c}");
    // nothing but stills: what changes is at the cuts (the timeline has one, between its two clips)
    let film: Vec<Frame> = [11u64, 12, 13, 14, 15].iter().flat_map(|s| still(*s, 50)).collect();
    // one still and no more: nothing in it says where it is, and that is told
    let one = still(11, N);
    let k = Kit::of("one", one.clone());
    let o = k.run("qc", json!({"op": "verify", "path": k.movie("one.mov", &one, Some(&k.sound), &[]), "timeline": "V"}));
    assert!(check_of(&o, "content")["ok"] == true && o["looked_at"]["not"].to_string().contains("that its pictures are in their places"), "{o:#}");
    let k = Kit::of("stills", film.clone());
    for (rate, group) in [("120k", "18"), ("500k", "40")] {
        let low = ["-qp", "-1", "-b:v", rate, "-maxrate", rate, "-bufsize", rate, "-preset", "medium", "-threads", "1", "-g", group];
        let c = content(&k, "low.mov", &film, &low);
        assert!(c["ok"] == true && c["found"]["places"] == 2, "{rate} {group}: {c}");
        for (by, word) in [(4i64, "4 frames late"), (-4, "4 frames early")] {
            let shifted: Vec<Frame> = (0..N as i64).map(|i| film[(i - by).clamp(0, N as i64 - 1) as usize].clone()).collect();
            let c = content(&k, "shifted.mov", &shifted, &low);
            assert!(c["ok"] == false && c["text"].as_str().unwrap().contains(word), "{rate} {group} {by}: {c}");
        }
    }
}
/// What Pounce writes itself passes: every kind of sound file, at other rates, of one channel, at a loudness that a limiter has to hold, through a coder that
/// leaves much out, of a mix that a hand has been at. The same files after somebody has been at them do not.
#[test]
fn what_is_rendered_passes() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("rendered");
    pn_audio::offline::write_wav(&k.path("second.wav"), SR as u32, 2, 24, &music(41, 6.0)).unwrap();
    k.app.engine.doc.edit("mix", "", |p| {
        let m = p.add_media(pn_engine::import::item(&k.path("second.wav")).unwrap());
        let mut c = Clip { id: p.new_id(), media: m, start: Time::SECOND * 2, dur: Time::SECOND * 6, ..Default::default() };
        c.audio.set_f(schemas::clip_audio(), "volume", -7.5)?;
        c.audio.set_f(schemas::clip_audio(), "pan", 0.4)?;
        let mut t = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
        t.audio.set_f(schemas::track_audio(), "pan", -0.25)?;
        let s = p.active_sequence;
        p.seq_mut(s)?.audio.push(Arc::new(t));
        Ok(())
    }).unwrap();
    let file = |n: &str, set: Value| -> (PathBuf, Value) {
        let mut s = json!({"kind": "audio_only"});
        for (x, v) in set.as_object().unwrap() {
            s[x] = v.clone()
        }
        let o = k.run("render", json!({"op": "add", "path": k.path(n), "settings": s}));
        let w = k.run("job", json!({"op": "wait", "job": o["job"], "timeout": 60}));
        assert_eq!(w["state"], "done", "{n}: {w}");
        (k.path(n), o["job"].clone())
    };
    let mut wav = None;
    for (n, set) in [
        ("a.wav", json!({"audio": "pcm16"})),
        ("b.wav", json!({"audio": "pcm24"})),
        ("c.aiff", json!({"audio": "pcm24"})),
        ("d.wav", json!({"audio": "pcm32f"})),
        ("e.m4a", json!({"audio": "alac"})),
        ("f.flac", json!({})),
        ("g.m4a", json!({"audio": "aac"})),
        ("h.m4a", json!({"audio": "aac", "audio_bitrate_kbps": 96})),
        ("i.wav", json!({"audio": "pcm24", "sample_rate": 44100})),
        ("j.wav", json!({"audio": "pcm24", "sample_rate": 96000})),
        ("k.wav", json!({"audio": "pcm24", "audio_channels": 1})),
        ("l.wav", json!({"audio": "pcm24", "loudness_lufs": -9, "true_peak": -3})),
        ("m.m4a", json!({"audio": "aac", "loudness_lufs": -14, "true_peak": -1})),
    ] {
        let (f, job) = file(n, set);
        let o = k.run("qc", json!({"op": "verify", "path": f, "job": job}));
        passes(&o);
        let l = &o["looked_at"]["sounds"][0];
        assert!(l["windows"].as_i64().unwrap() >= 200 && l["every_sample"] == !n.ends_with("m4a") || n == "e.m4a" && l["every_sample"] == true, "{n}: {l}");
        if n == "b.wav" {
            wav = Some((f, job))
        }
    }
    // a file of its own for every track: each is compared with its own
    let (_, job) = file("n.wav", json!({"audio": "pcm24", "audio_tracks": "tracks"}));
    let of = |n: &str| k.path(&format!("n - {n}.wav"));
    let verify = |f: PathBuf| k.run("qc", json!({"op": "verify", "path": f, "job": job}));
    for n in ["A1", "A2"] {
        let o = verify(of(n));
        passes(&o);
        assert_eq!(o["looked_at"]["sounds"][0]["sound"], n, "{o:#}");
    }
    std::fs::rename(of("A2"), k.path("away.wav")).unwrap();
    std::fs::copy(of("A1"), of("A2")).unwrap();
    fails(&verify(of("A2")), &["same_sound"], &[], &["loudness", "av_offset"]);
    // somebody has been at it
    let (f, job) = wav.unwrap();
    let x = {
        let a = pn_media::open_audio(&f, 0, SR as u32).unwrap();
        a.wait_ready(a.frames()).unwrap();
        let mut x = vec![0f32; a.frames() as usize * 2];
        a.read(0, &mut x);
        x
    };
    let again = |n: &str, f: &dyn Fn(&mut Vec<f32>)| {
        let mut y = x.clone();
        f(&mut y);
        pn_audio::offline::write_wav(&k.path(n), SR as u32, 2, 24, &y).unwrap();
        k.run("qc", json!({"op": "verify", "path": k.path(n), "job": job}))
    };
    passes(&again("same.wav", &|_| {}));
    let at = |s: f64| (s * SR as f64) as usize * 2;
    fails(&again("swap.wav", &|y| y.as_chunks_mut::<2>().0.iter_mut().for_each(|f| f.swap(0, 1))), &["same_sound"], &[], &[]);
    fails(&again("hole.wav", &|y| y[at(5.0)..at(5.1)].fill(0.0)), &["same_sound"], &[], &[]);
    fails(&again("pop.wav", &|y| y[at(5.0)] += 0.2), &["same_sound"], &[], &[]);
}
/// A file with several sounds has each of them compared with what it was to be, and so has a file of one track.
#[test]
fn every_sound_of_a_file_is_compared() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("sounds");
    let second = music(41, 10.0);
    pn_audio::offline::write_wav(&k.path("second.wav"), SR as u32, 2, 32, &second).unwrap();
    k.app.engine.doc.edit("second", "", |p| {
        let m = p.add_media(pn_engine::import::item(&k.path("second.wav")).unwrap());
        let c = Arc::new(Clip { id: p.new_id(), media: m, dur: Time::SECOND * 10, ..Default::default() });
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![c], ..Default::default() });
        let s = p.active_sequence;
        p.seq_mut(s)?.audio.push(t);
        Ok(())
    }).unwrap();
    let mix: Vec<f32> = k.sound.iter().zip(&second).map(|(a, b)| a + b).collect();
    let file = |n: &str, sounds: &[&[f32]]| -> PathBuf {
        let plain = k.movie("plain.mov", &k.frames, None, &[]);
        let mut a: Vec<String> = vec!["-i".into(), plain.to_string_lossy().into()];
        for (i, x) in sounds.iter().enumerate() {
            let f = k.path(&format!("{n}-{i}.wav"));
            pn_audio::offline::write_wav(&f, SR as u32, 2, 32, x).unwrap();
            a.extend(["-i".into(), f.to_string_lossy().into()]);
        }
        a.extend(["-map".into(), "0".into()]);
        (0..sounds.len()).for_each(|i| a.extend(["-map".into(), format!("{}:a", i + 1)]));
        a.extend(["-c:v", "copy", "-c:a", "pcm_s24le", "-movflags", "+faststart"].map(String::from));
        let out = k.path(n);
        a.push(out.to_string_lossy().into());
        assert!(ffmpeg(&a.iter().map(String::as_str).collect::<Vec<_>>()), "{a:?}");
        out
    };
    let on = |f: &PathBuf, job: &Value| k.run("qc", json!({"op": "verify", "path": f, "job": job}));
    let (a, b) = (&k.sound[..], &second[..]);
    let all = k.job(json!({"audio_tracks": "main_and_tracks"}));
    let good = file("good.mov", &[&mix, a, b]);
    let o = on(&good, &all);
    passes(&o);
    let names: Vec<&str> = o["looked_at"]["sounds"].as_array().unwrap().iter().map(|s| s["sound"].as_str().unwrap()).collect();
    assert_eq!(names, ["the mix", "A1", "A2"], "{o:#}");
    let o = on(&file("crossed.mov", &[&mix, b, a]), &all);
    fails(&o, &["same_sound"], &[], &[]);
    let p = check_of(&o, "same_sound")["places"].to_string();
    assert!(p.contains("\"sound\":\"A1\"") && p.contains("\"sound\":\"A2\"") && !p.contains("the mix"), "{p}");
    let mut pop = b.to_vec();
    pop[SR * 2 * 5] += 0.5;
    let o = on(&file("pop.mov", &[&mix, a, &pop]), &all);
    fails(&o, &["same_sound"], &[], &[]);
    let p = check_of(&o, "same_sound")["places"].clone();
    assert!(p.as_array().unwrap().len() == 1 && p[0]["sound"] == "A2" && p[0]["what"] == "pop", "{p}");
    fails(&on(&file("two.mov", &[&mix, a]), &all), &["streams"], &[], &[]);
    // the tracks alone, and one track alone
    let tracks = k.job(json!({"audio_tracks": "tracks"}));
    passes(&on(&file("tracks.mov", &[a, b]), &tracks));
    fails(&on(&file("tracks2.mov", &[&mix, b]), &tracks), &["same_sound"], &[], &["loudness"]);
    let t = k.app.project().active().unwrap().audio[1].id;
    let one = k.job(json!({"kind": "audio_only", "audio_of": format!("track:{t}")}));
    let wav = |n: &str, x: &[f32]| { pn_audio::offline::write_wav(&k.path(n), SR as u32, 2, 24, x).unwrap(); k.path(n) };
    passes(&on(&wav("b.wav", b), &one));
    fails(&on(&wav("a.wav", a), &one), &["same_sound"], &[], &["loudness"]);
    // of a timeline alone the first is compared, and that there are others is said
    let o = k.run("qc", json!({"op": "verify", "path": good, "timeline": "V"}));
    passes(&o);
    assert!(o["looked_at"]["not"].to_string().contains("2 more sounds"), "{o:#}");
}
/// The subtitle tracks of a file against those of the timeline (sub-deliver): as many, in their languages, with every text at its time, as what was asked for.
#[test]
fn faults_of_subtitles_are_detected() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("subs");
    k.run("subtitle", json!({"op": "add_many", "items": [{"text": "one", "start": 1.0, "end": 2.0}, {"text": "two\nlines", "start": 4.0, "end": 6.0}]}));
    k.run("track", json!({"op": "add", "kind": "subtitle"}));
    k.run("subtitle", json!({"op": "add", "text": "eins", "at": 1.0, "dur": "1s", "track": "S2"}));
    k.run("subtitle", json!({"op": "language", "track": "S1", "language": "en"}));
    k.run("subtitle", json!({"op": "language", "track": "S2", "language": "de"}));
    let job = k.job(json!({"embed_subtitles": true, "burn_subtitles": false}));
    let plain = k.movie("plain.mov", &k.frames, Some(&k.sound), &[]);
    let srt = |v: &[(f64, f64, &str)]| -> String {
        let t = |s: f64| format!("{:02}:{:02}:{:02},{:03}", (s / 3600.0) as u32, (s / 60.0) as u32 % 60, s as u32 % 60, (s * 1000.0).round() as u32 % 1000);
        v.iter().enumerate().map(|(i, c)| format!("{}\n{} --> {}\n{}\n\n", i + 1, t(c.0), t(c.1), c.2)).collect()
    };
    let en = [(1.0, 2.0, "one"), (4.0, 6.0, "two\nlines")];
    let de = [(1.0, 2.0, "eins")];
    let n = std::cell::Cell::new(0);
    let file = |tracks: &[(&str, &[(f64, f64, &str)])]| -> PathBuf {
        n.set(n.get() + 1);
        let out = k.path(&format!("subs{}.mov", n.get()));
        let mut a: Vec<String> = vec!["-i".into(), plain.to_string_lossy().into()];
        for (i, t) in tracks.iter().enumerate() {
            let f = k.path(&format!("{i}.srt"));
            std::fs::write(&f, srt(t.1)).unwrap();
            a.extend(["-i".into(), f.to_string_lossy().into()]);
        }
        a.extend(["-map", "0:v", "-map", "0:a", "-map", "0:d?"].map(String::from));
        for (i, t) in tracks.iter().enumerate() {
            a.extend(["-map".into(), format!("{}", i + 1), format!("-metadata:s:s:{i}"), format!("language={}", t.0)]);
        }
        a.extend(["-c:v", "copy", "-c:a", "copy", "-c:s", "mov_text", "-movflags", "+faststart"].map(String::from));
        a.push(out.to_string_lossy().into());
        assert!(ffmpeg(&a.iter().map(String::as_str).collect::<Vec<_>>()), "{a:?}");
        out
    };
    let check = |p: &PathBuf, job: &Value| k.run("qc", json!({"op": "verify", "path": p, "job": job}));
    let said = |o: &Value| o["checks"].as_array().unwrap().iter().find(|c| c["check"] == "subtitles").unwrap()["text"].as_str().unwrap().to_string();
    let good = file(&[("eng", &en), ("ger", &de)]);
    let o = check(&good, &job);
    passes(&o);
    assert!(said(&o).contains("2 of them"), "{o:#}");
    // a job that asks for none says nothing of them
    let o = check(&plain, &k.job(json!({})));
    assert!(o["checks"].as_array().unwrap().iter().all(|c| c["check"] != "subtitles"));
    // (several faults of a file are told together)
    let late = [(1.0, 2.0, "one"), (4.2, 6.0, "two\nlines")];
    let ends = [(1.0, 1.5, "eins")];
    let other = [(1.0, 2.0, "one"), (4.0, 6.0, "two line")];
    let more = [(1.0, 2.0, "eins"), (7.0, 8.0, "zwei")];
    let short = [(1.0, 2.0, "one")];
    for (f, why) in [
        (file(&[("eng", &en)]), &["track 2 (de) is not in it"][..]),
        (file(&[("ger", &de), ("eng", &en)]), &["track 1 is in", "track 2 is in eng", "'eins' at 1.00 s where 'one' at 1.00 s"]),
        (file(&[("eng", &late), ("ger", &ends), ("fre", &de)]), &["4.20 s", "track 2: 'eins' at 1.00 s where 'eins'", "1 more"]),
        (file(&[("eng", &other), ("ger", &more)]), &["two line' at 4.00 s where 'two / lines'", "track 2: 'zwei' at 7.00 s where nothing"]),
        (file(&[("eng", &short), ("ger", &de)]), &["track 1: nothing where 'two / lines'"]),
    ] {
        let o = check(&f, &job);
        fails(&o, &["subtitles"], &[], &[]);
        for w in why {
            assert!(said(&o).contains(w), "{w}: {}", said(&o));
        }
    }
    // as WebVTT: that is of MP4 files, and not what this is
    let set = json!({"codec": "h264", "audio": "pcm24", "embed_as": "webvtt"});
    let e = k.call("render", json!({"op": "validate", "path": k.path("x.mov"), "settings": set})).unwrap_err();
    assert!(e.contains("WebVTT tracks are of MP4"), "{e}");
    k.run("render", json!({"op": "validate", "path": k.path("x.mp4"), "settings": {"codec": "h264", "embed_as": "webvtt"}}));
    for (s, why) in [(json!({"embed_as": "webvtt", "embed_subtitles": false}), "embed_subtitles is off"), (json!({"embed_as": "webvtt", "kind": "still"}), "only a movie"), (json!({"embed_as": "srt"}), "timed_text")] {
        let e = k.call("render", json!({"op": "validate", "path": k.path("x.mp4"), "settings": s})).unwrap_err();
        assert!(e.contains(why), "{s}: {e}");
    }
    let vtt = k.run("render", json!({"op": "add", "path": k.path("vtt.mp4"), "settings": {"codec": "h264", "embed_as": "webvtt", "burn_subtitles": false}, "start": false}))["job"].clone();
    let g = k.run("param_get", json!({"target": vtt, "params": ["embed_subtitles", "embed_as"], "all": true})).to_string();
    assert!(g.contains("\"value\":\"webvtt\"") && g.contains("\"value\":true"), "{g}");
    let o = check(&good, &vtt);
    assert!(said(&o).contains("track 1 is timed text") && said(&o).contains("track 2 is timed text"), "{}", said(&o));
}
/// The limits of what a file may be: a fifth above the bit rate that was asked for is taken and two fifths are not, and what was to be all intra is.
#[test]
fn how_a_file_is_coded() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("coded");
    let (long, intra) = (k.movie("long.mov", &k.frames, Some(&k.sound), &[]), k.movie("intra.mov", &k.frames, Some(&k.sound), &["-g", "1"]));
    let o = k.run("qc", json!({"op": "verify", "path": long, "job": k.job(json!({"bitrate_mbps": 500}))}));
    let is = o["checks"].as_array().unwrap().iter().find(|c| c["check"] == "bit_rate").unwrap()["found"].as_f64().unwrap();
    passes(&o);
    passes(&k.run("qc", json!({"op": "verify", "path": long, "job": k.job(json!({"bitrate_mbps": is / 1.2}))})));
    fails(&k.run("qc", json!({"op": "verify", "path": long, "job": k.job(json!({"bitrate_mbps": is / 1.4}))})), &["bit_rate"], &[], &[]);
    let job = k.job(json!({"all_intra": true}));
    passes(&k.run("qc", json!({"op": "verify", "path": intra, "job": job})));
    fails(&k.run("qc", json!({"op": "verify", "path": long, "job": job})), &["codec"], &[], &[]);
}
/// A picture that the timeline shows again is meant to be shown again; one that the file alone shows again is a fault.
#[test]
fn what_the_timeline_repeats_is_meant() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let mut v = scene(31, N);
    v[60] = v[59].clone();
    let k = Kit::of("repeats", v.clone());
    let job = k.job(json!({}));
    let o = k.run("qc", json!({"op": "verify", "path": k.movie("same.mov", &v, Some(&k.sound), &[]), "job": job}));
    let dup: Vec<&Value> = o["faults"].as_array().unwrap().iter().filter(|f| f["rule"] == "duplicate").collect();
    assert!(dup.len() == 1 && dup[0]["meant"] == true && o["pass"] == true, "{o:#}");
    v[180] = v[179].clone();
    let o = k.run("qc", json!({"op": "verify", "path": k.movie("more.mov", &v, Some(&k.sound), &[]), "job": job}));
    fails(&o, &[], &["duplicate"], &["content"]);
}
/// Content of a file that a job would write with these settings, made by the pictures of a sequence (PNG) and coded by another program.
fn as_written(k: &Kit, n: &str, set: &Value) -> PathBuf {
    let d = k.path(n);
    std::fs::create_dir_all(&d).unwrap();
    let mut s = set.clone();
    s["kind"] = json!("image_sequence");
    s["image_format"] = json!("png8");
    let j = k.run("render", json!({"op": "add", "path": d.join("f.png"), "settings": s, "from": "2s", "to": "3s", "start": true}))["job"].clone();
    let o = k.run("job", json!({"op": "wait", "job": j, "timeout": 120}));
    assert_eq!(o["state"], "done", "{n}: {o}");
    let f = k.path(&format!("{n}.mov"));
    let list = std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "png")).count();
    assert_eq!(list, 25, "{n}");
    let pattern = d.join("*.png").to_string_lossy().into_owned();
    let says = "scale=out_color_matrix=bt709:out_range=tv,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709";
    let ok = ffmpeg(&[
        "-framerate", "25", "-pattern_type", "glob", "-i", &pattern, "-vf", says, "-c:v", "libx264", "-threads", "2", "-preset", "ultrafast", "-qp", "8", "-pix_fmt", "yuv420p", "-timecode", "01:00:02:00", "-movflags", "+faststart",
        f.to_str().unwrap(),
    ]);
    assert!(ok, "{n}");
    f
}
/// What a job makes of its pictures is what its file was to show: cut edges, bars, another shape, what is burned in and what is left out. A file that was
/// framed otherwise is another one.
#[test]
fn a_file_is_compared_with_what_its_job_frames_and_burns_in() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = Kit::new("framed");
    for (at, t) in [("2s", "A caption that lies over the picture"), ("2.5s", "and another one")] {
        k.run("subtitle", json!({"op": "add", "text": t, "at": at, "dur": 0.5}));
    }
    let burns = [
        ("plain", json!({"burn_subtitles": false})),
        ("captions", json!({"burn_subtitles": true})),
        ("marks", json!({"burn_subtitles": false, "burn_timecode": true, "burn_top_left": "{project} {clip}", "burn_bottom_right": "DRAFT", "burn_size": 90})),
    ];
    let content = |o: &Value| o["checks"].as_array().unwrap().iter().find(|c| c["check"] == "content").unwrap_or_else(|| panic!("{o:#}")).clone();
    let verify = |f: &PathBuf, set: &Value| {
        let mut s = set.clone();
        s["codec"] = json!("h264");
        s["audio"] = json!("none");
        let n = k.app.project().queue.len();
        let j = k.run("render", json!({"op": "add", "path": k.path(&format!("job{n}.mov")), "settings": s, "from": "2s", "to": "3s", "start": false}))["job"].clone();
        k.run("qc", json!({"op": "verify", "path": f, "job": j}))
    };
    let mut files: Vec<(String, Value, PathBuf)> = vec![];
    let mut bad = vec![];
    for (w, h) in [(320, 180), (180, 320), (240, 240), (192, 240), (480, 180)] {
        for fit in ["fit", "fill", "stretch", "inside"] {
            for (b, burn) in &burns {
                // (the shape of the timeline is framed by nothing: once is enough)
                if (w, h) == (320, 180) && fit != "fit" {
                    continue;
                }
                let mut set = burn.clone();
                (set["width"], set["height"], set["fit"]) = (json!(w), json!(h), json!(fit));
                let n = format!("{w}x{h} {fit} {b}");
                let f = as_written(&k, &n, &set);
                let o = verify(&f, &set);
                let c = content(&o);
                bad.extend((c["ok"] != true).then(|| format!("{n}: {}", c["text"])));
                let faults: Vec<&Value> = o["faults"].as_array().unwrap().iter().filter(|f| f["meant"] != true).collect();
                assert!(faults.is_empty(), "{n}: {faults:?}");
                let size = o["checks"].as_array().unwrap().iter().find(|c| c["check"] == "size").unwrap().clone();
                assert_eq!(size["ok"], true, "{n}: {size}");
                files.push((n, set, f));
            }
        }
    }
    assert!(bad.is_empty(), "{} of {} are not seen to be what they are:\n{}", bad.len(), files.len(), bad.join("\n"));
    // the same file against a job that frames otherwise: edges that were cut, or bars, where the other way was asked for
    for (n, set, f) in files.iter().filter(|x| x.0.ends_with("plain") && x.0.starts_with("180x320") && !x.0.contains("inside")) {
        for fit in ["fit", "fill", "stretch"].iter().filter(|x| set["fit"] != **x) {
            let mut other = set.clone();
            other["fit"] = json!(fit);
            let c = content(&verify(f, &other));
            assert!(c["ok"] == false, "{n} passes for a job with {fit}: {c}");
        }
    }
}
