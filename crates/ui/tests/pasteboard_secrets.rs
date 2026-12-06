//! The pasteboard is read by every program of this Mac: what is for the eyes of the person alone (`Node::secret`) goes onto it by their hand only. One rule
//! for every write of the window (`Plat`), whichever button writes and however (text, or data of several kinds): a request of an agent, or a control, that
//! presses a Copy of a secret copies nothing and is told why; the person's press copies. A question that shows a secret is answered by the person alone.
//! Headless window; the pasteboard is the headless stand-in.
use pn_ui::core::{Event, Headless, Platform};
use pn_ui::prelude::*;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";
const REQUEST: u32 = 7;

/// The token shown (marked), and three ways to copy it: as text, as data, and an address that has nothing secret in it.
fn window(ui: &mut Ui) {
    ui.node(Id::NONE, "token", rect(20.0, 20.0, 400.0, 20.0), Role::Text, "Token", |n| {
        n.value(format!("Authorization: Bearer {TOKEN}")).secret(TOKEN);
    });
    if Button::new(Caption::keyed("copy", "Copy")).at(rect(20.0, 60.0, 80.0, 22.0)).show(ui).clicked {
        ui.plat.set_clipboard_text(&format!("Authorization: Bearer {TOKEN}"));
    }
    if Button::new(Caption::keyed("data", "Copy as data")).at(rect(120.0, 60.0, 100.0, 22.0)).show(ui).clicked {
        ui.plat.set_clipboard(&[("app.pounce.test", TOKEN.as_bytes().to_vec())], Some("a token"));
    }
    if Button::new(Caption::keyed("address", "Copy address")).at(rect(240.0, 60.0, 100.0, 22.0)).show(ui).clicked {
        ui.plat.set_clipboard_text("http://127.0.0.1:9/mcp");
    }
}
/// A press at a point by whom (0 the person, else the number of a request), in the frames it takes.
fn press(h: &mut Headless, f: &mut dyn FnMut(&mut Ui), by: u32, x: f32, y: f32) {
    h.mouse_move(x, y);
    h.step(1.0 / 60.0, f);
    h.event(Event::By(by)).mouse_down(x, y).event(Event::By(0));
    h.step(1.0 / 60.0, f);
    h.event(Event::By(by)).mouse_up(x, y).event(Event::By(0));
    h.step(1.0 / 60.0, f);
    for _ in 0..3 {
        h.step(1.0 / 60.0, f);
    }
}
fn board(h: &mut Headless) -> (String, Option<Vec<u8>>) {
    let p = h.platform();
    (p.clipboard_text().unwrap_or_default(), p.clipboard_data("app.pounce.test"))
}

#[test]
fn a_secret_goes_onto_the_pasteboard_by_the_persons_hand_alone() {
    let mut h = Headless::new(500.0, 200.0, 1.0);
    let mut f = |ui: &mut Ui| window(ui);
    h.run("wait 0.1", &mut f).unwrap();
    // a request presses Copy, and Copy as data: nothing is copied, and it is told why
    h.platform().set_clipboard_text("nothing");
    press(&mut h, &mut f, REQUEST, 60.0, 71.0);
    assert_eq!(board(&mut h).0, "nothing", "a request copied the token as text");
    let why = h.ui.take_held_back(REQUEST).unwrap_or_default();
    assert!(why.contains("pasteboard") && why.contains("person"), "the request is told why: {why:?}");
    press(&mut h, &mut f, REQUEST, 170.0, 71.0);
    let (text, data) = board(&mut h);
    assert!(text == "nothing" && data.is_none(), "a request copied the token as data: {text:?} {data:?}");
    // what has nothing secret in it is copied by a request as ever; and by a control (`doer::CONTROL`) the token is not
    press(&mut h, &mut f, REQUEST, 290.0, 71.0);
    assert_eq!(board(&mut h).0, "http://127.0.0.1:9/mcp", "an address is no secret");
    press(&mut h, &mut f, pn_ui::core::doer::CONTROL, 60.0, 71.0);
    assert_eq!(board(&mut h).0, "http://127.0.0.1:9/mcp", "a control copied the token");
    // the person's press copies it
    press(&mut h, &mut f, 0, 60.0, 71.0);
    assert!(board(&mut h).0.contains(TOKEN), "the person's press copies the token");
    press(&mut h, &mut f, 0, 170.0, 71.0);
    assert_eq!(board(&mut h).1.as_deref(), Some(TOKEN.as_bytes()), "and as data");
}

/// The question that shows a recovery code (`Question::secret`): masked where the window is read from outside; a request that presses its buttons or
/// its keys answers nothing (it would take away the only sight of the code); the person answers it.
#[test]
fn a_question_that_shows_a_secret_is_answered_by_the_person() {
    let mut h = Headless::new(800.0, 600.0, 1.0);
    let code = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut answer = None;
    let mut f = |ui: &mut Ui| {
        let body = format!("Keep this code:\n{code}");
        match Question::new("seal", "Locked", &body, "Copy", "Done").secret(code).show(ui) {
            Answer::None => {}
            a => answer = Some(a),
        }
    };
    h.run("wait 0.1", &mut f).unwrap();
    let dump = h.tree().dump();
    assert!(!dump.contains(code) && h.tree().nodes.iter().any(|n| n.value.contains(code)), "masked for others, the person's tree has it: {dump}");
    let copy = h.tree().nodes.iter().find(|n| n.label == "Copy").map(|n| n.center()).expect("Copy");
    press(&mut h, &mut f, REQUEST, copy.x, copy.y);
    h.event(Event::By(REQUEST)).key("return").event(Event::By(0));
    for _ in 0..3 {
        h.step(1.0 / 60.0, &mut f);
    }
    drop(f);
    assert_eq!(answer, None, "a request answered the question");
    let mut f = |ui: &mut Ui| {
        let body = format!("Keep this code:\n{code}");
        match Question::new("seal", "Locked", &body, "Copy", "Done").secret(code).show(ui) {
            Answer::None => {}
            a => answer = Some(a),
        }
    };
    press(&mut h, &mut f, 0, copy.x, copy.y);
    drop(f);
    assert_eq!(answer, Some(Answer::Safe), "the person's press answers it");
}
