//! b-mend63: what is copied whatever else a job says (`out-smart-copy`), where a pre-conformed list is cut (`xchg-edl`), titles that are filled again (`title-data`), everything that is
//! paused (`play-background-tasks`). No encoder, no device.
mod common;
use common::*;
use pn_base::pace::Class;
use pn_base::*;
use pn_engine::background::Why;
use pn_engine::export::{ExportSettings, Kind};
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn item(p: &mut Project, name: &str) -> Id {
    let v = VideoStream { codec: "h264".into(), width: 640, height: 360, rate: R, frames: 5000, duration: f(5000), ..Default::default() };
    let info = MediaInfo { video: vec![v], duration: f(5000), start_tc: Some(90_000), tc_rate: Some(R), reel: name.into(), ..Default::default() };
    p.add_media(MediaItem { name: format!("{name}.mov"), path: format!("/nowhere/{name}.mov"), info, ..Default::default() })
}
/// Four shots of two seconds on V1, from one o'clock; `above` says what else is there: tracks over them.
fn cut(name: &str, above: impl Fn(&mut Project, Id) -> Vec<Track>) -> Kit {
    let k = empty(name);
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let m = item(&mut p, "A");
    let clips = (0..4).map(|i| Arc::new(Clip { id: p.new_id(), media: m, name: format!("shot {i}"), start: f(50 * i), dur: f(50), src_in: f(200 * i), ..Default::default() })).collect();
    let mut video = vec![Arc::new(Track { id: p.new_id(), clips, ..Default::default() })];
    video.extend(above(&mut p, m).into_iter().map(Arc::new));
    p.active_sequence = p.add_sequence(Sequence { name: "Cut".into(), rate: R, width: 640, height: 360, start_tc: Time::SECOND * 3600, video, ..Default::default() });
    k.app.engine.doc.reset(p);
    k
}
fn track(p: &mut Project, clips: Vec<Clip>) -> Track {
    let clips = clips.into_iter().map(|c| Arc::new(Clip { id: p.new_id(), ..c })).collect();
    Track { id: p.new_id(), clips, ..Default::default() }
}

// ------------------------------------------------------------------ what is taken over
/// What is said of a movie, who is told of it and what is checked before and done after it are no matter of its pictures: all of them are taken over, by whoever asks. (What is
/// not taken over whole fails for want of an encoder.)
#[test]
fn what_is_no_matter_of_the_pictures_stops_no_copy() {
    let Some(src) = fixture(
        "b63-prores.mov",
        &["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=50,format=yuv444p10le,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv", "-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"],
    ) else {
        return;
    };
    let k = empty("b63-copy");
    let m = k.ok("media_import", json!({"paths": [src]}))["imported"][0]["id"].clone();
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    k.ok("place", json!({"source": {"media": m}, "mode": "append"}));
    let mut wrong = vec![];
    for (n, who, more) in [
        (0, "person", json!({"credentials": true, "credentials_name": "Ann"})),
        (1, "agent:t", json!({"credentials": true, "refuse_missing": true})),
        (2, "agent:t", json!({"metadata": [["title", "X"]], "chapters": true, "eyes": "left", "timecode_track": false, "faststart": false, "quality": 0.5})),
    ] {
        let mut s = json!({"passthrough": true, "audio": "none", "codec": "prores422_hq"});
        more.as_object().unwrap().iter().for_each(|(a, b)| s[a] = b.clone());
        let o = k.run_as(&pn_commands::Ctx { actor: who, ..pn_commands::Ctx::none() }, "render", json!({"op": "add", "path": k.dir.join(format!("o{n}.mov")), "settings": s})).unwrap_or_else(|e| panic!("{more}: {e:#}"));
        let r = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
        if r["state"] != "done" || r["copied_frames"] != 50 {
            wrong.push(format!("{who}, {more}: {} of 50, {} {}", r["copied_frames"], r["warnings"], r["error"]))
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}")
}

// ------------------------------------------------------------------ pre-conformed lists
/// The record times of the events of the list, in frames from one o'clock.
fn events(k: &Kit) -> Vec<(i64, i64)> {
    let f = k.dir.join("master.edl");
    k.ok("conform", json!({"op": "edl", "kind": "preconformed", "path": f, "overwrite": true}));
    let of = |t: &str| R.parse_timecode(t).unwrap().0 - 90_000;
    std::fs::read_to_string(&f)
        .unwrap()
        .lines()
        .filter(|l| l.len() > 60 && l.as_bytes()[0].is_ascii_digit())
        .map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (of(w[w.len() - 2]), of(w[w.len() - 1]))
        })
        .collect()
}
const SHOTS: [(i64, i64); 4] = [(0, 50), (50, 100), (100, 150), (150, 200)];
/// A master is cut where what is seen is another shot, or has something over it that lets it be seen (words, a small picture): no cut below that is lost. What is not seen is not in
/// it, and an adjustment cuts nothing.
#[test]
fn a_master_is_cut_as_it_is_seen() {
    let media = |m: Id| Clip { media: m, name: "B".into(), start: f(25), dur: f(100), ..Default::default() };
    let title = |a: i64, b: i64| Clip { kind: ClipKind::Title, name: "Words".into(), start: f(a), dur: f(b - a), ..Default::default() };
    let set = |c: Clip, id: &str, v: Value| {
        let mut c = c;
        pn_commands::value::set(&mut c.video, schemas::clip_video(), id, &v, None, None).unwrap();
        c
    };
    let with = |name: &str, above: &dyn Fn(&mut Project, Id) -> Vec<Track>| events(&cut(&format!("b63-{name}"), above));
    let one = |name: &str, c: &dyn Fn(Id) -> Clip| with(name, &|p, m| vec![track(p, vec![c(m)])]);
    let insert = [(0, 25), (25, 125), (125, 150), (150, 200)];
    let over = [(0, 25), (25, 50), (50, 100), (100, 125), (125, 150), (150, 200)];
    assert_eq!(one("plain", &media), insert, "a shot over shots");
    assert_eq!(one("words", &|_| title(25, 125)), over, "words over the film");
    assert_eq!(one("card", &|_| title(220, 250)), [&SHOTS[..], &[(220, 250)]].concat(), "words over nothing");
    assert_eq!(one("half", &|_| title(190, 250)), [&SHOTS[..3], &[(150, 190), (190, 200), (200, 250)]].concat(), "words that stay when the film has gone");
    assert_eq!(one("small", &|m| set(media(m), "zoom", json!([0.3, 0.3]))), over, "a picture in the picture");
    assert_eq!(one("light", &|m| set(media(m), "blend", json!("screen"))), over, "light that is laid over it");
    assert_eq!(one("large", &|m| set(media(m), "zoom", json!([1.2, 1.2]))), insert, "a shot that was made larger");
    assert_eq!(one("adjust", &|_| Clip { kind: ClipKind::Adjustment, ..title(190, 250) }), SHOTS, "an adjustment of nothing");
    assert_eq!(with("muted", &|p, m| vec![Track { muted: true, ..track(p, vec![media(m)]) }]), SHOTS, "a track that is not seen");
    assert_eq!(with("solo", &|p, m| vec![Track { solo: true, ..track(p, vec![media(m)]) }]), [(25, 125)], "the only track that is seen");
    assert_eq!(with("off", &|p, m| vec![track(p, vec![Clip { enabled: false, ..media(m) }]), track(p, vec![Clip { kind: ClipKind::Adjustment, ..title(0, 60) }])]), SHOTS)
}

