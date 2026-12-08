//! b-point2 (C-59): what was pointed at belongs to the film, the moment and the place where it was pointed at, and what the person has left out goes to nobody. (The rig of chat.rs: a
//! stand-in, nothing reaches the network.)
use super::*;
use pn_ui::prelude::{Event, Mods, Rect, Vec2, vec2};

impl Rig {
    fn p2_point(&mut self, p: Vec2, more: bool) {
        let keys = Mods::ALT | Mods::CMD | if more { Mods::SHIFT } else { Mods::NONE };
        self.h.mouse_move(p.x - 8.0, p.y);
        self.step();
        self.h.event(Event::Mods(keys));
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
    fn p2_rect(&self, end: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end) && n.visible.w > 4.0).unwrap_or_else(|| panic!("no {end}: {}", self.h.dump())).visible
    }
    fn p2_seek(&mut self, t: f64) {
        self.app.engine.playback.seek(Time::from_secs(t), false);
        self.settle();
        self.settle()
    }
    fn p2_says(&self, key: &str) -> String {
        self.h.tree().nodes.iter().find(|n| n.path == format!("point/{key}")).map(|n| n.label.clone()).unwrap_or_default()
    }
    /// The block of the last message, and the picture that went with it.
    fn p2_sent(&self) -> (Value, Option<String>) {
        let c = self.heard().last().expect("a message")["message"]["content"].as_array().unwrap().clone();
        let t = c.iter().filter_map(|x| x["text"].as_str()).find(|t| t.contains("<pounce>")).unwrap_or_else(|| panic!("no block: {c:?}")).to_string();
        let block = serde_json::from_str(t.split("<pounce>").nth(1).unwrap().split("</pounce>").next().unwrap()).unwrap();
        (block, c.iter().find_map(|x| x["source"]["data"].as_str()).map(String::from))
    }
    fn p2_frame(&self, a: Value) -> String {
        let o = self.app.call(&Ctx { actor: "person", ..Ctx::none() }, "frame_get", a).unwrap();
        pn_base::base64_encode(&o.images[0].bytes)
    }
    fn p2_ask(&mut self, text: &str) {
        let n = self.heard().len();
        self.run(&format!("type {text}"));
        self.run("key enter");
        self.until("it is sent", |r| r.heard().len() > n && r.app.chat.phase() == Phase::Idle)
    }
}
/// Two places in the picture, one at the beginning and one two seconds on: each is told with its own time, and the frame is that of the first, also when the film is elsewhere by then.
#[test]
fn each_place_has_its_moment() {
    let mut r = Rig::agreed(json!({"turns": [[{"say": "Yes."}]]}));
    r.person("title", json!({"op": "add", "text": "Two", "at": 1.5, "dur": "1"}));
    r.settle();
    let v = r.p2_rect("viewer/program");
    r.p2_seek(0.0);
    r.p2_point(vec2(v.x + v.w * 0.2, v.y + v.h * 0.2), false);
    r.p2_seek(2.0);
    // (beside the card)
    r.p2_point(vec2(v.x + v.w * 0.08, v.y + v.h * 0.95), true);
    assert_eq!(r.sh.s.win.point.picks.len(), 2);
    r.p2_seek(3.0);
    r.p2_ask("Which is brighter");
    let (b, picture) = r.p2_sent();
    assert_eq!((b["pointed"][0]["picture"]["at"].as_str(), b["pointed"][1]["picture"]["at"].as_str(), b["frame"].as_str()), (Some("00:00:00:00"), Some("00:00:02:00"), Some("00:00:00:00")), "{b:#}");
    assert_eq!((b["pointed"][0]["n"].as_u64(), b["pointed"][1]["n"].as_u64()), (Some(1), Some(2)));
    let (here, there) = (r.p2_frame(json!({"op": "frame", "at": ["00:00:00:00"], "width": 768})), r.p2_frame(json!({"op": "frame", "at": ["00:00:02:00"], "width": 768})));
    assert!(here != there && picture == Some(here), "the picture is that of the first place")
}
/// Another timeline is looked at when it is asked: the frame is that of the one in which the place is.
#[test]
fn the_frame_is_of_its_timeline() {
    let mut r = Rig::agreed(json!({"turns": [[{"say": "Yes."}]]}));
    let first = r.sh.s.seq().unwrap().id;
    let v = r.p2_rect("viewer/program");
    r.p2_point(v.center(), false);
    r.person("timeline", json!({"op": "create", "name": "Second", "rate": "25", "size": [640, 360]}));
    r.person("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "4"}, "mode": "append"}));
    r.settle();
    assert_ne!(r.sh.s.seq().unwrap().id, first);
    let want = r.p2_frame(json!({"op": "frame", "at": ["00:00:00:00"], "timeline": format!("timeline:{first}"), "width": 768}));
    r.p2_ask("What is this");
    let (b, picture) = r.p2_sent();
    assert_eq!(b["pointed"][0]["picture"]["of"], format!("timeline:{first}"), "{b:#}");
    assert_eq!(picture, Some(want))
}
/// A place in a recording: its own frame, and not that of the film.
#[test]
fn a_place_in_a_recording_sends_its_frame() {
    let mut r = Rig::agreed(json!({"turns": [[{"say": "Yes."}]]}));
    let px = (0..320 * 180).map(|i| [(i % 320) as f32 / 320.0, 0.7, 0.1, 1.0]).collect();
    let f = r.files.join("picture.png");
    std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w: 320, h: 180, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = r.person("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let id: u64 = m.trim_start_matches("media:").parse().unwrap();
    r.settle();
    r.p2_seek(2.0);
    r.sh.s.click(pn_views::Obj::Media(id), None);
    r.settle();
    r.settle();
    let v = r.p2_rect("viewer/source");
    r.p2_point(v.center(), false);
    r.p2_ask("What is this");
    let (b, picture) = r.p2_sent();
    let p = &b["pointed"][0];
    assert_eq!((p["address"].as_str(), p["picture"]["of"].as_str(), p["picture"]["seconds"].as_f64()), (Some(m.as_str()), Some(m.as_str()), Some(0.0)), "{b:#}");
    assert_ne!(p["picture"]["at"], "00:00:02:00", "{b:#}");
    assert_eq!(picture, Some(r.p2_frame(json!({"op": "media", "ids": [m], "at": [0.0], "width": 768}))))
}
/// What goes along is seen in the card before it goes; what is left out in the column is neither shown nor sent, once; then it is there again.
#[test]
fn what_goes_along_is_seen() {
    let mut r = Rig::agreed(json!({"turns": [[{"say": "Yes."}], [{"say": "Yes."}], [{"say": "Yes."}]]}));
    let id = r.sh.s.seq().unwrap().video[0].clips[0].id;
    r.person("edit", json!({"op": "rename", "clips": [format!("clip:{id}")], "name": "Wedding"}));
    r.sh.s.click(pn_views::Obj::Clip(id), None);
    r.settle();
    let b = r.p2_rect("editbar/cut.split").center();
    for (left_out, there) in [(false, true), (true, false), (false, true)] {
        if left_out {
            let c = r.path_of("about/selection").expect("the chip");
            r.run(&format!("click {c}"))
        }
        r.p2_point(b, false);
        let along = r.p2_says("along");
        assert!(along.starts_with("Claude is also told: Edit page") && along.contains("00:00:00:00") && along.contains("Wedding") == there, "{along}");
        r.p2_ask("What is it");
        let (b, _) = r.p2_sent();
        assert!(b["selection"].is_null() != there && b["page"] == "edit", "{b:#}")
    }
}
/// "Leave out" on what is pointed at: it is gone for the message, and for everybody who asks what the person points at.
#[test]
fn left_out_is_told_to_nobody() {
    let mut r = Rig::new(json!({"turns": [[{"say": "Yes."}]]}));
    r.h.ui.run("panel.assistant");
    r.settle();
    let b = r.p2_rect("editbar/cut.split").center();
    r.p2_point(b, false);
    let s = r.call("agent:robot", "ui_control", json!({"op": "state"})).unwrap();
    assert_eq!(s["pointed"]["things"][0]["command"], "cut.split", "{s}");
    r.run("type Is it good");
    r.run("key enter");
    r.until("the column", |r| r.sees("Before you begin"));
    r.press("Agree and begin");
    let tag = r.path_of("about/pointed").expect("the tag");
    r.run(&format!("click {tag}"));
    let s = r.call("agent:robot", "ui_control", json!({"op": "state"})).unwrap();
    assert!(s["pointed"].is_null(), "{s}");
    r.say("");
    r.idle();
    let (b, _) = r.p2_sent();
    assert!(b["pointed"].is_null(), "{b:#}")
}
