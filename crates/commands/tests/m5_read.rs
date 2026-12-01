//! Sentences of the roadmap that had no assertion, as commands: edit-extend, edit-fit-to-fill, media-subclips, media-usage-unused, media-keywords-ratings.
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
fn footage(p: &mut Project, name: &str, frames: i64, sounds: usize) -> Id {
    let d = R.from_frame(frames);
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames, par: 1.0, ..Default::default() }],
        audio: (0..sounds).map(|i| AudioStream { track: i as u32 + 1, codec: "aac".into(), sample_rate: 48000, channels: 1, duration: d, ..Default::default() }).collect(),
        ..Default::default()
    };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
}
struct Kit {
    app: Arc<App>,
    m: Id,
}
fn kit() -> Kit {
    let mut p = Project::default();
    let m = footage(&mut p, "a.mov", 1000, 1);
    let s = edit::new_sequence(&mut p, "T", R, 1920, 1080, 2, 2).unwrap();
    p.active_sequence = s;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, m }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn no(&self, tool: &str, v: Value) -> String {
        let before = self.app.project();
        let e = match self.app.call(&Ctx::none(), tool, v.clone()) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{tool} {v} went through: {}", o.json),
        };
        assert!(*self.app.project() == *before, "{tool} {v}: a refusal changed the project");
        e
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().cloned().unwrap()
    }
    /// "V1 10-50@20 | A1 …"
    fn show(&self) -> String {
        let s = self.seq();
        let one = |c: &ClipRef| format!("{}-{}@{}{}", R.to_frame(c.start), R.to_frame(c.end()), R.to_frame(c.source_time(c.start)), if c.speed == 1.0 { String::new() } else { format!("x{:.3}", c.speed) });
        s.tracks().filter(|t| !t.clips.is_empty()).map(|t| format!("{} {}", s.track_label(t.id), t.clips.iter().map(one).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join(" | ")
    }
    fn media(&self) -> String {
        format!("media:{}", self.m)
    }
    fn put(&self, at: i64, a: i64, b: i64, track: &str, sound: bool) -> String {
        let o = self.call("place", json!({"source": {"media": self.media(), "in": format!("{a}f"), "out": format!("{b}f"), "audio": sound}, "mode": "overwrite", "at": format!("{at}f"), "track": track}));
        o["video"][0].as_str().unwrap().to_string()
    }
    fn steps(&self) -> usize {
        self.app.engine.doc.history().len()
    }
}
/// Several edits go to one place as one step, each as its own trim of the kind would; what stopped before says how far it went.
#[test]
fn edits_are_extended_together() {
    let k = kit();
    let a = k.put(0, 100, 200, "V1", true);
    let b = k.put(100, 300, 350, "V1", true);
    let u = k.put(60, 900, 990, "V2", false);
    let was = "V1 0-100@100 100-150@300 | V2 60-150@900 | A1 0-100@100 100-150@300";
    assert_eq!(k.show(), was);
    let rows = |o: &Value| -> Vec<(String, String, i64, i64, bool)> {
        let one = |r: &Value| (r["clip"].as_str().unwrap().to_string(), r["edge"].as_str().unwrap().to_string(), r["requested_f"].as_i64().unwrap(), r["applied_f"].as_i64().unwrap(), r["clamped"].as_bool().unwrap());
        o["edits"].as_array().unwrap().iter().map(one).collect()
    };
    let n = k.steps();
    let o = k.call("trim", json!({"op": "extend", "edits": [{"clip": b, "edge": "head"}, {"clip": u, "edge": "tail"}], "to": "120f"}));
    assert_eq!(k.show(), "V1 0-120@100 120-150@320 | V2 60-120@900 | A1 0-120@100 120-150@320");
    assert_eq!(rows(&o), [(b.clone(), "head".into(), 20, 20, false), (u.clone(), "tail".into(), -30, -30, false)]);
    assert!(o["warnings"].is_null() && k.steps() == n + 1, "{o}");
    k.call("history", json!({"op": "undo"}));
    assert_eq!(k.show(), was);
    // to the playhead where no place is given; the media of one ends before, the other is there
    k.app.engine.playback.seek(f(180), false);
    let o = k.call("trim", json!({"op": "extend", "edits": [{"clip": b, "edge": "tail"}, {"clip": u, "edge": "tail"}]}));
    assert_eq!(k.show(), "V1 0-100@100 100-180@300 | V2 60-160@900 | A1 0-100@100 100-180@300");
    assert_eq!(rows(&o), [(b.clone(), "tail".into(), 30, 30, false), (u.clone(), "tail".into(), 30, 10, true)]);
    assert!(o["warnings"].to_string().contains("1 of 2 edits stopped"), "{o}");
    k.call("history", json!({"op": "undo"}));
    // one edit says it at the top, as every trim does
    let o = k.call("trim", json!({"op": "extend", "clip": u, "edge": "tail", "to": "200f"}));
    assert_eq!((&o["requested_f"], &o["applied_f"], &o["clamped"]), (&json!(50), &json!(10), &json!(true)), "{o}");
    k.call("history", json!({"op": "undo"}));
    // alone, and with what follows
    for (mode, want) in [
        ("roll", "V1 0-80@100 80-150@280 | V2 60-150@900 | A1 0-80@100 80-150@280"),
        ("resize", "V1 0-80@100 100-150@300 | V2 60-150@900 | A1 0-80@100 100-150@300"),
        ("ripple", "V1 0-80@100 80-130@300 | V2 60-150@900 | A1 0-80@100 80-130@300"),
    ] {
        k.call("trim", json!({"op": "extend", "clip": a, "edge": "tail", "to": "80f", "mode": mode}));
        assert_eq!(k.show(), want, "{mode}");
        k.call("history", json!({"op": "undo"}));
    }
    // without its sound
    k.call("trim", json!({"op": "extend", "clip": b, "edge": "tail", "to": "160f", "linked": false}));
    assert_eq!(k.show(), "V1 0-100@100 100-160@300 | V2 60-150@900 | A1 0-100@100 100-150@300");
    k.call("history", json!({"op": "undo"}));
    for (a, why) in [
        (json!({"op": "extend", "clip": a, "to": "80f"}), "needs edge"),
        (json!({"op": "extend", "edits": [], "to": "80f"}), "'edits' is an empty list"),
        (json!({"op": "extend", "edits": [{"clip": a}], "to": "80f"}), "edge: head or tail"),
        (json!({"op": "extend", "clip": a, "edge": "tail", "edits": [{"clip": b, "edge": "tail"}]}), "not both"),
        (json!({"op": "dynamic", "clip": a, "edits": [{"clip": b, "edge": "tail"}], "delta": "1f"}), "not both"),
        (json!({"op": "extend", "clip": a, "edge": "tail", "to": "80f", "ripple_tracks": "all"}), "mode=ripple only"),
        (json!({"op": "extend", "edits": [{"clip": a, "edge": "tail"}, {"clip": u, "edge": "head"}], "to": "80f", "mode": "ripple"}), "one by one"),
    ] {
        let e = k.no("trim", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    assert_eq!(k.show(), was);
}
/// What is marked of the source fills what is marked of the timeline.
#[test]
fn what_is_marked_fills_what_is_marked() {
    let k = kit();
    k.call("media_set", json!({"op": "mark", "ids": [k.media()], "in": "200f", "out": "300f"}));
    k.call("place", json!({"source": k.media(), "mode": "fit_to_fill", "range": {"in": "40f", "out": "80f"}}));
    assert_eq!(k.show(), "V1 40-80@200x2.500 | A1 40-80@200x2.500");
    let s = k.seq();
    let c = &s.video[0].clips[0];
    assert_eq!(R.to_frame(c.source_time(f(79))), 297, "the last frame shown of the marked ones");
    assert_eq!(c.source_range(), (f(200), f(300)));
    // slower, and what cannot be
    k.call("place", json!({"source": k.media(), "mode": "fit_to_fill", "range": {"in": "100f", "out": "500f"}}));
    assert_eq!(k.show(), "V1 40-80@200x2.500 100-500@200x0.250 | A1 40-80@200x2.500 100-500@200x0.250");
    k.call("media_set", json!({"op": "mark", "ids": [k.media()], "in": "200f", "out": "201f"}));
    assert!(k.no("place", json!({"source": k.media(), "mode": "fit_to_fill", "range": {"in": "600f", "out": "900f"}})).contains("out of range"), "slower than 1 %");
    k.call("media_set", json!({"op": "mark", "ids": [k.media()], "in": "200f", "out": "500f"}));
    assert!(k.no("place", json!({"source": k.media(), "mode": "fit_to_fill", "range": {"in": "600f", "out": "602f"}})).contains("out of range"), "faster than 10 000 %");
}
/// Of a clip, the part of its media that it shows between two times of the timeline, whatever its speed and direction.
#[test]
fn a_subclip_is_made_from_a_range_of_the_timeline() {
    let k = kit();
    let c = k.put(40, 100, 200, "V1", false);
    let limit = |o: &Value| {
        let id: Id = o["id"].as_str().unwrap()[6..].parse().unwrap();
        let [x, y] = k.app.project().media[&id].limit.unwrap();
        (R.to_frame(x), R.to_frame(y))
    };
    let make = |from: &str, to: &str| {
        let mut a = json!({"op": "create", "clip": c});
        for (key, t) in [("from", from), ("to", to)] {
            if !t.is_empty() {
                a[key] = json!(t);
            }
        }
        limit(&k.call("media_subclip", a))
    };
    assert_eq!((make("60f", "90f"), make("60f", ""), make("", "90f")), ((120, 150), (120, 200), (100, 150)));
    for (from, to) in [("0f", "40f"), ("140f", "150f"), ("90f", "60f"), ("60f", "60f")] {
        k.no("media_subclip", json!({"op": "create", "clip": c, "from": from, "to": to}));
    }
    // what lies outside of the clip is left away, and said
    let o = k.call("media_subclip", json!({"op": "create", "clip": c, "from": "0f", "to": "90f"}));
    assert!(limit(&o) == (100, 150) && o["clamped"][0]["param"] == "from", "{o}");
    assert!(k.no("media_subclip", json!({"op": "create", "clip": c, "from": "60f", "in": "1s"})).contains("not both"));
    assert!(k.no("media_subclip", json!({"op": "create", "id": k.media(), "from": "60f"})).contains("with clip only"));
    // faster: from the same frame, twice as many
    k.call("speed", json!({"op": "set", "clip": c, "speed": 2, "ripple": false}));
    let span = {
        let s = k.seq();
        let x = s.video[0].clips[0].clone();
        (R.to_frame(x.start), R.to_frame(x.end()))
    };
    assert_eq!((make("50f", "60f"), span), ((120, 140), (40, 90)));
    // backwards: what is shown then
    k.call("speed", json!({"op": "set", "clip": c, "reverse": true}));
    assert_eq!(make("50f", "60f"), (160, 180));
    // the limits hold and go
    let before = k.show();
    assert!(before.contains("40-90"));
    let o = k.call("media_subclip", json!({"op": "create", "clip": c, "from": "50f", "to": "60f"}));
    let o2 = k.call("place", json!({"source": o["id"], "mode": "append"}));
    let n = o2["video"][0].as_str().unwrap();
    let t = k.call("trim", json!({"op": "resize", "clip": n, "edge": "tail", "delta": "50f"}));
    assert_eq!(t["applied_f"], 0);
    k.call("media_subclip", json!({"op": "lift", "ids": [o["id"]]}));
    let t = k.call("trim", json!({"op": "resize", "clip": n, "edge": "tail", "delta": "50f"}));
    assert_eq!(t["applied_f"], 50);
}
/// Media that are used in any way are used for every command and search that asks; what is left is unused for all of them.
#[test]
fn what_is_used_is_the_same_for_all_who_ask() {
    let k = kit();
    let mut p = (*k.app.project()).clone();
    let more: Vec<Id> = ["take.mov", "sound.wav", "matte.mov", "loaded.mov", "rendered.mov", "before.mov", "before-sound.wav", "far.wav", "free.mov", "free-sound.wav"].iter().map(|n| footage(&mut p, n, 100, 1)).collect();
    let [take, sound, matte, loaded, rendered, before, _, far, free, free_sound] = more[..] else { panic!() };
    let s = p.active_sequence;
    let shot = |media: Id| edit::SourceSpec { media, want_video: true, ..Default::default() };
    let place = |p: &mut Project, media: Id| edit::place(p, s, &shot(media), edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let a = place(&mut p, k.m);
    let b = place(&mut p, rendered);
    edit::add_take(&mut p, s, a.video[0], &edit::SourceSpec { media: take, ..Default::default() }, false).unwrap();
    // a sound recorded beside the shot, one beside a shot that nobody uses, and a picture that a transition is made with
    Arc::make_mut(p.media.get_mut(&k.m).unwrap()).synced = vec![SyncedSound { media: sound, ..Default::default() }];
    Arc::make_mut(p.media.get_mut(&free).unwrap()).synced = vec![SyncedSound { media: free_sound, ..Default::default() }];
    let c = p.clip_mut(s, b.video[0]).unwrap();
    let mut t = Transition { kind: "matte_wipe".into(), dur: f(10), ..Default::default() };
    t.params.set_text("media", &format!("media:{matte}"));
    c.head = Some(t);
    // a composition that loads one, and what a rendered clip was before
    let id = p.new_id();
    let mut g = Comp { id, name: "C".into(), ..Default::default() };
    let n = CompNode { id: p.new_id(), kind: "media".into(), media: loaded, ..Default::default() };
    g.output = n.id;
    g.nodes.push(n);
    p.comps.insert(id, Arc::new(g));
    let was = p.clip_mut(s, b.video[0]).unwrap().clone();
    let orig = Clip { media: before, head: None, ..was.clone() };
    Arc::make_mut(p.media.get_mut(&before).unwrap()).synced = vec![SyncedSound { media: far, ..Default::default() }];
    // (the numbers of media fall on the way back)
    let top = footage(&mut p, "top.mov", 100, 1);
    Arc::make_mut(p.media.get_mut(&top).unwrap()).original = Some(Arc::new(orig));
    let c = p.clip_mut(s, a.video[0]).unwrap();
    c.fx = vec![Effect { comp: id, ..Effect::new(id, "comp") }];
    place(&mut p, top);
    k.app.engine.doc.reset(p);
    let names = |v: &Value| {
        let mut n: Vec<String> = v.as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect();
        n.sort();
        n
    };
    let want = ["before-sound.wav", "free-sound.wav", "free.mov"];
    assert_eq!(names(&k.call("media_usage", json!({"op": "unused"}))["media"]), want);
    for a in [json!({"unused": true}), json!({"text": "used:0"}), json!({"bin": "bin:unused"})] {
        assert_eq!(names(&k.call("media_get", a.clone())["items"]), want, "{a}");
    }
    let used = k.call("media_get", json!({"text": "used:>0"}))["total"].as_u64().unwrap();
    assert_eq!(used as usize + want.len(), k.app.project().media.len());
    // and they are what is removed
    let o = k.call("media_usage", json!({"op": "remove", "what": "unused"}));
    assert_eq!(o["to_trash"].as_array().unwrap().len(), want.len(), "{o}");
    k.call("media_set", json!({"op": "trash_empty"}));
    let left = k.app.project();
    assert!([take, sound, matte, loaded, rendered, before, far].iter().all(|i| left.media.contains_key(i)) && !left.media.contains_key(&free));
}
/// The bin of what Pounce is not sure of is the one that the window shows: pictures whose space is a guess that nobody has confirmed.
#[test]
fn the_bin_of_uncertain_spaces() {
    let k = kit();
    let mut p = (*k.app.project()).clone();
    for (name, sure, set) in [("guess", 0.3, ""), ("known", 0.6, ""), ("set", 0.3, "slog3-sgamut3cine")] {
        let id = footage(&mut p, name, 100, 0);
        let m = Arc::make_mut(p.media.get_mut(&id).unwrap());
        (m.info.color_confidence, m.color_space_override) = (sure, set.into());
    }
    let sound = footage(&mut p, "sound", 100, 0);
    Arc::make_mut(p.media.get_mut(&sound).unwrap()).info.video.clear();
    k.app.engine.doc.reset(p);
    let o = k.call("media_get", json!({"bin": "bin:unsure"}));
    let n: Vec<&str> = o["items"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).filter(|n| ["guess", "known", "set", "sound"].contains(n)).collect();
    assert_eq!(n, ["guess"], "{o}");
}
/// Every number of stars, and the reject, is found by what asks for it, in searches and in smart bins.
#[test]
fn stars_are_found_by_their_number() {
    let k = kit();
    let mut p = (*k.app.project()).clone();
    let ids: Vec<(i64, String)> = (-1..=5).map(|r| (r, format!("media:{}", footage(&mut p, &format!("r{r}"), 100, 0)))).collect();
    k.app.engine.doc.reset(p);
    for (r, id) in &ids {
        k.call("keywords", json!({"op": "rate", "ids": [id], "rating": r}));
    }
    let names = |a: Value| {
        let mut n: Vec<String> = k.call("media_get", a)["items"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).filter(|n| n.starts_with('r')).collect();
        n.sort();
        n
    };
    let want = |f: &dyn Fn(i64) -> bool| {
        let mut v: Vec<String> = (-1..=5).filter(|r| f(*r)).map(|r| format!("r{r}")).collect();
        v.sort();
        v
    };
    for n in 0..=5i64 {
        for (op, f) in [(">=", (|r, n| r >= n) as fn(i64, i64) -> bool), (">", |r, n| r > n), ("<=", |r, n| r <= n), ("<", |r, n| r < n), ("", |r, n| r == n)] {
            let q = format!("rating:{op}{n}");
            assert_eq!(names(json!({"text": q})), want(&|r| f(r, n)), "{q}");
            let o = k.call("media_set", json!({"op": "bin_create", "name": q, "query": q}));
            assert_eq!(names(json!({"bin": o["bin"]})), want(&|r| f(r, n)), "bin {q} {o}");
        }
    }
    assert_eq!(names(json!({"bin": "bin:rejected"})), ["r-1"]);
    assert_eq!(names(json!({"text": "rating:<0"})), ["r-1"]);
    // a smart bin follows what is rated
    let o = k.call("media_set", json!({"op": "bin_create", "name": "Best", "query": "rating:>=4"}));
    k.call("keywords", json!({"op": "rate", "ids": [ids[0].1], "rating": 4}));
    k.call("keywords", json!({"op": "rate", "ids": [ids[6].1], "rating": 3}));
    assert_eq!(names(json!({"bin": o["bin"]})), ["r-1", "r4"]);
    // the good take stands beside the stars
    k.call("keywords", json!({"op": "rate", "ids": [ids[2].1], "good": true}));
    assert_eq!((names(json!({"text": "good:yes"})), k.app.project().media[&ids[2].1[6..].parse().unwrap()].rating), (vec!["r1".to_string()], 1));
    k.call("keywords", json!({"op": "rate", "ids": [ids[2].1], "good": false}));
    assert!(names(json!({"text": "good:yes"})).is_empty());
}
/// Words are found wherever looking at every one of them finds them: in all recordings and on all timelines, and marked where they are said.
#[test]
fn words_are_found_where_they_are_said() {
    let said = ["The sea, the open sea. Then the wind and the silence of the sea;", "A seagull over the sea. We see the Sea again, and the theatre."];
    let clean = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let k = kit();
    let mut p = (*k.app.project()).clone();
    // a word every ten frames, five long
    let mut media = vec![];
    for (i, text) in said.iter().enumerate() {
        let id = footage(&mut p, &format!("talk{i}.mov"), 600, 1);
        let words = text.split(' ').enumerate().map(|(n, t)| Word::new(f(n as i64 * 10), f(n as i64 * 10 + 5), t)).collect();
        Arc::make_mut(p.media.get_mut(&id).unwrap()).transcripts = vec![Arc::new(Transcript { language: "en".into(), words, ..Default::default() })];
        media.push(id);
    }
    // two timelines of parts of them, cut between words; the second says the second recording before the first
    let first = p.active_sequence;
    let second = edit::new_sequence(&mut p, "Second", R, 1920, 1080, 1, 1).unwrap();
    let mut parts: Vec<(Id, i64, usize, i64, i64)> = vec![];
    for (s, list) in [(first, [(0usize, 0i64, 78i64), (1, 28, 98), (0, 88, 138)]), (second, [(1, 8, 48), (0, 38, 118), (1, 78, 128)])] {
        let mut at = 7;
        for (m, a, b) in list {
            edit::place(&mut p, s, &edit::SourceSpec { media: media[m], src_in: Some(f(a)), src_out: Some(f(b)), ..Default::default() }, edit::PlaceMode::Overwrite, f(at), None, None, None).unwrap();
            parts.push((s, at, m, a, b));
            at += b - a + 4;
        }
    }
    k.app.engine.doc.reset(p);
    // (words with the frame they begin and end at) in which the query is said: whole words, the last one as it begins
    let looked = |words: &[(String, i64, i64)], q: &str| -> Vec<(i64, i64)> {
        let q: Vec<String> = q.split(' ').map(clean).collect();
        let (mut i, mut out) = (0, vec![]);
        while i + q.len() <= words.len() {
            let n = q.len() - 1;
            if (0..n).all(|j| words[i + j].0 == q[j]) && words[i + n].0.starts_with(&q[n]) {
                out.push((words[i].1, words[i + n].2));
                i += q.len();
            } else {
                i += 1;
            }
        }
        out
    };
    let of = |m: usize| -> Vec<(String, i64, i64)> { said[m].split(' ').enumerate().map(|(n, t)| (clean(t), n as i64 * 10, n as i64 * 10 + 5)).collect() };
    let on = |s: Id| -> Vec<(String, i64, i64)> {
        parts.iter().filter(|x| x.0 == s).flat_map(|(_, at, m, a, b)| of(*m).into_iter().filter(move |w| w.1 >= *a && w.2 <= *b).map(move |w| (w.0, w.1 - a + at, w.2 - a + at))).collect()
    };
    let frame = |v: &Value| (v.as_f64().unwrap() * 25.0).round() as i64;
    let mut seen = 0;
    for q in ["sea", "the sea", "the", "The SEA!", "seag", "the open", "and the", "nowhere", "sea then"] {
        for (place, with_media, with_timelines) in [("all", true, true), ("media", true, false), ("timeline", false, true)] {
            let mut want: Vec<(String, i64, i64)> = vec![];
            if with_media {
                (0..2).for_each(|m| want.extend(looked(&of(m), q).into_iter().map(|(a, b)| (format!("media:{}", media[m]), a, b))));
            }
            if with_timelines {
                [first, second].iter().for_each(|s| want.extend(looked(&on(*s), q).into_iter().map(|(a, b)| (format!("timeline:{s}"), a, b))));
            }
            let o = k.call("transcript", json!({"op": "search", "query": q, "in": place}));
            let got: Vec<(String, i64, i64)> = o["hits"].as_array().unwrap().iter().map(|h| (h["media"].as_str().or(h["timeline"].as_str()).unwrap().to_string(), frame(&h["start"]), frame(&h["end"]))).collect();
            assert_eq!(got, want, "{q} in {place}");
            assert_eq!(o["count"].as_u64().unwrap() as usize, want.len());
            seen += want.len();
        }
        // of one recording
        let o = k.call("transcript", json!({"op": "search", "query": q, "ids": [format!("media:{}", media[1])]}));
        assert_eq!(o["count"].as_u64().unwrap() as usize, looked(&of(1), q).len(), "{q}");
    }
    assert!(seen > 60, "{seen}");
    // about: what is heard wrong is found, what is another word is not
    let about = |q: &str| k.call("transcript", json!({"op": "search", "query": q, "fuzzy": true, "in": "media"}));
    assert_eq!(k.call("transcript", json!({"op": "search", "query": "silense", "in": "media"}))["count"], 0);
    let o = about("silense");
    assert!(o["count"] == 1 && o["hits"][0]["text"].as_str().unwrap().contains("«silence»") && o["hits"][0]["score"].as_f64().unwrap() < 1.0, "{o}");
    assert_eq!(about("submarine")["count"], 0);
    // marked where they are said, on the timeline that is named
    let name = "Second";
    let o = k.call("transcript", json!({"op": "search", "query": "the sea", "mark": true, "timeline": name, "in": "timeline"}));
    let p = k.app.project();
    let marks: Vec<(i64, i64)> = p.seq(second).unwrap().markers.iter().map(|m| (R.to_frame(m.t), R.to_frame_round(m.t + m.dur))).collect();
    assert_eq!((o["marked"].as_u64().unwrap() as usize, &marks), (marks.len(), &looked(&on(second), "the sea")), "{o}");
    assert!(!marks.is_empty() && p.seq(first).unwrap().markers.is_empty());
}
