//! `ui-input`: a double-click on the name of a number puts it back (G-31), one on the number types it. Every parameter of every place is tried.
use places::{Place, Rig, places, up};
use pn_base::{Vec2, vec2};
use pn_ui::core::{Event, Key, MouseButton};
use pn_ui::prelude::{Flags, Node as Seen, Role};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

mod places;

fn twice(r: &mut Rig, p: Vec2) {
    let m = r.mv(p);
    r.frame(vec![m]);
    for clicks in [1, 2] {
        r.frame(vec![Event::MouseDown { pos: p, button: MouseButton::Left, clicks }]);
        r.frame(vec![up(p)]);
    }
    r.frames(3);
}
/// Where the name of a parameter is: where the line at the bottom says what a double-click there does.
fn name_of(r: &mut Rig, n: &Seen) -> Option<Vec2> {
    let b = n.rect;
    let mut at = vec![vec2(b.x + 22.0, b.y + b.h.min(24.0) * 0.5), vec2(b.x + 8.0, b.cy()), vec2(b.cx(), b.y + 8.0), vec2(b.x + 22.0, b.y + 9.0)];
    at.extend((0..8).map(|k| vec2(b.x + 4.0 + k as f32 * 8.0, b.y + b.h.min(24.0) * 0.5)));
    for p in at {
        if !b.contains(p) {
            continue;
        }
        let m = r.mv(p);
        r.frame(vec![m]);
        r.frames(2);
        if r.h.ui.hint().contains("double-click to reset") {
            return Some(p);
        }
    }
    None
}
/// What was said is not said any more.
fn later(r: &mut Rig) {
    let Rig { sh, h, .. } = r;
    h.step(30.0, &mut |ui| sh.ui(ui));
    r.frames(2);
}
fn editing(r: &Rig) -> bool {
    r.h.ui.is_editing(r.h.focus())
}
/// Ok(why): nothing to try there.
fn one(r: &mut Rig, row: &str) -> Result<&'static str, String> {
    let Some(n) = r.reveal(row) else { return Ok("not in view") };
    let dot = format!("{row}/modified");
    let Some(p) = name_of(r, &n) else { return Ok("no name") };
    if r.find(&dot).is_some() {
        twice(r, p);
        if r.find(&dot).is_some() {
            return Err("what came changed is not put back".into());
        }
    }
    // (what it is now is what it goes back to)
    let was = r.find(row).map(|n| n.value.clone());
    r.press(p);
    r.key(Key::Char(']'));
    r.frames(2);
    if r.find(&dot).is_none() {
        r.key(Key::Char('['));
        r.frames(2);
    }
    if r.find(&dot).is_none() {
        return Ok("not changed by keys");
    }
    let (moved, steps) = (r.find(row).map(|n| n.value.clone()), r.steps());
    let Some(n) = r.reveal(row) else { return Ok("gone") };
    let Some(p) = name_of(r, &n) else { return Err("the name is gone".into()) };
    twice(r, p);
    if editing(r) {
        r.key(Key::Escape);
        return Err("it is typed".into());
    }
    let now = r.find(row).map(|n| n.value.clone());
    if r.find(&dot).is_some() || now != was {
        return Err(format!("{was:?} became {moved:?} and then {now:?}"));
    }
    if r.steps() > steps + 1 {
        return Err(format!("{} steps", r.steps() - steps));
    }
    // once more: nothing is left to put back
    let steps = r.steps();
    let Some(p) = r.reveal(row).and_then(|n| name_of(r, &n)) else { return Ok("") };
    twice(r, p);
    if r.steps() != steps || editing(r) {
        return Err(format!("at its default: {} steps, typed {}", r.steps() - steps, editing(r)));
    }
    later(r);
    Ok("")
}
#[test]
fn the_name_of_a_number_puts_it_back() {
    let only = std::env::var("NB").unwrap_or_default();
    let all: Vec<Place> = places().into_iter().filter(|p| p.name.contains(&only)).collect();
    let (done, next, out) = (Mutex::new(BTreeSet::new()), AtomicUsize::new(0), Mutex::new((0, std::collections::BTreeMap::<&str, Vec<String>>::new(), vec![])));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2)) {
            s.spawn(|| {
                while let Some(pl) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut r = Rig::new(pl);
                    if r.h.ui.any_popup() {
                        continue;
                    }
                    let number = |n: &Seen| matches!(n.role, Role::Number) && !n.flags.has(Flags::UNAVAILABLE);
                    let tree: Vec<Seen> = r.h.tree().nodes.to_vec();
                    let rows = tree.iter().filter(|n| n.role == Role::Group && n.reset && !n.flags.has(Flags::UNAVAILABLE));
                    let rows: Vec<String> = rows.filter(|n| tree.iter().any(|m| number(m) && m.path.starts_with(&format!("{}/", n.path)))).map(|n| n.path.clone()).collect();
                    for row in rows {
                        if !done.lock().unwrap().insert(row.clone()) {
                            continue;
                        }
                        // (a first change can make what it changes, and the rows are then those of that)
                        if r.find(&row).is_none() {
                            r = Rig::new(pl);
                        }
                        let o = one(&mut r, &row);
                        let mut x = out.lock().unwrap();
                        match o {
                            Ok("") => x.0 += 1,
                            Ok(why) => x.1.entry(why).or_default().push(format!("{}: {row}", pl.name)),
                            Err(e) => x.2.push(format!("{}: {row}: {e}", pl.name)),
                        }
                        drop(x);
                        if r.sh.s.page != pl.page || r.h.ui.any_popup() {
                            r = Rig::new(pl);
                        }
                    }
                }
            });
        }
    });
    let (tried, not, bad) = out.into_inner().unwrap();
    println!("{tried} were put back");
    for (why, v) in &not {
        println!("{why}: {}, such as {:?}", v.len(), &v[..v.len().min(12)]);
    }
    assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), tried + bad.len(), bad.join("\n"));
    assert!(!only.is_empty() || tried > 100, "{tried}");
}
