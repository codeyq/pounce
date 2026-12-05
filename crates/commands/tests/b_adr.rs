//! aud-adr by command: cues are markers of the timeline with who speaks them; they are listed in order with their takes and ratings, made of subtitles,
//! written to and read from a list of markers, and recorded over their range, sample exact, after three beeps.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48000;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// A timeline of 25 frames with a picture track, two tracks of sound with nothing on them and a track of subtitles.
fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("pn-b-adr-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    p.path = dir.join("adr.pounce").to_string_lossy().into_owned();
    let v = Arc::new(Track { id: 10, kind: TrackKind::Video, ..Default::default() });
    let audio = (0..2).map(|k| Arc::new(Track { id: 20 + k, kind: TrackKind::Audio, ..Default::default() })).collect();
    p.active_sequence = p.add_sequence(Sequence {
        name: "T".into(),
        rate: FrameRate::new(25, 1),
        width: 1920,
        height: 1080,
        video: vec![v],
        audio,
        ..Default::default()
    });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let app = App::new(e);
    // (what is asked here is not whether the person lets an agent record: b_listen)
    app.allow("record").unwrap();
    Rig { app, dir }
}
impl Rig {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    #[track_caller]
    fn refused(&self, tool: &str, v: Value) -> String {
        match self.call(tool, v.clone()) {
            Ok(o) => panic!("{tool} {v} was taken: {o}"),
            Err(e) => e,
        }
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
}

#[test]
fn cues_are_markers_with_who_speaks_them() {
    let r = rig("cues");
    let add = |at: &str, n: &str, line: &str, who: &str| {
        r.run("marker", json!({"op": "add", "at": at, "dur": "2s", "name": n, "note": line, "role": "cue", "character": who}))["id"].clone()
    };
    // out of order: listed by time
    let b = add("10s", "2", "Out.", "BEN");
    let a = add("4s", "1", "Where were you?", "ANNA");
    let c = r.run("audio_record", json!({"op": "cues"}));
    let list = c["cues"].as_array().unwrap();
    assert_eq!(list.iter().map(|x| x["number"].as_str().unwrap()).collect::<Vec<_>>(), ["1", "2"], "{c}");
    assert_eq!(
        (list[0]["character"].as_str(), list[0]["line"].as_str(), list[0]["from"]["tc"].as_str()),
        (Some("ANNA"), Some("Where were you?"), Some("00:00:04:00")),
        "{c}"
    );
    assert_eq!(c["characters"], json!(["ANNA", "BEN"]));
    // of one character
    let only = r.run("audio_record", json!({"op": "cues", "character": "BEN"}));
    assert_eq!(only["cues"].as_array().unwrap().len(), 1);
    // who speaks it changes; a marker that is no cue has nobody
    r.run("marker", json!({"op": "set", "id": a, "character": "ANNE"}));
    assert_eq!(r.run("audio_record", json!({"op": "cues", "character": "ANNE"}))["cues"].as_array().unwrap().len(), 1);
    let m = r.run("marker", json!({"op": "add", "at": "1s"}))["id"].clone();
    assert!(r.refused("marker", json!({"op": "set", "id": m, "character": "X"})).contains("role=cue makes it one"));
    // no longer a cue
    r.run("marker", json!({"op": "set", "id": b, "role": "none"}));
    assert_eq!(r.run("audio_record", json!({"op": "cues"}))["cues"].as_array().unwrap().len(), 1);
    assert!(r.refused("audio_record", json!({"op": "start", "track": "A1", "marker": m})).contains("is no cue"));
}

#[test]
fn cues_come_of_subtitles_and_go_to_lists() {
    let r = rig("subs");
    r.run("subtitle", json!({"op": "add_many", "items": [{"start": "1s", "end": "3s", "text": "ANNA: Where were you?"}, {"start": "5s", "end": "6s", "text": "Out."}, {"start": "8s", "end": "9s", "text": "安娜：你去哪儿了？"}]}));
    let o = r.run("audio_record", json!({"op": "cues_from", "track": "S1"}));
    assert_eq!(o["cues"].as_array().unwrap().len(), 3, "{o}");
    // (they are told apart from other markers at a glance)
    assert!(r.seq().markers.iter().all(|m| m.cue.is_some() && m.color == LabelColor::Yellow));
    let c = r.run("audio_record", json!({"op": "cues"}));
    let list = c["cues"].as_array().unwrap();
    let got: Vec<(&str, &str, &str)> =
        list.iter().map(|x| (x["number"].as_str().unwrap(), x["character"].as_str().unwrap(), x["line"].as_str().unwrap())).collect();
    assert_eq!(got, [("1", "ANNA", "Where were you?"), ("2", "", "Out."), ("3", "安娜", "你去哪儿了？")], "{c}");
    assert_eq!((list[0]["from"]["tc"].as_str(), list[0]["to"]["tc"].as_str()), (Some("00:00:01:00"), Some("00:00:03:00")));
    // again: nothing twice
    let o = r.run("audio_record", json!({"op": "cues_from", "track": "S1"}));
    assert_eq!((o["cues"].as_array().unwrap().len(), o["there_already"].as_u64()), (0, Some(3)), "{o}");
    assert!(r.refused("audio_record", json!({"op": "cues_from", "track": "A1"})).contains("no track of subtitles"));
    // a list of markers with who speaks, and back on another timeline
    let f = r.dir.join("cues.csv");
    r.run("interchange", json!({"op": "export", "format": "marker_csv", "path": f}));
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(text.lines().next().unwrap().ends_with("Character") && text.contains("ANNA") && text.contains("安娜"), "{text}");
    r.run("timeline", json!({"op": "create", "name": "Other"}));
    r.run("interchange", json!({"op": "import", "path": f, "kind": "marker_csv"}));
    let back = r.run("audio_record", json!({"op": "cues"}));
    let again: Vec<(&str, &str, &str)> = back["cues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["number"].as_str().unwrap(), x["character"].as_str().unwrap(), x["line"].as_str().unwrap()))
        .collect();
    assert_eq!(again, got, "{back}");
}

/// A cue is recorded over its range: the take begins at the sample where the cue begins, is listed under it, rated, and makes it done.
#[test]
fn a_cue_is_recorded_rated_and_done() {
    let r = rig("take");
    let cue = r.run("marker", json!({"op": "add", "at": "2s", "dur": "1s", "name": "7", "note": "Again.", "role": "cue", "character": "ANNA"}))["id"].clone();
    let f = pn_audio::record::Fake::new(1, 48000.0);
    r.app.engine.voice.set_fake(Some(f.clone()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let h = {
        let (f, s) = (f.clone(), stop.clone());
        std::thread::spawn(move || {
            // as many frames as the clock says, however late the thread wakes
            let (t0, mut sent) = (std::time::Instant::now(), 0usize);
            while !s.load(std::sync::atomic::Ordering::Acquire) {
                let due = (t0.elapsed().as_secs_f64() * 48000.0) as usize;
                while sent + 480 <= due {
                    f.push(&[0.1; 480], pn_audio::record::Recorder::now());
                    sent += 480;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        })
    };
    assert!(r.refused("audio_record", json!({"op": "start", "track": "A1", "marker": cue, "at": "1s"})).contains("own range"));
    // as cues have it: three beeps a second apart, the streamer over them
    r.run("audio_record", json!({"op": "start", "track": "A1", "marker": cue}));
    let st = r.run("audio_record", json!({"op": "state"}));
    assert_eq!((st["beats_left"].as_u64(), st["streamer_s"].as_f64()), (Some(3), Some(3.0)), "{st}");
    r.run("audio_record", json!({"op": "cancel"}));
    let t0 = std::time::Instant::now();
    while r.app.engine.voice.busy() && t0.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let o = r.run("audio_record", json!({"op": "start", "track": "A1", "marker": cue, "preroll": 0.4, "count": 2, "beat": 0.2}));
    assert_eq!(
        (o["at"]["tc"].as_str(), o["until"]["tc"].as_str(), o["line"].as_str()),
        (Some("00:00:02:00"), Some("00:00:03:00"), Some("Again.")),
        "{o}"
    );
    let t0 = std::time::Instant::now();
    while r.app.engine.voice.busy() && t0.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    stop.store(true, std::sync::atomic::Ordering::Release);
    h.join().unwrap();
    let st = r.run("audio_record", json!({"op": "state"}));
    assert_eq!(st["error"], "", "{st}");
    let s = r.seq();
    let take = s.audio.iter().flat_map(|t| &t.clips).find(|c| c.start == Time::SECOND * 2).expect("the take lies where the cue begins");
    assert_eq!(take.end(), Time::SECOND * 3);
    let c = r.run("audio_record", json!({"op": "cues"}));
    let x = &c["cues"][0];
    assert_eq!(
        (x["takes"].as_array().unwrap().len(), x["takes"][0]["used"].as_bool(), x["done"].as_bool()),
        (1, Some(true), Some(true)),
        "{c}"
    );
    // its name says the cue
    assert!(x["takes"][0]["name"].as_str().unwrap().starts_with("ANNA 7"), "{c}");
    let m = x["takes"][0]["media"].as_str().unwrap().to_string();
    r.run("media_set", json!({"op": "set", "ids": [m], "values": {"rating": 4}}));
    assert_eq!(r.run("audio_record", json!({"op": "cues"}))["cues"][0]["takes"][0]["rating"], 4);
}

/// Something is put in before a cue that was recorded: the cue and its take go along, and the list says still which take is whose.
#[test]
fn a_take_stays_with_its_cue_when_the_cut_changes() {
    let r = rig("moves");
    r.run("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "6s"}, "mode": "append"}));
    let cue = |at: &str, n: &str| r.run("marker", json!({"op": "add", "at": at, "dur": "1s", "name": n, "note": "Again.", "role": "cue", "character": "ANNA"}))["id"].clone();
    let one = cue("2s", "1");
    let _two = cue("4s", "2");
    let f = pn_audio::record::Fake::new(1, 48000.0);
    r.app.engine.voice.set_fake(Some(f.clone()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (g, s) = (f.clone(), stop.clone());
    let h = std::thread::spawn(move || {
        let (t0, mut sent) = (std::time::Instant::now(), 0usize);
        while !s.load(std::sync::atomic::Ordering::Acquire) {
            while sent + 480 <= (t0.elapsed().as_secs_f64() * 48000.0) as usize {
                g.push(&[0.1; 480], pn_audio::record::Recorder::now());
                sent += 480;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
    r.run("audio_record", json!({"op": "start", "track": "A1", "marker": one, "preroll": 0.3, "count": 0}));
    let t0 = std::time::Instant::now();
    while r.app.engine.voice.busy() && t0.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    stop.store(true, std::sync::atomic::Ordering::Release);
    h.join().unwrap();
    let list = || -> Vec<(String, f64, usize, bool)> {
        let c = r.run("audio_record", json!({"op": "cues"}));
        c["cues"].as_array().unwrap().iter().map(|x| (x["number"].as_str().unwrap().into(), x["from"]["s"].as_f64().unwrap(), x["takes"].as_array().unwrap().len(), x["done"] == true)).collect()
    };
    assert_eq!(list(), [("1".into(), 2.0, 1, true), ("2".into(), 4.0, 0, false)]);
    // two seconds more at the beginning: what stood at 2 s stands at 4 s
    r.run("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "insert", "at": "0s"}));
    let now = list();
    assert_eq!((now[0].1, now[1].1), (4.0, 6.0), "the cues went along: {now:?}");
    assert_eq!(now, [("1".into(), 4.0, 1, true), ("2".into(), 6.0, 0, false)], "a take is that of its cue");
}

/// A take makes its cue done as long as something plays it there; another take is put under the clip where the cue is now.
#[test]
fn a_take_that_nothing_plays_is_not_the_line() {
    let r = rig("unplayed");
    r.run("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "6s"}, "mode": "append"}));
    let cue = r.run("marker", json!({"op": "add", "at": "2s", "dur": "1s", "name": "1", "note": "Again.", "role": "cue", "character": "ANNA"}))["id"].clone();
    let f = pn_audio::record::Fake::new(1, 48000.0);
    r.app.engine.voice.set_fake(Some(f.clone()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (g, s) = (f.clone(), stop.clone());
    let h = std::thread::spawn(move || {
        let (t0, mut sent) = (std::time::Instant::now(), 0usize);
        while !s.load(std::sync::atomic::Ordering::Acquire) {
            while sent + 480 <= (t0.elapsed().as_secs_f64() * 48000.0) as usize {
                g.push(&[0.1; 480], pn_audio::record::Recorder::now());
                sent += 480;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
    for _ in 0..2 {
        r.run("audio_record", json!({"op": "start", "track": "A1", "marker": cue, "preroll": 0.3, "count": 0}));
        let t0 = std::time::Instant::now();
        while r.app.engine.voice.busy() && t0.elapsed().as_secs() < 60 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Release);
    h.join().unwrap();
    let list = || r.run("audio_record", json!({"op": "cues"}))["cues"][0].clone();
    let c = list();
    assert_eq!((c["takes"].as_array().unwrap().len(), c["done"].as_bool()), (2, Some(true)), "{c}");
    // the cut moves both: the first take fits under the clip there as it did where it was recorded
    r.run("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "insert", "at": "0s"}));
    let clip = || r.seq().audio.iter().flat_map(|t| t.clips.clone()).find(|c| c.media != 0).expect("the take");
    let was = clip();
    assert_eq!(was.start, Time::SECOND * 4);
    r.run("audio_record", json!({"op": "use", "clip": format!("clip:{}", was.id), "media": c["takes"][0]["media"]}));
    let now = clip();
    assert!(now.media != was.media && now.start == was.start && (now.src_in - was.src_in).secs().abs() < 0.05, "{} and {}", was.src_in.secs(), now.src_in.secs());
    r.run("edit", json!({"op": "delete", "clips": [format!("clip:{}", now.id)]}));
    let c = list();
    assert_eq!((c["takes"].as_array().unwrap().len(), c["done"].as_bool(), c["takes"][0]["used"].as_bool()), (2, Some(false), Some(false)), "{c}");
}
