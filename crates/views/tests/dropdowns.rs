//! Every dropdown of the application (S1 of : what is clicked, dragged to or reached by keys is what is set, in every
//! place where one can be seen. The places are read from the widget tree of all pages, of every kind of object and of the Settings, so that
//! a dropdown that is added later is tried without being written down here.
use places::{Place, Rig, down, places, up};
use pn_base::vec2;
use pn_ui::core::{Event, Key};
use pn_ui::prelude::{Flags, Node as Seen, Role};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

mod places;
/// Places, once the fonts of this Mac have been read: another thread does that, and until then their lists hold "Auto" and a row that says so, so that
/// what a test finds in them would be a matter of how busy the Mac is.
fn ready() -> Vec<Place> {
    let t = std::time::Instant::now();
    while pn_views::params::look::fonts_ready() == 0 {
        assert!(t.elapsed().as_secs() < 120, "the fonts of this Mac, which the lists of fonts show, were not read within 120 s; nothing was judged");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    places()
}

#[derive(Copy, Clone, Debug, PartialEq)]
enum Way {
    /// Open, go there, look, press, release.
    Rest,
    /// Motion, press and release in one frame, as soon as the menu is there.
    Fast,
    /// Press, drag, release.
    Drag,
    /// Opened by a press, then keys.
    Keys,
}
const WAYS: [Way; 4] = [Way::Rest, Way::Fast, Way::Drag, Way::Keys];
/// What is left of one attempt: the entry, and what the control says then; None when the control is not there any more.
type Out = Result<Option<(String, String)>, String>;
impl Rig {
    /// Opens the menu with a press and, unless it is a drag, a release; the rows.
    fn open(&mut self, path: &str, hold: bool) -> Result<Vec<Seen>, String> {
        let n = self.reveal(path).ok_or("not in view")?;
        let m = self.mv(n.center());
        self.frame(vec![m]);
        self.frame(vec![down(n.center())]);
        if !hold {
            self.frame(vec![up(n.center())]);
        }
        let rows = self.rows();
        if rows.is_empty() { Err("no menu".into()) } else { Ok(rows) }
    }
    fn close(&mut self) {
        for _ in 0..3 {
            if !self.rows().is_empty() {
                self.key(Key::Escape);
            }
        }
        self.frames(2);
    }
    /// Choose an entry by its name and place among those of the same name.
    fn choose(&mut self, path: &str, way: Way, name: &(String, usize)) -> Out {
        let o = self.attempt(path, way, name);
        if o.is_err() {
            self.close();
        }
        o
    }
    fn attempt(&mut self, path: &str, way: Way, name: &(String, usize)) -> Out {
        let (before, notices) = (self.steps(), self.sh.s.notices.len());
        let rows = self.open(path, way == Way::Drag)?;
        let place = |rows: &[Seen]| rows.iter().enumerate().filter(|(_, n)| n.label == name.0).nth(name.1).map(|(k, _)| k);
        let mut rows = rows;
        // a long list: the wheel brings it into view, when the wheel can
        let mut tries = 0;
        while place(&rows).is_none() && tries < 60 && way != Way::Keys {
            let (c, up) = (rows[rows.len() / 2].visible.center(), tries >= 30);
            let m = self.mv(c);
            self.frame(vec![
                m,
                Event::Scroll {
                    pos: c,
                    delta: vec2(0.0, if up { 66.0 } else { -66.0 }),
                    precise: true,
                    phase: pn_ui::core::Phase::Changed,
                },
            ]);
            rows = self.rows();
            tries += 1;
        }
        let Some(k) = place(&rows) else {
            // keys go to what is in view of the current entry only
            self.close();
            return Ok(None);
        };
        let n = rows[k].clone();
        let bad = n.flags.has(Flags::UNAVAILABLE);
        let current = rows.iter().position(|n| n.flags.has(Flags::CHECKED));
        let places = |r: &Rig| r.rows().iter().map(|n| (n.label.clone(), n.rect)).collect::<Vec<_>>();
        let t = vec2(n.visible.cx(), n.visible.cy());
        let at = self.h.ui.input.mouse;
        match way {
            Way::Rest => {
                let was = places(self);
                let m = self.mv(t);
                self.frame(vec![m]);
                // what is previewed has time to come back
                self.frames(4);
                if places(self) != was {
                    return Err(format!("the menu moved under the pointer: {was:?} {:?}", places(self)));
                }
                let marked = self.rows().iter().position(|n| n.flags.has(Flags::CHECKED));
                if marked != current {
                    return Err(format!("the mark went from {current:?} to {marked:?}"));
                }
                if self.steps() != before {
                    return Err(format!("{} steps in the history before anything was chosen", self.steps() - before));
                }
                self.frame(vec![down(t)]);
                self.frame(vec![up(t)]);
            }
            Way::Fast => {
                let m = self.mv(t);
                self.frame(vec![m, down(t), up(t)]);
            }
            Way::Drag => {
                for q in [at + vec2(24.0, 3.0), at + (t - at) * 0.5, t] {
                    let m = self.mv(q);
                    self.frame(vec![m]);
                }
                self.frame(vec![up(t)]);
            }
            Way::Keys => {
                let from = rows.iter().position(|n| n.flags.has(Flags::SELECTED)).or(current);
                let Some(from) = from else {
                    // several values: nothing is highlighted before the first key
                    self.close();
                    return Ok(None);
                };
                let free = |i: &usize| !rows[*i].flags.has(Flags::UNAVAILABLE);
                let (key, n) =
                    if k >= from { (Key::Down, (from + 1..=k).filter(free).count()) } else { (Key::Up, (k..from).filter(free).count()) };
                for _ in 0..n {
                    self.key(key);
                }
                if self.steps() != before {
                    return Err("a step in the history before Return".into());
                }
                if !bad {
                    self.key(Key::Enter);
                }
            }
        }
        self.frames(3);
        if bad {
            self.close();
        }
        if !self.rows().is_empty() {
            let e = format!("the menu is still open: {:?}", self.rows().iter().map(|r| &r.label).collect::<Vec<_>>());
            self.close();
            return Err(e);
        }
        self.frames(2);
        if self.steps() > before + 1 {
            return Err(format!("{} steps in the history for one choice", self.steps() - before));
        }
        // said to have been refused, or a list of actions that shows none of them: the step says which it was
        let told = self.sh.s.notices.len() > notices || self.steps() > before && self.last().contains(&n.label);
        if told && self.find(path).is_some_and(|c| c.value != n.label) {
            return Ok(None);
        }
        let want = if bad { current.map(|c| rows[c].label.clone()) } else { Some(n.label.clone()) };
        Ok(self.find(path).zip(want).map(|(c, w)| (w, c.value)))
    }
}
/// Entries to try of `n`: all of short lists, of long ones the ends, the middle and those about the current one.
fn entries(n: usize, current: Option<usize>) -> Vec<usize> {
    if n <= 7 {
        return (0..n).collect();
    }
    let c = current.unwrap_or(0);
    let mut v = vec![0, n - 1, n / 2, c, c.saturating_sub(1), (c + 1).min(n - 1)];
    v.sort();
    v.dedup();
    v
}
fn one_place(pl: &Place, done: &Mutex<BTreeSet<(String, u32)>>) -> (usize, Vec<String>) {
    let mut bad = vec![];
    let mut r = Rig::new(pl);
    let mut n = 0;
    for d in r.drops() {
        if !done.lock().unwrap().insert((d.path.clone(), pl.size.x as u32)) {
            continue;
        }
        let o = r.open(&d.path, false).or_else(|_| {
            r = Rig::new(pl);
            r.open(&d.path, false)
        });
        let rows = match o {
            Ok(x) => x,
            Err(e) => {
                bad.push(format!("{}: {} = {}: {e}", pl.name, d.path, d.value));
                r = Rig::new(pl);
                continue;
            }
        };
        let current = rows.iter().position(|n| n.flags.has(Flags::CHECKED));
        r.close();
        n += 1;
        for k in entries(rows.len(), current) {
            let name = (rows[k].label.clone(), rows[..k].iter().filter(|n| n.label == rows[k].label).count());
            for way in WAYS {
                let steps = r.steps();
                match r.choose(&d.path, way, &name) {
                    Ok(Some((want, got))) if want != got => {
                        bad.push(format!("{}: {} {way:?} {:?}: {want:?} was chosen, it says {got:?}", pl.name, d.path, name.0))
                    }
                    Err(e) => bad.push(format!("{}: {} {way:?} {:?}: {e}", pl.name, d.path, name.0)),
                    Ok(_) => {}
                }
                // what the choice changed can take the control away: every attempt begins where the first did
                if r.steps() > steps {
                    r.h.ui.run("edit.undo");
                    r.frames(3);
                }
                if r.steps() != steps || r.reveal(&d.path).is_none() {
                    r = Rig::new(pl);
                }
            }
        }
    }
    (n, bad)
}
#[test]
fn what_is_chosen_is_what_is_set() {
    let done = Mutex::new(BTreeSet::new());
    let only = std::env::var("DD").unwrap_or_default();
    let all: Vec<Place> = ready().into_iter().filter(|p| p.name.contains(&only)).collect();
    let next = AtomicUsize::new(0);
    let out = Mutex::new((0, vec![]));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2)) {
            s.spawn(|| {
                while let Some(pl) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let t = std::time::Instant::now();
                    let (n, bad) = one_place(pl, &done);
                    println!("{}: {n} dropdowns, {} wrong, {:.1} s", pl.name, bad.len(), t.elapsed().as_secs_f32());
                    let mut o = out.lock().unwrap();
                    o.0 += n;
                    o.1.extend(bad);
                }
            });
        }
    });
    let (n, bad) = out.into_inner().unwrap();
    let names: BTreeSet<String> = done.into_inner().unwrap().into_iter().map(|d| d.0).collect();
    println!("{n} dropdowns, {} of them different", names.len());
    assert!(!only.is_empty() || names.len() > 110, "only {} dropdowns were found", names.len());
    assert!(bad.is_empty(), "{} of {n} dropdowns:\n{}", bad.len(), bad.join("\n"));
}
/// What there is besides the screen: the project, the settings, what the interface remembers, the disk.
#[derive(PartialEq)]
struct Kept {
    doc: (u64, (usize, u64)),
    prefs: Vec<u8>,
    persist: String,
    disk: Vec<(std::path::PathBuf, Vec<u8>)>,
}
impl Rig {
    fn kept(&self) -> Kept {
        self.sh.s.files.flush(std::time::Duration::from_secs(5));
        let (mut disk, mut dirs) = (vec![], vec![self.home.path().to_path_buf()]);
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() { dirs.push(p) } else { disk.push((p.clone(), std::fs::read(p).unwrap_or_default())) }
            }
        }
        disk.sort();
        let d = &self.sh.s.app.engine.doc;
        Kept { doc: (d.revision(), d.position()), prefs: self.sh.s.prefs.bytes(), persist: self.h.ui.persist.save(), disk }
    }
}
/// Passing over the entries of any dropdown, by pointer and by keys, and leaving it with Esc changes nothing in the project, in the settings
/// and on disk, neither while it is open nor afterwards.
#[test]
fn what_is_passed_over_is_not_kept() {
    let done = Mutex::new(BTreeSet::new());
    let (all, next, out) = (ready(), AtomicUsize::new(0), Mutex::new((0, vec![])));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2)) {
            s.spawn(|| {
                while let Some(pl) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut r = Rig::new(pl);
                    // settings and what the interface remembers go to the disk as they do in the application
                    r.sh.s.real = true;
                    r.frames(2);
                    for d in r.drops() {
                        if !done.lock().unwrap().insert(d.path.clone()) {
                            continue;
                        }
                        let was = r.kept();
                        let Ok(rows) = r.open(&d.path, false) else {
                            r = Rig::new(pl);
                            r.sh.s.real = true;
                            r.frames(2);
                            continue;
                        };
                        out.lock().unwrap().0 += 1;
                        let mut bad = vec![];
                        let mut check = |r: &Rig, what: &str, open: bool| {
                            let now = r.kept();
                            // (what is seen at once is shown, not kept)
                            let shown = open && ["theme", "surround", "neutral_accent", "contrast"].iter().any(|x| d.path.contains(x));
                            for (k, same) in [
                                ("the project", now.doc == was.doc),
                                ("the settings", shown || now.prefs == was.prefs),
                                ("what is remembered", now.persist == was.persist),
                                ("the disk", now.disk == was.disk),
                            ] {
                                if !same {
                                    bad.push(format!("{}: {} {what}: {k} changed", pl.name, d.path));
                                }
                            }
                        };
                        for n in rows.iter().take(6).chain(rows.last()) {
                            let m = r.mv(n.visible.center());
                            r.frame(vec![m]);
                            r.frame(vec![]);
                        }
                        check(&r, "under the pointer", true);
                        r.key(Key::Escape);
                        r.frames(3);
                        check(&r, "after Esc", false);
                        if r.open(&d.path, false).is_ok() {
                            r.key(Key::Down);
                            r.key(Key::Down);
                            r.key(Key::Up);
                            check(&r, "by keys", true);
                            r.close();
                            check(&r, "by keys and Esc", false);
                        }
                        out.lock().unwrap().1.extend(bad);
                    }
                }
            });
        }
    });
    let (n, bad) = out.into_inner().unwrap();
    assert!(n > 100, "{n}");
    assert!(bad.is_empty(), "{} of {n} dropdowns:\n{}", bad.len(), bad.join("\n"));
}
/// Resting on an entry of the Settings keeps nothing, and shows what is seen at once only: what an agent may do is chosen, not passed over.
#[test]
fn a_setting_under_the_pointer_is_not_set() {
    let pl = ready().into_iter().find(|p| p.name == "settings 1728").unwrap();
    let mut r = Rig::new(&pl);
    let base = r.sh.s.prefs.clone();
    for d in r.drops().into_iter().filter(|d| d.path.contains("/settings/")) {
        let id = d.path.rsplit('/').nth(1).unwrap().to_string();
        let rows = r.open(&d.path, false).unwrap();
        let mut seen = false;
        for n in rows {
            let m = r.mv(n.visible.center());
            r.frame(vec![m]);
            r.frames(2);
            seen |= r.sh.s.prefs != base;
        }
        assert_eq!(seen, ["theme", "surround", "neutral_accent", "contrast"].contains(&id.as_str()), "{id}");
        r.key(Key::Escape);
        r.frames(2);
        assert!(r.sh.s.prefs == base, "{id}");
        assert_eq!(r.sh.s.viewer.surround as u8, base.surround);
    }
}
/// Increased contrast: controls at rest have an outline (8.1), dropdowns and insert slots like buttons and fields.
#[test]
fn increased_contrast_outlines_every_dropdown() {
    let mut seen = 0;
    for name in ["audio 1728", "deliver 1728", "edit 1728", "media 1728"] {
        let pl = ready().into_iter().find(|p| p.name == name).unwrap();
        let mut r = Rig::new(&pl);
        let p = pn_views::prefs::Prefs { contrast: 1, ..r.sh.s.prefs.clone() };
        r.sh.s.set_prefs(p);
        let away = r.mv(vec2(2.0, 1116.0));
        r.frame(vec![away]);
        r.frames(12);
        let line = (r.h.ui.theme.line_firm.r * 255.0).round() as i32;
        assert!(r.h.ui.theme.line_firm.r > 0.3, "contrast is on");
        let px = r.h.pixels().unwrap();
        let w = r.h.pixel_size().0;
        let slots = r.h.tree().nodes.iter().filter(|n| n.path.contains("/insert.") && !n.flags.has(Flags::UNAVAILABLE)).cloned();
        let all: Vec<Seen> = r.drops().into_iter().chain(slots).filter(Rig::whole).collect();
        seen += all.len();
        for n in all {
            let x = (n.rect.x + n.rect.w * 0.5) as u32;
            let top = px[((n.rect.y.round() as u32 * w + x) * 4) as usize] as i32;
            assert!((top - line).abs() <= 6, "{name}: {} has {top} at its edge, not {line}", n.path);
        }
    }
    assert!(seen > 20, "{seen} controls");
}
/// What a choice is drawn as.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Menu,
    Search,
    Segments,
    Switch,
}
/// A choice of a parameter: its row and its control.
struct Choice {
    row: Seen,
    control: Seen,
    kind: Kind,
}
impl Rig {
    /// Every choice of a parameter that is drawn, and the dropdowns that are none.
    fn choices(&self) -> (Vec<Choice>, Vec<String>) {
        let nodes = &self.h.tree().nodes;
        let (mut v, mut other) = (vec![], vec![]);
        for n in nodes.iter().filter(|n| !n.flags.has(Flags::UNAVAILABLE)) {
            let row = n.path.strip_suffix("/value").and_then(|p| nodes.iter().find(|m| m.path == p && m.role == Role::Group && !m.addr.is_empty()));
            let radio = || nodes.iter().any(|m| m.role == Role::Radio && m.path.starts_with(&format!("{}/", n.path)));
            let kind = match n.role {
                Role::Dropdown => Kind::Menu,
                Role::Switch | Role::Toggle => Kind::Switch,
                Role::Group if row.is_some() && radio() => Kind::Segments,
                _ => continue,
            };
            match row {
                Some(row) => v.push(Choice { row: row.clone(), control: n.clone(), kind }),
                None if kind == Kind::Menu => other.push(n.path.clone()),
                None => {}
            }
        }
        (v, other)
    }
    fn text(&self) -> Option<String> {
        self.h.ui.edited_text().map(str::to_string)
    }
    fn shows(&self, path: &str) -> Option<String> {
        let n = self.find(path)?;
        if matches!(n.role, Role::Switch | Role::Toggle) {
            return Some(format!("{}", n.flags.has(Flags::CHECKED)));
        }
        // (segments say which of them is on)
        let on = || self.h.tree().nodes.iter().find(|m| m.path.starts_with(&format!("{path}/")) && m.flags.has(Flags::CHECKED)).map(|m| m.label.clone());
        Some(if n.value.is_empty() { on().unwrap_or_default() } else { n.value })
    }
}
fn by_keys(r: &mut Rig, pl: &Place, c: &Choice) -> Result<Kind, String> {
    let fresh = |r: &mut Rig| *r = Rig::new(pl);
    let row = c.row.path.clone();
    let path = c.control.path.clone();
    let name = |r: &mut Rig| -> Result<pn_base::Vec2, String> {
        let n = r.reveal(&row).ok_or("not in view")?;
        Ok(vec2(n.rect.x + 22.0, n.rect.y + n.rect.h.min(24.0) * 0.5))
    };
    let twice = |r: &mut Rig, p: pn_base::Vec2| {
        let m = r.mv(p);
        r.frame(vec![m]);
        for k in [1, 2] {
            r.frame(vec![Event::MouseDown { pos: p, button: pn_ui::core::MouseButton::Left, clicks: k }]);
            r.frame(vec![up(p)]);
        }
        r.frames(2);
    };
    let sel = r.sh.s.sel.to_vec();
    let page = r.sh.s.page;
    let was = r.shows(&path).ok_or("gone")?;
    let steps = r.steps();
    let p = name(r)?;
    let at = |r: &Rig, p: &str| r.find(p).map(|n| n.rect).unwrap_or_default();
    if !at(r, &row).contains(p) || at(r, &path).contains(p) {
        return Err(format!("no name to press at {p:?}: {:?} {:?}", at(r, &row), at(r, &path)));
    }
    let same = |r: &Rig, what: &str| -> Result<(), String> {
        if r.sh.s.sel.to_vec() != sel || r.sh.s.page != page {
            return Err(format!("{what}: something else was chosen, {:?}", r.sh.s.sel.to_vec()));
        }
        if r.text().is_some_and(|_| r.rows().is_empty()) {
            return Err(format!("{what}: something is typed into, {:?}", r.text()));
        }
        Ok(())
    };
    r.press(p);
    r.frames(2);
    if r.h.ui.subject() != c.row.addr {
        return Err(format!("a press on its name: the subject is {:?}", r.h.ui.subject()));
    }
    // Return
    r.key(Key::Enter);
    r.frames(2);
    same(r, "Return")?;
    if c.kind == Kind::Switch {
        if r.shows(&path).as_ref() == Some(&was) || r.steps() != steps + 1 {
            // (a setting is no step; what the command refuses is said)
            let said = r.h.tree().nodes.iter().any(|n| n.role == Role::Toast);
            if r.steps() != steps || r.shows(&path).as_ref() == Some(&was) && !said {
                return Err(format!("Return: {was:?} stays {:?}, {} steps", r.shows(&path), r.steps() - steps));
            }
        }
        fresh(r);
        // an arrow changes nothing in it
        return Ok(Kind::Switch);
    }
    let rows = r.rows();
    if rows.is_empty() {
        return Err("Return opens nothing".into());
    }
    let kind = if r.h.ui.edited_text().is_some() { Kind::Search } else { c.kind };
    if r.steps() != steps {
        return Err("a step before anything was chosen".into());
    }
    // arrows and Esc
    r.key(Key::Down);
    r.key(Key::Down);
    r.key(Key::Up);
    same(r, "arrows")?;
    r.key(Key::Escape);
    r.frames(3);
    same(r, "Esc")?;
    if !r.rows().is_empty() || r.shows(&path).as_ref() != Some(&was) || r.steps() != steps {
        return Err(format!("Esc: {} rows, {was:?} became {:?}, {} steps", r.rows().len(), r.shows(&path), r.steps() - steps));
    }
    // a double-click on its name opens it too; a letter goes to an entry, Return chooses it
    let p = name(r)?;
    twice(r, p);
    same(r, "a double-click on the name")?;
    let rows = r.rows();
    if rows.is_empty() {
        return Err("a double-click on its name opens nothing".into());
    }
    let free: Vec<&Seen> = rows.iter().filter(|n| !n.flags.has(Flags::UNAVAILABLE)).collect();
    let letter = |n: &Seen| n.label.chars().next().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase());
    let to = free.iter().find(|n| n.label != was && letter(n).is_some_and(|l| free.iter().find(|m| letter(m) == Some(l)).is_some_and(|m| m.label == n.label)));
    if let Some(to) = to {
        let l = letter(to).unwrap();
        if kind == Kind::Search {
            r.frame(vec![Event::Text(to.label.clone())]);
            r.frames(2);
        } else {
            r.key(Key::Char(l));
        }
        same(r, "a letter")?;
        let on = r.rows().iter().find(|n| n.flags.has(Flags::SELECTED)).map(|n| n.label.clone());
        if on.as_deref() != Some(&to.label) {
            return Err(format!("the letter {l}: {on:?} and not {:?}", to.label));
        }
        r.key(Key::Enter);
        r.frames(3);
        same(r, "Return in the list")?;
        let now = r.shows(&path);
        let refused = r.h.tree().nodes.iter().any(|n| n.role == Role::Toast);
        if !r.rows().is_empty() || now.as_ref() != Some(&to.label) && now.is_some() && !refused {
            return Err(format!("Return in the list: {:?} was chosen, it says {now:?}", to.label));
        }
        if r.steps() > steps + 1 {
            return Err(format!("{} steps for one choice", r.steps() - steps));
        }
        fresh(r);
    } else {
        r.key(Key::Escape);
        r.frames(2);
    }
    // an arrow opens it as well, and never goes to the next clip
    for key in [Key::Down, Key::Up] {
        let p = name(r)?;
        r.press(p);
        r.frames(2);
        r.key(key);
        r.frames(2);
        same(r, &format!("{key:?} on the closed list"))?;
        if r.rows().is_empty() {
            return Err(format!("{key:?} opens nothing"));
        }
        r.key(Key::Escape);
        r.frames(3);
        if !r.rows().is_empty() || r.shows(&path).as_ref() != Some(&was) || r.steps() != steps {
            return Err(format!("{key:?} and Esc: {was:?} became {:?}, {} steps", r.shows(&path), r.steps() - steps));
        }
    }
    Ok(kind)
}
/// R4: every choice of a parameter is made from the keyboard: a press on its name or Tab makes it the subject, Return and a double-click on its
/// name open the list, arrows and letters go through it, Return chooses, Esc puts back; an arrow on the closed list opens it and never goes to
/// the next clip. A switch is switched by Return.
#[test]
fn every_choice_is_made_from_the_keyboard() {
    let only = std::env::var("DD").unwrap_or_default();
    let all: Vec<Place> = ready().into_iter().filter(|p| p.name.contains(&only)).collect();
    let (done, next, out) = (Mutex::new(BTreeSet::new()), AtomicUsize::new(0), Mutex::new((vec![], vec![], BTreeSet::new())));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2)) {
            s.spawn(|| {
                while let Some(pl) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut r = Rig::new(pl);
                    if r.h.ui.any_popup() {
                        continue;
                    }
                    let (list, other) = r.choices();
                    out.lock().unwrap().2.extend(other);
                    for c in list {
                        if !done.lock().unwrap().insert(c.control.path.clone()) {
                            continue;
                        }
                        let o = by_keys(&mut r, pl, &c);
                        let mut x = out.lock().unwrap();
                        match o {
                            Ok(k) => x.0.push(k),
                            Err(e) => x.1.push(format!("{}: {} ({:?}): {e}", pl.name, c.control.path, c.kind)),
                        }
                        drop(x);
                        if r.sh.s.page != pl.page || !r.rows().is_empty() || r.reveal(&c.row.path).is_none() || r.steps() > 4 {
                            r = Rig::new(pl);
                        }
                    }
                }
            });
        }
    });
    let (kinds, bad, other) = out.into_inner().unwrap();
    let count = |k: Kind| kinds.iter().filter(|x| **x == k).count();
    println!("menus {}, searched {}, segments {}, switches {}; dropdowns of no parameter: {other:?}", count(Kind::Menu), count(Kind::Search), count(Kind::Segments), count(Kind::Switch));
    assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), kinds.len() + bad.len(), bad.join("\n"));
    assert!(!only.is_empty() || [(Kind::Menu, 40), (Kind::Search, 2), (Kind::Segments, 10), (Kind::Switch, 20)].iter().all(|(k, n)| count(*k) >= *n));
}
/// The lists that stand beside a name and are no parameters: a press on the name gives them the keyboard, a double-click opens them.
#[test]
fn a_named_list_is_opened_by_its_name() {
    let mut seen = vec![];
    for (place, path) in [
        ("project", "edit/inspector/body/scroll/project∕defaults/size_preset"),
        ("timeline", "edit/inspector/body/scroll/timeline∕format/size_preset"),
        ("title", "edit/inspector/body/scroll/title∕text/preset"),
        ("project", "edit/inspector/body/scroll/cameras/slog3-sgamut3cine/mode"),
        ("clip", "edit/inspector/body/scroll/colour/input"),
        ("clip", "edit/inspector/body/scroll/colour/look"),
    ] {
        let pl = ready().into_iter().find(|p| p.name == place).unwrap();
        let mut r = Rig::new(&pl);
        let Some(n) = r.reveal(path) else { continue };
        let (was, steps, sel) = (n.value.clone(), r.steps(), r.sh.s.sel.to_vec());
        // the name is at the left of the panel
        let panel = r.h.tree().nodes.iter().find(|m| m.path.ends_with("inspector/body/scroll")).unwrap().rect;
        let p = vec2(panel.x + 30.0, n.rect.cy());
        for twice in [true, false] {
            let m = r.mv(p);
            r.frame(vec![m]);
            for k in 1..=1 + twice as u32 {
                r.frame(vec![Event::MouseDown { pos: p, button: pn_ui::core::MouseButton::Left, clicks: k }]);
                r.frame(vec![up(p)]);
            }
            r.frames(2);
            if !twice {
                assert!(r.rows().is_empty(), "{path}: one press opens nothing");
                for key in [Key::Enter, Key::Down] {
                    r.key(key);
                    r.frames(2);
                    assert!(!r.rows().is_empty(), "{path}: {key:?}");
                    r.key(Key::Escape);
                    r.frames(3);
                    assert!(r.rows().is_empty(), "{path}: Esc");
                }
            }
            if twice {
                assert!(!r.rows().is_empty(), "{path}: a double-click on its name");
                r.key(Key::Escape);
                r.frames(3);
            }
            assert_eq!((r.find(path).map(|n| n.value), r.steps(), r.sh.s.sel.to_vec()), (Some(was.clone()), steps, sel.clone()), "{path}");
            assert!(r.text().is_none(), "{path}: nothing is renamed");
        }
        seen.push(path);
    }
    assert!(seen.len() >= 5, "{seen:?}");
}
