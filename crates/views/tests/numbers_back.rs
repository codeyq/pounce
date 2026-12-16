//! `ui-input`: a double-click on a number puts its value back, in one step, as the control beside it does (G-31), and a click types it (G-43). Every
//! page (the Photo page with an album too), with each of the things that are worked on there chosen in turn, and every number that is seen: the
//! Inspector, the desks, the sliders of a photo, the strips of the mixer, the rows of keyframes. A number that is added later is tried without being
//! written down. (A timecode is a place, no value: it is no `Role::Number`, and a double-click types it.)
mod reach;
use pn_ui::core::{Event, Key, Mods, MouseButton};
use pn_ui::prelude::*;
use pn_views::Obj;
use reach::{Rig, stops};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

fn frame(r: &mut Rig, ev: Vec<Event>) {
    for e in ev {
        r.h.event(e);
    }
    r.step();
}
fn mv(r: &Rig, p: Vec2) -> Event {
    Event::MouseMove { pos: p, delta: p - r.h.ui.input.mouse }
}
fn twice(r: &mut Rig, p: Vec2) {
    let m = mv(r, p);
    frame(r, vec![m]);
    for clicks in [1, 2] {
        frame(r, vec![Event::MouseDown { pos: p, button: MouseButton::Left, clicks }]);
        frame(r, vec![Event::MouseUp { pos: p, button: MouseButton::Left }]);
    }
    for _ in 0..3 {
        r.step()
    }
}
fn pull(r: &mut Rig, p: Vec2, d: Vec2) {
    let m = mv(r, p);
    frame(r, vec![m]);
    frame(r, vec![Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 }]);
    for k in 1..=6 {
        let m = mv(r, p + d * (k as f32 / 6.0));
        frame(r, vec![m]);
    }
    frame(r, vec![Event::MouseUp { pos: p + d, button: MouseButton::Left }]);
    for _ in 0..3 {
        r.step()
    }
}
fn press(r: &mut Rig, p: Vec2) {
    let m = mv(r, p);
    frame(r, vec![m]);
    frame(r, vec![Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 }]);
    frame(r, vec![Event::MouseUp { pos: p, button: MouseButton::Left }]);
    r.step();
    r.step();
}
fn key(r: &mut Rig, k: Key) {
    frame(r, vec![Event::Key { key: k, mods: Mods::NONE, repeat: false }]);
    frame(r, vec![Event::KeyUp { key: k, mods: Mods::NONE }]);
}
fn editing(r: &Rig) -> bool {
    r.h.ui.is_editing(r.h.focus())
}
fn steps(r: &Rig) -> usize {
    r.sh.s.app.engine.doc.position().0
}
fn value(r: &Rig, path: &str) -> Option<String> {
    r.h.tree().nodes.iter().find(|n| n.path == path).map(|n| n.value.clone())
}
/// Seen whole enough that a pointer can come to its middle.
fn seen(r: &Rig, path: &str) -> Option<Node> {
    r.h.tree().nodes.iter().find(|n| n.path == path && n.visible.w >= 8.0 && n.visible.h > n.rect.h - 1.0 && n.visible.contains(n.center())).cloned()
}
/// Scrolled until it is seen whole, and it stays there.
fn reveal(r: &mut Rig, path: &str) -> Option<Node> {
    for _ in 0..200 {
        let n = r.h.tree().nodes.iter().find(|n| n.path == path).cloned()?;
        if let Some(n) = seen(r, path) {
            r.step();
            r.step();
            if seen(r, path).is_some_and(|m| m.rect == n.rect) {
                return Some(n);
            }
            continue;
        }
        // the scroll area it is in: what scrolls in the panel its path begins with
        let stem = path.split('/').take(2).collect::<Vec<_>>().join("/");
        let (mut lo, mut hi, mut x) = (f32::MAX, f32::MIN, 0.0);
        for m in r.h.tree().nodes.iter().filter(|m| m.path.starts_with(&stem) && !m.visible.is_empty() && m.path.contains("/scroll")) {
            (lo, hi, x) = (lo.min(m.visible.y), hi.max(m.visible.b()), m.visible.cx());
        }
        if lo > hi {
            // where nothing scrolls, what is seen of it is where the pointer comes
            return Some(n).filter(|n| n.visible.w >= 8.0 && n.visible.h >= 8.0 && n.visible.contains(n.center()));
        }
        let c = vec2(x, (lo + hi) * 0.5);
        let d = if n.rect.y < c.y { 60.0 } else { -60.0 };
        let m = mv(r, c);
        frame(r, vec![m, Event::Scroll { pos: c, delta: vec2(0.0, d), precise: true, phase: pn_ui::core::Phase::Changed }]);
    }
    None
}
/// Put back by a first double-click (what it goes back to), pulled away, put back by a double-click in one step (a setting of the application in none)
/// without being typed; then a click types it and Esc leaves it as it was. Ok(why): nothing to try there.
fn number(r: &mut Rig, path: &str) -> Result<&'static str, String> {
    let Some(n) = reveal(r, path) else { return Ok("not in view") };
    let s = steps(r);
    twice(r, n.center());
    if editing(r) {
        key(r, Key::Escape);
        return Err("a double-click types it".into());
    }
    if steps(r) > s + 1 {
        return Err(format!("a double-click made {} steps", steps(r) - s));
    }
    let Some(was) = value(r, path) else { return Ok("gone") };
    let before = steps(r);
    for d in [vec2(40.0, 0.0), vec2(-40.0, 0.0), vec2(120.0, 0.0)] {
        let Some(n) = reveal(r, path) else { return Ok("gone") };
        pull(r, n.center(), d);
        if value(r, path).is_some_and(|v| v != was) {
            break;
        }
    }
    let moved = value(r, path);
    if moved.as_ref() == Some(&was) {
        return Ok("not changed by a pull");
    }
    // (a setting of the application is no step of the project: it goes back without one)
    let (s, kept) = (steps(r), steps(r) != before);
    let Some(n) = reveal(r, path) else { return Ok("made what it is in") };
    twice(r, n.center());
    if editing(r) {
        key(r, Key::Escape);
        return Err("a double-click types it".into());
    }
    let now = value(r, path);
    if now.as_ref() != Some(&was) {
        return Err(format!("{was:?} became {moved:?} and then {now:?}"));
    }
    if steps(r) != s + kept as usize {
        return Err(format!("{} steps", steps(r) as i64 - s as i64));
    }
    let Some(n) = reveal(r, path) else { return Ok("gone") };
    let s = steps(r);
    press(r, n.center());
    if !editing(r) {
        return Err("a click does not type it".into());
    }
    key(r, Key::Escape);
    if editing(r) || value(r, path) != now || steps(r) != s {
        return Err(format!("Esc: typing {}, {now:?} became {:?}, {} steps", editing(r), value(r, path), steps(r) as i64 - s as i64));
    }
    Ok("")
}
/// The areas that scroll further down (or up): the middle of each. (Rows that are scrolled out of view are not built: they are seen by scrolling.)
fn further(r: &Rig, end: &str) -> Vec<Vec2> {
    let t = r.h.tree();
    let bars = t.nodes.iter().filter(|n| n.role == Role::Scroll && n.visible.h > 0.0 && n.value != end);
    bars.filter_map(|b| {
        let area = b.path.strip_suffix("/sy")?;
        t.nodes.iter().find(|a| a.path == area && a.visible.h > 20.0).map(|a| a.visible.center())
    })
    .collect()
}
fn choose(r: &mut Rig, o: &Option<Obj>) {
    match o {
        Some(o) => r.sh.s.click(o.clone(), None),
        None => {
            r.sh.s.sel.clear();
            r.sh.s.sub.clear()
        }
    }
    r.settle();
    // from the top
    for _ in 0..4 {
        for c in further(r, "0 %") {
            let m = mv(r, c);
            frame(r, vec![m, Event::Scroll { pos: c, delta: vec2(0.0, 20000.0), precise: true, phase: pn_ui::core::Phase::Changed }]);
        }
    }
    r.settle()
}
/// Every number that is seen and that has not been tried on this page, then those further down: `each` tries it.
fn walk(r: &mut Rig, o: &Option<Obj>, done: &mut BTreeSet<String>, each: &mut dyn FnMut(&mut Rig, &str)) {
    for round in 0..60 {
        let numbers: Vec<String> = r
            .h
            .tree()
            .nodes
            .iter()
            .filter(|n| n.role == Role::Number && !n.flags.has(Flags::UNAVAILABLE) && n.visible.w > 0.0)
            .map(|n| n.path.clone())
            .filter(|p| done.insert(p.clone()))
            .collect();
        // what is further down, once those that are seen have been tried
        if numbers.is_empty() && round > 0 {
            let more = further(r, "100 %");
            if more.is_empty() {
                break;
            }
            for c in more {
                let m = mv(r, c);
                frame(r, vec![m, Event::Scroll { pos: c, delta: vec2(0.0, -240.0), precise: true, phase: pn_ui::core::Phase::Changed }]);
            }
            r.step();
        }
        for path in numbers {
            for _ in 0..2 {
                if r.h.ui.any_popup() || editing(r) {
                    key(r, Key::Escape);
                }
            }
            if r.h.tree().find(&path).is_none() {
                choose(r, o);
            }
            each(r, &path);
        }
    }
}
/// The tabs that show other parameters: of the Inspector (the photo's too) and of the bays of the Color page.
fn tabs(r: &Rig) -> Vec<String> {
    let t = r.h.tree();
    let of = |n: &&Node| n.role == Role::Tab && !n.flags.has(Flags::UNAVAILABLE) && n.visible.w > 0.0 && (n.path.contains("/inspector/") || n.path.contains("/secondary/"));
    t.nodes.iter().filter(of).map(|n| n.path.clone()).collect()
}
/// How long the walk may take before it stops and says so.
const LIMIT: Duration = Duration::from_secs(40 * 60);

