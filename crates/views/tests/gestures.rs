//! What an agent's gestures answer (V-6: no wrong action goes unsaid): `act` and `script` that did something say so; one that did nothing is an
//! error that names why, and a script stops at that step and says which one. Nothing that a person is typing is touched.
use places::{Rig, places};
use pn_ui::core::{Event, Key, MouseButton};
use pn_ui::prelude::{Flags, Role, Ui};
use pn_views::{Obj, Page};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

mod places;

const PITCH: &str = "edit/inspector/body/scroll/clip∕transform/pitch/value";
fn rig() -> Rig {
    let pl = places().into_iter().find(|p| p.name == "edit 1728").unwrap();
    let mut r = Rig::new(&pl);
    *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
    // (a pass takes seconds on a machine that is full)
    r.sh.host.set_limit(Duration::from_secs(180));
    r.frames(2);
    r
}
impl Rig {
    /// A call of an agent, answered by frames of the interface.
    fn agent(&mut self, args: Value) -> Result<Value, String> {
        self.agent_beside(args, &mut |_, _| vec![])
    }
    /// The same, while a person does something in every frame: the events before and after those of the agent.
    fn agent_beside(&mut self, args: Value, person: &mut dyn FnMut(&mut Rig, usize) -> Vec<Event>) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        let mut paint = pn_ui::render::Renderer::new().unwrap();
        let call = std::thread::spawn(move || {
            let ctx = pn_commands::Ctx { actor: "agent:test", ..pn_commands::Ctx::none() };
            app.call(&ctx, "ui_control", args).map(|o| o.json).map_err(|e| format!("{e:#}"))
        });
        let t = Instant::now();
        let mut n = 0;
        while !call.is_finished() {
            assert!(t.elapsed().as_secs() < 240, "no answer");
            let host = self.sh.host.clone();
            for e in person(self, n) {
                self.h.event(e);
            }
            n += host.busy() as usize;
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            host.after(&mut self.h.ui, &mut paint);
            std::thread::sleep(Duration::from_millis(1));
        }
        self.frames(2);
        call.join().unwrap()
    }
    fn act(&mut self, path: &str) -> Result<Value, String> {
        self.agent(json!({"op": "act", "path": path}))
    }
    fn script(&mut self, text: &str) -> Result<Value, String> {
        self.agent(json!({"op": "script", "value": text}))
    }
    fn pitch(&self) -> f32 {
        let c = self.sh.s.app.engine.doc.snapshot().active().unwrap().clip(11).unwrap().clone();
        c.video.float(pn_model::schemas::clip_video(), "pitch", pn_base::Time::SECOND)
    }
    /// A person types into the pitch of clip 11.
    fn person_types(&mut self, text: &str) {
        let p = self.reveal(PITCH).unwrap().center();
        let m = self.mv(p);
        self.frame(vec![m]);
        for k in [1, 2] {
            self.frame(vec![Event::MouseDown { pos: p, button: MouseButton::Left, clicks: k }]);
            self.frame(vec![places::up(p)]);
        }
        self.frames(1);
        self.frame(vec![Event::Edit(pn_ui::text::edit::EditCmd::SelectAll)]);
        self.frame(vec![Event::Text(text.into())]);
        assert_eq!(self.h.ui.edited_text(), Some(text));
    }
    #[track_caller]
    fn untouched(&self, what: &str) {
        assert_eq!((self.h.ui.edited_text(), self.pitch()), (Some("99999"), 0.0), "{what}");
        assert_eq!(self.h.ui.input.down, [false; 3], "{what}: a button is still down");
        assert!(self.h.ui.input.keys_down.is_empty(), "{what}: {:?} still down", self.h.ui.input.keys_down);
    }
}
#[track_caller]
fn refused(o: &Result<Value, String>, words: &[&str]) {
    let Err(e) = o else { panic!("an answer like a success, not {words:?}: {o:?}") };
    for w in words {
        assert!(e.contains(w), "{w:?} is not in: {e}");
    }
}
/// The field, its text and its range, and that nothing was done.
const FIELD: [&str; 6] = ["did nothing", "Pitch", PITCH, "99999", "−89.00 – 89.00 °", "Esc"];

