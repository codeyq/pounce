//! Every number and timecode of the application (G-43, interaction 3: P3, interaction 4: R3): with Return what does not do stays as it was
//! typed, the field says below itself what does and that Esc gives the old value back, in both languages and wherever the pointer is. It holds
//! nothing: who leaves it leaves it, and a toast offers what was typed again. What the field says does, does.
use places::{Place, Rig, places};
use pn_ui::core::{Event, Key, Mods};
use pn_ui::i18n::Lang;
use pn_ui::prelude::{Flags, Node as Seen, Role, Ui};
use pn_views::Obj;
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

mod places;

impl Rig {
    fn numbers(&self) -> Vec<Seen> {
        let n = self.h.tree().nodes.iter().filter(|n| matches!(n.role, Role::Number | Role::Timecode) && !n.flags.has(Flags::UNAVAILABLE));
        n.cloned().collect()
    }
    fn note(&self) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("refused")).map(|n| n.label.clone())
    }
    fn text(&self) -> Option<String> {
        self.h.ui.edited_text().map(str::to_string)
    }
    fn script(&mut self, s: &str) -> Result<(), String> {
        let Rig { sh, h, .. } = self;
        h.run(s, &mut |ui: &mut Ui| sh.ui(ui)).map_err(|e| format!("{e:#}"))
    }
    /// Opens the field and types: a number by a click (a double-click puts it back, G-31), a timecode by a double-click (a click does too).
    fn type_into(&mut self, path: &str, text: &str) -> Result<(), String> {
        let n = self.reveal(path).ok_or("not in view")?;
        let p = n.center();
        let how = if n.role == Role::Timecode {
            self.press_twice(p);
            "a double-click"
        } else {
            self.press(p);
            "a click"
        };
        self.frames(1);
        if self.text().is_none() {
            let now = self.find(path).map(|m| m.rect);
            return Err(format!("{how} at {p:?} of {:?} (now {now:?}) does not open it; under it {:?}", n.rect, self.under(p)));
        }
        self.frame(vec![Event::Edit(pn_ui::text::edit::EditCmd::SelectAll)]);
        self.frame(vec![Event::Text(text.into())]);
        (self.text().as_deref() == Some(text)).then_some(()).ok_or(format!("typed {text:?}, there is {:?}", self.text()))
    }
    fn under(&self, p: pn_base::Vec2) -> Vec<String> {
        self.h.tree().nodes.iter().rev().filter(|n| n.visible.contains(p)).take(3).map(|n| format!("{} {:?}", n.path, n.role)).collect()
    }
    fn press_twice(&mut self, p: pn_base::Vec2) {
        let m = self.mv(p);
        self.frame(vec![m]);
        for k in [1, 2] {
            self.frame(vec![Event::MouseDown { pos: p, button: pn_ui::core::MouseButton::Left, clicks: k }]);
            self.frame(vec![places::up(p)]);
        }
    }
}
/// How a field is left.
#[derive(Copy, Clone, Debug)]
enum Way {
    Tab,
    Timeline,
    Bar,
    Viewer,
    Key,
    Page,
}
const WAYS: [Way; 5] = [Way::Timeline, Way::Bar, Way::Viewer, Way::Key, Way::Page];
impl Rig {
    fn toast(&self) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.role == Role::Toast).map(|n| n.label.clone())
    }
    fn leave(&mut self, way: Way) {
        let (w, h) = (self.h.ui.size().x, self.h.ui.size().y);
        match way {
            Way::Tab => self.key(Key::Tab),
            Way::Timeline => self.press(pn_base::vec2(w * 0.3, h * 0.75)),
            Way::Bar => self.press(pn_base::vec2(w - 300.0, h - 15.0)),
            Way::Viewer => self.press(pn_base::vec2(w * 0.4, h * 0.3)),
            Way::Key => {
                self.frame(vec![Event::Key { key: Key::Char('k'), mods: Mods::CMD, repeat: false }]);
                self.frame(vec![Event::KeyUp { key: Key::Char('k'), mods: Mods::NONE }, Event::Mods(Mods::NONE)]);
                self.frames(3);
                self.key(Key::Escape);
            }
            Way::Page => {
                let to = if self.sh.s.page == pn_views::Page::Color { "page.edit" } else { "page.color" };
                self.frame(vec![Event::Command(to.into())]);
            }
        }
        self.frames(3);
        // (a press can open something)
        for _ in 0..3 {
            if self.h.ui.any_popup() {
                self.key(Key::Escape);
                self.frames(2);
            }
        }
    }
}
/// The numbers that a range is written with.
fn ends(note: &str) -> Option<(String, String)> {
    let r = note.split_once("Allowed: ").or(note.split_once("允许范围：")).map(|x| x.1)?;
    let (a, b) = r.split_once(" – ")?;
    Some((a.trim().into(), b.split(' ').next()?.into()))
}
fn one_field(r: &mut Rig, path: &str, time: bool, again: &dyn Fn() -> Rig) -> Result<bool, String> {
    let was = r.find(path).ok_or("gone")?.value;
    let steps = r.steps();
    let bad = if time { "99:99:99;99" } else { "abc" };
    r.type_into(path, bad)?;
    r.key(Key::Enter);
    let Some(note) = r.note() else { return Err("a refused text says nothing".into()) };
    let word = if pn_ui::i18n::lang() == Lang::Zh { ["允许范围：", "不是数字"] } else { ["Allowed:", "Not a number"] };
    if !word.iter().any(|w| note.contains(w)) {
        return Err(format!("it says {note:?}"));
    }
    let stays = |r: &Rig, what: &str| -> Result<(), String> {
        if r.text().as_deref() != Some(bad) || r.note().as_deref() != Some(&note) {
            return Err(format!("{what}: {:?}, says {:?}", r.text(), r.note()));
        }
        let v = r.find(path).map(|n| n.value);
        // (a press in the timeline moves the playhead, which a timecode shows)
        if v.as_ref() != Some(&was) && !time || r.steps() != steps {
            return Err(format!("{what}: {was:?} became {v:?}, {} steps", r.steps() - steps));
        }
        Ok(())
    };
    stays(r, "Return")?;
    let m = r.mv(pn_base::vec2(700.0, 18.0));
    r.frame(vec![m]);
    r.frames(1);
    stays(r, "the pointer away")?;
    // left in every way: what was pressed acts, the old value stands, and what was typed is offered again
    let sel = (r.sh.s.sel.to_vec(), r.sh.s.page);
    for way in [Way::Tab, WAYS[(pn_base::hash64(path.as_bytes(), 0) % WAYS.len() as u64) as usize]] {
        r.leave(way);
        if r.text().as_deref() == Some(bad) || r.note().is_some() {
            return Err(format!("{way:?} does not leave it: {:?} {:?}", r.text(), r.note()));
        }
        if r.text().is_some() {
            r.key(Key::Escape);
        }
        let says = r.toast().ok_or(format!("{way:?}: no toast"))?;
        if !says.contains(bad) || !word.iter().any(|w| says.contains(w)) {
            return Err(format!("{way:?}: the toast says {says:?}"));
        }
        if r.steps() != steps {
            return Err(format!("{way:?}: {} steps", r.steps() - steps));
        }
        r.frame(vec![Event::Command("field.again".into())]);
        r.frames(45);
        // (the press moved the playhead away from the keys: there is nothing to type into any more)
        if r.find(path).is_some_and(|n| n.flags.has(Flags::UNAVAILABLE)) {
            *r = again();
            r.type_into(path, bad)?;
            r.key(Key::Enter);
            continue;
        }
        if (r.sh.s.sel.to_vec(), r.sh.s.page) != sel {
            return Err(format!("{way:?}, again: {:?} {:?}, not {sel:?}", r.sh.s.sel.to_vec(), r.sh.s.page));
        }
        stays(r, &format!("{way:?}, again"))?;
    }
    r.key(Key::Escape);
    r.frames(2);
    if r.note().is_some() || r.text().is_some() || !time && r.find(path).is_some_and(|n| n.value != was) || r.steps() != steps {
        return Err(format!("Esc: {:?} {:?} {:?}", r.note(), r.text(), r.find(path).map(|n| n.value)));
    }
    // out of the range it names, and its ends
    let Some((lo, hi)) = ends(&note) else { return Ok(false) };
    // Esc closes the popover a field is in first (G-26)
    if r.reveal(path).is_none() {
        *r = again();
    }
    if !time {
        r.type_into(path, "9e9")?;
        r.key(Key::Enter);
        if r.note().as_ref().and_then(|n| ends(n)) != Some((lo.clone(), hi.clone())) {
            return Err(format!("9e9 in {lo} – {hi}: {:?}", r.note()));
        }
        r.key(Key::Escape);
        r.frames(1);
        if r.reveal(path).is_none() {
            *r = again();
        }
        for x in [&lo, &hi] {
            let (steps, notices) = (r.steps(), r.sh.s.notices.len());
            r.type_into(path, x)?;
            r.key(Key::Enter);
            r.frames(2);
            if let Some(n) = r.note() {
                return Err(format!("{x} is in {lo} – {hi} and refused: {n}"));
            }
            if r.sh.s.notices.len() > notices && r.steps() == steps {
                return Err(format!("{x} is in {lo} – {hi} and the command refuses it: {}", r.sh.s.notices.last().unwrap().text));
            }
            if r.steps() > steps {
                r.h.ui.run("edit.undo");
                r.frames(3);
            }
        }
    }
    Ok(true)
}
fn one_place(pl: &Place, lang: Lang, done: &Mutex<BTreeSet<String>>) -> (usize, usize, Vec<String>) {
    let (mut bad, mut n, mut ranged) = (vec![], 0, 0);
    let mut r = Rig::with(pl, lang);
    for d in r.numbers() {
        // the same field shown for another object is the same field
        let key = format!("{}{}", d.path, lang as u8);
        if !done.lock().unwrap().insert(key) {
            continue;
        }
        if r.reveal(&d.path).is_none() {
            r = Rig::with(pl, lang);
        }
        n += 1;
        let time = d.role == Role::Timecode;
        let again = || Rig::with(pl, lang);
        let mut o = one_field(&mut r, &d.path, time, &again);
        // a message lay over it
        if o.as_ref().is_err_and(|e| e.contains(" Toast\"")) {
            r = again();
            o = one_field(&mut r, &d.path, time, &again);
        }
        match o {
            Ok(x) => ranged += x as usize,
            Err(e) => {
                bad.push(format!("{}: {} = {}: {e}", pl.name, d.path, d.value));
                r = Rig::with(pl, lang);
            }
        }
    }
    (n, ranged, bad)
}
#[test]
fn every_number_keeps_what_is_typed() {
    let only = std::env::var("DD").unwrap_or_default();
    let all: Vec<(Place, Lang)> = places()
        .into_iter()
        .filter(|p| p.name.contains(&only))
        .map(|p| {
            let l = if p.size.x == 1280.0 { Lang::Zh } else { Lang::En };
            (p, l)
        })
        .collect();
    let (done, next, out) = (Mutex::new(BTreeSet::new()), AtomicUsize::new(0), Mutex::new((0, 0, vec![])));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2)) {
            s.spawn(|| {
                while let Some((pl, lang)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let t = std::time::Instant::now();
                    let (n, ranged, bad) = one_place(pl, *lang, &done);
                    println!("{}: {n} fields, {ranged} with a range, {} wrong, {:.1} s", pl.name, bad.len(), t.elapsed().as_secs_f32());
                    let mut o = out.lock().unwrap();
                    (o.0, o.1) = (o.0 + n, o.1 + ranged);
                    o.2.extend(bad);
                }
            });
        }
    });
    let (n, ranged, bad) = out.into_inner().unwrap();
    println!("{n} fields, {ranged} with a range");
    assert!(!only.is_empty() || n > 250 && ranged > 150, "{n} fields, {ranged} with a range");
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}
/// A number that is typed and ended by a press on another clip is the first clip's; one that is refused is nobody's. Both times the press chooses.
#[test]
fn a_press_on_another_clip_comes_after_the_number() {
    let pl = places().into_iter().find(|p| p.name == "edit 1728").unwrap();
    for (text, taken) in [("40", true), ("99999", false)] {
        let mut r = Rig::new(&pl);
        r.sh.s.tl.scale = 60.0;
        r.frames(4);
        let path = "edit/inspector/body/scroll/clip∕transform/pitch/value";
        let at = r.h.tree().find("edit/timeline/tracks/clip.12").expect("the other clip").center();
        let steps = r.steps();
        r.type_into(path, text).unwrap();
        r.press(at);
        r.frames(6);
        let q = r.sh.s.seq().unwrap().clone();
        let pitch = |id| q.clip(id).unwrap().video.float(pn_model::schemas::clip_video(), "pitch", pn_base::Time::SECOND);
        if taken {
            assert_eq!((pitch(11), pitch(12)), (40.0, 0.0), "for the clip it was typed for");
            assert_eq!(r.steps(), steps + 1);
            assert!(r.sh.s.sel.contains(&Obj::Clip(12)), "and then the press chose");
        } else {
            assert_eq!((pitch(11), pitch(12), r.steps()), (0.0, 0.0, steps));
            assert!(r.sh.s.sel.contains(&Obj::Clip(12)) && r.text().is_none() && r.note().is_none(), "the press chose");
            assert!(r.toast().is_some_and(|t| t.contains("Pitch") && t.contains("99999") && t.contains("Allowed")), "{:?}", r.toast());
        }
        let _ = r.script("wait 0.1");
    }
}
const PITCH: &str = "edit/inspector/body/scroll/clip∕transform/pitch/value";
fn pitch(r: &Rig, id: u64) -> f32 {
    let c = r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(id).unwrap().clone();
    c.video.float(pn_model::schemas::clip_video(), "pitch", pn_base::Time::SECOND)
}
/// Edit, 1728: clip 11 chosen, its pitch is being typed.
fn typing(text: &str) -> Rig {
    let pl = places().into_iter().find(|p| p.name == "edit 1728").unwrap();
    let mut r = Rig::new(&pl);
    r.sh.s.tl.scale = 60.0;
    r.frames(4);
    r.type_into(PITCH, text).unwrap();
    r
}
impl Rig {
    #[track_caller]
    fn still_refused(&self, what: &str) {
        assert_eq!((self.text().as_deref(), self.note().is_some()), (Some("99999"), true), "{what}");
        assert_eq!(pitch(self, 11), 0.0, "{what}");
    }
    fn command(&mut self, id: &str) {
        self.frame(vec![Event::Command(id.into())]);
        self.frames(4);
    }
}
/// What protects the work runs beside a refused value, and the text stays.
#[test]
fn what_protects_the_work_runs() {
    let mut r = typing("99999");
    r.key(Key::Enter);
    r.still_refused("Return");
    // saving, by menu and by key: the file is there and the text is no part of it
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("kept-{}.pounce", std::process::id()));
    r.sh.s.app.engine.doc.save(Some(&file)).unwrap();
    let n = |_: &Rig| std::fs::metadata(&file).and_then(|m| m.modified()).unwrap();
    for by_key in [false, true] {
        r.sh.s
            .app
            .engine
            .doc
            .edit("beside", "", |p| p.clip_mut(900, 12)?.video.set_f(pn_model::schemas::clip_video(), "pitch", 1.0 + by_key as u8 as f32))
            .unwrap();
        r.frames(2);
        r.still_refused("a change of somebody else");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let was = n(&r);
        if by_key {
            r.frame(vec![Event::Key { key: Key::Char('s'), mods: Mods::CMD, repeat: false }]);
        } else {
            r.command("project.save");
        }
        r.frames(3);
        r.sh.s.files.flush(std::time::Duration::from_secs(20));
        r.frames(3);
        assert!(n(&r) > was, "saved, by key {by_key}");
        r.still_refused("saving");
    }
    // undo and redo of earlier steps, by menu and with the button of the history
    let at = r.steps();
    r.command("edit.undo");
    assert_eq!(r.steps(), at - 1);
    r.still_refused("undo");
    r.command("edit.redo");
    assert_eq!(r.steps(), at);
    r.still_refused("redo");
    // stopping playback too
    for c in ["play.stop", "play.toggle"] {
        r.sh.s.playback().play(1.0);
        r.frames(3);
        assert!(r.sh.s.f.playing);
        r.command(c);
        assert!(!r.sh.s.f.playing, "{c}");
        r.still_refused(c);
    }
    // everything else leaves the field and acts
    r.command("page.color");
    assert!(r.text().is_none() && r.note().is_none() && pitch(&r, 11) == 0.0 && r.sh.s.page == pn_views::Page::Color);
    assert!(r.toast().is_some_and(|t| t.contains("99999")));
    drop(r);
    let _ = std::fs::remove_file(&file);
}
/// R3, as round 4 tried it: 250 in opacity, and then everything that did nothing.
#[test]
fn a_refused_value_does_not_hold_the_window() {
    const OPACITY: &str = "edit/inspector/body/scroll/clip∕composite/opacity/value";
    for lang in [Lang::En, Lang::Zh] {
        for returned in [false, true] {
            let start = || {
                let pl = places().into_iter().find(|p| p.name == "edit 1728").unwrap();
                let mut r = Rig::with(&pl, lang);
                r.sh.s.tl.scale = 60.0;
                r.frames(4);
                r.type_into(OPACITY, "250").unwrap();
                if returned {
                    r.key(Key::Enter);
                    assert!(r.note().is_some_and(|n| n.contains("Esc") && n.contains("100")), "{:?}", r.note());
                }
                r
            };
            let at = |r: &Rig, p: &str| r.h.tree().find(p).unwrap_or_else(|| panic!("{p}")).center();
            let drag = |r: &mut Rig, p: pn_base::Vec2, d: f32| {
                let m = r.mv(p);
                r.frame(vec![m]);
                r.frame(vec![places::down(p)]);
                for k in 1..=3 {
                    let m = r.mv(p + pn_base::vec2(d * k as f32 / 3.0, 0.0));
                    r.frame(vec![m]);
                }
                r.frame(vec![places::up(p + pn_base::vec2(d, 0.0))]);
            };
            type Do<'a> = (&'a str, &'a dyn Fn(&mut Rig), &'a dyn Fn(&Rig) -> bool);
            let all: [Do; 10] = [
                ("a clip", &|r| r.press(at(r, "edit/timeline/tracks/clip.12")), &|r| r.sh.s.sel.contains(&Obj::Clip(12))),
                ("a page tab", &|r| r.press(at(r, "bottom/page.color")), &|r| r.sh.s.page == pn_views::Page::Color),
                ("a track's mute", &|r| r.press(at(r, "edit/timeline/A1/enabled")), &|r| r.sh.s.seq().unwrap().audio[0].muted),
                ("its own slider", &|r| drag(r, at(r, "edit/inspector/body/scroll/clip∕composite/opacity/slider"), -40.0), &|r| r.last().contains(if pn_ui::i18n::lang() == Lang::Zh { "不透明度" } else { "Opacity" })),
                ("the palette", &|r| r.frame(vec![Event::Key { key: Key::Char('k'), mods: Mods::CMD, repeat: false }]), &|r| r.h.tree().nodes.iter().any(|n| n.role == Role::Dialog)),
                ("a page by key", &|r| r.frame(vec![Event::Command("page.audio".into())]), &|r| r.sh.s.page == pn_views::Page::Audio),
                ("closing", &|r| r.command("project.close"), &|r| !r.sh.s.win.ask.is_empty() || !r.sh.s.open),
                ("another field", &|r| {
                    // (a click types a number, G-43)
                    let p = r.reveal(PITCH).unwrap().center();
                    r.press(p);
                    r.frames(2);
                }, &|r| r.text().is_some_and(|t| t.starts_with('0'))),
                ("Tab", &|r| r.key(Key::Tab), &|r| r.text().as_deref() != Some("250")),
                ("a right press", &|r| {
                    let p = at(r, "edit/timeline/tracks/clip.12");
                    r.frame(vec![Event::MouseDown { pos: p, button: pn_ui::core::MouseButton::Right, clicks: 1 }]);
                    r.frame(vec![Event::MouseUp { pos: p, button: pn_ui::core::MouseButton::Right }]);
                }, &|r| r.h.ui.any_popup()),
            ];
            for (what, act, did) in all {
                let mut r = start();
                act(&mut r);
                r.frames(4);
                let name = format!("{what}, {lang:?}, after Return {returned}");
                assert!(did(&r), "{name}: does not act ({:?})", r.toast());
                assert!(r.text().as_deref() != Some("250") && r.note().is_none(), "{name}");
                if !matches!(what, "its own slider" | "closing") {
                    let v = r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(11).unwrap().clone();
                    assert_eq!(v.video.float(pn_model::schemas::clip_video(), "opacity", pn_base::Time::SECOND * 2), 100.0, "{name}: the old value");
                }
                let t = r.toast().unwrap_or_else(|| panic!("{name}: says nothing"));
                assert!(t.contains("250") && t.contains("100") && t.contains(if lang == Lang::Zh { "不透明度" } else { "Opacity" }), "{name}: {t}");
                assert!(r.sh.s.notices.last().is_some_and(|n| n.text == t), "{name}: it is among the notices");
            }
        }
    }
}
/// The way back: the toast's button opens the field with the text and the caret at its end, for the object it was typed for, until the next toast.
#[test]
fn a_value_that_was_left_is_typed_again() {
    for returned in [false, true] {
        let mut r = typing("99999");
        if returned {
            r.key(Key::Enter);
        }
        let at = r.h.tree().find("edit/timeline/tracks/clip.12").unwrap().center();
        r.press(at);
        r.frames(2);
        r.command("page.audio");
        r.frames(4);
        let b = r.h.tree().nodes.iter().find(|n| n.label == "Type again" && n.role == Role::Button).expect("the action").center();
        r.press(b);
        r.frames(45);
        r.still_refused("again");
        assert!(r.sh.s.page == pn_views::Page::Edit && r.sh.s.sel.contains(&Obj::Clip(11)) && !r.sh.s.sel.contains(&Obj::Clip(12)));
        assert!(r.toast().is_none() && r.find(PITCH).is_some_and(|n| Rig::whole(&n)), "it is in view");
        // the caret is at the end
        for _ in 0..4 {
            r.key(Key::Backspace);
        }
        assert_eq!(r.text().as_deref(), Some("9"));
        r.key(Key::Enter);
        r.frames(4);
        assert_eq!((pitch(&r, 11), pitch(&r, 12)), (9.0, 0.0));
        // there is nothing to type again any more
        assert!(r.h.ui.cmds.reason("field.again").is_some());
        // the next toast takes the offer, a removed clip too
        r.type_into(PITCH, "99999").unwrap();
        r.press(at);
        r.frames(3);
        assert!(r.toast().is_some() && r.h.ui.cmds.reason("field.again").is_none());
        r.h.ui.toast(pn_ui::core::Toast::new(pn_ui::core::ToastKind::Info, "another"));
        r.frames(3);
        assert!(r.toast().as_deref() == Some("another") && r.h.ui.cmds.reason("field.again").is_some());
    }
    // a field in a popover opens with it
    let pl = places().into_iter().find(|p| p.name == "title").unwrap();
    let mut r = Rig::new(&pl);
    let sw = r.reveal("edit/inspector/body/scroll/title∕text/color/swatch").expect("a colour");
    r.press_twice(sw.center());
    r.frames(4);
    let hex = r.h.tree().nodes.iter().find(|n| n.path.contains("picker") && n.path.ends_with("hex")).expect("hex").path.clone();
    r.type_into(&hex, "12345").unwrap();
    r.press(pn_base::vec2(600.0, 500.0));
    r.frames(4);
    assert!(!r.h.ui.any_popup() && r.toast().is_some_and(|t| t.contains("12345")), "{:?}", r.toast());
    r.command("field.again");
    r.frames(20);
    assert!(r.h.ui.any_popup() && r.text().as_deref() == Some("12345") && r.note().is_some(), "{:?} {:?}", r.text(), r.note());
}
/// What a field says goes with it: scrolled away it lies over nothing.
#[test]
fn the_line_below_a_field_goes_with_it() {
    let mut r = typing("99999");
    r.key(Key::Enter);
    let note = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("refused")).map(|n| n.rect);
    assert!(note(&r).is_some_and(|n| n.y > 60.0));
    let body = r.find("edit/inspector/body/scroll").unwrap().rect;
    for dy in [-90.0, -400.0, -2000.0, 9000.0, 300.0] {
        let m = r.mv(body.center());
        r.frame(vec![m, Event::Scroll { pos: body.center(), delta: pn_base::vec2(0.0, dy), precise: true, phase: pn_ui::core::Phase::Changed }]);
        r.frames(3);
        let f = r.find(PITCH).map(|n| n.visible).unwrap_or_default();
        match note(&r) {
            Some(n) => assert!(f.h > 8.0 && n.y > body.y - 30.0 && (n.y - f.b()).abs() < 40.0, "{dy}: {n:?} {f:?}"),
            None => assert!(f.h < 18.0, "{dy}: the field is in view at {f:?} and says nothing"),
        }
        assert_eq!(r.text().as_deref(), Some("99999"), "{dy}: the text stays");
    }
}
/// Undo can choose other objects: the panel stays with the one that is typed for until that is done.
#[test]
fn an_undo_that_chooses_keeps_the_field() {
    let pl = places().into_iter().find(|p| p.name == "edit 1728").unwrap();
    let mut r = Rig::new(&pl);
    r.sh.s.tl.scale = 60.0;
    r.sh.s.click(Obj::Clip(12), None);
    r.frames(3);
    r.sh.s.app.engine.doc.edit("other", "", |p| p.clip_mut(900, 12)?.video.set_f(pn_model::schemas::clip_video(), "pitch", 3.0)).unwrap();
    r.frames(3);
    r.sh.s.click(Obj::Clip(11), None);
    r.frames(4);
    r.type_into(PITCH, "99999").unwrap();
    r.key(Key::Enter);
    r.still_refused("Return");
    r.command("edit.undo");
    r.frames(6);
    assert_eq!(pitch(&r, 12), 0.0, "undone");
    r.still_refused("undo");
    assert!(r.h.dump().lines().any(|l| l.contains("inspector/body/header/target") && l.contains("clip:11")), "{}", r.h.dump());
    // corrected, it is for the clip it was typed for, whatever is chosen now
    r.frame(vec![Event::Edit(pn_ui::text::edit::EditCmd::SelectAll)]);
    r.frame(vec![Event::Text("30".into())]);
    r.key(Key::Enter);
    r.frames(4);
    assert_eq!((pitch(&r, 11), pitch(&r, 12)), (30.0, 0.0));
}
/// Quitting: what does is in the project first; what is refused holds up nothing and stays in its field.
#[test]
fn quitting_takes_the_text_over_first() {
    for (text, taken) in [("40", true), ("99999", false)] {
        let mut r = typing(text);
        assert!(!pn_views::leave::may_quit(&mut r.sh.s, &mut r.h.ui), "first the field");
        r.frames(6);
        assert_eq!(pitch(&r, 11), if taken { 40.0 } else { 0.0 });
        // it goes on: a project without a file asks
        assert!(!r.sh.s.win.ask.is_empty() || r.h.platform().log.iter().any(|l| l == "quit"), "{text}: {:?}", r.h.platform().log);
        if !taken {
            assert_eq!(r.text().as_deref().or(Some("99999")), Some("99999"));
            assert!(r.note().is_some(), "the text is still there");
        }
    }
}
/// An agent that chooses something else while a person types: the text is the first object's, then the choice is made; a text that is
/// refused keeps its field, and the agent is told why.
#[test]
fn an_agent_waits_for_what_is_typed() {
    use serde_json::json;
    for (text, taken) in [("40", true), ("99999", false)] {
        for (op, args) in [
            ("select", json!({"op": "select", "objects": ["clip:12"]})),
            ("page", json!({"op": "page", "name": "color"})),
            ("act", json!({"op": "act", "path": "bottom/page.color"})),
        ] {
            let mut r = typing(text);
            let app = r.sh.s.app.clone();
            *app.ui.write() = Some(r.sh.host.clone());
            // (a pass takes seconds on a machine that is full: what is tested is the order, not the time)
            r.sh.host.set_limit(std::time::Duration::from_secs(180));
            let mut paint = pn_ui::render::Renderer::new().unwrap();
            let a = args.clone();
            let agent = std::thread::spawn(move || {
                let ctx = pn_commands::Ctx { actor: "agent:test", ..pn_commands::Ctx::none() };
                app.call(&ctx, "ui_control", a).map(|_| ()).map_err(|e| format!("{e:#}"))
            });
            let t = std::time::Instant::now();
            while !agent.is_finished() {
                assert!(t.elapsed().as_secs() < 240, "{op}: no answer");
                let host = r.sh.host.clone();
                for e in host.replay(&mut r.h.ui) {
                    r.h.event(e);
                }
                r.frame(vec![]);
                host.after(&mut r.h.ui, &mut paint);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let o = agent.join().unwrap();
            r.frames(6);
            *r.sh.s.app.ui.write() = None;
            let went = if op == "select" { r.sh.s.sel.contains(&Obj::Clip(12)) } else { r.sh.s.page == pn_views::Page::Color };
            if taken {
                assert_eq!((pitch(&r, 11), pitch(&r, 12), went), (40.0, 0.0, true), "{op}: {o:?}");
                assert!(o.is_ok(), "{op}: {o:?}");
            } else {
                assert!(!went, "{op}");
                r.still_refused(op);
                assert!(o.as_ref().is_err_and(|e| e.contains("did nothing") && e.contains("99999")), "{op}: {o:?}");
            }
        }
    }
}
/// Notes and names of clips end like numbers: for the clip they were typed for, before the press chooses another.
#[test]
fn notes_and_names_end_before_the_press() {
    for (cmd, read) in [("object.note", (|c| c.note.clone()) as fn(&pn_model::Clip) -> String), ("object.edit", |c| c.name.clone())] {
        let pl = places().into_iter().find(|p| p.name == "edit 1728").unwrap();
        let mut r = Rig::new(&pl);
        r.sh.s.tl.scale = 60.0;
        r.frames(4);
        let at = r.h.tree().find("edit/timeline/tracks/clip.12").unwrap().center();
        let was = (read(&r.sh.s.seq().unwrap().clip(11).unwrap().clone()), read(&r.sh.s.seq().unwrap().clip(12).unwrap().clone()));
        r.command(cmd);
        if r.text().is_none() {
            println!("{cmd}: nothing to type into");
            continue;
        }
        r.frame(vec![Event::Edit(pn_ui::text::edit::EditCmd::SelectAll)]);
        r.frame(vec![Event::Text("typed".into())]);
        r.press(at);
        r.frames(6);
        let q = r.sh.s.seq().unwrap().clone();
        assert_eq!((read(q.clip(11).unwrap()), read(q.clip(12).unwrap())), ("typed".to_string(), was.1.clone()), "{cmd}");
        assert!(r.sh.s.sel.contains(&Obj::Clip(12)), "{cmd}: and then the press chose");
        let _ = was.0;
    }
}
/// A clip keeps its name: nothing is none, and says so (S3 8).
#[test]
fn a_name_is_not_emptied() {
    for text in ["", "   "] {
        for press in [false, true] {
            let pl = places().into_iter().find(|p| p.name == "edit 1728").unwrap();
            let mut r = Rig::new(&pl);
            r.sh.s.tl.scale = 60.0;
            r.frames(4);
            let name = |r: &Rig| r.sh.s.seq().unwrap().clip(11).unwrap().name.clone();
            let (was, steps) = (name(&r), r.steps());
            r.command("object.edit");
            assert!(r.text().is_some(), "the name is typed into");
            r.frame(vec![Event::Edit(pn_ui::text::edit::EditCmd::SelectAll)]);
            r.frame(vec![Event::Key { key: Key::Backspace, mods: pn_ui::core::Mods::NONE, repeat: false }]);
            if !text.is_empty() {
                r.frame(vec![Event::Text(text.into())]);
            }
            if press {
                r.leave(Way::Viewer);
            } else {
                r.key(Key::Enter);
            }
            r.frames(4);
            assert_eq!((name(&r), r.steps()), (was, steps), "{text:?} {press}");
            let said = r.toast().or(r.note());
            assert!(said.as_deref().is_some_and(|t| t.contains("需要名称") || t.contains("name is needed")), "{text:?} {press}: {said:?}");
        }
    }
}

/// R4: an arrow in a field or in a list that is open is the field's and the list's; it never goes to the next clip.
#[test]
fn arrows_in_a_field_do_not_choose_the_next_clip() {
    let mut tried = vec![];
    for (name, open) in [
        ("a number", "click edit/inspector/body/scroll/clip∕transform/zoom/X"),
        ("a timecode", "dblclick edit/viewer/transport/timecode"),
        ("the playhead", "dblclick edit/editbar/timecode"),
        ("a search", "click edit/browser/pool/search"),
        ("the palette", "key cmd+k"),
        ("a name", "click edit/timeline/tracks/clip.11\nkey enter"),
        ("a note", "command object.note"),
        ("a list", "click edit/inspector/body/scroll/clip∕composite/blend/value"),
        ("a menu", "rclick edit/timeline/tracks/clip.11"),
    ] {
        let pl = places().into_iter().find(|p| p.name == "edit 1728").unwrap();
        let mut r = Rig::new(&pl);
        r.sh.s.tl.scale = 60.0;
        r.frames(4);
        if let Some(p) = open.split(' ').nth(1).filter(|p| p.starts_with("edit/inspector")) {
            r.reveal(p);
        }
        r.script(open).unwrap_or_else(|e| panic!("{name}: {e}"));
        r.frames(4);
        assert!(r.text().is_some() || !r.rows().is_empty() || r.h.ui.any_popup(), "{name}: nothing is open");
        let (sel, t) = (r.sh.s.sel.to_vec(), r.sh.s.f.t);
        for key in [Key::Down, Key::Down, Key::Up] {
            r.key(key);
            r.frames(2);
            assert_eq!((r.sh.s.sel.to_vec(), r.sh.s.f.t), (sel.clone(), t), "{name}, {key:?}");
        }
        tried.push(name);
    }
    assert_eq!(tried.len(), 9);
}