// ------------------------------------------------------------------ titles
fn texts(k: &Kit) -> Vec<String> {
    let s = k.p().active().unwrap().clone();
    let mut v: Vec<ClipRef> = s.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Title).cloned().collect();
    v.sort_by_key(|c| (c.start, c.id));
    v.iter().map(|c| c.gen_params.text("text").to_string()).collect()
}
/// The project with every clip changed.
fn changed(k: &Kit, g: impl Fn(&mut Clip)) {
    let mut p = Project::clone(&k.p());
    for id in p.sequences.keys().copied().collect::<Vec<_>>() {
        for t in p.seq_mut(id).unwrap().tracks_mut() {
            Arc::make_mut(t).clips.iter_mut().for_each(|c| g(Arc::make_mut(c)))
        }
    }
    k.app.engine.doc.reset(p)
}
/// A title says what is known of the shot it was made over, for as long as it lies over it: in a copy of the timeline of the copy of the shot; without its shot what is seen under it.
#[test]
fn a_title_stays_with_its_shot() {
    let k = cut("b63-shot", |p, m| vec![track(p, vec![Clip { media: m, name: "upper".into(), start: f(0), dur: f(50), ..Default::default() }])]);
    let s = k.p().active().unwrap().clone();
    let low = format!("clip:{}", s.video[0].clips[0].id);
    k.ok("title", json!({"op": "from_clips", "clips": [low], "mapping": {"text": "{clip} {index}/{count}"}}));
    assert_eq!(texts(&k), ["shot 0 1/1"]);
    assert_eq!(k.ok("title", json!({"op": "data"}))["titles"][0]["over"], json!(low));
    let before = k.p();
    let o = k.ok("title", json!({"op": "data_update"}));
    assert_eq!((texts(&k), &o["same"], *k.p() == *before), (vec!["shot 0 1/1".into()], &json!(1), true), "nothing is changed, not even a step: {o}");
    // a copy of the timeline: another name for its shots
    k.ok("timeline", json!({"op": "duplicate", "timeline": format!("timeline:{}", s.id)}));
    let copy = k.p().sequences.keys().copied().max().unwrap();
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{copy}")}));
    let q = k.p().active().unwrap().clone();
    assert_ne!(q.id, s.id);
    let its = q.video[0].clips[0].id;
    k.ok("edit", json!({"op": "rename", "clips": [format!("clip:{its}")], "name": "again"}));
    k.ok("title", json!({"op": "data_update"}));
    assert_eq!(texts(&k), ["again 1/1"], "the copy of its shot");
    // its shot is gone: what is seen under it, which the upper one is while it is on
    k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{its}")]}));
    k.ok("title", json!({"op": "data_update"}));
    assert_eq!(texts(&k), ["upper 1/1"]);
    // what versions before wrote says neither which shot nor which of how many it is
    k.app.engine.doc.reset(Project::clone(&before));
    changed(&k, |c| {
        c.enabled &= c.name != "upper";
        if let Some(d) = &mut c.data {
            *d = Arc::new(pn_model::data_of::DataOf { fields: d.fields.clone(), ..Default::default() })
        }
    });
    k.ok("title", json!({"op": "data_update"}));
    assert_eq!(texts(&k), ["shot 0 1/1"], "what is off is not seen")
}
/// Titles of a table keep their numbers: some of its rows, with an empty one among them; those that versions before made are counted among those that are filled alike.
#[test]
fn a_title_keeps_its_number() {
    let k = cut("b63-number", |_, _| vec![]);
    let t = k.dir.join("t.csv");
    std::fs::write(&t, "Name\nAda\nBo\nCy\nDi\n").unwrap();
    let o = k.ok("title", json!({"op": "from_csv", "path": t, "mapping": {"text": "{index}/{count} {Name}"}, "rows": [2, 4], "dur": 1, "at": 0}));
    let was = ["1/2 Bo", "2/2 Di"];
    assert_eq!(texts(&k), was);
    let last = o["clips"][1]["clip"].clone();
    for a in [json!({"op": "data_update", "clips": [last]}), json!({"op": "data_update"})] {
        let before = k.p();
        let o = k.ok("title", a);
        assert!(texts(&k) == was && *k.p() == *before, "{:?} {o}", texts(&k))
    }
    // (a name that is another one: the number stays)
    std::fs::write(&t, "Name\nAda\nBo\nCy\nDirk\n").unwrap();
    k.ok("title", json!({"op": "data_update", "clips": [last]}));
    assert_eq!(texts(&k), ["1/2 Bo", "2/2 Dirk"]);
    changed(&k, |c| {
        if let Some(d) = &mut c.data {
            *d = Arc::new(pn_model::data_of::DataOf { index: 0, count: 0, ..pn_model::data_of::DataOf::clone(d) })
        }
    });
    k.ok("title", json!({"op": "data_update", "clips": [last]}));
    assert_eq!(texts(&k), ["1/2 Bo", "2/2 Dirk"])
}