#[test]
fn gestures_that_act_say_so() {
    let mut r = rig();
    let o = r.act("bottom/page.color").unwrap();
    assert_eq!((o["done"].as_bool(), r.sh.s.page), (Some(true), Page::Color));
    let o = r.script("click bottom/page.edit\nwait 0.1\nkey cmd+k\nwait 0.1\nkey escape").unwrap();
    assert_eq!((o["done"].as_bool(), r.sh.s.page), (Some(true), Page::Edit));
    // its own typing, in one script and in several calls
    r.reveal(PITCH).unwrap();
    r.script(&format!("dblclick {PITCH}\nkey cmd+a\ntype 12\nkey enter")).unwrap();
    assert_eq!(r.pitch(), 12.0);
    r.agent(json!({"op": "act", "path": PITCH, "gesture": "double_click"})).unwrap();
    r.agent(json!({"op": "act", "gesture": "key", "value": "cmd+a"})).unwrap();
    r.agent(json!({"op": "act", "gesture": "type", "value": "13"})).unwrap();
    r.agent(json!({"op": "act", "gesture": "key", "value": "enter"})).unwrap();
    assert_eq!(r.pitch(), 13.0);
    r.agent(json!({"op": "act", "path": PITCH, "gesture": "set", "value": "14"})).unwrap();
    assert_eq!(r.pitch(), 14.0);
}
/// A value that a person has typed and that does: taken over first, then the gesture acts.
#[test]
fn what_a_person_typed_comes_first() {
    for gesture in ["click bottom/page.color", "key cmd+d", "command marker.add", "type 7"] {
        let mut r = rig();
        r.person_types("40");
        let steps = r.steps();
        let o = r.script(gesture);
        assert_eq!(r.pitch(), 40.0, "{gesture}: {o:?}");
        match gesture {
            // nothing is open any more: the text of an agent is not for the person's field
            "type 7" => refused(&o, &["did nothing", "no field is open"]),
            "click bottom/page.color" => assert!(o.is_ok() && r.sh.s.page == Page::Color, "{o:?}"),
            "command marker.add" => assert!(o.is_ok() && r.steps() >= steps + 2, "{o:?}"),
            _ => {}
        }
        assert_eq!(r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(12).unwrap().name, "C012");
    }
}
#[test]
fn a_refused_value_is_named() {
    let mut r = rig();
    r.person_types("99999");
    r.frame(vec![Event::Key { key: Key::Enter, mods: Default::default(), repeat: false }]);
    r.frame(vec![Event::KeyUp { key: Key::Enter, mods: Default::default() }]);
    let (steps, page) = (r.steps(), r.sh.s.page);
    for a in [
        json!({"op": "act", "path": "bottom/page.color"}),
        json!({"op": "act", "path": "bottom/page.color", "gesture": "double_click"}),
        json!({"op": "act", "path": "edit/timeline/tracks/clip.12", "gesture": "right_click"}),
        json!({"op": "act", "path": "edit/inspector/body/scroll/clip∕transform/flip_h/value"}),
        json!({"op": "act", "path": "edit/inspector/body/scroll/clip∕transform/yaw/slider", "gesture": "drag", "value": "20 0"}),
        json!({"op": "act", "gesture": "key", "value": "m"}),
        json!({"op": "act", "gesture": "key", "value": "cmd+d"}),
        json!({"op": "act", "gesture": "key", "value": "escape"}),
        json!({"op": "act", "gesture": "type", "value": "7"}),
        json!({"op": "select", "objects": ["clip:12"]}),
        json!({"op": "page", "name": "color"}),
        json!({"op": "command", "id": "cut.split"}),
    ] {
        let o = r.agent(a.clone());
        let words: Vec<&str> = FIELD.iter().copied().filter(|w| *w != PITCH || a["op"] == "act").collect();
        refused(&o, &words);
        r.untouched(&a.to_string());
        assert_eq!((r.steps(), r.sh.s.page), (steps, page), "{a}");
        assert!(r.sh.s.sel.contains(&Obj::Clip(11)), "{a}");
    }
    // a script stops there and says where
    let o = r.script("wait 0.05\nhover bottom/page.audio\nclick bottom/page.color\nclick bottom/page.audio");
    refused(&o, &FIELD);
    refused(&o, &["step 3 of 4", "click bottom/page.color", "stopped"]);
    assert_eq!(r.sh.s.page, page);
    let o = r.script("scroll edit/inspector/body/scroll 0 -5\nkey m\nkey m");
    refused(&o, &["step 2 of 3", "`key m`"]);
    let o = r.script("press edit/timeline/tracks/clip.12\nwait 0.1\nrelease");
    refused(&o, &["step 1 of 3"]);
    r.untouched("scripts");
    assert_eq!(r.steps(), steps);
    // what protects the work runs: it is no success that has no effect
    r.sh.s.app.engine.doc.edit("other", "", |p| p.clip_mut(900, 12)?.video.set_f(pn_model::schemas::clip_video(), "pitch", 3.0)).unwrap();
    r.frames(2);
    r.agent(json!({"op": "command", "id": "edit.undo"})).unwrap();
    assert_eq!(r.steps(), steps, "undone");
    r.untouched("undo");
    // the person's Esc, and the gestures act again
    r.frame(vec![Event::Key { key: Key::Escape, mods: Default::default(), repeat: false }]);
    r.frames(3);
    assert!(r.act("bottom/page.color").is_ok() && r.sh.s.page == Page::Color);
}
/// An agent's own text that a field refuses is no success either.
#[test]
fn a_text_of_the_agent_that_is_refused() {
    for a in [
        json!({"op": "script", "value": format!("dblclick {PITCH}\nkey cmd+a\ntype 99999\nkey enter\nclick bottom/page.color")}),
        json!({"op": "act", "path": PITCH, "gesture": "set", "value": "99999"}),
    ] {
        let mut r = rig();
        r.reveal(PITCH).unwrap();
        let o = r.agent(a.clone());
        refused(&o, &["did nothing", "Pitch", "99999", "−89.00 – 89.00 °"]);
        if a["op"] == "script" {
            refused(&o, &["step 4 of 5", "key enter"]);
        }
        assert_eq!((r.pitch(), r.sh.s.page), (0.0, Page::Edit));
        // the field is the agent's: it can be corrected, or left
        assert!(r.agent(json!({"op": "act", "gesture": "key", "value": "escape"})).is_ok());
        assert!(r.h.ui.edited_text().is_none());
        assert!(r.act("bottom/page.color").is_ok());
    }
}
#[test]
fn a_question_comes_first() {
    let mut r = rig();
    r.sh.s.app.engine.doc.edit("other", "", |p| p.clip_mut(900, 12)?.video.set_f(pn_model::schemas::clip_video(), "pitch", 3.0)).unwrap();
    r.frames(2);
    r.h.ui.run("project.close");
    r.frames(6);
    assert!(!r.sh.s.win.ask.is_empty(), "a question");
    refused(&r.act("bottom/page.color"), &["did nothing", "question"]);
    refused(&r.script("wait 0.05\ndown 400 700\nup 400 700"), &["step 2 of 3", "question"]);
    refused(&r.agent(json!({"op": "act", "gesture": "key", "value": "cmd+d"})), &["did nothing", "question"]);
    assert_eq!((r.sh.s.page, r.h.ui.input.down), (Page::Edit, [false; 3]));
    // its own buttons are the person's
    let cancel = r.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.label == "Cancel").expect("Cancel").path.clone();
    refused(&r.act(&cancel), &["did nothing", "question"]);
    let Rig { sh, h, .. } = &mut r;
    h.run(&format!("click {cancel}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    r.frames(2);
    assert!(r.sh.s.win.ask.is_empty() && r.act("bottom/page.color").is_ok());
}
#[test]
fn what_cannot_be_pressed_says_why() {
    let mut r = rig();
    // a control that is unavailable, by its path and by its place
    let n =
        r.h.tree()
            .nodes
            .iter()
            .find(|n| n.role == Role::Button && n.flags.has(Flags::UNAVAILABLE) && Rig::whole(n) && !n.reason.is_empty())
            .expect("an unavailable button")
            .clone();
    refused(&r.act(&n.path), &["did nothing", &n.reason]);
    let c = n.center();
    refused(&r.script(&format!("down {} {}\nup {} {}", c.x, c.y, c.x, c.y)), &["step 1 of 2", &n.reason]);
    assert_eq!(r.h.ui.input.down, [false; 3]);
    // a command that is
    let id = pn_views::registry::CMDS.iter().map(|d| d.id).find(|id| r.h.ui.cmds.reason(id).is_some()).unwrap();
    let why = r.h.ui.cmds.reason(id).unwrap().to_string();
    refused(&r.script(&format!("command {id}")), &["did nothing", id, &why]);
    refused(&r.agent(json!({"op": "command", "id": id})), &[&why]);
    // text and keyboard without a field for them
    refused(&r.agent(json!({"op": "act", "gesture": "type", "value": "abc"})), &["did nothing", "no field is open"]);
    let o = r.script("wait 0.05\nfocus edit/inspector/body/header/target\nkey down");
    refused(&o, &["step 2 of 3", "does not take the keyboard"]);
    // an open menu takes the press
    let d = "edit/inspector/body/scroll/clip∕transform/fit/value";
    r.reveal(d).unwrap();
    r.act(d).unwrap();
    assert!(r.h.ui.any_popup());
    refused(&r.act("bottom/page.color"), &["did nothing", "menu"]);
    assert!(r.h.ui.any_popup() && r.sh.s.page == Page::Edit, "it is still open");
    refused(&r.script("down 900 300\nup 900 300"), &["step 1 of 2", "menu"]);
    assert_eq!(r.sh.s.page, Page::Edit);
    // what lies over something takes its presses
    r.agent(json!({"op": "command", "id": "app.palette"})).unwrap();
    r.frames(6);
    let top = r.h.tree().nodes.iter().find(|n| n.role == Role::Dialog).expect("the palette").rect;
    let under =
        r.h.tree()
            .nodes
            .iter()
            .find(|n| n.path.starts_with("edit/viewer") && top.contains(n.center()) && !n.visible.is_empty())
            .map(|n| n.path.clone());
    if let Some(p) = under {
        refused(&r.act(&p), &["did nothing", "covered"]);
    }
}

const BODY: &str = "edit/inspector/body/scroll";
const RULER: &str = "edit/timeline/ruler";
const CARD: &str = "edit/browser/pool/grid/rows/0/0/A001";
const CLIP: &str = "edit/timeline/tracks/clip.12";
/// Scrolls, wheels and pinches: what moved something, and what did not.
#[test]
fn what_moves_nothing_says_so() {
    let mut r = rig();
    let more = "does not move any further that way";
    let size = "does not get any larger or smaller";
    let _ = r.script(&format!("scroll {BODY} 0 90000"));
    for (line, moved) in [
        (format!("scroll {BODY} 0 40"), Err(more)),
        (format!("scroll {BODY} 0 -40"), Ok(())),
        (format!("wheel {BODY} -2"), Ok(())),
        (format!("wheel {BODY} 20"), Ok(())),
        ("wait 0.5".into(), Ok(())),
        (format!("wheel {BODY} 1"), Err(more)),
        (format!("scroll {BODY} 0 -90000"), Ok(())),
        (format!("scroll {BODY} 0 -10"), Err(more)),
        (format!("scroll {BODY} 30 0"), Err(more)),
        (format!("scroll {BODY} 0 0"), Err("moves nothing")),
        (format!("pinch {BODY} 0.5"), Err("nothing at that place gets larger")),
        ("scroll bottom/page.color 0 -40".into(), Err("nothing at that place scrolls")),
        ("wheel bottom/page.color 1".into(), Err("nothing at that place scrolls")),
        // the timeline: all of it is shown, then a part
        (format!("pinch {RULER} -0.5"), Err(size)),
        (format!("scroll {RULER} 60 0"), Err(more)),
        (format!("scroll {CLIP} 0 40"), Err(more)),
        (format!("pinch {RULER} 1"), Ok(())),
        (format!("scroll {RULER} -200 0"), Ok(())),
        (format!("scroll {RULER} 90000 0"), Ok(())),
        (format!("scroll {RULER} 10 0"), Err(more)),
        // the viewer: a picture that fits does not move
        ("scroll edit/viewer/program 30 0".into(), Err(more)),
        ("pinch edit/viewer/program 0.5".into(), Ok(())),
        ("scroll edit/viewer/program 30 0".into(), Ok(())),
        // the size of cards
        (format!("pinch {CARD} 0.1"), Ok(())),
        (format!("pinch {CARD} 4"), Ok(())),
        (format!("pinch {CARD} 0.1"), Err(size)),
    ] {
        let o = r.script(&line);
        match moved {
            Ok(()) => assert!(o.is_ok(), "{line}: {o:?}"),
            Err(why) => refused(&o, &["did nothing", why, &line]),
        }
    }
    // act, and the step of a script
    let o = r.agent(json!({"op": "act", "path": BODY, "gesture": "scroll", "value": "0 -10"}));
    refused(&o, &["did nothing", more, BODY]);
    refused(&r.agent(json!({"op": "act", "path": BODY, "gesture": "pinch", "value": "0.2"})), &["did nothing"]);
    refused(&r.script(&format!("scroll {BODY} 0 50\nscroll {BODY} 0 -50\nscroll {BODY} 0 -50\nkey m")), &["step 3 of 4", more]);
    // the lists of the palette and of a dropdown
    r.script("key cmd+k\nwait 0.2").unwrap();
    let list = r.h.tree().nodes.iter().find(|n| n.role == Role::Dialog).expect("the palette").path.clone();
    r.script(&format!("scroll {list} 0 -60\nwheel {list} -900")).unwrap();
    refused(&r.script(&format!("scroll {list} 0 -60")), &["did nothing", "not any further"]);
    r.script("key escape").unwrap();
    let mut c = Rig::new(&places().into_iter().find(|p| p.name == "color 1728").unwrap());
    *c.sh.s.app.ui.write() = Some(c.sh.host.clone());
    c.act("color/secondary/node/params/group.transform/in_space/value").unwrap();
    let list = "color/secondary/node/params/group.transform/in_space/popup/sy";
    c.script(&format!("scroll {list} 0 -60\nwheel {list} -900")).unwrap();
    refused(&c.script(&format!("scroll {list} 0 -60")), &["did nothing", "not any further"]);
    c.script(&format!("scroll {list} 0 60")).unwrap();
    // the zoom of the timeline by the wheel
    let steps = r.steps();
    r.script("mods cmd\nwheel edit/timeline/ruler 2\nmods").unwrap();
    refused(&r.script("mods cmd\nwheel edit/timeline/ruler -50\nwheel edit/timeline/ruler -1\nmods"), &["step 3 of 4", size]);
    assert_eq!((r.steps(), r.h.ui.input.mods.is_empty()), (steps, true));
}
#[test]
fn a_key_without_a_meaning_says_so() {
    let mut r = rig();
    let steps = r.steps();
    for (key, label) in [("f19", "F19"), ("ctrl+alt+shift+q", "Q")] {
        assert!(r.h.ui.cmds.lookup(pn_ui::core::Shortcut::parse(key).unwrap()).is_none());
        refused(&r.agent(json!({"op": "act", "gesture": "key", "value": key})), &["did nothing", label, "means nothing here"]);
        refused(&r.script(&format!("wait 0.05\nkeydown {key}\nwait 0.1\nkeyup {key}")), &["step 2 of 4", "means nothing here"]);
        assert!(r.h.ui.input.keys_down.is_empty());
    }
    // Escape: up to the sequence and the project, and then there is nothing left to cancel
    let mut last = Ok(Value::Null);
    for _ in 0..8 {
        last = r.agent(json!({"op": "act", "gesture": "key", "value": "escape"}));
        if last.is_err() {
            break;
        }
    }
    refused(&last, &["did nothing", "selection.up"]);
    assert!(r.sh.s.sel.is_empty());
    // in an open field text is typed, not keys
    let mut r = rig();
    r.reveal(PITCH).unwrap();
    let o = r.script(&format!("dblclick {PITCH}\nkey cmd+a\nkey 7\nkey enter"));
    refused(&o, &["step 3 of 4", "`type`"]);
    assert!(r.script("key left\nkey escape").is_ok());
    // keys with a meaning
    r.script("key m").unwrap();
    assert_eq!((r.steps() > steps, r.pitch()), (true, 0.0));
}
/// Drops: taken, ignored, refused by the place; drags of what is not dragged.
#[test]
fn a_drop_that_nothing_takes_says_so() {
    let mut r = rig();
    let steps = r.steps();
    let none = "nothing at that place takes what is dragged";
    for (from, to, why) in [
        (CARD, "bottom/page.audio", none),
        (CARD, "top/project", none),
        (CARD, BODY, none),
        // the bin it is in
        (CARD, "edit/browser/pool/bins/rows/0/row", none),
        // a smart bin
        (CARD, "edit/browser/pool/bins/rows/3/row", none),
        ("edit/inspector/body/header/target", CLIP, "not something to drag"),
        ("edit/viewer/transport/duration", CLIP, "not something to drag"),
        ("top/project", CLIP, "not something to drag"),
        ("bottom/page.edit", RULER, "not something to drag"),
    ] {
        let o = r.script(&format!("wait 0.05\ndragto {from} -> {to}"));
        refused(&o, &["step 2 of 2", "dragto", "did nothing", why]);
        refused(&r.agent(json!({"op": "act", "path": from, "gesture": "drag_to", "value": to})), &["did nothing", why]);
        assert_eq!((r.steps(), r.sh.s.page, r.h.ui.input.down), (steps, Page::Edit, [false; 3]), "{from} {to}");
        assert!(!r.h.ui.dragging_any() && !r.h.ui.any_popup(), "{from} {to}");
    }
    for p in ["edit/viewer/transport/duration", "edit/timeline/duration", "edit/viewer/damaged"] {
        refused(&r.act(p), &["did nothing", "can be pressed"]);
    }
    // a clip let go where it lay, and on a locked track
    refused(&r.script(&format!("drag {CLIP} 0 9")), &["did nothing", "let go where it was"]);
    let lock = |p: &mut pn_model::Project| {
        p.track_mut(900, 2)?.locked = true;
        Ok(())
    };
    r.sh.s.app.engine.doc.edit("other", "", lock).unwrap();
    r.frames(2);
    let steps = r.steps();
    refused(&r.script(&format!("drag {CLIP} 0 -60")), &["did nothing", "lock"]);
    refused(&r.script(&format!("dragto {CARD} -> edit/timeline/tracks/clip.605")), &["did nothing", "lock"]);
    assert_eq!(r.steps(), steps);
    // taken
    assert!(r.script(&format!("drag {CLIP} 90 0")).is_ok());
    assert_eq!(r.steps(), steps + 1);
    assert!(r.script(&format!("dragto {CARD} -> edit/viewer/program")).is_ok());
    assert_eq!(r.steps(), steps + 2, "{}", r.last());
    r.script("drag edit/edit.main/split.0 20 0").unwrap();
}
/// What a person does at the same moment is not the script's: what did nothing then is not told to it, and what it did not do is.
#[test]
fn only_its_own_gestures_count() {
    let key = |k: &str| {
        let k = pn_ui::core::Shortcut::parse(k).unwrap();
        [Event::Key { key: k.key, mods: k.mods, repeat: false }, Event::KeyUp { key: k.key, mods: Default::default() }]
    };
    let mut r = rig();
    let off =
        r.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.flags.has(Flags::UNAVAILABLE) && Rig::whole(n) && !n.reason.is_empty()).unwrap().center();
    let bar = r.find("bottom/page.media").unwrap().center();
    let press = |p| [Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 }, places::up(p)];
    let unavailable = pn_views::registry::CMDS.iter().map(|d| d.id).find(|id| r.h.ui.cmds.reason(id).is_some()).unwrap();
    let why = r.h.ui.cmds.reason(unavailable).unwrap().to_string();
    // everything that does nothing, in every frame of the script: keys, a press on what is unavailable, a wheel, a command, text
    let mut noise = |_: &mut Rig, n: usize| -> Vec<Event> {
        match n % 6 {
            0 => key("f19").to_vec(),
            1 => press(off).to_vec(),
            2 => vec![Event::Scroll { pos: bar, delta: pn_base::vec2(0.0, 9.0), precise: false, phase: Default::default() }],
            3 => vec![Event::Command(unavailable.into())],
            4 => vec![Event::Text("x".into())],
            _ => vec![Event::Magnify { pos: bar, amount: 0.3 }],
        }
    };
    let steps = r.steps();
    let o = r.agent_beside(json!({"op": "script", "value": "wait 0.4\nkey m\nwait 0.2"}), &mut noise);
    assert!(o.is_ok(), "{o:?}");
    assert_eq!(r.steps(), steps + 1);
    for _ in 0..3 {
        let o = r.agent_beside(json!({"op": "command", "id": "edit.undo"}), &mut noise);
        assert!(o.is_ok(), "{o:?}");
        let o = r.agent_beside(json!({"op": "command", "id": "edit.redo"}), &mut noise);
        assert!(o.is_ok(), "{o:?}");
    }
    // its own step that does nothing is told to it all the same
    let o = r.agent_beside(json!({"op": "script", "value": "wait 0.1\nkey ctrl+alt+shift+q\nkey m"}), &mut noise);
    refused(&o, &["step 2 of 3", "means nothing here", "Q"]);
    let o = r.agent_beside(json!({"op": "command", "id": unavailable}), &mut noise);
    refused(&o, &[&why]);
    // a person's refused text and their presses beside it: the script that only waits and looks did nothing wrong
    let mut r = rig();
    r.person_types("99999");
    r.frame(key("enter").to_vec());
    let page = r.find("bottom/page.color").unwrap().center();
    let mut presses = |_: &mut Rig, n: usize| if n % 4 == 1 { press(page).to_vec() } else { vec![] };
    let o = r.agent_beside(json!({"op": "script", "value": "wait 0.5\nhover bottom/page.audio\nwait 0.1"}), &mut presses);
    assert!(o.is_ok(), "{o:?}");
    // (theirs act: the field is left)
    assert_eq!((r.sh.s.page, r.pitch(), r.h.ui.edited_text()), (Page::Color, 0.0, None));
    // the person opens a field while the script runs: its keys and its text do not go there
    let mut r = rig();
    let p = r.reveal(PITCH).unwrap().center();
    let mut types = |_: &mut Rig, n: usize| match n {
        2 => press(p).to_vec(),
        3 => vec![Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 2 }, places::up(p)],
        6 => vec![Event::Edit(pn_ui::text::edit::EditCmd::SelectAll), Event::Text("40".into())],
        _ => vec![],
    };
    let o = r.agent_beside(json!({"op": "script", "value": "wait 0.3\ntype 7\nkey 7"}), &mut types);
    refused(&o, &["step 2 of 3", "no field is open"]);
    assert_eq!(r.pitch(), 40.0);
    // and into a search field neither, which stays open
    let mut r = rig();
    let p = r.find("edit/browser/pool/search").unwrap().center();
    r.frame(vec![r.mv(p)]);
    r.frame(press(p).to_vec());
    r.frame(vec![Event::Text("A0".into())]);
    assert_eq!(r.h.ui.edited_text(), Some("A0"));
    refused(&r.script("type 7"), &["did nothing", "a person is typing"]);
    refused(&r.agent(json!({"op": "act", "gesture": "key", "value": "m"})), &["did nothing", "a person is typing"]);
    assert_eq!(r.h.ui.edited_text(), Some("A0"));
    // two requests at once: each is told what is its own
    let mut r = rig();
    let app = r.sh.s.app.clone();
    let other = std::thread::spawn(move || {
        let ctx = pn_commands::Ctx { actor: "agent:other", ..pn_commands::Ctx::none() };
        std::thread::sleep(Duration::from_millis(30));
        let ok = app.call(&ctx, "ui_control", json!({"op": "command", "id": "marker.add"})).map(|_| ());
        let no = app.call(&ctx, "ui_control", json!({"op": "command", "id": unavailable})).map(|_| ());
        (ok.map_err(|e| format!("{e:#}")), no.map_err(|e| format!("{e:#}")))
    });
    let o = r.script("wait 1\nkey f19");
    refused(&o, &["step 2 of 2", "means nothing here"]);
    while !other.is_finished() {
        r.script("wait 0.1").unwrap();
    }
    let (ok, no) = other.join().unwrap();
    assert!(ok.is_ok(), "{ok:?}");
    assert!(no.is_err());
}

