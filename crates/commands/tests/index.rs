//! The edit index, finding things, lists as files.
mod common;
use common::*;
use pn_base::*;
use pn_interchange::report::pdf::text_of;
use pn_model::*;
use serde_json::{Value, json};

/// 25 fps: V1 has clips of two recordings with a through edit, a gap, a repetition; V2 a title; A1 sound with the name Music.
fn kit(name: &str) -> (Kit, Vec<Id>) {
    let k = empty(name);
    let r = FrameRate::new(25, 1);
    let mut p = Project { name: "Film".into(), ..Default::default() };
    let mut ids = vec![];
    for (i, n) in ["A001", "B002"].iter().enumerate() {
        let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 5000, duration: r.from_frame(5000), ..Default::default() };
        let mut info = MediaInfo { video: vec![v], duration: r.from_frame(5000), start_tc: Some(90_000 * (i as i64 + 1)), tc_rate: Some(r), reel: n.to_string(), ..Default::default() };
        info.meta.insert("camera.model".into(), ["NIKON Z f", "ILCE-7RM5"][i].into());
        ids.push(p.add_media(MediaItem { name: format!("{n}.mov"), path: format!("/Users/somebody/cards/{n}.mov"), info, rating: i as i8 * 4, offline: true, ..Default::default() }));
    }
    let a = AudioStream { channels: 2, sample_rate: 48000, duration: Time::SECOND * 200, ..Default::default() };
    let mut song = MediaItem { name: "song.wav".into(), path: "/Users/somebody/song.wav".into(), info: MediaInfo { audio: vec![a], duration: Time::SECOND * 200, ..Default::default() }, offline: true, ..Default::default() };
    for (f, v) in [("title", "Dawn"), ("composer", "A. Person"), ("publisher", "P"), ("isrc", "XX1234567890")] {
        song.fields.insert(f.into(), v.into());
    }
    ids.push(p.add_media(song));
    k.app.engine.doc.reset(p);
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 64]}));
    k.ok("project_settings", json!({"op": "set", "values": {"start_timecode": "01:00:00:00"}}));
    let m = |i: usize| format!("media:{}", ids[i]);
    k.ok("place", json!({"source": {"media": m(0), "in": "100f", "duration": "50f", "audio": false}, "mode": "append"}));
    k.ok("place", json!({"source": {"media": m(0), "in": "150f", "duration": "50f", "audio": false}, "mode": "append"}));
    k.ok("place", json!({"source": {"media": m(1), "in": "0f", "duration": "30f", "audio": false}, "mode": "append"}));
    k.ok("place", json!({"source": {"media": m(0), "in": "120f", "duration": "10f", "audio": false}, "mode": "overwrite", "at": "150f"}));
    k.ok("title", json!({"op": "add", "text": "Hello dawn", "at": "10f", "dur": "20f"}));
    k.ok("track", json!({"op": "set", "track": "A1", "values": {"name": "Music"}}));
    k.ok("place", json!({"source": {"media": m(2), "in": "1", "duration": "100f"}, "mode": "overwrite", "at": "0f"}));
    k.ok("edit", json!({"op": "split", "at": "40f", "tracks": ["A1"]}));
    k.ok("marker", json!({"op": "add", "at": "20f", "name": "Fix", "note": "too dark", "color": "orange"}));
    k.ok("marker", json!({"op": "add", "at": "90f", "name": "Good", "color": "green", "dur": "10f"}));
    let c = k.p().active().unwrap().video[0].clips[2].id;
    k.ok("speed", json!({"op": "set", "clips": [format!("clip:{c}")], "speed": 2, "ripple": false}));
    (k, ids)
}
fn rows(v: &Value) -> Vec<String> {
    v["rows"].as_array().unwrap().iter().map(|r| r["rec_in"].as_str().unwrap_or("").to_string() + " " + r["name"].as_str().unwrap_or("-")).collect()
}
#[test]
fn events_and_their_remarks() {
    let (k, _) = kit("index");
    let all = k.ok("timeline_index", json!({"op": "events"}));
    assert_eq!(all["count"], 7, "{all}");
    let r = &all["rows"][0];
    assert_eq!((r["track"].as_str(), r["src_in"].as_str(), r["rec_in"].as_str(), r["rec_out"].as_str(), r["reel"].as_str()), (Some("V1"), Some("01:00:04:00"), Some("01:00:00:00"), Some("01:00:02:00"), Some("A001")), "{r}");
    assert_eq!(r["media"], "A001.mov", "the name of the file, not its folder");
    let only = |w: &str| rows(&k.ok("timeline_index", json!({"op": "events", "only": [w]})));
    assert_eq!(only("through"), ["01:00:02:00 A001.mov", "01:00:01:15 song.wav"].iter().map(|s| s.to_string()).rev().collect::<Vec<_>>());
    assert_eq!(only("repeated"), ["01:00:00:00 A001.mov", "01:00:06:00 A001.mov"], "frames 120 to 130 are there twice");
    assert_eq!(only("gap").len(), 2, "before the title, and between the last clips");
    assert_eq!(only("speed"), ["01:00:04:00 B002.mov"]);
    assert_eq!(only("titles"), ["01:00:00:10 Hello dawn"]);
    assert_eq!(only("offline").len(), 6);
    assert!(only("disabled").is_empty() && only("graded").is_empty());
    assert_eq!(only("marked").len(), 5, "{:?}", only("marked"));
    let text = |t: &str| rows(&k.ok("timeline_index", json!({"op": "events", "text": t})));
    assert_eq!(text("cam:zf").len(), 3);
    assert_eq!(text("rating:>=3"), ["01:00:04:00 B002.mov"]);
    assert_eq!(text("hello"), ["01:00:00:10 Hello dawn"], "the words of a title");
    let v1 = k.ok("timeline_index", json!({"op": "events", "tracks": ["V1"], "from": "60f", "to": "130f"}));
    assert_eq!(v1["count"], 2, "{v1}");
    let d = k.ok("timeline_index", json!({"op": "events", "sort": "duration", "limit": 2, "columns": ["name", "frames"]}));
    assert_eq!((d["rows"][0]["frames"].as_str(), d["next_offset"].as_u64()), (Some("60"), Some(2)), "{d}");
    assert!(k.no("timeline_index", json!({"op": "events", "columns": ["nope"]})).contains("rec_in"));
    assert!(k.no("timeline_index", json!({"op": "events", "tracks": ["V9"]})).contains("V1"));
}
/// What is found is what a look at every clip finds.
#[test]
fn found_is_what_is_there() {
    let (k, ids) = kit("find");
    let f = |a: Value| k.ok("timeline_index", a)["found"].as_array().unwrap().clone();
    let p = k.p();
    for (text, media) in [("a001", 0), ("b002", 1), ("song", 2)] {
        let scan: Vec<String> = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).filter(|c| c.media == ids[media]).map(|c| format!("clip:{}", c.id)).collect();
        let mut got: Vec<String> = f(json!({"op": "find", "text": text, "what": ["clips"]})).iter().map(|x| x["id"].as_str().unwrap().to_string()).collect();
        let mut scan = scan;
        scan.sort();
        got.sort();
        assert_eq!(got, scan, "{text}");
    }
    let m = f(json!({"op": "find", "text": "dark"}));
    assert_eq!((m.len(), m[0]["kind"].as_str(), m[0]["at"].as_str()), (1, Some("marker"), Some("01:00:00:20")));
    let g = f(json!({"op": "find", "what": ["gaps"]}));
    assert!(g.iter().any(|x| x["frame"] == 115 && x["name"] == "35 frames"), "{g:?}");
    let dawn = f(json!({"op": "find", "text": "dawn"}));
    let kinds: Vec<&str> = dawn.iter().map(|x| x["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["clip", "clip", "clip"], "a title and two cuts of the song: {dawn:?}");
    assert_eq!(f(json!({"op": "find", "text": "cut", "what": ["timelines"]})).len(), 1);
    assert!(k.no("timeline_index", json!({"op": "find"})).contains("required"));
    let mk = k.ok("timeline_index", json!({"op": "markers", "color": "green"}));
    assert_eq!((mk["count"].as_u64(), mk["rows"][0]["frames"].as_str()), (Some(1), Some("10")));
}
#[test]
fn lists_as_files() {
    let (k, _) = kit("report");
    let w = |a: Value| k.ok("report", a);
    let read = |f: &str| std::fs::read_to_string(k.dir.join(f)).unwrap();
    // CSV equals the model: every event is a row, every row an event
    let r = w(json!({"op": "write", "list": "events", "path": k.dir.join("e.csv")}));
    assert_eq!(r["rows"], 7);
    let csv = read("e.csv");
    assert_eq!(csv.lines().count(), 8);
    assert!(!csv.contains("/Users/"), "no folders of this Mac");
    for c in k.p().active().unwrap().tracks().flat_map(|t| &t.clips) {
        assert!(csv.contains(&format!("clip:{}", c.id)), "{}", c.name);
    }
    let r = w(json!({"op": "write", "list": "media", "path": k.dir.join("m.csv"), "paths": true, "encoding": "utf8_bom"}));
    assert!(read("m.csv").contains("/Users/somebody") && r["notes"][0].as_str().unwrap().contains("paths"));
    // PDF: every row is on a page
    w(json!({"op": "write", "list": "events", "path": k.dir.join("e.pdf"), "language": "zh"}));
    let t = text_of(&std::fs::read(k.dir.join("e.pdf")).unwrap()).concat();
    for c in k.p().active().unwrap().tracks().flat_map(|t| &t.clips) {
        assert!(t.contains(&format!("clip:{}", c.id)), "{t}");
    }
    assert!(t.contains("录制入点"));
    // markers with pictures
    w(json!({"op": "write", "list": "markers", "path": k.dir.join("m.html"), "stills": true}));
    let h = read("m.html");
    assert_eq!(h.matches("data:image/jpeg;base64,").count(), 2);
    w(json!({"op": "write", "list": "markers", "path": k.dir.join("m.pdf"), "stills": true}));
    let b: String = std::fs::read(k.dir.join("m.pdf")).unwrap().iter().map(|c| *c as char).collect();
    assert_eq!(b.matches("/DCTDecode").count(), 2);
    let r = w(json!({"op": "write", "list": "markers", "path": k.dir.join("m.tsv"), "stills": true, "columns": ["name", "in"]}));
    assert!(r["notes"][0].as_str().unwrap().contains("no pictures"));
    assert_eq!(read("m.tsv"), "Name\tIn\r\nFix\t01:00:00:20\r\nGood\t01:00:03:15\r\n");
    // cue sheet: two cuts that follow each other are one cue
    w(json!({"op": "write", "list": "music", "path": k.dir.join("c.json")}));
    let v: Value = serde_json::from_str(&read("c.json")).unwrap();
    let c = &v["rows"][0];
    assert_eq!(v["rows"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!((c["title"].as_str(), c["composer"].as_str(), c["code"].as_str(), c["in"].as_str(), c["out"].as_str(), c["duration"].as_str()), (Some("Dawn"), Some("A. Person"), Some("XX1234567890"), Some("01:00:00:00"), Some("01:00:04:00"), Some("0:04")));
    w(json!({"op": "write", "list": "effects", "path": k.dir.join("fx.csv")}));
    assert!(read("fx.csv").contains("200%"));
    w(json!({"op": "write", "list": "captions", "path": k.dir.join("s.csv")}));
    // not over something, not with another extension
    assert!(k.no("report", json!({"op": "write", "list": "events", "path": k.dir.join("e.csv")})).contains("overwrite=true"));
    w(json!({"op": "write", "list": "events", "path": k.dir.join("e.csv"), "overwrite": true}));
    assert!(k.no("report", json!({"op": "write", "list": "events", "path": k.dir.join("e.doc")})).contains(".csv or .tsv"));
    // (whether the place may be written into is not asked here)
    k.app.allow("place").unwrap();
    assert!(k.no("report", json!({"op": "write", "list": "events", "path": "/nowhere/at/all/e.csv"})).contains("there is no folder /nowhere/at/all"));
}
/// Lists and, when it is asked for, timelines for other applications name no folder of this Mac; where they do it is said.
#[test]
fn folders_of_this_mac_stay_at_home() {
    let (k, _) = kit("private");
    let home = home_dir().to_string_lossy().into_owned();
    let (h, p) = (home.clone(), k.p());
    let mut q = Project::clone(&p);
    for m in q.media.values_mut() {
        let m = std::sync::Arc::make_mut(m);
        m.path = format!("{h}/secret folder/{}", m.name);
    }
    k.app.engine.doc.reset(q);
    let write = |name: &str, extra: Value| {
        let f = k.dir.join(name);
        let mut a = json!({"op": "export", "path": f});
        a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let r = k.ok("interchange", a);
        let text: String = r["files"].as_array().unwrap().iter().map(|f| String::from_utf8_lossy(&std::fs::read(f.as_str().unwrap()).unwrap()).into_owned()).collect();
        (r["private"].is_string(), text)
    };
    for ext in ["otio", "fcpxml", "xml"] {
        let (told, text) = write(&format!("a.{ext}"), json!({}));
        assert!(told && text.contains("secret%20folder") | text.contains("secret folder"), "{ext}: {text}");
        let (told, text) = write(&format!("b.{ext}"), json!({"paths": "names"}));
        assert!(!told && !text.contains(&home) && !text.contains("secret") && text.contains("A001.mov"), "{ext}: {text}");
    }
    for (n, format) in [("c.ale", "ale"), ("c.csv", "shot_csv"), ("c.edl", "edl")] {
        let formats = k.ok("interchange", json!({"op": "formats"}));
        let Some(id) = formats["formats"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).find(|i| *i == format) else { panic!("{format}: {formats}") };
        let (told, text) = write(n, json!({"format": id}));
        assert!(!told && !text.contains(&home) && text.contains("A001"), "{n}: {text}");
    }
    assert!(k.p().media.values().filter(|m| m.path.starts_with(&home)).count() == 3, "the project is as it was");
}
/// The cells of an Avid log, column by name, in the order of the rows.
fn ale(text: &str) -> (Vec<(String, String)>, Vec<std::collections::BTreeMap<String, String>>) {
    let (head, rest) = text.split_once("\r\n\r\nColumn\r\n").unwrap();
    let (columns, data) = rest.split_once("\r\n\r\nData\r\n").unwrap();
    let head = head.lines().skip(1).map(|l| l.split_once('\t').map(|(a, b)| (a.to_string(), b.to_string())).unwrap()).collect();
    let columns: Vec<&str> = columns.split('\t').collect();
    let mut named = columns.clone();
    named.sort_unstable();
    named.dedup();
    assert_eq!(named.len(), columns.len(), "a column twice: {columns:?}");
    let rows = data
        .lines()
        .map(|l| {
            let cells: Vec<&str> = l.split('\t').collect();
            assert_eq!(cells.len(), columns.len(), "{l}");
            columns.iter().zip(cells).map(|(a, b)| (a.to_string(), b.to_string())).collect()
        })
        .collect();
    (head, rows)
}
/// xchg-reports: what is in the files is what is in the project, cell by cell, said here a second time and not by the code that writes the lists.
#[test]
fn lists_say_what_the_project_holds() {
    let (k, ids) = kit("report-model");
    let r = FrameRate::new(25, 1);
    let tc = |n: i64| r.timecode(n, false);
    let rec = |t: Time| tc(90_000 + r.to_frame_round(t));
    // awkward words, a disabled clip, a hidden track with a clip, an adjustment
    let first = k.p().active().unwrap().video[0].clips[0].id;
    let last = k.p().active().unwrap().video[0].clips.last().unwrap().id;
    let mut q = Project::clone(&k.p());
    let sid = q.active_sequence;
    let c = q.clip_mut(sid, first).unwrap();
    (c.note, c.label) = ("say \"hi\", then\tgo".into(), LabelColor::Teal);
    q.clip_mut(sid, last).unwrap().enabled = false;
    let m = q.media_mut(ids[0]).unwrap();
    m.fields.insert("scene".into(), "12".into());
    m.fields.insert("take".into(), "3".into());
    m.notes = "a, b".into();
    k.app.engine.doc.reset(q);
    let write = |list: &str, name: &str| {
        k.ok("report", json!({"op": "write", "list": list, "path": k.dir.join(name)}));
        std::fs::read(k.dir.join(name)).unwrap()
    };
    let table = |b: Vec<u8>| {
        let t = csv(&String::from_utf8(b).unwrap());
        let head = t[0].clone();
        t[1..].iter().map(|r| head.iter().cloned().zip(r.iter().cloned()).collect::<std::collections::BTreeMap<_, _>>()).collect::<Vec<_>>()
    };
    let p = k.p();
    let s = p.active().unwrap();
    let mut clips: Vec<(&TrackRef, &ClipRef)> = s.tracks().flat_map(|t| t.clips.iter().map(move |c| (t, c))).collect();
    clips.sort_by_key(|(t, c)| (c.start, t.kind != TrackKind::Video, t.id));
    let source = |c: &Clip| -> Option<(String, String)> {
        let m = p.media_item(c.media).filter(|_| c.kind == ClipKind::Media)?;
        let of = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).unwrap_or_default();
        let n = |t: Time| of.timecode(m.info.start_tc.unwrap_or(0) + of.to_frame(t), false);
        Some((n(c.src_in), n(c.src_in + c.dur.mul_f64(c.speed))))
    };
    // ---- the edit index
    let events = table(write("events", "e.csv"));
    let (head, logged) = ale(&String::from_utf8(write("events", "e.ale")).unwrap());
    assert_eq!(head, [("FIELD_DELIM", "TABS"), ("VIDEO_FORMAT", "CUSTOM"), ("AUDIO_FORMAT", "48khz"), ("FPS", "25")].map(|(a, b)| (a.to_string(), b.to_string())));
    assert_eq!((events.len(), logged.len()), (clips.len(), clips.len()));
    for (i, (t, c)) in clips.iter().enumerate() {
        let (e, l) = (&events[i], &logged[i]);
        let src = source(c);
        let track = s.track_label(t.id);
        let speed = if c.kind == ClipKind::Media { format!("{}%", c.speed * 100.0) } else { String::new() };
        let media = p.media_item(c.media).filter(|_| c.kind == ClipKind::Media);
        for (column, want) in [
            ("#", (i + 1).to_string()),
            ("Track", track.clone()),
            ("Clip", format!("clip:{}", c.id)),
            ("Name", c.name.clone()),
            ("File", media.map_or(String::new(), |m| m.name.clone())),
            ("Reel", media.map_or(String::new(), |m| m.info.reel.clone())),
            ("Source In", src.clone().unwrap_or_default().0),
            ("Source Out", src.clone().unwrap_or_default().1),
            ("Record In", rec(c.start)),
            ("Record Out", rec(c.end())),
            ("Frames", r.to_frame_round(c.dur).to_string()),
            ("Speed", speed),
            ("Label", if c.id == first { "teal".into() } else { String::new() }),
            ("Note", c.note.clone()),
        ] {
            assert_eq!(e[column], want, "{column} of event {i}");
            let same = match column {
                "Name" | "Track" => continue,
                "File" => "Source File",
                "Reel" => "Tape",
                "Note" => "Comments",
                c => c,
            };
            assert_eq!(l[same], want.replace('\t', " "), "ALE, {column} of event {i}");
        }
        let place = src.unwrap_or((rec(c.start), rec(c.end())));
        assert_eq!((&l["Name"], &l["Tracks"], &l["Start"], &l["End"]), (&c.name, &track, &place.0, &place.1));
        assert_eq!(e["Remarks"].contains("disabled"), !c.enabled);
    }
    // ---- the shot list: the pictures that are seen
    let seen: Vec<_> = clips.iter().filter(|(t, c)| t.kind == TrackKind::Video && c.enabled).collect();
    let shots = table(write("shots", "s.csv"));
    let (_, logged) = ale(&String::from_utf8(write("shots", "s.ale")).unwrap());
    assert_eq!((shots.len(), logged.len(), seen.len()), (4, 4, 4));
    for (i, (t, c)) in seen.iter().enumerate() {
        let src = source(c).unwrap_or_default();
        let media = p.media_item(c.media).filter(|_| c.kind == ClipKind::Media);
        let of = |f: fn(&MediaItem) -> String| media.map_or(String::new(), |m| f(m));
        for (column, want) in [
            ("Shot", (i + 1).to_string()),
            ("Name", c.name.clone()),
            ("Track", s.track_label(t.id)),
            ("Record In", rec(c.start)),
            ("Record Out", rec(c.end())),
            ("Frames", r.to_frame_round(c.dur).to_string()),
            ("Seconds", format!("{:.3}", c.dur.secs())),
            ("Source In", src.0),
            ("Source Out", src.1),
            ("File", of(|m| m.name.clone())),
            ("Reel", of(|m| m.info.reel.clone())),
            ("Scene", of(|m| m.fields.get("scene").cloned().unwrap_or_default())),
            ("Take", of(|m| m.fields.get("take").cloned().unwrap_or_default())),
            ("Camera", of(|m| m.info.meta["camera.model"].clone())),
            ("Size", of(|_| "64x64".into())),
            ("Rate", of(|_| "25".into())),
            ("Codec", of(|_| "h264".into())),
            ("Note", c.note.clone()),
            ("Clip", format!("clip:{}", c.id)),
        ] {
            assert_eq!(shots[i][column], want, "{column} of shot {i}");
            let same = match column {
                "Name" | "Track" => continue,
                "File" => "Source File",
                "Reel" => "Tape",
                "Note" => "Comments",
                "Rate" => "FPS",
                c => c,
            };
            assert_eq!(logged[i][same], want.replace('\t', " "), "ALE, {column} of shot {i}");
        }
    }
    // ---- markers
    let marks = table(write("markers", "m.csv"));
    let (_, logged) = ale(&String::from_utf8(write("markers", "m.ale")).unwrap());
    assert_eq!((marks.len(), logged.len(), s.markers.len()), (2, 2, 2));
    for (i, m) in s.markers.iter().enumerate() {
        let (a, b) = (rec(m.t), rec(m.t + m.dur));
        for (column, want) in [("Marker", format!("marker:{}", m.id)), ("In", a.clone()), ("Out", b.clone()), ("Frames", r.to_frame_round(m.dur).to_string()), ("Name", m.name.clone()), ("Note", m.note.clone()), ("Color", serde_json::to_value(m.color).unwrap().as_str().unwrap().into())] {
            assert_eq!(marks[i][column], want, "{column} of marker {i}");
        }
        assert_eq!((&logged[i]["Name"], &logged[i]["Start"], &logged[i]["End"], &logged[i]["Comments"]), (&m.name, &a, &b, &m.note));
    }
    // ---- media
    let media = table(write("media", "i.csv"));
    let (_, logged) = ale(&String::from_utf8(write("media", "i.ale")).unwrap());
    let mut items: Vec<_> = p.media.values().collect();
    items.sort_by_key(|m| m.name.clone());
    assert_eq!((media.len(), logged.len()), (items.len(), items.len()));
    for (i, m) in items.iter().enumerate() {
        let of = m.info.tc_rate.unwrap_or_default();
        let (a, b) = (m.info.start_tc.unwrap_or(0), of.to_frame(m.info.duration));
        for (column, want) in [
            ("Item", format!("media:{}", m.id)),
            ("Name", m.name.clone()),
            ("File", m.name.clone()),
            ("Seconds", format!("{:.3}", m.info.duration.secs())),
            ("Start", m.info.start_tc.map_or(String::new(), |n| of.timecode(n, false))),
            ("Reel", m.info.reel.clone()),
            ("Scene", m.fields.get("scene").cloned().unwrap_or_default()),
            ("Rating", m.rating.to_string()),
            ("Notes", m.notes.clone()),
            ("Missing", "missing".into()),
        ] {
            assert_eq!(media[i][column], want, "{column} of {}", m.name);
        }
        let l = &logged[i];
        assert_eq!((&l["Name"], l["Start"].as_str(), l["End"].as_str(), l["Tracks"].as_str()), (&m.name, &*of.timecode(a, false), &*of.timecode(a + b, false), if m.info.video.is_empty() { "A1A2" } else { "V" }));
        assert_eq!((&l["Tape"], &l["Comments"], &l["Source File"]), (&m.info.reel, &m.notes, &m.name));
    }
    // ---- as pages: every cell of every row is on one, of every list
    for (list, rows) in [("events", &events), ("shots", &shots), ("markers", &marks), ("media", &media)] {
        let pages = text_of(&write(list, &format!("{list}.pdf"))).concat();
        let squeezed = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let text = squeezed(&pages);
        let html = String::from_utf8(write(list, &format!("{list}.html"))).unwrap();
        for (i, r) in rows.iter().enumerate() {
            for x in r.values().filter(|x| !x.is_empty()) {
                assert!(text.contains(&squeezed(x)), "{list}.pdf: '{x}' of row {i} in {pages}");
                let e = x.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
                assert!(html.contains(&format!(">{e}</td>")), "{list}.html: '{x}' of row {i}");
            }
        }
        assert_eq!(html.matches("<tr>").count(), rows.len() + 1, "{list}");
    }
    // the shot list has its stills without being asked, the others when they are
    let pictures = |f: &str| String::from_utf8_lossy(&std::fs::read(k.dir.join(f)).unwrap()).matches("data:image/jpeg;base64,").count();
    assert_eq!((pictures("shots.html"), pictures("events.html")), (4, 0));
    let pdf: String = std::fs::read(k.dir.join("shots.pdf")).unwrap().iter().map(|c| *c as char).collect();
    assert_eq!(pdf.matches("/DCTDecode").count(), 4);
    // and takes what it says it takes: none, and the filters of the index
    k.ok("report", json!({"op": "write", "list": "shots", "path": k.dir.join("plain.html"), "stills": false}));
    assert_eq!(pictures("plain.html"), 0);
    let some = k.ok("report", json!({"op": "write", "list": "shots", "path": k.dir.join("some.csv"), "tracks": ["V1"], "from": "0s", "to": "2s"}));
    let of = k.ok("report", json!({"op": "write", "list": "shots", "path": k.dir.join("of.csv")}));
    assert!((1..of["rows"].as_u64().unwrap()).contains(&some["rows"].as_u64().unwrap()), "{some} {of}");
    for (list, a) in [("effects", json!({"stills": true})), ("markers", json!({"tracks": ["V1"]})), ("media", json!({"from": "1s"}))] {
        let mut c = json!({"op": "write", "list": list, "path": k.dir.join("refused.html")});
        c.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        assert!(k.no("report", c).contains("only"), "{list}");
    }
    assert!(k.no("report", json!({"op": "write", "list": "captions", "path": k.dir.join("c.ale")})).contains("cannot be written as .ale"));
}
/// The list of media has a picture of each recording, from its middle; what has none is empty, what is not there says so.
#[test]
fn media_have_pictures() {
    let (Some(a), Some(b)) = (movie(), movie2()) else { return };
    let k = empty("report-pictures");
    let (gone, sound) = (k.dir.join("gone.mp4"), k.dir.join("sound.wav"));
    std::fs::copy(&a, &gone).unwrap();
    pn_audio::offline::write_wav(&sound, 48000, 1, 16, &vec![0.1; 24000]).unwrap();
    k.ok("media_import", json!({"paths": [a, b, gone, sound]}));
    std::fs::remove_file(&gone).unwrap();
    let f = k.dir.join("m.html");
    let r = k.ok("report", json!({"op": "write", "list": "media", "path": f, "stills": true}));
    let html = std::fs::read_to_string(&f).unwrap();
    // row by row, in the order of the names
    let mut media: Vec<std::sync::Arc<MediaItem>> = k.p().media.values().cloned().collect();
    media.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
    let rows: Vec<&str> = html.split("<tr>").skip(2).collect();
    assert_eq!((r["rows"].as_u64(), rows.len()), (Some(4), 4), "{r}");
    for (m, row) in media.iter().zip(&rows) {
        let has = m.name != "gone.mp4" && !m.info.video.is_empty();
        assert_eq!(row.matches("data:image/jpeg;base64,").count(), has as usize, "{}", m.name);
        if !has {
            continue;
        }
        let jpeg = base64_decode(row.split("base64,").nth(1).unwrap().split('"').next().unwrap()).unwrap();
        let at = k.dir.join(format!("{}.jpg", m.id));
        std::fs::write(&at, jpeg).unwrap();
        let x = pn_media::load_image(&at).unwrap();
        let png = k.dir.join(format!("{}.png", m.id));
        k.ok("frame_save", json!({"op": "media", "ids": [format!("media:{}", m.id)], "at": [m.info.duration.secs() / 2.0], "width": x.w, "path": png}));
        let y = pn_media::load_image(&png).unwrap();
        assert_eq!(((x.w, x.h), x.w.max(x.h)), ((y.w, y.h), 320), "{}", m.name);
        let d = x.px.iter().zip(&y.px).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).sum::<f32>() / 3.0).sum::<f32>() / x.px.len() as f32;
        assert!(d < 0.04, "{}: {d}", m.name);
    }
    let notes = r["notes"].to_string();
    assert!(notes.contains("no picture of 'gone.mp4'") && !notes.contains("sound.wav"), "{notes}");
    let f = k.dir.join("without.html");
    k.ok("report", json!({"op": "write", "list": "media", "path": f}));
    assert!(!std::fs::read_to_string(&f).unwrap().contains("base64,"));
    let r = k.ok("report", json!({"op": "write", "list": "media", "path": k.dir.join("m.csv"), "stills": true}));
    assert!(r["notes"].to_string().contains("has no pictures"), "{r}");
}
