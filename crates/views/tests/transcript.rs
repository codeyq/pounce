//! Transcript panel: words are read from the timeline and from recordings, chosen, taken out, corrected, placed and built into a rough cut, each
//! with the commands that everything else uses, one step of history each.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_speech::recognise::Heard;
use pn_speech::script::Script;
use pn_ui::prelude::{Headless, Role, Ui};
use pn_views::browser::{Browser, ShowTab, View};
use pn_views::{Obj, Session};
use std::sync::Arc;

type Id = pn_base::Id;
/// The recogniser belongs to the process.
static ONE: Mutex<()> = Mutex::new(());
fn ms(v: i64) -> Time {
    Time::from_scale(v, 1000)
}
const TALK: &str = "Before sunrise, the valley is silent. Um, the first light uh touches the summit. We forgot what day it was.";
/// One word every half second; sentences after a second more.
fn transcript() -> Transcript {
    let mut at = 500;
    let words = TALK
        .split(' ')
        .map(|t| {
            let w = Word { confidence: if t == "touches" { 0.3 } else { 0.9 }, ..Word::new(ms(at), ms(at + 400), t) };
            at += if t.ends_with('.') { 1500 } else { 500 };
            w
        })
        .collect();
    Transcript { language: "en".into(), words, ..Default::default() }
}
struct Rig {
    s: Session,
    b: Browser,
    h: Headless,
    talk: Id,
    seq: Id,
}
fn step(s: &mut Session, b: &mut Browser, ui: &mut Ui) {
    if ui.cmds.get("media.import").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    let r = rect(0.0, 0.0, 354.0, 700.0);
    b.ui(ui, s, r, View::All);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new() -> Rig {
        Rig::with(|_, _| {})
    }
    fn with(f: impl FnOnce(&mut Project, Id)) -> Rig {
        pn_views::strings::register();
        pn_speech::use_recogniser(Arc::new(Script::new("en", vec![Heard { start: 1.0, end: 2.0, text: "word".into(), confidence: 0.9 }])));
        let r = FrameRate::new(25, 1);
        let mut p = Project::default();
        let d = Time::SECOND * 30;
        let info = MediaInfo {
            duration: d,
            video: vec![VideoStream {
                codec: "h264".into(),
                width: 640,
                height: 360,
                rate: r,
                frames: 750,
                duration: d,
                par: 1.0,
                ..Default::default()
            }],
            audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
            ..Default::default()
        };
        let talk = p.add_media(MediaItem {
            name: "talk".into(),
            path: "/talk.mov".into(),
            offline: true,
            info,
            transcripts: vec![Arc::new(transcript())],
            ..Default::default()
        });
        let link = p.new_id();
        let mut track = |p: &mut Project, kind| {
            let c = Arc::new(Clip { id: p.new_id(), media: talk, link, dur: d, name: "talk".into(), ..Default::default() });
            Arc::new(Track { id: p.new_id(), kind, clips: vec![c], ..Default::default() })
        };
        let (v, a) = (track(&mut p, TrackKind::Video), track(&mut p, TrackKind::Audio));
        let seq = p.add_sequence(Sequence {
            name: "cut".into(),
            rate: r,
            width: 640,
            height: 360,
            video: vec![v],
            audio: vec![a],
            ..Default::default()
        });
        p.active_sequence = seq;
        f(&mut p, talk);
        let mut r = Rig {
            s: Session::new(App::new(Engine::with(Document::new(p)))),
            b: Browser::default(),
            h: Headless::new(354.0, 700.0, 1.0),
            talk,
            seq,
        };
        for _ in 0..20 {
            r.idle();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        r.frame(|ui| ui.post(ShowTab("transcript")));
        r.idle();
        r.idle();
        r
    }
    fn frame(&mut self, f: impl Fn(&mut Ui)) {
        let Rig { s, b, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui| {
            f(ui);
            step(s, b, ui)
        });
    }
    fn idle(&mut self) {
        self.frame(|_| {})
    }
    fn run(&mut self, script: &str) {
        let Rig { s, b, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui| step(s, b, ui)) {
            panic!("{script}: {e:#}\n{}", h.dump());
        }
        h.settle(0.3, &mut |ui| step(s, b, ui));
    }
    fn p(&self) -> ProjectRef {
        self.s.app.engine.doc.snapshot()
    }
    fn q(&self) -> SequenceRef {
        self.p().seq(self.seq).cloned().unwrap()
    }
    fn text(&self) -> String {
        pn_speech::timeline::text(&pn_speech::timeline::said(&self.p(), self.p().active().unwrap(), true))
    }
    /// Path of a word in the automation tree.
    fn word(&self, i: usize) -> String {
        let d = self.h.dump();
        let l = d
            .lines()
            .find(|l| l.contains(&format!("/w{i} ")) || l.trim_end().ends_with(&format!("/w{i}")))
            .unwrap_or_else(|| panic!("no word {i}\n{d}"));
        l.split_whitespace().find(|t| t.ends_with(&format!("/w{i}"))).unwrap().to_string()
    }
    fn click(&mut self, i: usize) {
        let w = self.word(i);
        self.run(&format!("click {w}"))
    }
}
#[test]
fn a_click_brings_the_playhead_to_the_word() {
    let _g = ONE.lock();
    let mut r = Rig::new();
    assert!(r.word(0).contains("transcript"), "{}", r.h.dump());
    r.click(3);
    // "valley": 2.0 s
    assert_eq!(r.s.f.t.max(r.s.playback().position()), ms(2000));
    let c = r.q().audio[0].clips[0].id;
    assert_eq!(r.s.sel.lead, Some(Obj::Clip(c)));
}
#[test]
fn chosen_words_are_taken_out() {
    let _g = ONE.lock();
    let mut r = Rig::new();
    r.click(6);
    r.run("key shift+backspace");
    assert_eq!(r.text(), TALK.replace("Um, ", ""));
    let q = r.q();
    assert_eq!((q.video[0].clips.len(), q.audio[0].clips.len()), (2, 2), "picture and sound");
    assert_eq!(q.video[0].clips[1].start, q.audio[0].clips[1].start);
    assert!(q.duration() < Time::SECOND * 30);
    r.run("key cmd+z");
    assert_eq!((r.text().as_str(), r.q().duration()), (TALK, Time::SECOND * 30));
    // a drag over words, then a gap instead of a ripple (GT-3)
    let (a, b) = (r.word(6), r.word(9));
    r.run(&format!("dragto {a} {b}"));
    r.run("key backspace");
    assert_eq!((r.text(), r.q().duration()), (TALK.replace("Um, the first light ", ""), Time::SECOND * 30));
    r.run("key cmd+z");
    // Esc lets go of the words: nothing is removed, the clip least of all
    r.click(2);
    r.run("key escape\nkey shift+backspace\nkey backspace");
    assert_eq!(r.q().duration(), Time::SECOND * 30, "{}", r.text());
}
/// (ui-accessibility) Without a pointer: the words are one stop, the arrows go from word to word and the playhead with them, ⇧ takes more, ⌫ takes them out.
#[test]
fn words_are_chosen_by_keys() {
    let mut r = Rig::new();
    r.h.ui.opts.full_keyboard = Some(true);
    r.idle();
    let stop = r.h.tree().nodes.iter().find(|n| n.role == Role::List && n.path.contains("transcript")).unwrap_or_else(|| panic!("{}", r.h.dump())).clone();
    let t = |r: &Rig| r.s.f.t;
    let (mut come, at) = (false, t(&r));
    for _ in 0..60 {
        r.run("key tab");
        come |= r.h.focus() == stop.id;
        if come {
            break;
        }
    }
    assert!(come, "Tab comes to the words");
    r.idle();
    assert_eq!(t(&r), at, "coming to them chooses nothing");
    r.run("key cmd+up");
    assert!((t(&r) - ms(500)).abs() <= ms(40), "the first word: {:?}", t(&r));
    r.run("key down\nkey down");
    assert!((t(&r) - ms(1500)).abs() <= ms(40), "{:?}", t(&r));
    r.run("key up");
    assert!((t(&r) - ms(1000)).abs() <= ms(40), "{:?}", t(&r));
    // three of them, and one less
    r.run("key shift+down\nkey shift+down\nkey shift+up");
    let before = r.q().duration();
    r.run("key shift+backspace");
    // two words of half a second each
    assert!((before - r.q().duration() - ms(1000)).abs() <= ms(200), "{:?} {:?}", before, r.q().duration());
    assert!(r.s.app.engine.doc.undo());
    r.run("key cmd+down");
    assert!(t(&r) > ms(9000), "the last word: {:?}", t(&r));
}
#[test]
fn spelling_is_corrected_in_place() {
    let _g = ONE.lock();
    let mut r = Rig::new();
    r.click(11);
    r.run("key enter");
    r.run("key cmd+a\ntype touched\nkey enter");
    assert_eq!(r.text(), TALK.replace("touches", "touched"));
    let t = r.p().media[&r.talk].transcripts[0].clone();
    assert!(t.words[11].edited && !t.words[10].edited);
    r.run("key cmd+z");
    assert_eq!(r.text(), TALK);
}
#[test]
fn fillers_are_shown_before_they_go() {
    let _g = ONE.lock();
    let mut r = Rig::new();
    let w = r.s.f.rev;
    r.run("command transcript.fillers");
    assert_eq!(r.s.f.rev, w, "nothing has happened yet");
    let d = r.h.dump();
    assert!(d.contains("transcript.take_out"), "{d}");
    let b =
        d.lines().find(|l| l.contains("transcript.take_out")).unwrap().split_whitespace().find(|t| t.contains('/')).unwrap().to_string();
    r.run(&format!("click {b}"));
    assert_eq!(r.text(), TALK.replace("Um, ", "").replace("uh ", ""));
    assert!(!r.h.dump().contains("transcript.take_out"));
}
#[test]
fn a_search_finds_and_a_rough_cut_is_built() {
    let _g = ONE.lock();
    let mut r = Rig::new();
    let field =
        r.h.dump()
            .lines()
            .find(|l| l.contains("transcript/search"))
            .unwrap()
            .split_whitespace()
            .find(|t| t.ends_with("transcript/search"))
            .unwrap()
            .to_string();
    r.run(&format!("set {field} summit"));
    // two sentences in the order in which they are pressed: the second first
    let (a, b, c, d) = (r.word(14), r.word(19), r.word(0), r.word(5));
    r.run(&format!("click {a}\nmods shift\nclick {b}\nmods"));
    r.run(&format!("mods cmd\nclick {c}\nmods\nmods shift\nclick {d}\nmods"));
    r.run("command transcript.assemble");
    let p = r.p();
    let q = p.active().unwrap();
    assert!(q.id != r.seq, "a timeline of its own");
    assert_eq!(r.text(), "We forgot what day it was. Before sunrise, the valley is silent.");
    r.run("key cmd+z");
    assert_eq!(r.p().sequences.len(), 1);
}
/// txt-speakers: where several people speak, one of them is chosen: only their words are shown, found, chosen (what lies between is not among them, however
/// far a choice reaches), taken out and built from; with nobody chosen all are there again. A name that goes shows everybody.
#[test]
fn the_words_of_one_speaker() {
    let _g = ONE.lock();
    let mut r = Rig::with(|p, talk| {
        let mut t = transcript();
        for (i, w) in t.words.iter_mut().enumerate() {
            w.speaker = if (6..14).contains(&i) { 2 } else { 1 };
        }
        t.speakers = vec![Speaker { id: 1, name: "Anna".into(), ..Default::default() }, Speaker { id: 2, name: "Bo".into(), ..Default::default() }];
        p.media_mut(talk).unwrap().transcripts = vec![Arc::new(t)];
    });
    let shown = |r: &Rig| -> Vec<usize> { (0..20).filter(|i| r.h.dump().lines().any(|l| l.contains(&format!("/w{i} ")))).collect() };
    let all: Vec<usize> = (0..20).collect();
    let anna: Vec<usize> = all.iter().copied().filter(|i| !(6..14).contains(i)).collect();
    assert_eq!(shown(&r), all);
    let choose = |r: &mut Rig, name: &str| {
        let path = r.h.dump().lines().find(|l| l.contains("transcript/speaker")).unwrap_or_else(|| panic!("{}", r.h.dump())).split_whitespace().find(|t| t.ends_with("transcript/speaker")).unwrap().to_string();
        r.run(&format!("click {path}\nwait 0.2"));
        let p = r.h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.label == name && !n.visible.is_empty()).unwrap_or_else(|| panic!("no {name}\n{}", r.h.dump())).rect.center();
        r.run(&format!("mouse {0} {1}\nwait 0.2\ndown {0} {1}\nup {0} {1}\nwait 0.2", p.x, p.y));
    };
    choose(&mut r, "Anna");
    assert_eq!(shown(&r), anna);
    // found: "the" is said by Anna once and by Bo twice
    let field = r.h.dump().lines().find(|l| l.contains("transcript/search")).unwrap().split_whitespace().find(|t| t.ends_with("transcript/search")).unwrap().to_string();
    r.run(&format!("set {field} the"));
    let info = |r: &mut Rig| -> Vec<String> {
        let Rig { s, b, h, .. } = r;
        h.texts_drawn(&mut |ui: &mut Ui| step(s, b, ui)).into_iter().map(|d| d.text).collect()
    };
    let texts = info(&mut r);
    assert!(texts.contains(&"1 found".to_string()), "{texts:?}");
    r.run(&format!("set {field} \"\""));
    // from the first sentence to the last, over what Bo says
    let (a, b) = (r.word(2), r.word(16));
    r.run(&format!("click {a}\nmods shift\nclick {b}\nmods"));
    r.run("command transcript.assemble");
    assert_eq!(r.text(), "the valley is silent. We forgot what");
    r.run("key cmd+z");
    r.run(&format!("click {a}\nmods shift\nclick {b}\nmods\nkey shift+backspace"));
    assert_eq!(r.text(), "Before sunrise, Um, the first light uh touches the summit. day it was.");
    r.run("key cmd+z");
    choose(&mut r, "Bo");
    assert_eq!(shown(&r), (6..14).collect::<Vec<_>>());
    choose(&mut r, "Everybody");
    assert_eq!(shown(&r), all);
    // the name goes: everybody
    choose(&mut r, "Bo");
    let talk = r.talk;
    r.s.app.call(&pn_commands::Ctx::none(), "transcript", serde_json::json!({"op": "speaker", "id": talk, "speaker": 2, "name": "Cem"})).unwrap();
    r.idle();
    r.idle();
    assert_eq!(shown(&r), all);
    r.s.app.call(&pn_commands::Ctx::none(), "transcript", serde_json::json!({"op": "speaker", "id": talk, "speaker": 2, "into": 1})).unwrap();
    r.idle();
    r.idle();
    assert!(!r.h.dump().contains("transcript/speaker"), "one person: nobody to choose\n{}", r.h.dump());
}
/// txt-speakers in the window: the speaker that is chosen is renamed and merged into another, in all recordings in which that name stands; one step each, and it says why it
/// is not done when the name is taken.
#[test]
fn speakers_are_named_and_merged_by_hand() {
    let _g = ONE.lock();
    let mut r = Rig::with(|p, talk| {
        let mut t = transcript();
        for (i, w) in t.words.iter_mut().enumerate() {
            w.speaker = [1, 2, 3][if i < 6 { 0 } else if i < 14 { 1 } else { 2 }];
        }
        t.speakers = vec![Speaker { id: 1, name: "Anna".into(), ..Default::default() }, Speaker { id: 2, name: "Bo".into(), ..Default::default() }, Speaker { id: 3, name: String::new(), ..Default::default() }];
        p.media_mut(talk).unwrap().transcripts = vec![Arc::new(t)];
    });
    let path = |r: &Rig, part: &str| r.h.dump().lines().find(|l| l.contains(part)).unwrap_or_else(|| panic!("no {part}\n{}", r.h.dump())).split_whitespace().find(|t| t.contains(part)).unwrap().to_string();
    let choose = |r: &mut Rig, name: &str| {
        let p = path(r, "transcript/speaker");
        r.run(&format!("click {p}\nwait 0.2"));
        let p = r.h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.label == name && !n.visible.is_empty()).unwrap_or_else(|| panic!("no {name}\n{}", r.h.dump())).rect.center();
        r.run(&format!("mouse {0} {1}\nwait 0.2\ndown {0} {1}\nup {0} {1}\nwait 0.2", p.x, p.y));
    };
    let menu = |r: &mut Rig| {
        let p = path(r, "transcript/person");
        r.run(&format!("click {p}\nwait 0.2"));
    };
    let item = |r: &mut Rig, label: &str| {
        let p = r.h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.label == label && !n.visible.is_empty()).unwrap_or_else(|| panic!("no {label}\n{}", r.h.dump())).rect.center();
        r.run(&format!("mouse {0} {1}\nwait 0.2\ndown {0} {1}\nup {0} {1}\nwait 0.2", p.x, p.y));
    };
    let of = |r: &Rig| -> Vec<(u32, String)> { let p = r.p(); p.media[&r.talk].transcripts[0].speakers.iter().map(|s| (s.id, s.name.clone())).collect() };
    let who = |r: &Rig| -> Vec<u32> { let p = r.p(); p.media[&r.talk].transcripts[0].words.iter().map(|w| w.speaker).collect() };
    // nobody chosen: there is nothing to rename
    assert!(!r.h.dump().contains("transcript/person"));
    choose(&mut r, "Bo");
    menu(&mut r);
    item(&mut r, "Rename…");
    let field = path(&r, "name_of");
    r.run(&format!("set {field} Cem\nwait 0.2"));
    assert_eq!(of(&r), [(1, "Anna".to_string()), (2, "Cem".to_string()), (3, String::new())]);
    assert!(r.h.dump().contains("Cem"), "{}", r.h.dump());
    r.run("key cmd+z");
    assert_eq!(of(&r)[1].1, "Bo", "one step");
    // a name that is taken: it says so and nothing is named
    choose(&mut r, "Bo");
    menu(&mut r);
    item(&mut r, "Rename…");
    let field = path(&r, "name_of");
    r.run(&format!("set {field} Anna\nwait 0.2"));
    assert_eq!(of(&r)[1].1, "Bo");
    assert!(r.h.ui.hint().contains("merge"), "{}", r.h.ui.hint());
    // escape leaves it
    choose(&mut r, "Bo");
    menu(&mut r);
    item(&mut r, "Rename…");
    let field = path(&r, "name_of");
    r.run(&format!("click {field}\ntype Nobody\nkey escape\nwait 0.2"));
    assert_eq!(of(&r)[1].1, "Bo");
    // the unnamed one is Speaker 3: named like everybody
    choose(&mut r, "Speaker 3");
    menu(&mut r);
    item(&mut r, "Rename…");
    let field = path(&r, "name_of");
    r.run(&format!("set {field} Dee\nwait 0.2"));
    assert_eq!(of(&r)[2], (3, "Dee".to_string()));
    // merged: the words go to the other, who goes from the list; the words that are shown are theirs
    choose(&mut r, "Bo");
    menu(&mut r);
    item(&mut r, "Merge into Anna");
    assert_eq!(of(&r), [(1, "Anna".to_string()), (3, "Dee".to_string())]);
    assert!(who(&r)[..14].iter().all(|k| *k == 1) && who(&r)[14..].iter().all(|k| *k == 3), "{:?}", who(&r));
    r.run("key cmd+z");
    assert_eq!(of(&r).len(), 3, "one step");
}
/// txt-edit: a paragraph is carried by its head and put down between others: what is said there goes there with picture and sound, one step of history; Escape
/// and a place beside itself leave everything; the paragraphs of a recording are not carried.
/// Three sentences with pauses that make paragraphs of them.
fn three() -> Rig {
    Rig::with(|p, talk| {
        let mut t = transcript();
        for (i, w) in t.words.iter_mut().enumerate() {
            let by = ms(3000) * [(6, 1), (14, 2)].iter().filter(|x| i >= x.0).map(|x| x.1 - (x.1 - 1)).sum::<i64>();
            (w.start, w.end) = (w.start + by, w.end + by);
        }
        p.media_mut(talk).unwrap().transcripts = vec![Arc::new(t)];
    })
}
/// (ui-accessibility) `[` and `]` carry what is chosen as its head is carried: in front of the paragraph before it, behind the one after it; one step each, it stays
/// chosen, and at the ends nothing happens.
#[test]
fn paragraphs_are_carried_by_keys() {
    let _g = ONE.lock();
    let mut r = three();
    let (a, b, c) = ("Before sunrise, the valley is silent.", "Um, the first light uh touches the summit.", "We forgot what day it was.");
    let steps = |r: &Rig| r.s.app.engine.doc.history().len();
    let n = steps(&r);
    r.h.ui.opts.full_keyboard = Some(true);
    r.idle();
    let stop = r.h.tree().nodes.iter().find(|n| n.role == Role::List && n.path.contains("transcript")).unwrap().id;
    r.h.ui.set_focus(stop, true);
    r.idle();
    // nothing is chosen: nothing is carried
    r.run("key [");
    r.idle();
    assert_eq!((r.text(), steps(&r)), (TALK.to_string(), n));
    r.run("key cmd+down");
    r.idle();
    for (key, want, more) in [("[", [a, c, b], 1), ("[", [c, a, b], 2), ("[", [c, a, b], 2), ("]", [a, c, b], 3), ("]", [a, b, c], 4), ("]", [a, b, c], 4)] {
        r.run(&format!("key {key}"));
        r.idle();
        assert_eq!((r.text(), steps(&r)), (want.join(" "), n + more), "{key} {more}");
    }
    assert_eq!(r.q().duration(), Time::SECOND * 30);
    // one undo takes back one of them
    assert!(r.s.app.engine.doc.undo());
    r.idle();
    assert_eq!(r.text(), [a, c, b].join(" "));
}
#[test]
fn paragraphs_are_carried() {
    let _g = ONE.lock();
    let mut r = three();
    let (a, b, c) = ("Before sunrise, the valley is silent.", "Um, the first light uh touches the summit.", "We forgot what day it was.");
    let heads = |r: &Rig| -> Vec<(usize, pn_base::Rect)> {
        let mut v: Vec<(usize, pn_base::Rect)> = r.h.tree().nodes.iter().filter_map(|n| Some((n.path.rsplit("paragraph.").next().filter(|_| n.path.contains("paragraph."))?.parse().ok()?, n.rect))).collect();
        v.sort_by_key(|h| h.0);
        v
    };
    assert_eq!(heads(&r).iter().map(|h| h.0).collect::<Vec<_>>(), [0, 6, 14], "{}", r.h.dump());
    let before = serde_json::to_string(&*r.p()).unwrap();
    let steps = |r: &Rig| r.s.app.engine.doc.history().len();
    let n = steps(&r);
    let pull = |r: &mut Rig, from: Vec2, to: Vec2, end: &str| {
        r.run(&format!("mouse {} {}\nwait 0.05\ndown {} {}", from.x, from.y, from.x, from.y));
        for k in [0.25, 0.5, 0.75, 1.0] {
            r.run(&format!("mouse {} {}", from.x + (to.x - from.x) * k, from.y + (to.y - from.y) * k));
        }
        r.run(&if end == "up" { format!("up {} {}", to.x, to.y) } else { format!("key {end}\nup {} {}", to.x, to.y) });
        r.idle();
    };
    let at = |r: &Rig, i: usize| heads(r).iter().find(|h| h.0 == i).unwrap().1.center();
    let end = |r: &Rig| { let w = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/w19")).unwrap().rect; vec2(w.x, w.b() + 4.0) };
    // the last to the beginning
    let (x, y) = (at(&r, 14), at(&r, 0));
    pull(&mut r, x, y, "up");
    assert_eq!(r.text(), format!("{c} {a} {b}"));
    assert_eq!(steps(&r), n + 1);
    let q = r.q();
    assert!(q.video[0].clips.len() >= 2 && q.video[0].clips.iter().zip(&q.audio[0].clips).all(|(v, a)| (v.start, v.dur, v.src_in) == (a.start, a.dur, a.src_in)), "picture and sound");
    assert_eq!(q.duration(), Time::SECOND * 30);
    r.run("key cmd+z");
    assert_eq!(r.text(), TALK);
    // the first behind the last, and between the others
    let (x, y) = (at(&r, 0), end(&r));
    pull(&mut r, x, y, "up");
    assert_eq!(r.text(), format!("{b} {c} {a}"));
    r.run("key cmd+z");
    let (x, y) = (at(&r, 0), at(&r, 14));
    pull(&mut r, x, y, "up");
    assert_eq!(r.text(), format!("{b} {a} {c}"));
    r.run("key cmd+z");
    // beside itself, and let go of: no step, and no word about it
    let (m, rev, said) = (steps(&r), r.s.app.engine.doc.revision(), r.s.notices.len());
    let (x, y) = (at(&r, 0), at(&r, 6));
    pull(&mut r, x, y, "up");
    let (x, y) = (at(&r, 14), at(&r, 0));
    pull(&mut r, x, y, "escape");
    assert_eq!((r.text().as_str(), serde_json::to_string(&*r.p()).unwrap() == before), (TALK, true));
    assert_eq!((steps(&r), r.s.app.engine.doc.revision(), r.s.notices.len()), (m, rev, said));
    // of a recording: words are chosen there, nothing is moved
    let talk = r.talk;
    r.s.click(Obj::Media(talk), None);
    let show = r.h.dump().lines().find(|l| l.contains("transcript/show/media")).map(|l| l.split_whitespace().find(|t| t.ends_with("show/media")).unwrap().to_string()).unwrap();
    r.run(&format!("click {show}"));
    assert!(heads(&r).is_empty());
}
#[test]
fn recordings_have_words_of_their_own() {
    let _g = ONE.lock();
    let mut r = Rig::new();
    let talk = r.talk;
    r.s.click(Obj::Media(talk), None);
    let show =
        r.h.dump()
            .lines()
            .find(|l| l.contains("transcript/show/media"))
            .map(|l| l.split_whitespace().find(|t| t.ends_with("show/media")).unwrap().to_string())
            .unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {show}"));
    let (a, b) = (r.word(14), r.word(19));
    r.run(&format!("click {a}\nmods shift\nclick {b}\nmods"));
    r.run("key shift+,");
    assert_eq!(r.text(), format!("{TALK} We forgot what day it was."));
    r.run("key cmd+z");
    assert_eq!(r.text(), TALK);
    // several runs go in one behind the other, in one step
    let (c, d) = (r.word(0), r.word(1));
    r.run(&format!("click {a}\nmods cmd\nclick {c}\nmods\nmods shift\nclick {d}\nmods"));
    r.run("key ,");
    assert_eq!(r.text(), format!("We Before sunrise, {TALK}"));
    r.run("key cmd+z");
    assert_eq!(r.text(), TALK);
}
#[test]
fn without_words_it_says_what_to_do() {
    let _g = ONE.lock();
    let mut r = Rig::with(|p, talk| p.media_mut(talk).unwrap().transcripts.clear());
    let d = r.h.dump();
    assert!(d.contains("transcript.create"), "{d}");
    // the recording is selected: the command can run; it is offline here and says so
    let talk = r.talk;
    r.s.click(Obj::Media(talk), None);
    r.idle();
    assert_eq!(r.h.ui.cmds.reason("transcript.create"), Some("The media is offline"));
}
/// The search says how often it is said, Return goes from one place to the next, the first one first; where nothing is said so, what sounds like it is
/// found; and what was found is marked.
#[test]
fn a_search_goes_to_what_it_found_and_marks_it() {
    let _g = ONE.lock();
    let mut r = Rig::new();
    let path = |r: &Rig| r.h.dump().lines().find(|l| l.contains("transcript/search")).unwrap().split_whitespace().find(|t| t.ends_with("transcript/search")).unwrap().to_string();
    let field = path(&r);
    let at = |r: &Rig| FrameRate::new(25, 1).to_frame_round(r.s.f.t);
    // (the first frame on which it is said)
    let rate = FrameRate::new(25, 1);
    let starts: Vec<i64> = transcript().words.iter().map(|w| rate.to_frame(w.start - Time(1)) + 1).collect();
    let the: Vec<i64> = TALK.split(' ').enumerate().filter(|x| x.1.to_lowercase() == "the").map(|x| starts[x.0]).collect();
    assert_eq!(the.len(), 3);
    r.run(&format!("click {field}\ntype the"));
    let said = |r: &Rig| r.h.dump();
    assert!(said(&r).contains("3 found"), "{}", said(&r));
    let mut went = vec![];
    for _ in 0..4 {
        r.run("key enter");
        r.idle();
        went.push(at(&r));
    }
    assert_eq!(went, [the[0], the[1], the[2], the[0]], "one after the other, and round again");
    // a press on a word is where the playhead goes, not to what is found next
    r.click(4);
    assert_eq!(at(&r), starts[4]);
    r.run("command transcript.mark");
    r.idle();
    let marks: Vec<(i64, String)> = r.q().markers.iter().map(|m| (FrameRate::new(25, 1).to_frame(m.t), m.name.clone())).collect();
    assert_eq!(marks.iter().map(|m| (m.0 + 1 >= the[0] && the.iter().any(|t| *t - m.0 <= 1 && *t >= m.0), m.1.as_str())).collect::<Vec<_>>(), [(true, "the"); 3], "{marks:?}");
    r.run("key cmd+z");
    assert!(r.q().markers.is_empty(), "one step");
    // nothing is said so
    r.run("command selection.up");
    r.run(&format!("click {field}\nkey cmd+a\ntype sumit"));
    r.idle();
    assert!(said(&r).contains("1 that sound alike"), "{}", said(&r));
    r.run("key enter");
    r.idle();
    let summit = TALK.split(' ').position(|w| w.starts_with("summit")).unwrap();
    assert_eq!(at(&r), starts[summit]);
    r.run(&format!("click {field}\nkey cmd+a\ntype submarine"));
    r.idle();
    assert!(said(&r).contains("0 found"), "{}", said(&r));
}
/// txt-export: what is said is saved as a document from the panel, of the timeline and of a recording, and a corrected one is read into the recording.
#[test]
fn a_transcript_is_saved_and_a_corrected_one_is_read() {
    let _g = ONE.lock();
    let mut r = Rig::new();
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/transcript-panel");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let until = |r: &mut Rig, f: &dyn Fn(&Rig) -> bool| {
        for _ in 0..600 {
            if f(r) {
                return;
            }
            r.idle();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("it did not come\n{}", r.h.dump())
    };
    // (the timeline has a clock of its own: what is saved says whose words they are)
    r.s.app.engine.doc.edit("tc", "", |p| { let q = p.active_sequence; p.seq_mut(q)?.start_tc = Time::SECOND * 3600; Ok(()) }).unwrap();
    r.idle();
    for (what, n, has) in [("timeline", "line.txt", "[01:00:00:12]"), ("media", "talk.csv", "00:00:00:12,"), ("media", "talk.srt", "1\n")] {
        let show = r.h.dump().lines().find_map(|l| l.split_whitespace().find(|t| t.ends_with(&format!("transcript/show/{what}"))).map(str::to_string)).unwrap();
        r.run(&format!("click {show}\nwait 0.2"));
        let to = dir.join(n);
        r.h.platform().save_answers.push_back(Some(to.clone()));
        assert!(r.h.dump().contains("transcript.save") || r.h.dump().contains("Save transcript"), "{}", r.h.dump());
        r.h.ui.run("transcript.save");
        r.idle();
        assert!(r.h.platform().save_answers.is_empty(), "{n}: no panel was shown");
        until(&mut r, &|_| to.is_file());
        let s = std::fs::read_to_string(&to).unwrap();
        assert!(s.contains(has) && s.contains("Before sunrise, the valley is silent."), "{n}: {s}");
    }
    // a corrected one: one step, and it says how much
    let was = r.p().media[&r.talk].transcripts[0].clone();
    let fixed = dir.join("fixed.txt");
    std::fs::write(&fixed, TALK.replace("Um, the first light uh", "The first light").replace("summit", "peak")).unwrap();
    r.h.platform().open_answers.push_back(vec![fixed]);
    r.h.ui.run("transcript.load");
    r.idle();
    until(&mut r, &|r| r.p().media[&r.talk].transcripts[0] != was);
    let now = r.p().media[&r.talk].transcripts[0].clone();
    let at = |t: &Transcript, w: &str| t.words.iter().find(|x| x.text == w).map(|x| (x.start, x.end));
    assert!(at(&now, "uh").is_none() && at(&now, "touches") == at(&was, "touches") && at(&now, "peak.") == at(&was, "summit."), "{:?}", now.words);
    r.run("key cmd+z");
    assert_eq!(r.p().media[&r.talk].transcripts[0], was);
    // nothing is said: both say why
    r.s.app.engine.doc.edit("none", "", |p| { let id = *p.media.keys().next().unwrap(); p.media_mut(id)?.transcripts.clear(); Ok(()) }).unwrap();
    r.idle();
    r.idle();
    assert!(r.h.ui.cmds.reason("transcript.save").is_some() && r.h.ui.cmds.reason("transcript.load").is_some());
}
