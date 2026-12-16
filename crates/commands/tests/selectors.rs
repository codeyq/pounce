//! The truth table of selectors and phrases (mcp-selectors): every word of the language, what people say instead, and the explanation, against what the
//! model says clip by clip.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct Kit {
    app: Arc<App>,
    /// (name, id): v1 to v4 on V1, w1 w2 on V2, t1 on V2, a1 to a3 on A1, s1 on S1.
    ids: Vec<(&'static str, Id)>,
    group: Id,
    media: Id,
}
/// Four cameras, clips of 2 to 8 s, a grade, a window that follows, labels, flags, links, one disabled, a title, sound and a subtitle.
fn kit() -> Kit {
    let mut p = Project { next_id: 1000, ..Default::default() };
    let mut item = |make: &str, model: &str, space: &str, codec: &str| {
        let v = VideoStream { codec: codec.into(), rate: R, width: 1920, height: 1080, frames: 1000, duration: f(1000), ..Default::default() };
        let mut info = MediaInfo { duration: f(1000), video: vec![v], audio: vec![AudioStream { channels: 2, sample_rate: 48000, duration: f(1000), ..Default::default() }], color_space: space.into(), ..Default::default() };
        info.meta.insert("camera.make".into(), make.into());
        info.meta.insert("camera.model".into(), model.into());
        p.add_media(MediaItem { name: model.into(), path: format!("/nowhere/{model}.mov"), info, offline: true, ..Default::default() })
    };
    let (zf, sony, mini, pocket) = (item("Nikon", "NIKON Z f", "nlog", "hevc"), item("Sony", "ILCE-7RM5", "slog3-sgamut3cine", "h264"), item("DJI", "Mini 4 Pro", "dlogm", "hevc"), item("DJI", "Osmo Pocket 4", "dlogm", "hevc"));
    p.media_mut(mini).unwrap().flags = vec![LabelColor::Pink];
    let clip = |id: Id, media: Id, name: &str, at: i64, len: i64| Clip { id, media, name: name.into(), start: f(at), dur: f(len), ..Default::default() };
    let (mut v1, v2, mut v3, v4) = (clip(1, zf, "v1", 0, 50), clip(2, sony, "v2", 50, 150), clip(3, mini, "v3", 200, 100), clip(4, pocket, "v4", 300, 200));
    v1.label = LabelColor::Blue;
    v1.link = 77;
    let mut n = Node { id: 900, ..Default::default() };
    n.params.set_f(schemas::node(), "exposure", 0.4).unwrap();
    let mut follows = Window { id: 901, ..Default::default() };
    follows.params.add_key(schemas::window(), "track_pos", Keyframe::vec(Time::ZERO, [0.1, 0.0, 0.0, 0.0])).unwrap();
    n.windows.push(follows);
    v3.grade = Some(Arc::new(Grade { nodes: vec![n], output: 900, ..Default::default() }));
    v3.stabilization = Some(Box::new(Stabilize::default()));
    v3.group = 950;
    p.groups.push(GradeGroup { id: 950, name: "Beach".into(), ..Default::default() });
    let (mut w1, w2) = (clip(5, mini, "w1", 60, 60), clip(6, sony, "w2", 220, 25));
    w1.enabled = false;
    w1.flags = vec![LabelColor::Teal];
    let mut t1 = clip(7, 0, "t1", 400, 40);
    t1.kind = ClipKind::Title;
    let (mut a1, a2, a3) = (clip(8, zf, "a1", 0, 50), clip(9, sony, "a2", 50, 150), clip(10, mini, "a3", 300, 220));
    a1.link = 77;
    let mut s1 = clip(11, 0, "s1", 10, 40);
    s1.kind = ClipKind::Title;
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let q = Sequence {
        name: "T".into(), rate: R, width: 1920, height: 1080,
        video: vec![track(20, TrackKind::Video, vec![v1, v2, v3, v4]), track(21, TrackKind::Video, vec![w1, w2, t1])],
        audio: vec![track(22, TrackKind::Audio, vec![a1, a2, a3])],
        subs: vec![track(23, TrackKind::Subtitle, vec![s1])],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    app.engine.playback.seek(f(230), false);
    Kit { app, ids: vec![("v1", 1), ("v2", 2), ("v3", 3), ("v4", 4), ("w1", 5), ("w2", 6), ("t1", 7), ("a1", 8), ("a2", 9), ("a3", 10), ("s1", 11)], group: 950, media: sony }
}
impl Kit {
    fn select(&self, v: Value) -> std::result::Result<Value, String> {
        let p = self.app.project();
        let o = self.app.call(&Ctx::none(), "select", json!({"clips": v})).map(|o| o.json).map_err(|e| format!("{e:#}"));
        assert!(Arc::ptr_eq(&p, &self.app.project()), "{v} changed something");
        o
    }
    /// Names of the clips of an answer, in the order of the kit.
    fn names(&self, o: &Value) -> String {
        let got: Vec<Id> = o["clips"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().split("clip:").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap()).collect();
        assert_eq!(o["count"], got.len());
        self.ids.iter().filter(|x| got.contains(&x.1)).map(|x| x.0).collect::<Vec<_>>().join(" ")
    }
    fn of(&self, s: &str) -> String {
        self.names(&self.select(json!(s)).unwrap_or_else(|e| panic!("{s}: {e}")))
    }
}
#[test]
fn the_truth_table() {
    let k = kit();
    let (media, group) = (format!("media:{}", k.media), format!("group:{}", k.group));
    let table: Vec<(&str, &str)> = vec![
        ("all", "v1 v2 v3 v4 w1 w2 t1 a1 a2 a3 s1"), ("*", "v1 v2 v3 v4 w1 w2 t1 a1 a2 a3 s1"), ("video", "v1 v2 v3 v4 w1 w2 t1"), ("audio", "a1 a2 a3"), ("under_playhead", "v3 w2"), ("playhead", "v3 w2"), ("current", "w2"),
        ("track:V1", "v1 v2 v3 v4"), ("V2", "w1 w2 t1"), ("track:A1", "a1 a2 a3"), ("S1", "s1"), ("name:w", "w1 w2"), (&media, "v2 w2 a2"), (&group, "v3"), ("group:beach", "v3"),
        ("camera:sony", "v2 w2 a2"), ("camera:ILCE-7RM5", "v2 w2 a2"), ("camera:NIKON Z f", "v1 a1"), ("camera:mini", "v3 w1 a3"), ("camera:pocket", "v4"), ("camera:dji", "v3 v4 w1 a3"), ("space:nlog", "v1 a1"), ("space:dlogm", "v3 v4 w1 a3"),
        ("drone", "v3 w1 a3"), ("codec:h264", "v2 w2 a2"), ("kind:title", "t1 s1"), ("kind:media", "v1 v2 v3 v4 w1 w2 a1 a2 a3"), ("label:blue", "v1"), ("graded", "v3"), ("ungraded", "v1 v2 v4 w1 w2 t1 a1 a2 a3 s1"),
        ("stabilised", "v3"), ("stabilized", "v3"), ("tracked", "v3"), ("linked", "v1 a1"), ("enabled", "v1 v2 v3 v4 w2 t1 a1 a2 a3 s1"), ("disabled", "w1"), ("from:300f", "v4 t1 a3"), ("to:60f", "v1 v2 a1 a2 s1"),
        ("dur>5s", "v2 v4 a2 a3"), ("dur<2s", "w2 t1 s1"), ("dur>150f", "v4 a3"), ("flag:pink", "v3 w1 a3"), ("flag:teal", "w1"), ("flag:any", "v3 w1 a3"), ("first", "v1"), ("video and last", "t1"),
        // the last and the first clip of a track, whatever the order of the words
        ("track:V1 and last", "v4"), ("last and track:V1", "v4"), ("track:V2 and last", "t1"), ("V2 and last", "t1"), ("V2 and first", "w1"), ("A1 and last", "a3"), ("V1 and not last", "v1 v2 v3"), ("V1 and not first", "v2 v3 v4"),
        // shots of a camera, joined with what else is asked
        ("camera:sony and video", "v2 w2"), ("camera:mini and V1", "v3"), ("camera:sony and video or camera:mini and audio", "v2 w2 a3"), ("video and not camera:dji", "v1 v2 w2 t1"), ("drone and video and last", "v3"),
        ("ungraded and drone and video", "w1"), ("V1 and dur>5s", "v2 v4"), ("not video and not audio", "s1"),
        // as people say it
        ("under playhead", "v3 w2"), ("under the playhead", "v3 w2"), ("clips under the playhead", "v3 w2"), ("at the playhead", "v3 w2"), ("V2 last clip", "t1"), ("last clip of V2", "t1"), ("the last clip on V1", "v4"), ("first clip of A1", "a1"), ("v1 last", "v4"),
        ("all drone shots", "v3 w1 a3"), ("drone shots", "v3 w1 a3"), ("aerial shots on V1", "v3"), ("clips >5 s", "v2 v4 a2 a3"), ("clips > 5s", "v2 v4 a2 a3"), ("clips longer than 5 seconds", "v2 v4 a2 a3"), ("V1 clips over 5 s", "v2 v4"), ("clips < 2 s", "w2 t1 s1"), ("clips shorter than 2 seconds", "w2 t1 s1"), ("clips under 50 frames", "w2 t1 s1"), ("clips longer than 0.1 min", "v4 a3"),
        ("ungraded clips", "v1 v2 v4 w1 w2 t1 a1 a2 a3 s1"), ("all ungraded video clips", "v1 v2 v4 w1 w2 t1"), ("all clips", "v1 v2 v3 v4 w1 w2 t1 a1 a2 a3 s1"), ("every disabled shot", "w1"), ("not V2 last clip", "v1 v2 v3 v4 w1 w2 a1 a2 a3 s1"), ("video and not V2 last clip", "v1 v2 v3 v4 w1 w2"), ("V1 last clip or V2 first clip", "v4 w1"), ("graded and last clip of V1", "v3"),
    ];
    for (s, want) in &table {
        // a name can have words of the language in it: the phrase is tried only where there is no such word
        assert_eq!(k.of(s), *want, "{s}");
    }
    // every word of the list is in the table
    for w in pn_commands::args::SELECTORS.iter().filter(|w| !w.starts_with("joined")) {
        let head = w.split([':', '>', '<']).next().unwrap();
        assert!(table.iter().any(|t| t.0.contains(head)) || *w == "selected", "no row for {w}");
    }
    // what is selected is the window's (views: interaction2); without one nothing is, and that is said
    for s in ["selected", "selected clips"] {
        let o = k.select(json!(s)).unwrap();
        assert!(o["count"] == 0 && !o["matched_nothing"].is_null(), "{o}");
    }
    for bad in ["nonsense", "V2 last shoe", "last clip of", "clips >", "clips > five s", "clips > 5 furlongs", "track:V9", "V9 last clip", "under the bridge", "clip of the of"] {
        match k.select(json!(bad)) {
            Ok(o) => panic!("{bad}: {o}"),
            Err(e) => assert!(e.contains("unknown selector") || e.contains("no track"), "{bad}: {e}"),
        }
    }
}
/// A phrase is for who asks. What changes something takes the words of the language, and says which ones were meant.
#[test]
fn phrases_change_nothing() {
    let k = kit();
    let before = k.app.project();
    for (p, means) in [("V2 last clip", "track:V2 and last"), ("all drone shots", "drone"), ("clips >5 s", "dur>5s"), ("under the playhead", "under_playhead"), ("video ungraded", "video and ungraded")] {
        for (tool, a) in [("edit", json!({"op": "delete", "clips": [p]})), ("edit", json!({"op": "disable", "clips": p}))] {
            let e = format!("{:#}", k.app.call(&Ctx::none(), tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a}")));
            assert!(e.contains("unknown selector") && e.contains(&format!("\"{means}\"")), "{tool} {p}: {e}");
        }
    }
    assert!(Arc::ptr_eq(&before, &k.app.project()));
    assert!(k.select(json!("video ungraded")).is_ok());
}
/// How it came to that: every term in the order in which it counted, with what it left of how many, and what a phrase was read as.
#[test]
fn the_answer_is_explained() {
    let k = kit();
    let why = |s: Value| k.select(s).unwrap()["explain"].clone();
    assert_eq!(why(json!("last and track:V2")), json!([{"selector": "last and track:V2", "terms": [{"term": "track:V2", "left": 3, "of": 11}, {"term": "last", "left": 1, "of": 3}]}]));
    assert_eq!(
        why(json!("V2 last clip")),
        json!([{"selector": "V2 last clip", "terms": [{"term": "track:V2", "left": 3, "of": 11, "read_from": "V2 last clip"}, {"term": "last", "left": 1, "of": 3, "read_from": "V2 last clip"}]}])
    );
    assert_eq!(why(json!("clips >5 s"))[0]["terms"], json!([{"term": "dur>5s", "left": 4, "of": 11, "read_from": "clips >5 s"}]));
    assert_eq!(why(json!("video and not drone"))[0]["terms"], json!([{"term": "video", "left": 7, "of": 11}, {"term": "not drone", "left": 5, "of": 7}]));
    assert_eq!(why(json!("not V2 last clip"))[0]["terms"], json!([{"term": "not track:V2 and last", "left": 10, "of": 11, "read_from": "not V2 last clip"}]).as_array().map(|v| { let mut v = v.clone(); v[0]["read_from"] = json!("V2 last clip"); json!(v) }).unwrap());
    assert_eq!(why(json!("graded or drone"))[0]["terms"], json!([{"term": "graded", "left": 1, "of": 11, "alternative": 1}, {"term": "drone", "left": 3, "of": 11, "alternative": 2}]));
    // of several selectors every one; a number explains itself
    assert_eq!(why(json!(["drone", "clip:1", "audio"])).as_array().unwrap().iter().map(|x| x["selector"].as_str().unwrap()).collect::<Vec<_>>(), ["drone", "audio"]);
    assert!(why(json!([1, 2])).is_null());
}