/// Every canvas tells what its gestures did: a pinch makes it larger until it cannot get any larger.
#[test]
fn every_canvas_says_when_it_moved() {
    let mut seen = vec![];
    for name in ["color 1728", "window", "keyframes", "edit 1728", "media 1728", "audio 1728"] {
        let mut pl = places().into_iter().find(|p| p.name == name).unwrap();
        if name == "window" {
            pl.sel = vec![Obj::Clip(12)];
            pl.script = "click color/secondary/tabs/curves\nwait 0.1\nclick color/secondary2/tabs/hue";
        }
        let mut r = Rig::new(&pl);
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        r.frames(2);
        let list: Vec<String> =
            r.h.tree().nodes.iter().filter(|n| n.visible.h > 40.0 && (matches!(n.role, Role::Canvas | Role::Curve) || n.path.ends_with("/viewer/program"))).map(|n| n.path.clone()).collect();
        for p in list {
            let o = r.script(&format!("pinch {p} 0.3"));
            if o.as_ref().is_err_and(|e| e.contains("nothing at that place gets larger")) {
                continue;
            }
            assert!(o.is_ok(), "{name}: {o:?}");
            let end = (0..60).map(|_| r.script(&format!("pinch {p} 3"))).find(|o| o.is_err()).unwrap_or_else(|| panic!("{name}: {p} gets larger for ever"));
            refused(&end, &["does not get any larger or smaller"]);
            // larger than its place: it moves
            let o = r.script(&format!("scroll {p} 30 30"));
            assert!(o.is_ok(), "{name}: {o:?}");
            seen.push(p);
        }
    }
    for want in ["color/nodes/graph", "color/scopes/0/plot", "color/scopes/1/plot", "keyframes/body/keys", "viewer/program", "secondary/curves", "secondary2/hue"] {
        assert!(seen.iter().any(|p| p.contains(want)), "{want}: {seen:?}");
    }
}
/// A list of the selection is what is selected: an empty one is nothing. (Any other list that came out empty is refused, see `pn_commands::empties`.)
#[test]
fn selecting_nothing_empties_the_selection() {
    let mut r = rig();
    for list in ["objects", "clips"] {
        let o = r.agent(json!({"op": "select", "objects": ["clip:12"]})).unwrap();
        assert!(r.sh.s.sel.contains(&Obj::Clip(12)), "{o}");
        let o = r.agent(json!({"op": "select", list: []})).unwrap_or_else(|e| panic!("{list}: {e}"));
        assert!(o["selected"] == json!([]) && r.sh.s.sel.is_empty(), "{list}: {o}");
    }
    // a list of one beside an empty one is that one
    let o = r.agent(json!({"op": "select", "clips": [], "objects": ["clip:12"]})).unwrap();
    assert!(r.sh.s.sel.contains(&Obj::Clip(12)), "{o}");
}
/// What is seen and can be pressed lies under nothing: no path is refused as covered.
#[test]
fn nothing_that_is_seen_is_covered() {
    let mut n = 0;
    let mut bad = vec![];
    for pl in places() {
        let r = Rig::new(&pl);
        if r.h.ui.any_popup() {
            continue;
        }
        for x in r.h.tree().nodes.iter().filter(|x| !x.visible.is_empty() && x.role != Role::Panel) {
            // (a row that is cut at the edge of its panel has its middle under the grip of the splitter there)
            let grip = |w: &String| w.contains("/split.") && x.role != Role::Splitter;
            if let Some(why) = r.h.ui.covered(x.id).filter(|w| !grip(w)) {
                bad.push(format!("{}: {why} {:?}", pl.name, x.rect));
            }
            n += 1;
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(n > 5000, "{n}");
}

/// What an agent is told when the interface is busy is what becomes of its request: nothing, also not later; or it is carried out and answered.
#[test]
fn a_busy_interface_says_what_becomes_of_it() {
    // it does not come to it
    let mut r = rig();
    r.sh.host.set_limit(Duration::from_millis(300));
    let app = r.sh.s.app.clone();
    let calls: Vec<_> = [json!({"op": "act", "path": "bottom/page.audio"}), json!({"op": "page", "name": "audio"}), json!({"op": "command", "id": "marker.add"})]
        .into_iter()
        .map(|a| {
            let app = app.clone();
            std::thread::spawn(move || app.call(&pn_commands::Ctx { actor: "agent:test", ..pn_commands::Ctx::none() }, "ui_control", a).map(|o| o.json).map_err(|e| format!("{e:#}")))
        })
        .collect();
    for c in calls {
        refused(&c.join().unwrap(), &["nothing was done", "not be done later"]);
    }
    let steps = r.steps();
    r.frames(20);
    assert_eq!((r.sh.s.page, r.steps(), r.sh.host.busy()), (Page::Edit, steps, false));
    // it has begun, and then a pass takes longer than the limit: answered when it is done
    r.sh.host.set_limit(Duration::from_secs(3));
    let mut slow = |_: &mut Rig, n: usize| {
        if n == 6 {
            std::thread::sleep(Duration::from_secs(4));
        }
        vec![]
    };
    let o = r.agent_beside(json!({"op": "script", "value": "wait 0.3\nclick bottom/page.audio"}), &mut slow);
    assert!(o.is_ok() && r.sh.s.page == Page::Audio, "{o:?}");
    // … and does not go on at all: it may have been carried out, and so it is said
    r.sh.host.set_limit(Duration::from_secs(1));
    let call = std::thread::spawn(move || {
        app.call(&pn_commands::Ctx { actor: "agent:test", ..pn_commands::Ctx::none() }, "ui_control", json!({"op": "script", "value": "wait 5\nclick bottom/page.edit"})).map(|o| o.json).map_err(|e| format!("{e:#}"))
    });
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(10));
        r.sh.host.replay(&mut r.h.ui).into_iter().for_each(|e| _ = r.h.event(e));
        r.frame(vec![]);
    }
    let o = call.join().unwrap();
    assert!(o.as_ref().is_err_and(|e| e.contains("may have been carried out") || e.contains("nothing was done")), "{o:?}");
}
/// There is one pointer. While an agent presses, the mouse of a person does not move what it holds; a press of the person takes the pointer,
/// and what was dragged goes back; while a person holds something down, an agent waits.
mod one_pointer {
    use super::*;
    use pn_base::{Vec2, vec2};
    use pn_ui::core::Mods;

