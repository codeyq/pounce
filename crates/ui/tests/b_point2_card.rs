//! b-point2 (C-59): while the card beside what is pointed at has the keyboard, nobody else is asked. Below it stands everything that could take a key, and something that takes the cursor
//! in every pass; every key with every modifier, text, editing commands and the input method go into the card, and nothing of them is seen anywhere else. (The same in the whole
//! window: views/tests/b_point2_keys.rs.)
use pn_ui::core::{CmdDef, Event, Headless, ImeEvent, cmd};
use pn_ui::prelude::*;

const CMDS: &[CmdDef] = &[
    cmd("x.save", "Save", "存储").key("cmd+s"),
    cmd("x.cut", "Cut it", "剪").key("b, cmd+b, shift+b, alt+b, ctrl+b, f5, cmd+backspace, cmd+enter"),
    cmd("x.gone", "Remove", "移除").key("backspace, delete, space, enter, left, right, up, down, home, end, pageup, pagedown"),
    cmd("x.tab", "Next", "下一个").key("tab, shift+tab"),
];
const CARD: Rect = rect(300.0, 200.0, 240.0, 160.0);
#[derive(Default)]
struct Window {
    open: bool,
    fresh: bool,
    menu: bool,
    asks: bool,
    palette: bool,
    steals: bool,
    /// Typed into the card, and into the field below it.
    text: String,
    below: String,
    /// What anybody but the card has seen, and what was run or answered.
    seen: Vec<String>,
    ran: Vec<String>,
    pressed: usize,
    card_pressed: usize,
    let_go: usize,
}
impl Window {
    fn spy(&mut self, ui: &mut Ui, who: &str) {
        // (what an agent types is not looked at)
        if ui.done_for() != 0 {
            return;
        }
        if let Some(k) = ui.input.peek_key() {
            self.seen.push(format!("{who}: {:?} {:?}", k.mods, k.key))
        }
        if let Some(t) = ui.input.take_text() {
            self.seen.push(format!("{who}: the text {t}"))
        }
        if let Some(t) = ui.input.take_edit() {
            self.seen.push(format!("{who}: {t:?}"))
        }
        if !ui.input.keys_down.is_empty() {
            self.seen.push(format!("{who}: held {:?}", ui.input.keys_down))
        }
        self.pressed += (ui.input.pressed.is_some() || ui.input.released.is_some()) as usize
    }
    fn ui(&mut self, ui: &mut Ui) {
        if ui.cmds.get("x.save").is_none() {
            ui.cmds.register(CMDS)
        }
        ui.may_point(true);
        self.spy(ui, "the window");
        let o = TextField::new(Caption::keyed("below", "Below")).multiline(1.0, 2.0).keep().at(rect(20.0, 20.0, 200.0, 24.0)).show(ui, &mut self.below);
        if self.steals {
            ui.set_focus(o.id, true)
        }
        let b = Button::new(Caption::keyed("button", "Button")).at(rect(20.0, 60.0, 100.0, 24.0)).show(ui);
        if b.clicked {
            self.ran.push("the button".into())
        }
        let m = Id::new("the menu");
        if std::mem::take(&mut self.menu) {
            ui.open_context_menu(m)
        }
        if let Some(x) = ui.context_menu_at(m, || Menu::new().item("alpha", "Alpha").item("bravo", "Bravo")) {
            self.ran.push(x)
        }
        let p = Palette::show(ui, &mut self.palette, &[]);
        if p != PaletteOut::None {
            self.ran.push(format!("{p:?}"))
        }
        if self.asks {
            match Question::new("ask", "Really?", "All is lost.", "Keep", "Lose").ask(ui, "Cancel") {
                None => {}
                Some(Reply::Safe) => self.ran.push("safe".into()),
                Some(_) => self.ran.push("answered".into()),
            }
        }
        if let Some(c) = ui.any_command() {
            self.ran.push(c.0)
        }
        self.spy(ui, "what is drawn last");
        if self.open {
            if std::mem::take(&mut self.fresh) {
                ui.card_takes_keys()
            }
            self.let_go += ui.card_let_go() as usize;
            let text = &mut self.text;
            let pressed = ui.card_layer(WindowId::MAIN, CARD, None, |ui| {
                ui.interact(CARD, Id::new("card"), Sense::CLICK);
                let pressed = ui.input.pressed.is_some();
                let o = TextField::new(Caption::keyed("card", "Card")).multiline(2.0, 4.0).keep().at(rect(CARD.x + 10.0, CARD.y + 10.0, 200.0, 60.0)).show(ui, text);
                let b = Button::new(Caption::keyed("send", "Send")).at(rect(CARD.x + 10.0, CARD.y + 90.0, 80.0, 24.0)).show(ui);
                ui.card_home(o.id, &["x.save"]);
                pressed || b.clicked
            });
            self.card_pressed += (pressed && ui.input.pressed.is_some()) as usize;
            // (not what is pressed: that is known to have been one by now)
            let n = self.pressed;
            self.spy(ui, "after the card");
            self.pressed = n
        }
    }
}
struct Rig(Headless, Window);
impl Rig {
    fn new(w: Window) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let mut r = Rig(Headless::new(800.0, 600.0, 1.0), w);
        r.0.mouse_move(600.0, 500.0);
        r.step(4);
        (r.1.open, r.1.fresh) = (true, true);
        r.step(4);
        r
    }
    fn step(&mut self, n: usize) {
        let Rig(h, w) = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| w.ui(ui))
        }
    }
    fn typed(&mut self, key: Key, mods: Mods) {
        self.0.event(Event::Key { key, mods, repeat: false });
        if let Key::Char(c) = key && !mods.cmd() && !mods.ctrl() {
            self.0.text(&c.to_string());
        }
        if key == Key::Space && mods.is_empty() {
            self.0.text(" ");
        }
        self.step(1);
        self.0.event(Event::KeyUp { key, mods });
        self.step(1)
    }
    fn press(&mut self, x: f32, y: f32) {
        self.0.mouse_move(x, y);
        self.step(1);
        self.0.mouse_down(x, y);
        self.step(1);
        self.0.mouse_up(x, y);
        self.step(2)
    }
    fn quiet(&self, what: &str) {
        assert!(self.1.seen.is_empty() && self.1.ran.is_empty() && self.1.below.is_empty(), "{what}: seen {:?}, run {:?}, typed below {:?}", self.1.seen, self.1.ran, self.1.below)
    }
}
fn windows() -> Vec<(&'static str, Window)> {
    let w = Window::default;
    vec![
        ("the window", w()),
        ("something that takes the cursor", Window { steals: true, ..w() }),
        ("a menu", Window { menu: true, ..w() }),
        ("the palette", Window { palette: true, ..w() }),
        ("a question", Window { asks: true, ..w() }),
        ("all of it", Window { steals: true, menu: true, palette: true, asks: true, ..w() }),
    ]
}
#[test]
fn every_key_is_the_cards() {
    let keys = || {
        let some = [Key::Space, Key::Enter, Key::Tab, Key::Backspace, Key::Delete, Key::Left, Key::Right, Key::Up, Key::Down, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Escape];
        "abcxyz019[].".chars().map(Key::Char).chain(some).chain((1..=12).map(Key::F))
    };
    for (what, w) in windows() {
        let mut r = Rig::new(w);
        // (what it was before the card came)
        (r.1.seen, r.1.ran) = (vec![], vec![]);
        for m in 0..16 {
            for key in keys() {
                let mods = Mods(m);
                r.typed(key, mods);
                assert!(r.0.ui.card_has_keys());
                r.quiet(&format!("over {what}, {mods:?} {key:?}"))
            }
        }
        // (Tab has gone about in it)
        r.press(CARD.x + 40.0, CARD.y + 30.0);
        for e in [Event::Ime(ImeEvent::Marked { text: "ni".into(), sel: 0..2, replace: None }), Event::Ime(ImeEvent::Commit { text: "你".into(), replace: None }), Event::Edit(pn_ui::text::edit::EditCmd::SelectAll), Event::Edit(pn_ui::text::edit::EditCmd::Cut), Event::Text("words".into())] {
            r.0.event(e.clone());
            r.step(2);
            r.quiet(&format!("over {what}, {e:?}"))
        }
        r.0.event(Event::Mods(Mods::NONE));
        r.step(1);
        assert_eq!(r.1.text, "words", "over {what}");
    }
}
/// What is pressed in it is pressed in nothing else: a menu that is open stays, and the cursor is back in its field.
#[test]
fn what_is_pressed_in_it_is_its_own() {
    for (what, w) in windows() {
        let mut r = Rig::new(w);
        let popups = r.0.ui.any_popup();
        (r.1.seen, r.1.ran, r.1.pressed) = (vec![], vec![], 0);
        for p in [vec2(CARD.x + 200.0, CARD.y + 140.0), vec2(CARD.x + 40.0, CARD.y + 100.0), vec2(CARD.x + 40.0, CARD.y + 30.0)] {
            r.press(p.x, p.y)
        }
        assert_eq!((r.1.pressed, r.1.card_pressed, r.0.ui.any_popup()), (0, 3, popups), "over {what}: {:?}", r.1.seen);
        r.typed(Key::Char('b'), Mods::NONE);
        r.quiet(&format!("over {what}"));
        assert_eq!(r.1.text, "b", "over {what}")
    }
}
/// Something else that is pressed has the keyboard, and the card has it again when it is pressed. The keys that are let through leave it, too.
#[test]
fn until_something_else_is_pressed() {
    let mut r = Rig::new(Window::default());
    r.press(70.0, 72.0);
    assert_eq!((r.1.ran.join(" "), r.1.let_go, r.0.ui.card_has_keys()), ("the button".into(), 1, false));
    r.typed(Key::Char('b'), Mods::NONE);
    assert_eq!((r.1.ran.join(" "), r.1.text.as_str()), ("the button x.cut".into(), ""));
    r.press(CARD.x + 200.0, CARD.y + 140.0);
    (r.1.seen, r.1.ran) = (vec![], vec![]);
    r.typed(Key::Char('b'), Mods::NONE);
    r.quiet("again");
    assert_eq!(r.1.text, "b");
    r.typed(Key::Char('s'), Mods::CMD);
    assert_eq!((r.1.ran.join(" "), r.1.let_go, r.0.ui.card_has_keys()), ("x.save".into(), 2, false));
    // an entry of the menu bar, too
    r.press(CARD.x + 200.0, CARD.y + 140.0);
    assert!(r.0.ui.card_has_keys());
    r.0.event(Event::Command("x.cut".into()));
    r.step(2);
    assert_eq!((r.1.ran.join(" "), r.1.let_go, r.0.ui.card_has_keys()), ("x.save x.cut".into(), 3, false));
    // (it is gone, and nothing is left of it)
    r.1.open = false;
    r.step(2);
    r.1.ran.clear();
    r.typed(Key::Char('b'), Mods::NONE);
    assert_eq!(r.1.ran.join(" "), "x.cut")
}
/// An agent's hand goes on as ever: what it types is not the card's, and the person's next key is.
#[test]
fn agents_go_on() {
    let mut r = Rig::new(Window::default());
    r.typed(Key::Char('a'), Mods::NONE);
    for e in [Event::By(7), Event::MouseMove { pos: vec2(100.0, 32.0), delta: vec2(0.0, 0.0) }, Event::MouseDown { pos: vec2(100.0, 32.0), button: MouseButton::Left, clicks: 1 }, Event::MouseUp { pos: vec2(100.0, 32.0), button: MouseButton::Left }, Event::Text("theirs".into()), Event::By(0)] {
        r.0.event(e);
    }
    r.step(1);
    assert_eq!((r.1.text.as_str(), r.1.below.as_str()), ("a", "theirs"));
    r.1.ran.clear();
    r.typed(Key::Char('b'), Mods::NONE);
    r.typed(Key::Char('c'), Mods::NONE);
    assert_eq!((r.1.text.as_str(), r.1.ran.len()), ("abc", 0), "{:?}", r.1.ran)
}
