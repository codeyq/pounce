//! Judge 51b: what goes to the assistant of what is pointed at (C-59; , in the rig of chat.rs (a stand-in; nothing reaches the network).
use super::*;
use pn_ui::prelude::{Event, Mods, Vec2, vec2};

impl Rig {
    fn j_point(&mut self, p: Vec2) {
        self.h.mouse_move(p.x - 8.0, p.y);
        self.step();
        self.h.event(Event::Mods(Mods::ALT | Mods::CMD));
        self.step();
        self.h.mouse_move(p.x, p.y);
        for _ in 0..4 {
            let Rig { sh, h, .. } = self;
            h.step(0.1, &mut |ui: &mut Ui| sh.ui(ui))
        }
        assert!(self.h.ui.pointing());
        self.h.mouse_down(p.x, p.y);
        self.step();
        self.h.mouse_up(p.x, p.y);
        self.step();
        self.h.event(Event::Mods(Mods::NONE));
        self.step();
        self.settle()
    }
    fn j_clip(&self, i: usize) -> (String, Vec2) {
        let a = format!("clip:{}", self.sh.s.seq().unwrap().video[0].clips[i].id);
        let n = self.h.tree().nodes.iter().find(|n| n.path.contains("timeline") && n.addr == a && n.visible.w > 4.0).unwrap_or_else(|| panic!("{}", self.h.dump()));
        (a, n.center())
    }
    /// The block that went with the last message.
    fn j_block(&self) -> Value {
        let h = self.heard();
        let c = h.last().expect("a message")["message"]["content"].as_array().unwrap().clone();
        let t = c.iter().filter_map(|x| x["text"].as_str()).find(|t| t.contains("<pounce>")).unwrap_or_else(|| panic!("no block: {c:?}")).to_string();
        serde_json::from_str(t.split("<pounce>").nth(1).unwrap().split("</pounce>").next().unwrap()).unwrap()
    }
    fn j_chip(&self, what: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("about/{what}"))).map(|n| n.path.clone())
    }
}
/// What the person has left out of their message ("Leave out: …") does not go with a question of the card either.
#[test]
fn what_was_left_out_stays_out() {
    let mut r = Rig::agreed(json!({"turns": [[{"say": "Yes."}], [{"say": "Yes."}]]}));
    let (_, at) = r.j_clip(0);
    r.run(&format!("mouse {} {}\ndown {} {}\nup {} {}", at.x, at.y, at.x, at.y, at.x, at.y));
    let c = r.j_chip("selection").unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {c}"));
    assert!(r.j_chip("selection").is_none(), "it is left out");
    let b = r.h.tree().nodes.iter().find(|n| n.path.ends_with("editbar/cut.split")).unwrap().center();
    r.j_point(b);
    r.run("type What is it?");
    r.run("key enter");
    r.until("the answer", |r| r.sees("Yes."));
    let b = r.j_block();
    assert!(b["pointed"][0]["command"] == "cut.split" && b["selection"].is_null(), "{b:#}");
}
/// What was pointed at in one film is not sent in another one: there its address is something else, or nothing.
#[test]
fn nothing_of_another_film_is_sent() {
    let mut r = Rig::new(json!({"turns": [[{"say": "Yes."}]]}));
    r.h.ui.run("panel.assistant");
    r.settle();
    r.person("edit", json!({"op": "rename", "clips": [r.j_clip(0).0], "name": "Wedding"}));
    r.settle();
    let (_, at) = r.j_clip(0);
    r.j_point(at);
    r.run("type Is it too dark?");
    r.run("key enter");
    r.until("the column", |r| r.sees("Before you begin"));
    r.person("project", json!({"op": "new", "name": "Another film", "discard": true}));
    r.person("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360]}));
    r.settle();
    r.press("Agree and begin");
    r.say(" please");
    r.idle();
    let b = r.j_block();
    assert!(!b.to_string().contains("Wedding"), "{b:#}");
    let s = r.call("agent:robot", "ui_control", json!({"op": "state"})).unwrap();
    assert!(!s["pointed"].to_string().contains("Wedding"), "{}", s["pointed"]);
}
/// "With a place in the picture its frame goes along": the frame in which the place is, also when the film has gone on meanwhile.
#[test]
fn the_frame_is_that_of_the_place() {
    let mut r = Rig::agreed(json!({"turns": [[{"say": "Yes."}]]}));
    let v = r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/program")).unwrap().rect;
    r.j_point(vec2(v.x + v.w * 0.25, v.y + v.h * 0.75));
    r.run("type Make this brighter");
    r.app.engine.playback.seek(Time::from_secs(3.0), false);
    r.settle();
    r.run("key enter");
    r.until("the answer", |r| r.sees("Yes."));
    let b = r.j_block();
    assert_eq!(b["frame"], b["pointed"][0]["picture"]["at"], "{b:#}");
}
/// "Only the person points: the gestures of agents go on as ever." While the person is about to point, a press of an agent is a press.
#[test]
fn agents_go_on_while_the_person_points() {
    let mut r = Rig::agreed(json!({}));
    r.h.ui.run("panel.assistant");
    r.settle();
    let marks = |r: &Rig| r.app.project().active().unwrap().markers.len();
    let path = r.h.tree().nodes.iter().find(|n| n.path.ends_with("editbar/marker.add")).unwrap().path.clone();
    let mut bad = vec![];
    for (k, pointing) in [false, true].into_iter().enumerate() {
        r.app.engine.playback.seek(Time::from_secs(k as f64 + 1.0), false);
        r.settle();
        if pointing {
            r.h.ui.run("assistant.point");
            r.settle();
            assert!(r.h.ui.pointing());
        }
        let n = marks(&r);
        let o = r.call("agent:robot", "ui_control", json!({"op": "act", "path": path, "gesture": "click"}));
        if marks(&r) == n {
            bad.push(format!("pointing {pointing}: {o:?}"))
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
