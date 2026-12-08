//! fast-replay: three cameras whose files are still being written (a thread appends to transport streams), one multicam timeline of them; moments are marked while they record, and
//! become slow-motion clips of every angle with a stinger over each cut.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FRAMES: i64 = 300;
/// What a camera has recorded when it is done: 12 s.
fn feed(n: usize) -> Option<PathBuf> {
    let src = format!("testsrc2=size=160x90:rate=25,hue=h={},trim=end_frame={FRAMES}", n * 90);
    fixture(&format!("replay-feed-{n}.ts"), &["-f", "lavfi", "-i", &src, "-c:v", "libx264", "-preset", "ultrafast", "-g", "10", "-pix_fmt", "yuv420p", "-f", "mpegts"])
}
/// One second, half of it seen through.
fn stinger() -> Option<PathBuf> {
    fixture("replay-stinger.mov", &["-f", "lavfi", "-i", "color=yellow@0.5:size=160x90:rate=25,format=rgba,trim=end_frame=25", "-f", "lavfi", "-i", "sine=900:d=1:r=48000", "-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le", "-c:a", "pcm_s16le"])
}
struct Game {
    k: Kit,
    feeds: Vec<(PathBuf, Vec<u8>)>,
    media: Vec<String>,
    cams: String,
}
/// The second camera was started a second later, the third one half a second.
const OFFSETS: [f64; 3] = [0.0, 1.0, 0.5];
impl Game {
    /// `part` of each file is written.
    fn new(name: &str, part: f64) -> Option<Game> {
        let k = empty(name);
        k.ok("project", json!({"op": "new", "name": "Game", "rate": "25", "size": [160, 90], "path": k.dir.join("Game.pounce")}));
        let mut feeds = vec![];
        let mut media = vec![];
        for i in 0..3 {
            let b = std::fs::read(feed(i)?).unwrap();
            let f = k.dir.join(format!("CAM{}.ts", i + 1));
            std::fs::write(&f, &b[..(b.len() as f64 * part) as usize]).unwrap();
            media.push(k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string());
            feeds.push((f, b))
        }
        if part < 1.0 {
            k.ok("media_set", json!({"op": "set", "ids": media, "values": {"growing": true}}));
        }
        k.app.engine.doc.watch_media();
        let o = k.ok("multicam", json!({"op": "create", "media": media, "method": "offset", "offsets": OFFSETS, "name": "Cameras", "names": "file", "place": false}));
        let cams = o["multicam"].as_str().or(o["timeline"].as_str()).map(str::to_string).unwrap_or_else(|| format!("timeline:{}", k.p().sequences.values().find(|s| s.multicam).unwrap().id));
        Some(Game { k, feeds, media, cams })
    }
    /// The cameras go on, piece by piece and cut anywhere, until so much is written.
    fn records(&self, to: f64) {
        let l: Vec<(PathBuf, Vec<u8>, usize)> = self.feeds.iter().map(|(f, b)| (f.clone(), b.clone(), (b.len() as f64 * to) as usize)).collect();
        std::thread::spawn(move || {
            for (f, b, to) in l {
                use std::io::Write;
                let mut o = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
                let mut at = o.metadata().unwrap().len() as usize;
                while at < to {
                    let n = (at + 50_011).min(to);
                    o.write_all(&b[at..n]).unwrap();
                    at = n
                }
            }
        })
        .join()
        .unwrap();
        // (what is added is seen within two seconds; on a busy Mac a little later)
        let t = Instant::now();
        let want = FRAMES as f64 / 25.0 * to;
        while self.media.iter().any(|m| self.long(m) < want - 1.5) {
            assert!(t.elapsed() < Duration::from_secs(30), "{:?} of {want}", self.media.iter().map(|m| self.long(m)).collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(50))
        }
    }
    fn long(&self, m: &str) -> f64 {
        self.k.p().media.values().find(|x| format!("media:{}", x.id) == m).unwrap().info.duration.secs()
    }
    fn cams(&self) -> SequenceRef {
        self.k.p().sequences.values().find(|s| s.multicam).unwrap().clone()
    }
    fn timeline(&self, name: &str) -> SequenceRef {
        self.k.p().sequences.values().find(|s| s.name == name).unwrap().clone()
    }
}
fn frames(s: &Sequence, t: Time) -> i64 {
    s.rate.to_frame_round(t)
}
/// (first frame, frames, frame of the recording that it begins with, name)
fn row(s: &Sequence, t: usize) -> Vec<(i64, i64, i64, String)> {
    s.video[t].clips.iter().map(|c| (frames(s, c.start), frames(s, c.dur), frames(s, c.src_in), c.name.clone())).collect()
}
#[test]
fn marks_of_cameras_that_still_record_become_replays() {
    let Some(g) = Game::new("replay-live", 0.4) else { return };
    let Some(st) = stinger() else { return };
    let k = &g.k;
    // the cameras have come to some five seconds
    g.records(0.5);
    let o = k.ok("capture", json!({"op": "mark", "name": "Goal"}));
    let s = g.cams();
    let m = &s.markers[0];
    let edge = g.media.iter().zip(OFFSETS).map(|(m, o)| g.long(m) + o).fold(0.0, f64::max);
    assert!((m.t.secs() - edge).abs() < 0.1 && m.keywords == ["replay"] && m.name == "Goal" && o["marker"] == m.id, "{o}: {} of {edge}", m.t.secs());
    // two seconds ago
    k.ok("capture", json!({"op": "mark", "back": 2}));
    let t = g.cams().markers[0].t.secs();
    assert!((t - (edge - 2.0)).abs() < 0.1, "{t}");
    k.ok("history", json!({"op": "undo"}));
    // at once: what is not recorded yet is said, and the clip is as long as what there is
    let o = k.ok("capture", json!({"op": "replay", "before": 2, "after": 2, "transition": "none"}));
    let first = &o["replays"][0]["clips"];
    assert!(first.as_array().unwrap().iter().all(|c| c["not_recorded_s"].as_f64().unwrap() > 1.0) && o["note"].as_str().unwrap().contains("made again later"), "{o}");
    k.ok("history", json!({"op": "undo"}));
    assert!(k.p().sequences.values().all(|s| s.name != "Replays"), "one step");
    // the game goes on; what was marked is recorded now, by those cameras that were running (the multicam timeline is as long as it was when it was made)
    g.records(1.0);
    let st = k.ok("media_import", json!({"paths": [st]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let at = g.cams().markers[0].t;
    let o = k.ok("capture", json!({"op": "replay", "before": 2, "after": 2, "speed": 50, "stinger": st}));
    assert_eq!(o["replays"][0]["clips"].as_array().unwrap().iter().map(|c| (c["angle"].as_str().unwrap().contains("CAM"), c["not_recorded_s"].is_null())).collect::<Vec<_>>(), [(true, true); 3], "{o}");
    let r = g.timeline("Replays");
    let t = frames(&r, at);
    let v = row(&r, 0);
    // three angles, one after the other: four seconds each at half the speed, from two seconds before the moment, each by its own clock
    let want: Vec<(i64, i64, i64)> = (0..3).map(|i| (i * 200, 200, t - 50 - (OFFSETS[i as usize] * 25.0) as i64)).collect();
    assert_eq!(v.iter().map(|x| (x.0, x.1, x.2)).collect::<Vec<_>>(), want, "{v:?}");
    assert!(v.iter().all(|x| x.3.starts_with("Goal · ")) && r.video[0].clips.iter().all(|c| c.speed == 0.5 && c.retime == RetimeMode::OpticalFlow), "{v:?}");
    // the stinger lies with its middle over every cut, and half of it at the beginning and at the end; it is heard
    assert_eq!(row(&r, 1).iter().map(|x| (x.0, x.1, x.2)).collect::<Vec<_>>(), [(0, 12, 13), (188, 25, 0), (388, 25, 0), (588, 25, 0)].map(|x: (i64, i64, i64)| x), "{:?}", row(&r, 1));
    assert!(r.audio[0].clips.len() == 4 && o["over_cuts"] == 4, "{o}");
    assert!(validate::validate(&k.p()).is_empty());
    // the pictures are those of the moment: frame 250 of the replay is the second camera, 25 frames of it after its beginning
    let shown = |s: &SequenceRef, f: i64| pn_gpu::autorelease(|| k.app.engine.render_frame(s, s.rate.from_frame(f), &pn_render::RenderOpts::new(160, 90)).unwrap().px);
    k.ok("timeline", json!({"op": "create", "name": "Plain", "rate": "25", "size": [160, 90]}));
    k.ok("place", json!({"source": {"media": g.media[1]}, "mode": "append", "timeline": "Plain"}));
    let plain = g.timeline("Plain");
    let (a, b) = (shown(&r, 250), shown(&plain, want[1].2 + 25));
    let off = |a: &[[f32; 4]], b: &[[f32; 4]]| a.iter().zip(b).map(|(x, y)| (0..3).map(|c| (x[c] - y[c]).abs()).fold(0.0, f32::max)).sum::<f32>() / a.len() as f32;
    let other = shown(&plain, want[1].2 + 60);
    assert!(off(&a, &b) < 0.01 && off(&a, &other) > 0.02, "{} {}", off(&a, &b), off(&a, &other));
    // under the stinger both are seen: it is half transparent
    let (cut, bare) = (shown(&r, 395), shown(&g.timeline("Plain"), 0));
    assert!(off(&cut, &bare) > 0.0 && cut.iter().any(|p| p[0] > 0.05), "something is seen");
    // another moment goes behind: by a time, two angles by name, with a transition
    let names: Vec<String> = (0..3).map(|i| edit::angle_name(&g.cams(), i).to_string()).collect();
    let o = k.ok("capture", json!({"op": "replay", "marks": ["100f"], "angles": [names[2], 0], "before": 1, "after": 1, "speed": 25, "transition": "push"}));
    let r = g.timeline("Replays");
    let v = row(&r, 0);
    assert_eq!(v[3..].iter().map(|x| (x.0, x.1, x.2)).collect::<Vec<_>>(), [(600, 200, 100 - 25 - 12), (800, 200, 75)].map(|x: (i64, i64, i64)| x), "{v:?} {o}");
    let tr = &r.video[0].clips[4].head;
    assert_eq!(tr.as_ref().map(|t| t.kind.as_str()), Some("push"), "{o}");
    // it looks as the angle does
    let cam = g.cams();
    let of = &cam.video[0].clips[0];
    k.ok("param_set", json!({"target": format!("clip:{}", of.id), "values": {"opacity": 40}, "timeline": format!("timeline:{}", cam.id)}));
    k.ok("grade", json!({"op": "cdl_set", "clips": [format!("clip:{}", of.id)], "slope": [1.2, 1.1, 1.0], "timeline": format!("timeline:{}", cam.id)}));
    k.ok("capture", json!({"op": "replay", "marks": ["100f", "110f"], "angles": [0], "before": 1, "after": 1, "name": "Look"}));
    let of = g.cams().video[0].clips[0].clone();
    let nodes = |c: &Clip| c.grade.iter().flat_map(|g| &g.nodes).map(|n| n.params.clone()).collect::<Vec<_>>();
    for made in &g.timeline("Look").video[0].clips {
        assert!(made.video == of.video && nodes(made) == nodes(&of) && !nodes(&of).is_empty() && made.video != Clip::default().video && made.by_ai == of.by_ai, "{made:?}");
    }
    assert!(g.timeline("Look").video[0].clips.len() == 2 && validate::validate(&k.p()).is_empty());
    // a moment that a camera was not running at is shown by the others
    let o = k.ok("capture", json!({"op": "replay", "marks": [0.2], "before": 0.2, "after": 1, "name": "Start"}));
    assert_eq!(o["replays"][0]["clips"].as_array().unwrap().len(), 1, "{o}");
    let o = k.ok("capture", json!({"op": "replay", "marks": [0.2, 500], "before": 0.2, "after": 1, "name": "Start"}));
    assert_eq!(o["missed"].as_array().unwrap().len(), 1, "{o}");
}
#[test]
fn what_cannot_be_done_is_said() {
    let k = empty("replay-none");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [160, 90]}));
    for op in ["mark", "replay"] {
        assert!(k.no("capture", json!({"op": op})).contains("there is no multicam timeline"), "{op}");
    }
    let Some(g) = Game::new("replay-faults", 1.0) else { return };
    let k = &g.k;
    assert!(k.no("capture", json!({"op": "replay"})).contains("nothing is marked on 'Cameras'"));
    k.ok("capture", json!({"op": "mark", "at": 5}));
    let before = serde_json::to_string(&*k.p()).unwrap();
    for (a, says) in [
        (json!({"op": "replay", "speed": 3}), "speed"),
        (json!({"op": "replay", "before": 99}), "before"),
        (json!({"op": "replay", "clip": "clip:99999"}), "99999"),
        (json!({"op": "mark", "clip": "clip:99999"}), "99999"),
        (json!({"op": "replay", "angles": [7]}), "no angle 7"),
        (json!({"op": "replay", "marks": ["marker:99999"]}), "no marker"),
        (json!({"op": "replay", "marks": ["nonsense"]}), "neither a marker"),
        (json!({"op": "replay", "stinger": "media:99999"}), "there is no media"),
        (json!({"op": "replay", "transition": "nonsense"}), "is none"),
        (json!({"op": "replay", "marks": [900]}), "none of the 1 moments is recorded"),
        (json!({"op": "mark", "at": 900}), "after what the cameras have recorded"),
        (json!({"op": "mark", "back": -1}), "back"),
    ] {
        let e = k.no("capture", a.clone());
        assert!(e.contains(says), "{a}: {e}");
    }
    let d = k.ok("capture", json!({"op": "replay", "dry_run": true}));
    assert_eq!(d["dry_run"], true);
    assert_eq!(serde_json::to_string(&*k.p()).unwrap(), before);
    let _: (&Value, &Path) = (&d, &k.dir);
    // an agent builds them as a person does: nothing is recorded by it, and nothing goes on air
    k.ok("capture", json!({"op": "replay"}));
    assert_eq!(g.timeline("Replays").video[0].clips.len(), 3);
    let _ = &g.cams;
}
