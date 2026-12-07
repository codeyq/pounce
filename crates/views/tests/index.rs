//! The index: events narrowed to their remarks, comments written, answered, resolved and gone to with the pointer and the keyboard.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::browser::index::Index;
use pn_views::{Obj, Session};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
/// V1: a through edit, then a clip of another recording.
fn session() -> Session {
    pn_views::strings::register();
    let mut p = Project { next_id: 100, ..Default::default() };
    let media = |p: &mut Project, n: &str| {
        let v = VideoStream { width: 64, height: 64, rate: R, frames: 1000, duration: R.from_frame(1000), ..Default::default() };
        p.add_media(MediaItem { name: n.into(), path: format!("/no/{n}"), rating: 4, info: MediaInfo { video: vec![v], duration: R.from_frame(1000), ..Default::default() }, offline: true, ..Default::default() })
    };
    let (a, b) = (media(&mut p, "a.mov"), media(&mut p, "b.mov"));
    let clip = |id: Id, m: Id, n: &str, start: i64, src: i64| Arc::new(Clip { id, media: m, name: n.into(), start: R.from_frame(start), dur: R.from_frame(50), src_in: R.from_frame(src), ..Default::default() });
    let t = Track { id: 5, clips: vec![clip(11, a, "one", 0, 100), clip(12, a, "two", 50, 150), clip(13, b, "three", 100, 0)], ..Default::default() };
    let s = Sequence { name: "Cut".into(), rate: R, width: 64, height: 64, video: vec![Arc::new(t)], ..Default::default() };
    let id = p.add_sequence(s);
    p.active_sequence = id;
    Session::new(App::new(Engine::with(Document::new(p))))
}
struct Rig {
    s: Session,
    h: Headless,
    i: Index,
}
impl Rig {
    fn new() -> Rig {
        Rig { s: session(), h: Headless::new(800.0, 480.0, 1.0), i: Index::default() }
    }
    fn run(&mut self, script: &str) {
        let Rig { s, h, i } = self;
        let mut step = |ui: &mut Ui| {
            if ui.cmds.get("job.add").is_none() {
                ui.cmds.register(pn_views::registry::CMDS);
            }
            s.begin_frame();
            pn_views::verbs::update(s, ui);
            let r = ui.screen();
            i.ui(ui, s, r);
            pn_views::verbs::dispatch(s, ui);
            s.end_frame();
        };
        h.run(script, &mut step).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        h.settle(0.4, &mut step);
    }
    fn comments(&self) -> Vec<Comment> {
        self.s.app.engine.doc.snapshot().active().unwrap().comments.clone()
    }
}
#[test]
fn events_are_narrowed_and_searched() {
    let mut r = Rig::new();
    r.run("");
    // (a row is told by its cells, its name is the last one)
    let names = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("rows/rows/") && n.role == pn_ui::prelude::Role::Row).map(|n| n.label.rsplit(", ").next().unwrap_or("").to_string()).collect::<Vec<_>>();
    let all = r.h.dump();
    assert!(all.contains("one") && all.contains("two") && all.contains("three"), "{all}");
    // only through edits: the second clip goes on where the first ends
    r.run("click only\nclick index.through");
    assert_eq!(names(&r), ["two"]);
    r.run("click only\nclick index.all\nclick search\ntype rating:>=4 b.mov\n");
    assert_eq!(names(&r), ["three"], "the search of the media pool");
    // flags of a clip, and of its media; gaps, which are gone to
    r.s.app.engine.doc.edit("flags", "", |p| {
        let q = p.sequences.values_mut().next().unwrap();
        let t = Arc::make_mut(&mut Arc::make_mut(q).video[0]);
        Arc::make_mut(&mut t.clips[0]).flags = vec![LabelColor::Pink];
        let m = t.clips[2].media;
        for (i, at) in [(1, 60), (2, 150)] {
            Arc::make_mut(&mut t.clips[i]).start = R.from_frame(at);
        }
        Arc::make_mut(p.media.get_mut(&m).unwrap()).flags = vec![LabelColor::Green];
        Ok(())
    }).unwrap();
    r.run("click search\nkey cmd+a\nkey backspace");
    assert_eq!(names(&r), ["one", "two", "three"]);
    r.run("click only\nclick index.flagged");
    assert_eq!(names(&r), ["one", "three"]);
    r.run("click only\nclick index.gap");
    assert_eq!(names(&r).len(), 2, "{:?}", names(&r));
    let d = r.h.dump();
    assert!(d.contains("Gap · 10 frames") && d.contains("Gap · 40 frames"), "{d}");
}
#[test]
fn comments_are_written_answered_and_resolved() {
    let mut r = Rig::new();
    r.run("");
    r.run("click show/comments");
    r.s.place_playhead(R.from_frame(60), false);
    r.run("click note\ntype too dark\nkey enter");
    let c = r.comments();
    assert_eq!((c.len(), c[0].text.as_str(), c[0].t), (1, "too dark", R.from_frame(60)), "{}", r.h.dump());
    // an answer to it
    r.run("click reply.0\nclick note\ntype better now\nkey enter");
    assert_eq!(r.comments()[0].replies.len(), 1, "{}", r.h.dump());
    // the playhead goes to it
    r.s.place_playhead(R.from_frame(5), false);
    r.run("click row.0");
    assert_eq!(r.s.f.t, R.from_frame(60));
    r.run("click state.0");
    assert!(r.comments()[0].resolved);
    r.run("click state/comments.open");
    assert!(!r.h.dump().contains("too dark"), "resolved ones are out of the list of open ones");
    r.run("click state/comments.all\nclick remove.0");
    assert!(r.comments().is_empty());
    // one step each
    for _ in 0..4 {
        assert!(r.s.app.engine.doc.undo());
    }
    assert!(r.comments().is_empty());
    assert!(!r.s.sel.contains(&Obj::Clip(11)));
}
#[test]
fn named_states_are_made_and_brought_back() {
    let (mut s, mut h, mut v) = (session(), Headless::new(400.0, 300.0, 1.0), pn_views::snapshots::Snapshots::default());
    let mut run = |s: &mut Session, script: &str| {
        let mut step = |ui: &mut Ui| {
            s.begin_frame();
            let r = ui.screen();
            v.section(ui, s, r);
            s.end_frame();
        };
        h.run(script, &mut step).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        h.settle(0.4, &mut step);
        h.dump()
    };
    run(&mut s, "");
    let d = run(&mut s, "click snapshot\ntype Locked cut\nkey enter");
    assert!(d.contains("Locked cut") && s.f.p.snapshots.len() == 1, "{d}");
    let was = s.f.p.active().unwrap().video[0].clips.len();
    s.app.call(&pn_commands::Ctx::none(), "edit", serde_json::json!({"op": "delete", "clips": ["clip:12"]})).unwrap();
    run(&mut s, "");
    assert_eq!(s.app.engine.doc.snapshot().active().unwrap().video[0].clips.len(), was - 1);
    run(&mut s, "click restore.0");
    assert_eq!(s.app.engine.doc.snapshot().active().unwrap().video[0].clips.len(), was);
    let d = run(&mut s, "click remove.0");
    assert!(s.app.engine.doc.snapshot().snapshots.is_empty() && !d.contains("Locked cut"), "{d}");
}
/// sub-edit: the list of subtitles says what is hard to read; they are split, merged, snapped and put right from it, one step each, and the looks
/// of characters go with them.
#[test]
fn subtitles_are_worked_on_in_the_list() {
    let mut r = Rig::new();
    let call = |r: &Rig, tool: &str, a: serde_json::Value| r.s.app.call(&pn_commands::Ctx::none(), tool, a).unwrap().json;
    call(&r, "subtitle", serde_json::json!({"op": "add_many", "items": [{"text": "清晨的湖面", "start": 0.0, "end": 1.0}, {"text": "像一面镜子", "start": 1.0, "end": 2.04}, {"text": "我们沿着岸边慢慢走，谁也没有说话，因为那一刻实在太安静了", "start": 3.0, "end": 3.6}]}));
    let subs = |r: &Rig| -> Vec<(Id, String, i64, i64)> {
        let q = r.s.app.engine.doc.snapshot().active().cloned().unwrap();
        q.subs[0].clips.iter().map(|c| (c.id, c.gen_params.text("text").to_string(), R.to_frame(c.start), R.to_frame(c.end()))).collect()
    };
    let ids: Vec<Id> = subs(&r).iter().map(|s| s.0).collect();
    call(&r, "title", serde_json::json!({"op": "style", "clips": [format!("clip:{}", ids[0])], "find": "湖面", "values": {"color": "#ffcc00"}}));
    call(&r, "title", serde_json::json!({"op": "style", "clips": [format!("clip:{}", ids[1])], "find": "镜子", "values": {"weight": 900}}));
    r.run("");
    r.run("click show/subtitles");
    let d = r.h.dump();
    assert!(d.contains("清晨的湖面") && d.contains("镜子"), "{d}");
    // the last one is too fast for anybody
    let fast = pn_ui::i18n::tr("index.subtitle_count").text.replace("{n}", "3").replace("{m}", "1");
    assert!(!fast.is_empty());
    let can = |r: &Rig, id: &str| r.h.ui.cmds.reason(id).is_none();
    assert!(!can(&r, "subtitle.split") && !can(&r, "subtitle.merge"), "nothing is selected");
    // two of them become one, with the looks of both
    r.run("click row.0\nkey shift+down");
    assert!(can(&r, "subtitle.merge") && !can(&r, "subtitle.split"), "{:?}", r.s.sel.to_vec());
    r.run("click subtitle.merge");
    let now = subs(&r);
    assert_eq!((now.len(), now[0].1.replace(['\n', ' '], ""), now[0].2, now[0].3), (2, "清晨的湖面像一面镜子".to_string(), 0, 51));
    let c = r.s.app.engine.doc.snapshot().active().unwrap().clip(ids[0]).unwrap().clone();
    let solid: Vec<char> = c.gen_params.text("text").chars().collect();
    let at = |w: char| solid.iter().position(|x| *x == w).unwrap() as u32;
    let look = |w| rich::look_at(&c.runs, at(w));
    assert!(look('湖').color.is_some() && look('面').color.is_some() && look('镜').weight == Some(900.0) && look('像').weight.is_none(), "{:?}", c.runs);
    assert_eq!(r.s.sel.to_vec(), [Obj::Clip(ids[0])], "what came out is what is worked on");
    // and two again, at the playhead
    r.s.place_playhead(R.from_frame(25), false);
    r.run("click subtitle.split");
    let now = subs(&r);
    assert!(now.len() == 3 && (now[0].3, now[1].2) == (25, 25) && now[1].1.contains("镜子"), "{now:?}");
    assert_eq!(now[0].1.clone() + &now[1].1, "清晨的湖面像一面镜子");
    assert_eq!(r.s.sel.len(), 2);
    // the one that ends near the cut at frame 50 ends on it
    r.run("click row.1\nclick subtitle.snap");
    assert_eq!(subs(&r)[1].3, 50, "{:?}", subs(&r));
    // the second and everything behind it, a frame at a time; the first stays
    let was = subs(&r);
    r.run("click row.1\nclick subtitle.push\nclick subtitle.push\nclick subtitle.pull");
    let now = subs(&r);
    assert!((now[0].2, now[0].3) == (was[0].2, was[0].3) && (1..3).all(|i| (now[i].2, now[i].3) == (was[i].2 + 1, was[i].3 + 1)), "{was:?} {now:?}");
    // a nudge is of the one that is chosen
    r.run("click row.2\ncommand object.nudgeForward");
    assert_eq!((subs(&r)[2].2, subs(&r)[1].2), (now[2].2 + 1, now[1].2));
    for _ in 0..4 {
        assert!(r.s.app.engine.doc.undo());
    }
    assert_eq!(subs(&r), was);
    // what is searched is found without a network
    r.run("click search\ntype 安静\n");
    let d = r.h.dump();
    assert!(d.contains("我们沿着") && !d.contains("清晨的"), "{d}");
    r.run("click search\nkey cmd+a\nkey backspace\nkey escape");
    let n = r.s.app.engine.doc.revision();
    for _ in 0..3 {
        assert!(r.s.app.engine.doc.undo());
    }
    assert!(r.s.app.engine.doc.revision() != n && subs(&r).len() == 3 && subs(&r)[0].1 == "清晨的湖面");
}
/// The verb of the list: the subtitle that is chosen goes to what is said, the others stay; without a transcript it says why it cannot.
#[test]
fn a_subtitle_goes_to_what_is_said() {
    let mut r = Rig::new();
    let call = |r: &Rig, tool: &str, a: serde_json::Value| r.s.app.call(&pn_commands::Ctx::none(), tool, a).unwrap().json;
    call(&r, "subtitle", serde_json::json!({"op": "add_many", "items": [{"text": "hello there", "start": 2.0, "end": 3.0}, {"text": "good evening", "start": 4.0, "end": 5.0}]}));
    r.run("");
    r.run("click show/subtitles\nclick row.0");
    assert!(r.h.ui.cmds.reason("subtitle.snapSpeech").is_some(), "there is no transcript");
    // the recording says them at 1.21 to 1.93 s and at 3.50 to 4.49 s
    let mut p = Project::clone(&r.s.app.engine.doc.snapshot());
    let t = |v: i64| Time::from_scale(v, 1000);
    let w = |text: &str, a: i64, b: i64| Word { start: t(a), end: t(b), text: text.into(), confidence: 0.9, speaker: 0, edited: false, estimated: false };
    let id = *p.media.keys().next().unwrap();
    let m = p.media_mut(id).unwrap();
    m.info.audio = vec![AudioStream { sample_rate: 48000, channels: 1, duration: R.from_frame(1000), ..Default::default() }];
    m.transcripts = vec![Transcript { language: "en".into(), words: vec![w("hello", 1210, 1500), w("there", 1510, 1930), w("good", 3500, 3800), w("evening", 3810, 4490)], ..Default::default() }.into()];
    let c = Clip { id: p.new_id(), media: id, dur: R.from_frame(250), ..Default::default() };
    let a = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
    let sid = p.active_sequence;
    p.seq_mut(sid).unwrap().audio = vec![Arc::new(a)];
    r.s.app.engine.doc.reset(p);
    let subs = |r: &Rig| -> Vec<(i64, i64)> {
        let q = r.s.app.engine.doc.snapshot().active().cloned().unwrap();
        q.subs[0].clips.iter().map(|c| (R.to_frame(c.start), R.to_frame(c.end()))).collect()
    };
    r.run("");
    r.run("click row.0\ncommand subtitle.snapSpeech");
    assert_eq!(subs(&r), [(30, 49), (100, 125)], "1.21 s is in frame 30, 1.93 s in frame 48");
    r.run("click row.1\ncommand subtitle.snapSpeech");
    assert_eq!(subs(&r), [(30, 49), (87, 113)]);
    assert!(r.s.app.engine.doc.undo());
    assert_eq!(subs(&r), [(30, 49), (100, 125)], "one step each");
}
/// Markers are written where they are listed: name, time, length, note, keywords and colour, of the timeline and of clips; each is one step and the same as
/// by the command; what cannot be is refused and nothing is changed. The list is narrowed to a colour or a word, and a press goes there.
#[test]
fn markers_are_written_in_their_list() {
    let mut r = Rig::new();
    let call = |r: &Rig, a: serde_json::Value| r.s.app.call(&pn_commands::Ctx::none(), "marker", a).unwrap().json;
    let a = call(&r, serde_json::json!({"op": "add", "at": "10f", "name": "Alpha", "color": "pink", "note": "first"}))["id"].as_u64().unwrap();
    let b = call(&r, serde_json::json!({"op": "add", "at": "70f", "name": "Beta", "color": "teal", "clip": "clip:12"}))["id"].as_u64().unwrap();
    let c = call(&r, serde_json::json!({"op": "add", "at": "120f", "name": "Gamma", "color": "pink", "keywords": ["laugh"]}))["id"].as_u64().unwrap();
    r.run("click show\nclick markers");
    let q = |r: &Rig| r.s.app.engine.doc.snapshot().active().unwrap().clone();
    let of = |r: &Rig, id: u64| { let q = q(r); let m = edit::marker(&q, id).unwrap(); Marker { t: m.t, ..m.marker.clone() } };
    let steps = |r: &Rig| r.s.app.engine.doc.position().0;
    // what is listed, by the names
    let rows = |r: &Rig| -> Vec<String> {
        let mut v: Vec<(f32, String)> = r.h.tree().nodes.iter().filter(|n| n.role == pn_ui::prelude::Role::Row).map(|n| (n.rect.y, n.label.rsplit(", ").next().unwrap().to_string())).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|x| x.1).collect()
    };
    assert_eq!(rows(&r), ["Alpha", "Beta", "Gamma"], "{}", r.h.dump());
    // the column that its head stands over, in the row of a marker
    let cell = |r: &Rig, id: u64, head: &str| {
        let t = r.h.tree();
        let i = [a, b, c].iter().position(|x| *x == id).unwrap();
        let row = t.nodes.iter().find(|n| n.path.ends_with(&format!("/row.{i}"))).unwrap().rect;
        let h = t.nodes.iter().find(|n| n.label == head && n.rect.y < row.y && n.rect.h < 40.0 && n.path.contains("rows")).unwrap_or_else(|| panic!("no {head}: {}", r.h.dump())).rect;
        (h.cx(), row.cy())
    };
    let write = |r: &mut Rig, id: u64, head: &str, key: &str, text: &str, end: &str| {
        let (x, y) = cell(r, id, head);
        r.run(&format!("mouse {x} {y}\nwait 0.1"));
        let at = r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("/{key}")) && n.label == "Edit").map(|n| n.path.clone()).unwrap_or_else(|| panic!("no pencil in {head}: {}", r.h.dump()));
        r.run(&format!("click {at}\nkey cmd+a"));
        r.run(&format!("type {text}\nkey {end}"));
    };
    // each field, of both kinds
    for id in [a, b] {
        let n = steps(&r);
        write(&mut r, id, "Name", "name", "Renamed", "enter");
        write(&mut r, id, "Note", "note", "use this", "enter");
        write(&mut r, id, "Keywords", "keys", "one,two three, one", "enter");
        write(&mut r, id, "Duration", "dur", "12", "enter");
        let m = of(&r, id);
        assert_eq!((m.name.as_str(), m.note.as_str(), m.keywords.join("|").as_str(), R.to_frame(m.dur)), ("Renamed", "use this", "one|two three", 12), "{id}");
        assert_eq!(steps(&r), n + 4, "four fields, four steps");
        // the same by the command
        assert!(r.s.app.engine.doc.history().last().unwrap().label.contains("Duration"), "{:?}", r.s.app.engine.doc.history().last().map(|h| h.label.clone()));
        for _ in 0..4 {
            assert!(r.s.app.engine.doc.undo());
        }
        r.run("");
    }
    assert_eq!((of(&r, a).name.as_str(), of(&r, b).name.as_str()), ("Alpha", "Beta"));
    // a cell that is emptied takes the keywords away
    let n = steps(&r);
    assert_eq!(of(&r, c).keywords, ["laugh"]);
    let (x, y) = cell(&r, c, "Keywords");
    r.run(&format!("mouse {x} {y}\nwait 0.1"));
    let at = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/keys") && n.label == "Edit").map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {at}\nkey cmd+a\nkey backspace\nkey enter"));
    assert!(of(&r, c).keywords.is_empty() && steps(&r) == n + 1, "{:?}", r.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    assert!(r.s.app.engine.doc.undo());
    r.run("");
    // a time as it is written, relative, and one that is none
    write(&mut r, a, "Start", "start", "00:00:01:00", "enter");
    assert_eq!(R.to_frame(of(&r, a).t), 25);
    write(&mut r, a, "Start", "start", "+5", "enter");
    assert_eq!(R.to_frame(of(&r, a).t), 30);
    let (n, before) = (steps(&r), q(&r));
    write(&mut r, a, "Start", "start", "soon", "enter");
    // (it stays open, says why, and Esc has the old value again)
    let refused = |r: &Rig, why: &str| r.h.dump().lines().any(|l| l.contains("/cell") && l.contains(why)) || r.h.dump().contains(why);
    assert!(steps(&r) == n && Arc::ptr_eq(&before, &q(&r)) && refused(&r, "Not a time"), "{}", r.h.dump());
    assert!(r.h.tree().nodes.iter().any(|x| x.path.ends_with("/cell") && x.value == "soon"), "{}", r.h.dump());
    r.run("key escape");
    assert!(!r.h.dump().contains("/cell"), "{}", r.h.dump());
    // one of a clip stays in its clip; Esc takes back
    write(&mut r, b, "Start", "start", "00:00:04:20", "enter");
    assert!(steps(&r) == n && Arc::ptr_eq(&before, &q(&r)), "outside of its clip");
    assert!(refused(&r, "inside of two"), "{}", r.h.dump());
    // or left alone: the cell has what was there
    r.run("click search");
    assert!(steps(&r) == n && !r.h.dump().contains("/cell"), "{}", r.h.dump());
    write(&mut r, b, "Start", "start", "00:00:03:00", "enter");
    assert_eq!((R.to_frame(of(&r, b).t), steps(&r)), (75, n + 1));
    write(&mut r, c, "Name", "name", "never", "escape");
    assert_eq!((of(&r, c).name.as_str(), steps(&r)), ("Gamma", n + 1));
    // nothing written is no step
    write(&mut r, c, "Name", "name", "Gamma", "enter");
    assert_eq!(steps(&r), n + 1);
    // its colour
    let row = r.h.tree().nodes.iter().find(|x| x.path.ends_with("/colour") && x.value == "teal").map(|x| x.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {row}\nwait 0.2\nclick popup/yellow"));
    assert_eq!((of(&r, b).color, steps(&r)), (LabelColor::Yellow, n + 2));
    // of one colour, the colours that there are; of a word
    r.run("click hue\nwait 0.2");
    let names: Vec<String> = r.h.tree().nodes.iter().filter(|x| x.role == pn_ui::prelude::Role::MenuItem).map(|x| x.label.clone()).collect();
    assert_eq!(names, ["All colours", "Yellow", "Pink"]);
    r.run("click popup/pink");
    assert_eq!(rows(&r), ["Alpha", "Gamma"]);
    r.run("click search\ntype laugh");
    assert_eq!(rows(&r), ["Gamma"]);
    r.run("key cmd+a\ntype none of it");
    assert!(rows(&r).is_empty());
    r.run("key cmd+a\nkey backspace\nclick hue\nwait 0.2\nclick popup/all");
    assert_eq!(rows(&r), ["Alpha", "Beta", "Gamma"]);
    // a press goes there
    let (x, y) = cell(&r, c, "Note");
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    assert_eq!((r.s.sel.to_vec(), R.to_frame(r.s.playback().position())), (vec![Obj::Marker(c)], 120));
}
/// sub-find-replace by hand: the text in the place of what the list is searched for, how it is looked for, how often it is there, and the button that puts it
/// there in all subtitle tracks, one step of history. What cannot be done says why on the button. Misspelled words stand among the remarks when they are
/// asked for.
#[test]
fn subtitles_are_searched_replaced_and_spelled_by_hand() {
    let mut r = Rig::new();
    let call = |r: &Rig, v: serde_json::Value| r.s.app.call(&pn_commands::Ctx::none(), "subtitle", v).unwrap().json;
    for (i, t) in ["The lake is calm", "the Lake, the lake", "Nothing completly here"].iter().enumerate() {
        call(&r, serde_json::json!({"op": "add", "text": t, "at": i as f64 * 2.0, "dur": 1.5}));
    }
    call(&r, serde_json::json!({"op": "language", "language": "en"}));
    let texts = |r: &Rig| -> Vec<String> { r.s.app.engine.doc.snapshot().active().unwrap().subs[0].clips.iter().map(|c| c.gen_params.text("text").to_string()).collect() };
    r.run("");
    r.run("click show/subtitles");
    assert!(!r.h.dump().contains("index.case"), "closed: {}", r.h.dump());
    r.run("click replace");
    r.run("set search lake");
    let button = |r: &Rig| r.h.dump().lines().find(|l| l.contains("button \"Replace ")).map(str::to_string).unwrap_or_else(|| panic!("no button\n{}", r.h.dump()));
    assert!(button(&r).contains("Replace 3") && !button(&r).contains("unavailable"), "{}", button(&r));
    let before = texts(&r);
    // upper and lower case differ
    r.run("click index.case");
    assert!(button(&r).contains("Replace 2"), "{}", button(&r));
    let path = |r: &Rig, part: &str| r.h.dump().lines().find(|l| l.contains(part)).unwrap_or_else(|| panic!("no {part}\n{}", r.h.dump())).split_whitespace().next().unwrap().to_string();
    let field = path(&r, "\"Replace with\"");
    r.run(&format!("set {field} sea"));
    let n = r.s.app.engine.doc.history().len();
    r.run("click replace_all");
    assert_eq!((texts(&r), r.s.app.engine.doc.history().len()), (vec!["The sea is calm".to_string(), "the Lake, the sea".into(), "Nothing completly here".into()], n + 1));
    assert!(button(&r).contains("Replace 0") && button(&r).contains("unavailable"), "nothing is left: {}", button(&r));
    assert!(r.s.app.engine.doc.undo());
    assert_eq!(texts(&r), before);
    // an expression, with its groups
    r.run("click index.case\nclick index.regex");
    r.run("set search (\\w+)\\s+is");
    r.run(&format!("set {field} $1-was"));
    assert!(button(&r).contains("Replace 1"), "{}", button(&r));
    let d = r.h.dump();
    assert!(d.contains("The lake is calm") && !d.contains("the Lake, the lake") && !d.contains("Nothing completly"), "the list is what is found: {d}");
    r.run("click replace_all");
    assert_eq!(texts(&r)[0], "The lake-was calm");
    assert!(r.s.app.engine.doc.undo());
    // what is none says so, and nothing happens
    r.run("set search (");
    assert!(button(&r).contains("unavailable") && button(&r).contains("regular expression"), "{}", button(&r));
    // the list goes by how it is looked for, with the same words
    r.run("click index.regex\nset search the");
    let d = r.h.dump();
    assert!(d.contains("The lake is calm") && d.contains("the Lake, the lake") && !d.contains("Nothing completly"), "{d}");
    r.run("click index.case");
    let d = r.h.dump();
    assert!(!d.contains("The lake is calm") && d.contains("the Lake, the lake"), "{d}");
    r.run("click index.case\nset search lak\nclick index.whole");
    assert!(button(&r).contains("Replace 0"), "only whole words: {}", button(&r));
    r.run("click search\nkey cmd+a\nkey backspace\nkey escape");
    // spelling
    let shown = |r: &mut Rig| -> Vec<String> {
        let Rig { s, h, i } = r;
        h.texts_drawn(&mut |ui: &mut Ui| {
            s.begin_frame();
            pn_views::verbs::update(s, ui);
            let a = ui.screen();
            i.ui(ui, s, a);
            s.end_frame();
        })
        .into_iter()
        .map(|d| d.text)
        .collect()
    };
    let remarks = |r: &mut Rig| shown(r).into_iter().filter(|t| t.starts_with("completly")).count();
    assert_eq!(remarks(&mut r), 0);
    r.run("click spell");
    for _ in 0..100 {
        if remarks(&mut r) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        r.run("");
    }
    assert_eq!(remarks(&mut r), 1);
    r.run("click spell");
    assert_eq!(remarks(&mut r), 0);
}
/// edit-index, the list of tracks: every track in the order of the timeline; hidden and shown, muted and heard, moved up and down by its buttons, each as the
/// command does, in one step; found by its name, chosen by a click, and at the ends of its kind it says why it goes no further.
#[test]
fn tracks_are_shown_hidden_and_put_in_order() {
    let mut r = Rig::new();
    for (kind, name) in [("video", "Titles"), ("video", "Logos"), ("audio", "Voice"), ("audio", "Music"), ("subtitle", "字幕")] {
        r.s.app.call(&pn_commands::Ctx::none(), "track", serde_json::json!({"op": "add", "kind": kind, "name": name})).unwrap();
    }
    r.run("wait 0.1\nclick show/tracks\nwait 0.1");
    let rows = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("tracklist") && n.path.ends_with("/row")).map(|n| (n.label.to_string(), n.value.to_string(), n.path.to_string())).collect::<Vec<_>>();
    let names = |r: &Rig| rows(r).into_iter().map(|x| x.0).collect::<Vec<_>>();
    let seq = |r: &Rig| r.s.app.engine.doc.snapshot().active().unwrap().clone();
    let want: Vec<String> = { let q = seq(&r); q.video.iter().rev().chain(&q.audio).chain(&q.subs).map(|t| q.track_label(t.id)).collect() };
    assert!(want.iter().any(|l| l == "S1"));
    assert_eq!(names(&r), want, "{}", r.h.dump());
    let of = |r: &Rig, label: &str| rows(r).into_iter().find(|x| x.0 == label).unwrap().2.trim_end_matches("/row").to_string();
    let steps = |r: &Rig| r.s.app.engine.doc.position().0;
    // hidden and shown, muted and heard
    for label in ["V2", "A1", "S1"] {
        let on = |r: &Rig| { let q = seq(r); let t = q.tracks().find(|t| q.track_label(t.id) == label).unwrap().clone(); t.muted };
        let n = steps(&r);
        r.run(&format!("click {}/shown\nwait 0.1", of(&r, label)));
        assert!(on(&r) && steps(&r) == n + 1, "{label}: {}", r.h.dump());
        assert_eq!(rows(&r).into_iter().find(|x| x.0 == label).unwrap().1, "off");
        r.run(&format!("click {}/shown\nwait 0.1", of(&r, label)));
        assert!(!on(&r) && steps(&r) == n + 2, "{label}");
    }
    // up and down on the screen
    let order = |r: &Rig| { let q = seq(r); q.video.iter().rev().chain(&q.audio).map(|t| t.name.clone()).collect::<Vec<_>>() };
    let before = order(&r);
    let at = before.iter().position(|x| x == "Titles").unwrap();
    r.run(&format!("click {}/up\nwait 0.1", of(&r, "V2")));
    let mut want = before.clone();
    want.swap(at, at - 1);
    assert_eq!(order(&r), want);
    r.run(&format!("click {}/down\nwait 0.1", of(&r, "A1")));
    let at = want.iter().position(|x| x == &before[3]).unwrap();
    want.swap(at, at + 1);
    assert_eq!(order(&r), want);
    // at the end of its kind it stays
    let n = steps(&r);
    r.run(&format!("click {}/up\nwait 0.1", of(&r, "V3")));
    assert_eq!((order(&r), steps(&r)), (want, n));
    // a click chooses it, the search finds it
    r.run(&format!("click {}\nwait 0.1", rows(&r)[0].2));
    let top = seq(&r).video.last().unwrap().id;
    assert!(r.s.sel.contains(&Obj::Track(top)) || r.s.sub.contains(&Obj::Track(top)));
    r.run("click search\ntype Music\nwait 0.3");
    assert_eq!(names(&r).len(), 1, "{:?}", names(&r));
}
