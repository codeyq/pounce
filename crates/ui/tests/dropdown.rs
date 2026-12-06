//! Choosing from a dropdown (C-09, G-25, G-81): a click takes exactly the row under the pointer as it was seen; previewing changes neither
//! what is compared, nor where the menu lies, nor which row is marked; keys move a highlight that is not the choice before Return; the menu
//! does not move under a pointer that rests. With the callers there are: one that writes the preview through, one that does not preview,
//! and parameter rows.
use pn_base::{Vec2, vec2};
use pn_ui::core::{Event, Flags, Headless, Key, Mods, MouseButton};
use pn_ui::prelude::*;

const FRAME: f32 = 1.0 / 120.0;
const NAMES: [&str; 60] = {
    let mut a = [""; 60];
    let s = "e00e01e02e03e04e05e06e07e08e09e10e11e12e13e14e15e16e17e18e19e20e21e22e23e24e25e26e27e28e29e30e31e32e33e34e35e36e37e38e39e40e41e42e43e44e45e46e47e48e49e50e51e52e53e54e55e56e57e58e59";
    let mut i = 0;
    while i < 60 {
        a[i] = s.split_at(i * 3).1.split_at(3).0;
        i += 1;
    }
    a
};
/// What the caller does with the entry under the pointer.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Caller {
    /// Nothing is previewed.
    Plain,
    /// The preview is the value the dropdown is given in the next pass (settings, anything that takes effect at once).
    Through,
    /// The same, and the whole column moves and its names get longer (a previewed language).
    Moving,
    /// A parameter row that previews.
    Param,
}
#[derive(Copy, Clone, Debug, PartialEq)]
enum Way {
    /// Open, look, go there, look, press, release.
    Rest,
    /// Open, and in one frame: motion, press, release.
    Fast,
    /// Press, drag, release.
    Drag,
    Keys,
    /// Opened by a key too.
    KeysOnly,
}
const WAYS: [Way; 5] = [Way::Rest, Way::Fast, Way::Drag, Way::Keys, Way::KeysOnly];