    const TAB: &str = "edit/browser/tabs/titles";
    const SLIDER: &str = "edit/inspector/body/scroll/clip∕transform/yaw/slider";
    fn moves(p: Vec2, dx: f32) -> Event {
        Event::MouseMove { pos: p, delta: vec2(dx, 0.0) }
    }
    fn press(p: Vec2) -> Event {
        Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 }
    }
    /// What is in the timeline and in the clip of the Inspector.
    fn state(r: &Rig) -> (Vec<(u64, f64, f64)>, Option<f32>, Vec<Obj>) {
        let doc = r.sh.s.app.engine.doc.snapshot();
        let q = doc.active().unwrap();
        let clips = q.tracks().flat_map(|t| t.clips.iter().map(|c| (c.id, c.start.secs(), c.dur.secs()))).collect();
        let yaw = q.clip(11).map(|c| c.video.float(pn_model::schemas::clip_video(), "yaw", pn_base::Time::SECOND));
        (clips, yaw, r.sh.s.sel.iter().cloned().collect())
    }
    #[test]
    fn a_moving_mouse_changes_nothing() {
        for script in [
            format!("click {CLIP}"),
            format!("drag {CLIP} 90 0"),
            format!("dragto {CARD} -> edit/viewer/program"),
            format!("press {CLIP}\nwait 0.1\nrelease"),
            format!("drag {SLIDER} 20 0"),
            "drag edit/edit.main/split.0 40 0".to_string(),
        ] {
            let run = |person: &mut dyn FnMut(&mut Rig, usize) -> Vec<Event>| {
                let mut r = rig();
                r.reveal(SLIDER).unwrap();
                let o = r.agent_beside(json!({"op": "script", "value": script}), person);
                r.frames(6);
                (o.map(|_| ()), state(&r), r.find("edit/browser/panel").unwrap().rect.w, r.h.ui.input.down)
            };
            let alone = run(&mut |_, _| vec![]);
            assert!(alone.0.is_ok(), "{script}: {alone:?}");
            // in every frame: the mouse runs across the window, the wheel turns, a button that nobody pressed comes up
            let beside = run(&mut |_, n| {
                let p = vec2(300.0 + 30.0 * (n % 30) as f32, 300.0);
                vec![moves(p, 30.0), Event::Scroll { pos: p, delta: vec2(0.0, -20.0), precise: false, phase: Default::default() }, moves(p, 5.0)]
            });
            assert_eq!(beside, alone, "{script}");
        }
    }
    #[test]
    fn a_press_of_the_person_takes_the_pointer() {
        for script in [format!("drag {CLIP} 90 0"), format!("dragto {CARD} -> edit/viewer/program"), format!("press {CLIP}\nwait 0.5\nrelease"), format!("drag {SLIDER} 60 0")] {
            let (mut taken, mut done) = (0, 0);
            for at in [2, 3, 4, 6] {
                let mut r = rig();
                r.reveal(SLIDER).unwrap();
                let (before, steps) = (state(&r), r.steps());
                let p = r.find(TAB).unwrap().center();
                let mut theirs = false;
                let mut person = |r: &mut Rig, n: usize| match n {
                    // only while the agent holds the button
                    n if n == at && r.h.ui.input.down[0] => {
                        (taken, theirs) = (taken + 1, true);
                        vec![moves(p, 0.0), press(p)]
                    }
                    n if n == at + 1 && theirs => {
                        theirs = false;
                        vec![places::up(p)]
                    }
                    _ => vec![],
                };
                let o = r.agent_beside(json!({"op": "script", "value": script}), &mut person);
                if theirs {
                    r.frame(vec![places::up(p)]);
                }
                r.frames(6);
                assert_eq!((r.h.ui.input.down, r.h.ui.dragging_any()), ([false; 3], false), "{script} {at}");
                // (their press did what it does)
                if r.find(TAB).unwrap().flags.has(Flags::SELECTED) {
                    done += 1;
                    refused(&o, &["did nothing", "the person pressed a mouse button"]);
                    let now = state(&r);
                    assert_eq!((now.0, now.1, r.steps()), (before.0, before.1, steps), "{script} {at}: it went back");
                }
            }
            assert!(taken >= 2 && taken == done, "{script}: {taken} {done}");
        }
    }
    #[test]
    fn an_agent_waits_for_what_the_person_holds() {
        // a drag of the person: the agent's click neither ends it nor is said to have been carried out
        let mut r = rig();
        let p = r.find(CLIP).unwrap().center() + vec2(5.0, 0.0);
        let alone = {
            let mut r = rig();
            let ev = [moves(p, 0.0), press(p), moves(p + vec2(30.0, 0.0), 30.0), moves(p + vec2(60.0, 0.0), 30.0), places::up(p + vec2(60.0, 0.0))];
            ev.into_iter().for_each(|e| r.frame(vec![e]));
            r.frames(4);
            state(&r)
        };
        for e in [moves(p, 0.0), press(p), moves(p + vec2(30.0, 0.0), 30.0)] {
            r.frame(vec![e]);
        }
        for a in [json!({"op": "act", "path": "bottom/page.color"}), json!({"op": "act", "gesture": "key", "value": "escape"}), json!({"op": "script", "value": "wait 0.1\nhover bottom/page.color\nclick bottom/page.color"})] {
            refused(&r.agent(a), &["did nothing", "the person holds a mouse button"]);
            assert_eq!((r.sh.s.page, r.h.ui.input.down[0]), (Page::Edit, true));
        }
        // they let go while it waits: then it is carried out
        let mut lets_go = |_: &mut Rig, n: usize| match n {
            4 => vec![moves(p + vec2(60.0, 0.0), 30.0)],
            8 => vec![places::up(p + vec2(60.0, 0.0))],
            _ => vec![],
        };
        let o = r.agent_beside(json!({"op": "act", "path": "bottom/page.color"}), &mut lets_go);
        assert!(o.is_ok(), "{o:?}");
        assert_eq!((r.sh.s.page, state(&r).0), (Page::Color, alone.0));
        // a modifier: the agent's click is none with ⇧; a key that cuts: it does not cut
        for (hold, let_go) in [
            (Event::Mods(Mods::SHIFT), Event::Mods(Mods::NONE)),
            (Event::Key { key: Key::Char('b'), mods: Mods::NONE, repeat: false }, Event::KeyUp { key: Key::Char('b'), mods: Mods::NONE }),
        ] {
            let mut r = rig();
            r.frame(vec![hold.clone()]);
            r.frames(2);
            let before = state(&r);
            refused(&r.act(CLIP), &["did nothing", "a modifier or a key"]);
            assert_eq!(state(&r), before, "{hold:?}");
            r.frame(vec![let_go]);
            r.frames(2);
            assert!(r.act("bottom/page.color").is_ok());
        }
    }
}