#[test]
fn every_number_of_every_page_is_put_back_by_a_double_click_and_typed_after_a_click() {
    let only = std::env::var("NB").unwrap_or_default();
    let all: Vec<(pn_views::Page, bool)> = stops::stops().filter(|(p, a)| stops::name(*p, *a).contains(&only)).collect();
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let out = Mutex::new((BTreeMap::<String, usize>::new(), BTreeMap::<&str, Vec<String>>::new(), vec![]));
    std::thread::scope(|sc| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2)).min(all.len()) {
            sc.spawn(|| {
                while let Some(&(page, album)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let at = stops::name(page, album);
                    let mut r = Rig::new(Lang::En);
                    r.stop(page, album);
                    let mut done = BTreeSet::new();
                    for (what, o) in stops::subjects(&r.sh) {
                        let mut each = |r: &mut Rig, path: &str| {
                            assert!(start.elapsed() < LIMIT, "the walk took longer than {LIMIT:?}, at {at}, {what}: {path}");
                            let got = number(r, path);
                            let mut x = out.lock().unwrap();
                            match got {
                                Ok("") => *x.0.entry(format!("{at}, {what}")).or_default() += 1,
                                Ok(why) => x.1.entry(why).or_default().push(format!("{at}, {what}: {path}")),
                                Err(e) => x.2.push(format!("{at}, {what}: {path}: {e}")),
                            }
                        };
                        choose(&mut r, &o);
                        walk(&mut r, &o, &mut done, &mut each);
                        // and under every tab
                        for t in tabs(&r) {
                            let Some(n) = reveal(&mut r, &t) else { continue };
                            press(&mut r, n.center());
                            r.step();
                            walk(&mut r, &o, &mut done, &mut each);
                        }
                    }
                }
            });
        }
    });
    let (tried, not, bad) = out.into_inner().unwrap();
    println!("tried: {tried:#?}");
    for (why, v) in &not {
        println!("{why}: {}: {v:#?}", v.len());
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
    if only.is_empty() {
        // numbers were put back on every page that has them: the film's, the photos', the sound's, the colour's
        for at in ["edit", "color", "audio", "photo, an album"] {
            assert!(tried.iter().any(|(k, n)| k.starts_with(at) && *n > 0), "nothing was tried on {at}: {tried:?}");
        }
        assert!(tried.values().sum::<usize>() > 100, "{tried:?}");
    }
}