struct Rig {
    h: Headless,
    caller: Caller,
    n: usize,
    search: bool,
    mixed: bool,
    /// Top left corner of the control.
    at: Vec2,
    value: usize,
    shown: usize,
    /// Every reported choice.
    log: Vec<usize>,
    /// Every entry that was previewed, without repetitions.
    previews: Vec<Option<usize>>,
}
impl Rig {
    fn new(caller: Caller, n: usize, value: usize, size: Vec2, at: Vec2) -> Rig {
        let h = Headless::new(size.x, size.y, 2.0);
        let mut r = Rig { h, caller, n, search: false, mixed: false, at, value, shown: value, log: vec![], previews: vec![None] };
        r.settle(0.5);
        r
    }
    fn searchable(mut self) -> Rig {
        self.search = true;
        self.settle(0.5);
        self
    }
    fn frame(&mut self, dt: f32, ev: Vec<Event>) {
        for e in ev {
            self.h.event(e);
        }
        let Rig { h, caller, n, search, mixed, at, value, shown, log, previews } = self;
        let mut f = |ui: &mut Ui| {
            let moved = *caller == Caller::Moving && *shown != *value;
            let long: Vec<String> =
                NAMES[..*n].iter().map(|s| if moved { format!("{s} a good deal longer") } else { s.to_string() }).collect();
            let items: Vec<Choice> = NAMES[..*n].iter().zip(&long).map(|(k, t)| Choice::new(k, t)).collect();
            let r = if moved { rect(at.x - 30.0, at.y - 9.0, 190.0, 22.0) } else { rect(at.x, at.y, 160.0, 22.0) };
            if *caller == Caller::Param {
                let d = ParamDesc { preview: true, plain: true, ..ParamDesc::choice("mode", "Mode", &items) };
                let mut v = *shown as f32;
                let o = ui.param_look(Place::At(rect(r.x, r.y, 160.0, 22.0)), ParamLook::Inline, &d, &mut v);
                *shown = v as usize;
                let seen = (*shown != *value).then_some(*shown);
                if o.ended && !o.cancelled {
                    *value = *shown;
                    log.push(*value);
                } else if previews.last() != Some(&seen) {
                    previews.push(seen);
                }
                return;
            }
            let (mut i, mut p) = (*shown, None);
            let d = Dropdown::new("Mode", &items).mixed(*mixed).at(r);
            let d = if *search { d.searchable() } else { d };
            if d.show_preview(ui, &mut i, &mut p).changed {
                (*value, *mixed) = (i, false);
                log.push(i);
            }
            if previews.last() != Some(&p) {
                previews.push(p);
            }
            let now = if *caller == Caller::Plain { *value } else { p.unwrap_or(*value) };
            if now != *shown {
                *shown = now;
                ui.relayout();
            }
        };
        h.step(dt, &mut f);
    }
    fn settle(&mut self, secs: f32) {
        for _ in 0..(secs / FRAME) as usize {
            self.frame(FRAME, vec![]);
        }
    }
    fn mv(&self, p: Vec2) -> Event {
        Event::MouseMove { pos: p, delta: p - self.h.ui.input.mouse }
    }
    fn down(p: Vec2) -> Event {
        Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 }
    }
    fn up(p: Vec2) -> Event {
        Event::MouseUp { pos: p, button: MouseButton::Left }
    }
    fn key(&mut self, key: Key) {
        self.frame(FRAME, vec![Event::Key { key, mods: Mods::NONE, repeat: false }]);
        self.frame(FRAME, vec![Event::KeyUp { key, mods: Mods::NONE }]);
    }
    fn control(&self) -> Node {
        self.h.tree().nodes.iter().find(|n| n.role == Role::Dropdown).expect("the dropdown").clone()
    }
    /// Rows of the open menu: entry, place, checked, highlighted.
    fn rows(&self) -> Vec<(usize, Node)> {
        let it = self.h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem);
        it.map(|n| (NAMES.iter().position(|k| n.label.starts_with(k)).unwrap(), n.clone())).collect()
    }
    fn row(&self, e: usize) -> Option<Node> {
        self.rows().into_iter().find(|r| r.0 == e).map(|r| r.1).filter(|n| n.visible.h > 12.0)
    }
    fn open(&self) -> bool {
        !self.rows().is_empty()
    }
    fn hi(&self) -> Option<usize> {
        self.rows().iter().find(|r| r.1.flags.has(Flags::SELECTED)).map(|r| r.0)
    }
    fn places(&self) -> Vec<(usize, [f32; 4])> {
        self.rows().iter().map(|(i, n)| (*i, [n.rect.x, n.rect.y, n.rect.w, n.rect.h])).collect()
    }
    /// Frames while the pointer rests: nothing moves, the mark stays.
    #[track_caller]
    fn rest(&mut self, secs: f32, marked: Option<usize>) {
        let was = self.places();
        for _ in 0..(secs / FRAME) as usize {
            self.frame(FRAME, vec![]);
            assert_eq!(self.places(), was, "the menu moved under a pointer that rests");
            let m: Vec<usize> = self.rows().iter().filter(|r| r.1.flags.has(Flags::CHECKED)).map(|r| r.0).collect();
            assert!(marked.is_none_or(|x| m.iter().all(|y| *y == x)), "{m:?} is marked, not {marked:?}");
        }
    }
    /// Bring an entry of a long list into view with the wheel.
    fn reveal(&mut self, e: usize) {
        for _ in 0..400 {
            if self.row(e).is_some() {
                return;
            }
            let rows = self.rows();
            let c = rows[rows.len() / 2].1.center();
            let up = rows.iter().all(|r| r.0 > e) || rows.iter().find(|r| r.0 == e).is_some_and(|r| r.1.rect.y < c.y);
            let ev = vec![
                self.mv(c),
                Event::Scroll {
                    pos: c,
                    delta: vec2(0.0, if up { 11.0 } else { -11.0 }),
                    precise: true,
                    phase: pn_ui::core::Phase::Changed,
                },
            ];
            self.frame(FRAME, ev);
        }
        panic!("{e} never comes into view");
    }
    /// Choose entry `e`, the pointer at `frac` of the height of its row.
    fn choose(&mut self, way: Way, e: usize, frac: f32) {
        let c = self.control();
        let p = c.rect.center();
        let from = self.value;
        let target = |r: &Rig| r.row(e).map(|n| vec2(n.rect.cx() - 8.0, n.visible.y + n.visible.h * frac));
        match way {
            Way::Rest | Way::Fast | Way::Keys => {
                let m = self.mv(p);
                self.frame(FRAME, vec![m]);
                self.frame(FRAME, vec![Rig::down(p)]);
                self.frame(FRAME, vec![Rig::up(p)]);
            }
            Way::Drag => {
                let m = self.mv(p);
                self.frame(FRAME, vec![m]);
                self.frame(FRAME, vec![Rig::down(p)]);
                self.frame(FRAME, vec![]);
            }
            Way::KeysOnly => {
                // far away from everything
                let m = self.mv(vec2(1.0, 1.0));
                self.frame(FRAME, vec![m]);
                self.h.ui.set_focus(c.id, true);
                self.frame(FRAME, vec![]);
                self.key(Key::Enter);
            }
        }
        assert!(self.open(), "{way:?}: no menu");
        match way {
            Way::Rest => {
                self.settle(0.2);
                self.rest(0.2, Some(from));
                if target(self).is_none() {
                    self.reveal(e);
                }
                let t = target(self).unwrap();
                let was = self.places();
                let m = self.mv(t);
                self.frame(FRAME, vec![m]);
                assert_eq!(self.places(), was, "moving over a row moves nothing");
                self.rest(0.3, Some(from));
                assert_eq!(self.hi(), Some(e), "the row under the pointer is the highlighted one");
                self.frame(FRAME, vec![Rig::down(t)]);
                assert_eq!(self.places(), was, "a press moves nothing");
                self.frame(FRAME, vec![Rig::up(t)]);
            }
            Way::Fast => {
                if target(self).is_none() {
                    self.reveal(e);
                }
                let t = target(self).unwrap();
                let m = self.mv(t);
                self.frame(FRAME, vec![m, Rig::down(t), Rig::up(t)]);
            }
            Way::Drag => {
                if target(self).is_none() {
                    self.reveal(e);
                }
                let t = target(self).unwrap();
                // a drag, also when it ends where it began
                let away = p + vec2(40.0, 3.0);
                for k in 1..=6 {
                    let m = self.mv(away + (t - away) * (k as f32 / 6.0));
                    self.frame(FRAME, vec![m]);
                    if k == 1 {
                        let m = self.mv(away);
                        self.frame(FRAME, vec![m]);
                    }
                }
                let t2 = target(self).unwrap();
                assert_eq!((t.x, t.y), (t2.x, t2.y), "the menu moved during the drag");
                self.frame(FRAME, vec![Rig::up(t)]);
            }
            Way::Keys | Way::KeysOnly => {
                assert_eq!(self.hi(), Some(from), "{way:?}: the highlight starts at the current entry");
                let (k, n) = if e >= from { (Key::Down, e - from) } else { (Key::Up, from - e) };
                for i in 0..n {
                    self.key(k);
                    assert_eq!(self.value, from, "a highlight is no choice");
                    assert_eq!(self.hi(), Some(if e >= from { from + i + 1 } else { from - i - 1 }));
                    self.rest(0.02, Some(from));
                }
                assert!(self.log.is_empty(), "{:?}", self.log);
                self.key(Key::Enter);
            }
        }
        self.settle(0.3);
    }
    #[track_caller]
    fn chosen(&self, e: usize, from: usize, what: &str) {
        assert_eq!(self.value, e, "{what}");
        assert_eq!(self.shown, e, "{what}: what is shown");
        assert_eq!(self.log, if e == from { vec![] } else { vec![e] }, "{what}: reported choices");
        assert!(!self.open(), "{what}: still open");
        assert_eq!(self.control().value, NAMES[e], "{what}: the name on the control");
    }
}
const SIZE: Vec2 = Vec2 { x: 420.0, y: 560.0 };

