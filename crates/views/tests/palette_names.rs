//! Every command is found by what it is called (ui-command-palette, G-71): in both languages, whether it can be used or not, whatever is chosen. What is
//! called as it was typed stands first, with the reason when it cannot be used now. A value is offered only where it is one.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Flags, Headless, Role, Ui};
use pn_views::{Obj, Page, Shell, registry};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
/// The address of this clip has the digits of a value in it.
const CLIP: Id = 1050;
/// Clips, a title, a node with a window, sound, a marker; and a timeline without clips.
fn film() -> Project {
    let mut p = Project { next_id: 5000, ..Default::default() };
    let d = R.from_frame(1000);
    let mut m = MediaItem { id: 7, name: "A001".into(), path: "/no/A001.mov".into(), offline: true, ..Default::default() };
    m.info = MediaInfo { duration: d, video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 1000, par: 1.0, ..Default::default() }], ..Default::default() };
    p.add_media(m);
    let clip = |id: Id, at: i64| Clip { id, media: 7, name: format!("C{id}"), start: Time::SECOND * at, dur: Time::SECOND * 4, ..Default::default() };
    let mut a = clip(CLIP, 0);
    let n = Node { id: 401, kind: NodeType::Corrector, inputs: vec![0], windows: vec![Window { id: 450, ..Default::default() }], ..Default::default() };
    a.grade = Some(Arc::new(Grade { nodes: vec![n], ..Default::default() }));
    let mut t = clip(13, 10);
    (t.kind, t.media) = (ClipKind::Title, 0);
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, target: true, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let q = Sequence {
        id: 900,
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: R,
        video: vec![track(1, TrackKind::Video, vec![a, clip(12, 4)]), track(2, TrackKind::Video, vec![t])],
        audio: vec![track(3, TrackKind::Audio, vec![clip(22, 6)])],
        markers: vec![Marker { id: 60, t: Time::SECOND, name: "Flare".into(), ..Default::default() }],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    p.add_sequence(Sequence { id: 901, name: "Blank".into(), width: 1920, height: 1080, rate: R, video: vec![track(4, TrackKind::Video, vec![])], audio: vec![track(5, TrackKind::Audio, vec![])], ..Default::default() });
    p
}
#[derive(Copy, Clone, Debug, PartialEq)]
enum State {
    Nothing,
    Clip,
    Title,
    Node,
    NoClips,
}
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
#[derive(Clone, Debug)]
struct Line {
    key: String,
    label: String,
    off: bool,
    reason: String,
    lit: bool,
}
impl Rig {
    fn new(lang: Lang, state: State) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::with(Document::new(film())));
        pn_views::prefs::install(&app);
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
        r.steps(8);
        match state {
            // (not on a clip either: with nothing selected the target is what is under the playhead)
            State::Nothing => r.sh.s.place_playhead(Time::SECOND * 30, false),
            State::Clip => r.sh.s.click(Obj::Clip(CLIP), None),
            State::Title => r.sh.s.click(Obj::Clip(13), None),
            State::Node => {
                r.sh.s.click(Obj::Clip(CLIP), None);
                r.steps(2);
                r.sh.s.set_sub(Obj::Node(CLIP, 401));
            }
            State::NoClips => drop(r.call("timeline", json!({"op": "activate", "timeline": "timeline:901"}))),
        }
        r.steps(6);
        r
    }
    #[track_caller]
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn steps(&mut self, n: usize) {
        let Rig { sh, h, .. } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    /// The rows that are seen, from the top.
    fn lines(&self) -> Vec<Line> {
        let t = self.h.tree();
        let rows = t.nodes.iter().filter(|n| n.path.contains("palette") && n.role == Role::MenuItem);
        rows.map(|n| Line { key: n.path.rsplit('/').next().unwrap().into(), label: n.label.clone(), off: n.flags.has(Flags::UNAVAILABLE), reason: n.reason.clone(), lit: n.flags.has(Flags::SELECTED) }).collect()
    }
    fn look_for(&mut self, q: &str) -> Vec<Line> {
        if self.sh.s.win.palette.is_none() {
            self.run("key cmd+k");
            self.steps(2);
        }
        self.run("key cmd+a");
        self.run(&format!("type {q}"));
        self.steps(2);
        self.lines()
    }
    fn close(&mut self) {
        while self.sh.s.win.palette.is_some() {
            self.run("key escape");
            self.steps(2);
        }
    }
}
/// What everything that a row can stand for is called, by its key.
fn names() -> BTreeMap<String, Vec<String>> {
    let mut m: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut add = |k: String, en: &str, zh: &str| m.entry(k).or_default().extend([en.to_lowercase(), zh.to_lowercase()]);
    for d in registry::CMDS {
        add(d.id.into(), d.en, d.zh);
    }
    for x in schemas::VIDEO_FX.iter().chain(schemas::AUDIO_FX) {
        add(format!("fx:{}", x.id), x.en, x.zh);
    }
    for x in schemas::TRANSITIONS {
        add(format!("transition:{}", x.id), x.en, x.zh);
    }
    for x in schemas::GENERATORS {
        add(format!("generator:{}", x.id), x.en, x.zh);
    }
    for x in schemas::TITLE_PRESETS {
        add(format!("title:{}", x.id), x.en, x.zh);
    }
    for d in pn_views::prefs::DEFS {
        add(format!("app.{}", d.id), d.en, d.zh);
    }
    for s in [schemas::clip_video(), schemas::clip_audio(), schemas::node(), schemas::title(), schemas::track_audio()] {
        for d in s.defs {
            add(format!(".{}", d.id), d.en, d.zh);
        }
    }
    m
}
/// Commands of what is held back in this version (`doors::HELD`) are nowhere, the palette included (b_web_window looks).
fn there(id: &str) -> bool {
    use pn_commands::doors;
    !(doors::held(doors::Door::Scripts) && ["panel.extensions", "extensions.install"].contains(&id))
}
/// What is wrong with what the palette has for the names of all commands, in this state; and how many of them could be used.
fn asked(lang: Lang, state: State) -> (usize, Vec<String>) {
    let mut r = Rig::new(lang, state);
    let names = names();
    let (mut bad, mut free) = (vec![], 0);
    let called = |l: &Line, q: &str| {
        // a parameter is known by the last part of its address
        let k = names.get(&l.key).or_else(|| names.get(&format!(".{}", l.key.rsplit('.').next()?)).filter(|_| l.key.contains(':')));
        l.label.eq_ignore_ascii_case(q) || k.is_some_and(|k| k.iter().any(|n| n == q))
    };
    for d in registry::CMDS.iter().filter(|d| there(d.id)) {
        for q in [d.en, d.zh] {
            let v = r.look_for(q);
            let low = q.to_lowercase();
            // (in this moment: a search changes nothing of what can be used)
            let why = r.h.ui.cmds.reason(d.id).map(str::to_string);
            free += why.is_none() as usize;
            let top = v.iter().take_while(|l| called(l, &low)).count();
            let what = format!("{lang:?} {state:?} '{q}' ({})", d.id);
            match v.iter().position(|l| l.key == d.id) {
                None => bad.push(format!("{what} is not there: {:?}", v.first().map(|l| &l.label))),
                // (in the first three, however many are called so)
                Some(i) if i >= top.min(3) => bad.push(format!("{what} stands in place {}, behind {:?}", i + 1, v[..i].iter().map(|l| &l.label).collect::<Vec<_>>())),
                Some(i) if v[i].off != why.is_some() || v[i].reason != why.clone().unwrap_or_default() => bad.push(format!("{what} says {:?}, and it is {why:?}", v[i].reason)),
                _ => {}
            }
            // the name of a command is no value of anything
            for l in v.iter().filter(|l| !called(l, &low) && l.label.to_lowercase().ends_with(low.split_whitespace().last().unwrap_or(&low)) && is_valued(l, &names)) {
                bad.push(format!("{what} is taken apart: {} '{}'", l.key, l.label));
            }
        }
    }
    (free, bad)
}
/// Every command is found by the initials of its Chinese name: nothing stands above it but what is called or spelled so too, so that it is one of the first three
/// wherever fewer than three others are spelled as it is.
#[test]
fn by_initials() {
    // (with both readings of a character that has two, as the palette knows them; and one direction of a name that has two)
    const READ: [(char, char); 7] = [('调', '条'), ('弹', '谈'), ('重', '虫'), ('长', '常'), ('行', '杭'), ('解', '谢'), ('参', '深')];
    let spelled = |n: &str| pn_ui::prelude::latin_initials(n);
    let known_as = |n: &str, q: &str| {
        let other: String = n.chars().map(|c| READ.iter().find(|r| r.0 == c).map_or(c, |r| r.1)).collect();
        [n, &other].iter().any(|n| spelled(n) == q || n.split('/').any(|p| spelled(p.trim()) == q))
    };
    let names = names();
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(lang, State::Clip);
        let (mut bad, mut first) = (vec![], 0);
        for d in registry::CMDS.iter().filter(|d| there(d.id)) {
            let q = spelled(d.zh.split('/').next().unwrap().trim());
            if q.len() < 2 {
                continue;
            }
            let v = r.look_for(&q);
            let so = |l: &Line| {
                let k = names.get(&l.key).or_else(|| names.get(&format!(".{}", l.key.rsplit('.').next()?)).filter(|_| l.key.contains(':')));
                l.label.to_lowercase() == q || known_as(&l.label, &q) || k.is_some_and(|k| k.iter().any(|n| *n == q || known_as(n, &q)))
            };
            match v.iter().position(|l| l.key == d.id) {
                Some(i) if v[..i].iter().all(so) => first += (i < 3) as usize,
                Some(i) => bad.push(format!("{lang:?} '{q}' ({}, {}) stands in place {}: {:?}", d.id, d.zh, i + 1, v[..i].iter().filter(|l| !so(l)).map(|l| &l.label).collect::<Vec<_>>())),
                None => bad.push(format!("{lang:?} '{q}' ({}, {}) is not there: {:?}", d.id, d.zh, v.iter().take(4).map(|l| &l.label).collect::<Vec<_>>())),
            }
        }
        println!("{lang:?}: {first} of {} commands by initials in the first three, {} wrong", registry::CMDS.len(), bad.len());
        assert!(bad.is_empty() && first * 25 > registry::CMDS.len() * 24, "{first}; {} wrong:\n{}", bad.len(), bad[..bad.len().min(40)].join("\n"));
    }
    set_thread_lang(None);
}
/// Does the row say something behind the name of its thing?
fn is_valued(l: &Line, names: &BTreeMap<String, Vec<String>>) -> bool {
    let k = names.get(&l.key).or_else(|| names.get(&format!(".{}", l.key.rsplit('.').next()?)).filter(|_| l.key.contains(':')));
    let low = l.label.to_lowercase();
    k.is_some_and(|k| k.iter().any(|n| low.len() > n.len() && low.starts_with(n.as_str()) && [" to ", " 设为 ", " · "].iter().any(|m| low[n.len()..].starts_with(m))))
}
fn all_of(states: &[(Lang, State)]) {
    let mut bad = vec![];
    for (lang, state) in states {
        let (free, b) = asked(*lang, *state);
        println!("{lang:?} {state:?}: {} names, {free} could be used, {} wrong", registry::CMDS.len() * 2, b.len());
        // the state is what it is called: in every one something can be used and something cannot
        assert!(free > 200 && free < registry::CMDS.len() * 2 - 100, "{lang:?} {state:?}: {free}");
        bad.extend(b);
    }
    set_thread_lang(None);
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad[..bad.len().min(60)].join("\n"));
}
#[test]
fn by_name_with_nothing_chosen() {
    all_of(&[(Lang::En, State::Nothing), (Lang::Zh, State::Nothing)]);
}
#[test]
fn by_name_with_a_clip() {
    all_of(&[(Lang::En, State::Clip), (Lang::Zh, State::Clip)]);
}
#[test]
fn by_name_with_a_title_or_a_node() {
    all_of(&[(Lang::En, State::Title), (Lang::En, State::Node)]);
}
#[test]
fn by_name_without_clips() {
    all_of(&[(Lang::En, State::NoClips), (Lang::Zh, State::NoClips)]);
}
/// Values that are ones are offered, as they will be set, and others are not.
#[test]
fn values_that_are_ones() {
    let mut r = Rig::new(Lang::En, State::Clip);
    let offered = |r: &mut Rig, q: &str| r.look_for(q).into_iter().next();
    for (q, key, label) in [
        ("opacity 50", "clip:1050.opacity", "Opacity to 50"),
        ("不透明度 50", "clip:1050.opacity", "Opacity to 50"),
        ("blend mode multi", "clip:1050.blend", "Blend mode to Multiply"),
        ("speed 50%", "clip.speed", "Speed to 50%"),
        ("label colour green", "object.label", "Label colour to Green"),
        ("标签颜色 绿", "object.label", "Label colour to Green"),
        ("go to timecode 00:00:02:00", "go.timecode", "Go to timecode to 00:00:02:00"),
        ("insert gap 2s", "gap.insert", "Insert gap to 2s"),
        ("marker green \"fix flare\"", "marker.add", "Add marker · Green · fix flare"),
        ("add title Harbour", "title.add", "Add title · Harbour"),
        ("标题 海边", "title.add", "Add title · 海边"),
        ("new bin Day 2", "bin.new", "New bin · Day 2"),
        ("nudge by 5", "app.nudge", "Nudge by to 5"),
        ("reduce motion off", "app.reduce_motion", "Reduce motion to Off"),
        ("playback resolution 1/2", "play.resolution", "Playback resolution to 1/2"),
        ("interface size 125", "app.ui_scale", "Interface size to 125 %"),
    ] {
        let l = offered(&mut r, q).unwrap_or_else(|| panic!("{q}: nothing"));
        assert_eq!((l.key.as_str(), l.label.as_str()), (key, label), "{q}");
    }
    for q in ["nudge back", "nudge by back", "opacity back", "blend mode nonsense", "speed fast", "label colour loud", "go to timecode nowhere", "insert gap wide", "reduce motion path", "playback resolution keyframes", "rating 9", "add to onto"] {
        let v = r.look_for(q);
        let n = names();
        assert!(!v.iter().any(|l| is_valued(l, &n)), "{q}: {:?}", v.iter().map(|l| &l.label).collect::<Vec<_>>());
    }
    set_thread_lang(None);
}
/// What a row with a value says is what Return does.
#[test]
fn what_a_row_says_is_done() {
    let mut r = Rig::new(Lang::En, State::Clip);
    let clip = |r: &Rig| r.sh.s.app.project().active().unwrap().clip(CLIP).unwrap().clone();
    let mut enter = |r: &mut Rig, q: &str| {
        r.look_for(q);
        r.run("key enter");
        r.steps(4);
        assert!(r.sh.s.win.palette.is_none(), "{q}: {:?}", r.sh.s.notices.len());
    };
    enter(&mut r, "opacity 50");
    assert_eq!(clip(&r).video.float(schemas::clip_video(), "opacity", Time::ZERO), 50.0);
    enter(&mut r, "blend mode multi");
    let multiply = schemas::BLEND_MODES.iter().position(|b| *b == "multiply").unwrap();
    assert_eq!(clip(&r).video.float(schemas::clip_video(), "blend", Time::ZERO), multiply as f32);
    enter(&mut r, "label colour green");
    assert_eq!(clip(&r).label, LabelColor::Green);
    enter(&mut r, "reduce motion off");
    assert_eq!(r.sh.s.prefs.reduce_motion, 2);
    enter(&mut r, "interface size 110");
    assert_eq!(r.sh.s.prefs.ui_scale, 1.1);
    enter(&mut r, "new bin Day 2");
    assert!(r.sh.s.app.project().bins.iter().any(|b| b.name == "Day 2"));
    r.sh.s.click(Obj::Media(7), None);
    r.steps(3);
    enter(&mut r, "rating 3");
    assert_eq!(r.sh.s.app.project().media[&7].rating, 3);
    set_thread_lang(None);
}
/// What cannot be used says why when it is run, and is not run; also with a value, also for an agent.
#[test]
fn what_cannot_be_used_says_why() {
    let mut r = Rig::new(Lang::En, State::Nothing);
    let before = r.sh.s.app.project();
    let v = r.look_for("speed 50%");
    assert!(v[0].key == "clip.speed" && v[0].off && !v[0].reason.is_empty(), "{:?}", v.first());
    let said = r.sh.s.notices.len();
    r.run("key enter");
    r.steps(3);
    assert!(r.sh.s.win.palette.is_some() && r.sh.s.notices.len() > said, "it stays open and says why");
    r.close();
    let e = pn_views::palette::run_with(&mut r.sh.s, &mut r.h.ui, "clip.speed", "50%").unwrap_err();
    assert!(e.contains(&v[0].reason), "{e}");
    assert!(Arc::ptr_eq(&before, &r.sh.s.app.project()), "nothing changed");
    set_thread_lang(None);
}
/// An agent changes the project while the list is open: what was lit stays lit, and what Return runs is what is lit.
#[test]
fn the_project_changes_behind_it() {
    let mut r = Rig::new(Lang::En, State::Clip);
    // (the settings are the last of what there is: their places change with everything before them)
    let v = r.look_for("reduce motion");
    assert!(v[0].key == "app.reduce_motion", "{v:?}");
    r.call("edit", json!({"op": "delete", "clips": ["clip:12", "clip:22"]}));
    r.call("marker", json!({"op": "remove", "id": 60}));
    r.steps(3);
    let v = r.lines();
    assert!(v[0].key == "app.reduce_motion" && v[0].lit, "{v:?}");
    r.close();
    // further down, with a clip above it that comes while the list is open
    let v = r.look_for("color");
    r.run("key down");
    r.run("key down");
    r.steps(2);
    let lit = |r: &Rig| r.lines().into_iter().find(|l| l.lit).map(|l| l.key);
    let was = lit(&r);
    assert_eq!(was.as_deref(), Some(v[2].key.as_str()));
    r.call("edit", json!({"op": "rename", "clips": ["clip:1050"], "name": "color"}));
    r.steps(3);
    assert!(r.lines()[0].key == "clip:1050", "the clip is there: {:?}", r.lines().first());
    assert_eq!(lit(&r), was, "what was lit stays lit");
    set_thread_lang(None);
}