// ------------------------------------------------------------------ everything is paused
/// Renders that run, and those that come, stand still while everything is paused, and say so; one that the person lets go on goes on, until everything is paused again. A line of
/// other work that waits with all the others is not let go alone, and that is said.
#[test]
fn everything_stands_and_one_may_go_on() {
    let k = empty("b63-pause");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": k.dir.join("film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 1, "audio_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "noise", "duration": "900s"}, "mode": "append", "track": "V1"}));
    let e = k.app.engine.clone();
    let to = k.dir.join("pictures");
    std::fs::create_dir_all(&to).unwrap();
    let add = |n: &str| e.exporter.add(e.active().unwrap().id, &to.join(n).to_string_lossy(), ExportSettings { kind: Kind::ImageSequence, ..Default::default() }, None).unwrap();
    let done = |j: Id| e.exporter.status(j).map_or(0, |s| s.frames_done);
    let held = |j: Id| e.exporter.status(j).and_then(|s| s.held);
    let until = |what: &str, g: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !g() {
            assert!(t.elapsed() < Duration::from_secs(60), "{what}: not within 60 s");
            std::thread::sleep(Duration::from_millis(10))
        }
    };
    let stands = |j: Id| {
        let a = done(j);
        std::thread::sleep(Duration::from_millis(400));
        done(j) == a
    };
    let all = |op: &str| k.ok("tasks", json!({"op": op, "all": true}));
    // one that is asked for while everything is paused is not begun
    all("pause");
    let j = add("x");
    until("it waits", &|| held(j) == Some(Why::Paused));
    assert_eq!(done(j), 0);
    let w = e.background.spawn(Class::Analysis, "Work", |t| {
        while t.breathe() {
            std::thread::sleep(Duration::from_millis(5))
        }
        Ok(())
    });
    let no = k.no("tasks", json!({"op": "resume", "id": format!("task:{}", w.id())}));
    assert!(no.contains("all=true"), "{no}");
    // the person lets this one go on
    k.ok("tasks", json!({"op": "resume", "id": format!("job:{j}")}));
    until("it goes on", &|| done(j) >= 5);
    assert!(e.background.all_paused() && held(j).is_none());
    // everything again
    let o = all("pause");
    until("it stands", &|| held(j) == Some(Why::Paused));
    assert!(stands(j), "{o}");
    let line = k.ok("tasks", json!({"op": "list"}))["tasks"].as_array().unwrap().iter().find(|t| t["id"] == format!("job:{j}")).cloned().unwrap();
    assert_eq!((&line["state"], &line["why"]), (&json!("waiting"), &json!("paused")), "{line}");
    all("resume");
    let a = done(j);
    until("all goes on", &|| done(j) > a && held(j).is_none());
    w.cancel();
    e.exporter.cancel(j);
    until("it ends", &|| e.exporter.status(j).is_none_or(|s| !s.live()) && !w.state().live())
}