#[test]
fn every_entry_in_every_way() {
    for caller in [Caller::Plain, Caller::Through, Caller::Moving, Caller::Param] {
        for n in [4, 9] {
            for from in [0, 2, n - 1] {
                for way in WAYS {
                    for e in 0..n {
                        for frac in [0.06, 0.5, 0.94] {
                            let mut r = Rig::new(caller, n, from, SIZE, vec2(130.0, 260.0));
                            r.choose(way, e, frac);
                            r.chosen(e, from, &format!("{caller:?}, {n} entries, from {from} to {e}, {way:?} at {frac}"));
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn every_entry_of_a_list_with_a_search_field() {
    for caller in [Caller::Plain, Caller::Through, Caller::Moving] {
        for from in [0, 7, 29] {
            for way in WAYS {
                for e in [0, 1, 6, 7, 8, 15, 28, 29] {
                    let mut r = Rig::new(caller, 30, from, SIZE, vec2(130.0, 60.0)).searchable();
                    r.choose(way, e, 0.5);
                    r.chosen(e, from, &format!("{caller:?}, from {from} to {e}, {way:?}"));
                }
            }
        }
    }
}
/// By the edges of the window: the menu is whole, the current entry covers the control where there is room for it, and what is chosen is
/// what is under the pointer.
#[test]
fn by_the_edges_of_the_window() {
    for caller in [Caller::Plain, Caller::Through, Caller::Moving] {
        for at in [vec2(6.0, 6.0), vec2(254.0, 6.0), vec2(6.0, 532.0), vec2(254.0, 532.0), vec2(130.0, 30.0), vec2(130.0, 500.0)] {
            for from in [0, 4, 8] {
                let mut r = Rig::new(caller, 9, from, SIZE, at);
                let p = r.control().rect.center();
                let m = r.mv(p);
                r.frame(FRAME, vec![m]);
                r.frame(FRAME, vec![Rig::down(p)]);
                r.frame(FRAME, vec![Rig::up(p)]);
                let rows = r.rows();
                assert_eq!(rows.len(), 9);
                for (i, n) in &rows {
                    assert!(
                        n.rect.x >= 4.0 && n.rect.y >= 4.0 && n.rect.r() <= SIZE.x - 4.0 && n.rect.b() <= SIZE.y - 4.0,
                        "{at:?} {i}: {:?}",
                        n.rect
                    );
                    assert_eq!(n.visible.h, n.rect.h, "{at:?} {i}: a row is cut");
                }
                let (top, bottom) = (at.y - 4.0 - from as f32 * 22.0, at.y + 4.0 + (9 - from) as f32 * 22.0);
                if top >= 4.0 && bottom <= SIZE.y - 4.0 {
                    assert!(
                        (r.row(from).unwrap().rect.cy() - p.y).abs() < 0.6,
                        "{at:?} {from}: the current entry does not cover the control"
                    );
                }
                for way in WAYS {
                    for e in 0..9 {
                        let mut r = Rig::new(caller, 9, from, SIZE, at);
                        r.choose(way, e, 0.5);
                        r.chosen(e, from, &format!("{caller:?} at {at:?}, from {from} to {e}, {way:?}"));
                    }
                }
            }
        }
    }
}
/// Longer than the window: the current entry still covers the control, arrows are no rows, and the list moves only under a pointer that came
/// to an arrow.
#[test]
fn longer_than_the_window() {
    for caller in [Caller::Plain, Caller::Through] {
        for at in [vec2(130.0, 30.0), vec2(130.0, 260.0), vec2(130.0, 520.0)] {
            for from in [0, 30, 59] {
                let mut r = Rig::new(caller, 60, from, SIZE, at);
                let p = r.control().rect.center();
                let m = r.mv(p);
                r.frame(FRAME, vec![m]);
                r.frame(FRAME, vec![Rig::down(p)]);
                r.frame(FRAME, vec![Rig::up(p)]);
                let n = r.row(from).expect("the current entry is in view");
                if from == 30 {
                    assert!((n.rect.cy() - p.y).abs() < 17.0, "{at:?}: {:?}", n.rect);
                }
                r.rest(0.5, Some(from));
                for way in [Way::Rest, Way::Fast, Way::Drag, Way::Keys] {
                    for e in [0, 1, 29, 30, 31, 58, 59] {
                        let mut r = Rig::new(caller, 60, from, SIZE, at);
                        r.choose(way, e, 0.5);
                        r.chosen(e, from, &format!("{caller:?} at {at:?}, from {from} to {e}, {way:?}"));
                    }
                }
            }
        }
    }
}
/// A pointer that has not moved chooses nothing and previews nothing: a long press, a second press of a double click, a menu that had to be
/// put elsewhere and lies with another row under the pointer (G-81).
#[test]
fn a_resting_pointer_does_not_count() {
    for caller in [Caller::Through, Caller::Param] {
        for at in [vec2(130.0, 260.0), vec2(130.0, 8.0), vec2(130.0, 530.0)] {
            for from in [0, 4, 8] {
                // a long press
                let mut r = Rig::new(caller, 9, from, SIZE, at);
                let p = r.control().rect.center();
                let m = r.mv(p);
                r.frame(FRAME, vec![m]);
                r.frame(FRAME, vec![Rig::down(p)]);
                r.rest(0.6, Some(from));
                r.frame(FRAME, vec![Rig::up(p)]);
                r.settle(0.2);
                assert_eq!((r.value, &r.log[..], &r.previews[..]), (from, &[][..], &[None][..]), "{at:?} {from}: a long press");
                // Return with a pointer that rests on a row: the highlight is the current entry
                if r.open() {
                    assert_eq!(r.hi(), Some(from));
                    r.key(Key::Enter);
                    r.settle(0.2);
                }
                assert_eq!((r.value, r.open()), (from, false), "{at:?} {from}: Return");
                // a double click
                let mut r = Rig::new(caller, 9, from, SIZE, at);
                let m = r.mv(p);
                r.frame(FRAME, vec![m]);
                for k in [1, 2] {
                    r.frame(FRAME, vec![Event::MouseDown { pos: p, button: MouseButton::Left, clicks: k }]);
                    r.frame(FRAME, vec![Rig::up(p)]);
                }
                r.settle(0.2);
                assert_eq!((r.value, &r.log[..]), (from, &[][..]), "{at:?} {from}: a double click");
            }
        }
    }
}
/// Esc, a press elsewhere and the current entry restore what was there before the previews.
#[test]
fn what_was_previewed_is_restored() {
    for caller in [Caller::Through, Caller::Moving, Caller::Param] {
        for end in ["esc", "outside", "current"] {
            let mut r = Rig::new(caller, 9, 4, SIZE, vec2(130.0, 260.0));
            let p = r.control().rect.center();
            let m = r.mv(p);
            r.frame(FRAME, vec![m]);
            r.frame(FRAME, vec![Rig::down(p)]);
            r.frame(FRAME, vec![Rig::up(p)]);
            r.settle(0.2);
            for e in [5, 7, 2] {
                let t = r.row(e).unwrap().center();
                let m = r.mv(t);
                r.frame(FRAME, vec![m]);
                r.settle(0.05);
                assert_eq!(r.shown, e, "{caller:?}: {e} is previewed");
                assert!(r.control().value.starts_with(NAMES[4]), "{caller:?}: the control says what is chosen");
            }
            match end {
                "esc" => r.key(Key::Escape),
                "outside" => {
                    let q = vec2(3.0, 555.0);
                    let m = r.mv(q);
                    r.frame(FRAME, vec![m, Rig::down(q), Rig::up(q)]);
                }
                _ => {
                    // in one frame: the preview of another entry is still applied when the press comes
                    let t = r.row(4).unwrap().center();
                    let m = r.mv(t);
                    r.frame(FRAME, vec![m, Rig::down(t), Rig::up(t)]);
                }
            }
            r.settle(0.3);
            assert_eq!((r.value, r.shown, r.open()), (4, 4, false), "{caller:?}, {end}");
            assert!(r.log.iter().all(|x| *x == 4), "{caller:?}, {end}: {:?}", r.log);
        }
    }
}
/// Several values: any entry can be chosen, the one that happens to be first too; nothing is marked, nothing previewed before a motion.
#[test]
fn mixed_takes_every_entry() {
    for search in [false, true] {
        for way in [Way::Rest, Way::Fast, Way::Drag] {
            for e in 0..4 {
                let mut r = Rig::new(Caller::Through, 4, 1, SIZE, vec2(130.0, 260.0));
                r.mixed = true;
                r.search = search;
                r.settle(0.2);
                let p = r.control().rect.center();
                let m = r.mv(p);
                r.frame(FRAME, vec![m]);
                r.frame(FRAME, vec![Rig::down(p)]);
                if way != Way::Drag {
                    r.frame(FRAME, vec![Rig::up(p)]);
                }
                r.settle(0.1);
                assert!(r.rows().iter().all(|x| !x.1.flags.has(Flags::CHECKED)), "nothing is marked");
                assert_eq!(r.previews, [None], "nothing is previewed");
                let t = r.row(e).unwrap().center();
                let m = r.mv(t);
                match way {
                    Way::Fast => r.frame(FRAME, vec![m, Rig::down(t), Rig::up(t)]),
                    Way::Drag => {
                        for q in [p + vec2(40.0, 2.0), t] {
                            let m = r.mv(q);
                            r.frame(FRAME, vec![m]);
                        }
                        r.frame(FRAME, vec![Rig::up(t)]);
                    }
                    _ => {
                        r.frame(FRAME, vec![m]);
                        r.settle(0.1);
                        r.frame(FRAME, vec![Rig::down(t)]);
                        r.frame(FRAME, vec![Rig::up(t)]);
                    }
                }
                r.settle(0.2);
                assert_eq!((r.value, &r.log[..], r.mixed), (e, &[e][..], false), "search {search}, {way:?}");
            }
        }
    }
}
/// The arrow keys of a focused dropdown open it with the next entry highlighted: what they move is never the choice before Return (C-09).
#[test]
fn arrows_on_a_closed_dropdown_open_it() {
    for (search, n) in [(false, 9), (true, 30)] {
        for (key, e) in [(Key::Down, 5), (Key::Up, 3)] {
            let mut r = Rig::new(Caller::Through, n, 4, SIZE, vec2(130.0, 200.0));
            r.search = search;
            r.settle(0.1);
            let c = r.control();
            r.h.ui.set_focus(c.id, true);
            r.frame(FRAME, vec![]);
            r.key(key);
            assert!(r.open() && r.value == 4 && r.log.is_empty(), "search {search}: {} {:?}", r.value, r.log);
            assert_eq!(r.hi(), Some(e));
            r.settle(0.1);
            assert_eq!(r.shown, e, "keys preview (G-81)");
            r.key(Key::Enter);
            r.settle(0.2);
            assert_eq!((r.value, &r.log[..]), (e, &[e][..]));
            // and Esc leaves it
            let c = r.control();
            r.h.ui.set_focus(c.id, true);
            r.frame(FRAME, vec![]);
            r.key(key);
            r.key(Key::Escape);
            r.settle(0.2);
            assert_eq!((r.value, r.shown, r.open()), (e, e, false));
        }
    }
}
/// Entries with the same key are told apart; one that cannot be chosen is not chosen in any way.
#[test]
fn same_keys_and_entries_that_cannot_be_chosen() {
    for search in [false, true] {
        for (e, want) in [(0, Some(0)), (1, Some(1)), (2, None), (3, Some(3))] {
            for keys in [false, true] {
                let mut h = Headless::new(420.0, 560.0, 2.0);
                let items = [
                    Choice::new("k", "e00"),
                    Choice::new("k", "e01"),
                    Choice::new("k", "e02").reason(Some("why not")),
                    Choice::new("k", "e03"),
                ];
                let (mut i, mut log) = (3usize - (e == 3) as usize * 3, vec![]);
                let from = i;
                let mut f = |ui: &mut Ui| {
                    let d = Dropdown::new("Mode", &items).at(rect(130.0, 200.0, 160.0, 22.0));
                    if (if search { d.searchable() } else { d }).show(ui, &mut i).changed {
                        log.push(i);
                    }
                };
                h.settle(0.2, &mut f);
                h.run("click Mode\nwait 0.2", &mut f).unwrap();
                if keys {
                    let k = if e > from { "down" } else { "up" };
                    // the unavailable one is passed over
                    let n = (0..4).filter(|x| (from.min(e)..from.max(e)).contains(x)).count();
                    let n = n - ((from.min(e)..=from.max(e)).contains(&2) && e != 2 && from != 2) as usize;
                    if e == 2 {
                        continue;
                    }
                    for _ in 0..n {
                        h.run(&format!("key {k}"), &mut f).unwrap();
                    }
                    h.run("key enter\nwait 0.2", &mut f).unwrap();
                } else {
                    let p = h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.label == items[e].text).unwrap().center();
                    h.run(&format!("mouse {} {}\ndown {} {}\nup {} {}\nwait 0.2", p.x, p.y, p.x, p.y, p.x, p.y), &mut f).unwrap();
                }
                assert_eq!(log, want.into_iter().collect::<Vec<_>>(), "search {search}, entry {e}, keys {keys}");
            }
        }
    }
}
/// Menus of buttons and context menus: a press that did not move chooses nothing, wherever the menu had to be put; the menu stays when its
/// button moves.
#[test]
fn other_menus_rest_too() {
    let mut h = Headless::new(300.0, 200.0, 2.0);
    let (mut got, mut x) = (vec![], 20.0);
    let shift = std::cell::Cell::new(false);
    let mut f = |ui: &mut Ui| {
        x = if shift.get() { 60.0 } else { 20.0 };
        let o = Button::new("Open").at(rect(x, 20.0, 60.0, 22.0)).show(ui);
        got.extend(ui.menu_button(&o, || Menu::new().item("a", "First").item("b", "Second")));
        let id = ui.make_id("area");
        let a = ui.interact(rect(0.0, 120.0, 300.0, 80.0), id, Sense::CLICK);
        got.extend(ui.context_menu(&a, || Menu::new().item("c", "Third").item("d", "Fourth").item("e", "Fifth").item("f", "Sixth")));
    };
    h.settle(0.2, &mut f);
    h.run("click Open\nwait 0.2", &mut f).unwrap();
    let was = h.tree().find("Second").unwrap().rect;
    shift.set(true);
    h.run("wait 0.2", &mut f).unwrap();
    assert_eq!(h.tree().find("Second").unwrap().rect, was, "the menu stays where it was opened");
    h.run("key esc\nwait 0.1", &mut f).unwrap();
    // in the corner: the menu lies under the pointer
    let p = vec2(290.0, 192.0);
    h.event(Event::MouseMove { pos: p, delta: p });
    h.event(Event::MouseDown { pos: p, button: MouseButton::Right, clicks: 1 });
    h.step(FRAME, &mut f);
    h.run("wait 0.6", &mut f).unwrap();
    assert!(h.tree().find("Third").is_some());
    h.event(Event::MouseUp { pos: p, button: MouseButton::Right });
    h.step(FRAME, &mut f);
    h.run("wait 0.2", &mut f).unwrap();
    drop(f);
    assert!(got.is_empty(), "{got:?}");
}
/// Judge 41, eye 7, #1: with a submenu open, Escape did nothing three times over, and ← neither: the submenu closed and opened again at once under the pointer that
/// rested on its row. Escape closes the submenu, a second Escape the menu; ← closes the submenu; a pointer that moves on its row opens it again.
#[test]
fn escape_and_left_close_the_submenu_first() {
    let mut h = Headless::new(500.0, 300.0, 1.0);
    let mut f = |ui: &mut Ui| {
        let a = Button::new("Thing").at(rect(20.0, 20.0, 100.0, 22.0)).show(ui);
        ui.context_menu(&a, || Menu::new().item("a", "Alpha").sub("More##more", Menu::new().item("b", "Beta").item("c", "Gamma")));
    };
    h.settle(0.2, &mut f);
    let shown = |h: &Headless, what: &str| h.tree().nodes.iter().any(|n| n.role == Role::MenuItem && n.label == what);
    for how in ["click", "hover"] {
        h.run(&format!("rclick Thing\nwait 0.2\n{how} sub.more\nwait 0.4"), &mut f).unwrap();
        assert!(shown(&h, "Beta"), "{how}: the submenu is open\n{}", h.dump());
        h.run("key esc\nwait 0.4", &mut f).unwrap();
        assert!(!shown(&h, "Beta") && shown(&h, "Alpha"), "{how}: Escape closes the submenu\n{}", h.dump());
        h.run("key esc\nwait 0.4", &mut f).unwrap();
        assert!(!shown(&h, "Alpha") && !h.ui.any_popup(), "{how}: a second Escape the menu\n{}", h.dump());
    }
    h.run("rclick Thing\nwait 0.2\nhover sub.more\nwait 0.4\nkey left\nwait 0.4", &mut f).unwrap();
    assert!(!shown(&h, "Beta") && shown(&h, "Alpha"), "← closes the submenu\n{}", h.dump());
    // (the pointer moves on its row: it opens again, as it opens anywhere)
    let r = h.tree().find("sub.more").unwrap().rect;
    h.run(&format!("mouse {} {}\nwait 0.4", r.cx() + 3.0, r.cy()), &mut f).unwrap();
    assert!(shown(&h, "Beta"), "{}", h.dump());
    h.run("key esc\nkey esc\nwait 0.3", &mut f).unwrap();
    assert!(!h.ui.any_popup());
}
