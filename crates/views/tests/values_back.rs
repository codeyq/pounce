//! `ui-input`: a double-click puts back the value of every control that shows one (G-31): a slider, a knob, a fader, a wheel and its dials, a bar, the ends
//! of a range, a handle in the picture or in a graph, and the number beside it, which is typed after a single click (G-43). A keyframe and the point of a curve are
//! objects (I-2): a double-click opens them, their value for typing (GT-2), and changes nothing. Every control of these kinds in every place is tried
//! (`places`), so that one that is added later is tried without being written down.
use places::{Place, Rig, down, places, up};
use pn_base::{Vec2, vec2};
use pn_ui::core::{Event, Key, MouseButton};
use pn_ui::prelude::{Flags, Node as Seen, Role};
use std::collections::{BTreeMap, BTreeSet};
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
fn pull(r: &mut Rig, p: Vec2, d: Vec2) {
    let m = r.mv(p);
    r.frame(vec![m]);
    r.frame(vec![down(p)]);
    for k in 1..=6 {
        let to = p + d * (k as f32 / 6.0);
        let m = r.mv(to);
        r.frame(vec![m]);
    }
    r.frame(vec![up(p + d)]);
    r.frames(3);
}
fn editing(r: &Rig) -> bool {
    r.h.ui.is_editing(r.h.focus())
}
/// What a control shows: its own value, else that of the parameter that it stands in.
fn value(r: &Rig, path: &str) -> Option<String> {
    let t = r.h.tree();
    let n = t.nodes.iter().find(|n| n.path == path)?;
    if !n.value.is_empty() && n.role != Role::Wheel {
        return Some(n.value.clone());
    }
    t.nodes.iter().filter(|g| g.role == Role::Group && g.reset && path.starts_with(&format!("{}/", g.path))).max_by_key(|g| g.path.len()).map(|g| g.value.clone())
}
/// Ok(why): nothing to try there.
/// Seen, so that a pointer can come to it: small ones (a keyframe, the end of a range) where they are.
fn seen(r: &mut Rig, path: &str) -> Option<Seen> {
    let n = r.find(path)?;
    if n.visible.w >= 4.0 && n.visible.h >= 4.0 && n.visible.contains(n.center()) && n.rect.w < 24.0 {
        return Some(n);
    }
    r.reveal(path)
}
fn one(r: &mut Rig, path: &str) -> Result<&'static str, String> {
    let Some(n) = seen(r, path) else { return Ok("not in view") };
    // what it goes back to: what a first double-click leaves
    twice(r, n.center());
    if editing(r) {
        r.key(Key::Escape);
        return Err("a double-click types it".into());
    }
    let Some(was) = value(r, path) else { return Ok("gone") };
    let before = r.steps();
    // (upright first: a keyframe in a graph keeps its time so, G-20)
    for d in [vec2(0.0, -40.0), vec2(40.0, 0.0), vec2(0.0, 40.0), vec2(-40.0, 0.0)] {
        let Some(n) = seen(r, path) else { return Ok("gone") };
        // (a dial turns about its middle: it is pulled from its top)
        let from = if n.role == Role::Knob { n.center() - vec2(0.0, n.rect.h * 0.35) } else { n.center() };
        pull(r, from, d);
        if value(r, path).is_some_and(|v| v != was) {
            break;
        }
    }
    let moved = value(r, path);
    if moved.as_ref() == Some(&was) || r.steps() == before {
        return Ok("not changed by a pull");
    }
    let steps = r.steps();
    // (the first change of a node that is not there yet makes it, and its controls are others then)
    let Some(n) = seen(r, path) else { return Ok("made what it is in") };
    twice(r, n.center());
    if editing(r) {
        r.key(Key::Escape);
        return Err("it is typed".into());
    }
    let now = value(r, path);
    if now.as_ref() != Some(&was) {
        return Err(format!("{was:?} became {moved:?} and then {now:?}"));
    }
    if r.steps() != steps + 1 {
        return Err(format!("{} steps", r.steps() as i64 - steps as i64));
    }
    Ok("")
}
/// Of the handles (`Role::Key`), those that are objects (I-2, GT-1): a keyframe, a point of a curve or of a window, a band of the equaliser; the rest are
/// handles of parameters, controls of a value.
fn object(n: &Seen) -> bool {
    n.role == Role::Key && (n.path.contains('@') || n.label == "Point" || n.path.rsplit('/').next().is_some_and(|x| x.starts_with("band.")))
}
/// An object that has a value (a keyframe, the point of a curve) is opened by a double-click, its value for typing, and nothing is changed; Esc leaves it.
fn opened(r: &mut Rig, path: &str) -> Result<&'static str, String> {
    let Some(n) = seen(r, path) else { return Ok("not in view") };
    let (was, steps) = (value(r, path), r.steps());
    twice(r, n.center());
    // (a keyframe opens its number; a point its x and y beside it)
    let typing = editing(r) || r.h.ui.any_popup();
    let changed = (value(r, path) != was, r.steps() != steps);
    for _ in 0..2 {
        if editing(r) || r.h.ui.any_popup() {
            r.key(Key::Escape);
            r.frames(2);
        }
    }
    if !typing {
        return Err(format!("a double-click does not open it for typing ({})", r.last()));
    }
    if changed != (false, false) {
        return Err(format!("a double-click changed it: {was:?} became {:?}, {} steps", value(r, path), r.steps() as i64 - steps as i64));
    }
    Ok("")
}
/// A click on a number opens it for typing, and Esc leaves it as it was (`one` has put it back by a double-click before).
fn number(r: &mut Rig, path: &str) -> Result<&'static str, String> {
    let Some(n) = r.reveal(path) else { return Ok("not in view") };
    let (was, steps) = (value(r, path), r.steps());
    r.press(n.center());
    r.frames(2);
    if !editing(r) {
        return Err("a click does not type it".into());
    }
    r.key(Key::Escape);
    r.frames(2);
    if editing(r) || value(r, path) != was || r.steps() != steps {
        return Err(format!("Esc: typing {}, {was:?} became {:?}, {} steps", editing(r), value(r, path), r.steps() - steps));
    }
    Ok("")
}
/// Kinds of controls that show a value, and those of numbers. (Of the handles, `Role::Key`, a keyframe, a point and a band are objects: they are opened.)
const SHOWN: [Role; 5] = [Role::Slider, Role::Knob, Role::Fader, Role::Wheel, Role::Key];
/// Of each kind in a place, so many are tried.
const EACH: usize = 6;
#[test]
fn a_double_click_puts_back_what_shows_a_value_and_a_click_types_its_number() {
    let only = std::env::var("VB").unwrap_or_default();
    let mut all = places();
    // every tab of the bays of the Color page: wheels, bars, ranges and curves stand in them
    let color = all.iter().find(|p| p.name == "color").cloned().expect("color");
    let tabs: Vec<String> = Rig::new(&color).h.tree().nodes.iter().filter(|n| n.role == Role::Tab && n.path.starts_with("color/") && n.path.contains("/tabs/")).map(|n| n.path.clone()).collect();
    assert!(tabs.len() > 6, "{tabs:?}");
    for t in tabs {
        all.push(Place { name: format!("color, {t}"), script: Box::leak(format!("click {t}\nwait 0.3").into_boxed_str()), ..color.clone() });
    }
    // keyframes in their graph, where they are pulled up and down
    let keys = all.iter().find(|p| p.name == "keyframes").cloned().expect("keyframes");
    for g in ["rotation", "opacity"] {
        let script = format!("command panel.keyframes\nwait 0.3\nclick edit/keyframes/body/keys/rows/graph.clip:11.{g}\nwait 0.3");
        all.push(Place { name: format!("keyframes, graph of {g}"), script: Box::leak(script.into_boxed_str()), ..keys.clone() });
    }
    let all: Vec<Place> = all.into_iter().filter(|p| p.name.contains(&only)).collect();
    let done = Mutex::new(BTreeSet::new());
    let next = AtomicUsize::new(0);
    let out = Mutex::new((BTreeMap::<String, usize>::new(), BTreeMap::<&str, Vec<String>>::new(), vec![]));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2)) {
            s.spawn(|| {
                while let Some(pl) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut r = Rig::new(pl);
                    if r.h.ui.any_popup() {
                        continue;
                    }
                    let tree: Vec<Seen> = r.h.tree().nodes.to_vec();
                    let able = |n: &&Seen| !n.flags.has(Flags::UNAVAILABLE) && n.visible.w > 0.0 && !n.path.contains("/timeline/");
                    let mut per: BTreeMap<String, usize> = BTreeMap::new();
                    let mut want = vec![];
                    for n in tree.iter().filter(able) {
                        let kind = if object(n) && n.reset {
                            "Object".into()
                        } else if SHOWN.contains(&n.role) && n.reset {
                            format!("{:?}", n.role)
                        } else if n.role == Role::Number && n.path.contains("/inspector/") {
                            "Number".into()
                        } else {
                            continue;
                        };
                        let k = per.entry(kind.clone()).or_default();
                        // (a keyframe of a lane and the same one in its graph are two controls)
                        let of = if kind == "Key" || kind == "Object" { pl.name.clone() } else { pl.page.id().to_string() };
                        if *k < EACH && done.lock().unwrap().insert(format!("{of}|{}", n.path)) {
                            *k += 1;
                            want.push((kind, n.path.clone()));
                        }
                    }
                    for (kind, path) in want {
                        if r.find(&path).is_none() || r.h.ui.any_popup() || r.sh.s.page != pl.page {
                            r = Rig::new(pl);
                        }
                        let o = match kind.as_str() {
                            // put back as the control beside it is, then typed
                            "Number" => one(&mut r, &path).and_then(|why| if why.is_empty() { number(&mut r, &path) } else { Ok(why) }),
                            "Object" => opened(&mut r, &path),
                            _ => one(&mut r, &path),
                        };
                        let mut x = out.lock().unwrap();
                        match o {
                            Ok("") => *x.0.entry(kind).or_default() += 1,
                            Ok(why) => x.1.entry(why).or_default().push(format!("{}: {kind} {path}", pl.name)),
                            Err(e) => x.2.push(format!("{}: {kind} {path}: {e}", pl.name)),
                        }
                    }
                }
            });
        }
    });
    let (tried, not, bad) = out.into_inner().unwrap();
    println!("tried: {tried:?}");
    for (why, v) in &not {
        println!("{why}: {}, such as {:?}", v.len(), &v[..v.len().min(8)]);
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
    if only.is_empty() {
        // every kind was tried somewhere
        for k in ["Slider", "Knob", "Fader", "Wheel", "Key", "Object", "Number"] {
            assert!(tried.get(k).is_some_and(|n| *n > 0), "{k} was never tried: {tried:?}");
        }
    }
}
/// A keyframe is an object (I-2): a double-click on it, in its lane, opens it, its value for typing (GT-2), and changes nothing; `R` puts it back.
#[test]
fn a_keyframe_is_opened_by_a_double_click() {
    let pl = places().into_iter().find(|p| p.name == "keyframes").expect("keyframes");
    let mut r = Rig::new(&pl);
    r.sh.s.app.call(&pn_commands::Ctx::none(), "keyframe", serde_json::json!({"op": "edit", "edits": [{"target": "clip:11", "param": "rotation", "at": 2, "v": 30}]})).unwrap();
    r.frames(4);
    let path = "edit/keyframes/body/keys/rows/clip:11.rotation@50";
    let n = seen(&mut r, path).unwrap_or_else(|| panic!("{}", r.h.dump()));
    assert_eq!(n.value, "30.000");
    let steps = r.steps();
    twice(&mut r, n.center());
    assert!(editing(&r), "its value is open for typing: {}", r.last());
    assert_eq!(value(&r, path).as_deref(), Some("30.000"), "{}", r.last());
    assert_eq!(r.steps(), steps, "nothing is changed");
    r.key(Key::Escape);
    r.frames(2);
    // what puts it back is R
    let Some(n) = seen(&mut r, path) else { panic!("{}", r.h.dump()) };
    r.press(n.center());
    r.key(Key::Char('r'));
    r.frames(2);
    assert_eq!(value(&r, path).as_deref(), Some("0.000"), "{}", r.last());
    assert_eq!(r.steps(), steps + 1);
}
/// A handle in the picture is put back by a double-click; what it changes is typed where the Inspector shows it, after a click on the number.
#[test]
fn a_handle_is_put_back_and_its_numbers_are_typed_in_the_inspector() {
    let pl = places().into_iter().find(|p| p.name == "clip").expect("clip");
    let mut r = Rig::new(&pl);
    let zoom = |r: &Rig| {
        let s = pn_model::schemas::clip_video();
        r.sh.s.app.project().active().unwrap().clip(11).unwrap().video.get(s, s.find("zoom").unwrap(), pn_base::Time::from_secs(2.5))
    };
    let def = zoom(&r);
    r.sh.s.app.call(&pn_commands::Ctx::none(), "param_set", serde_json::json!({"target": "clip:11", "values": {"zoom": [0.5, 0.5]}})).unwrap();
    r.frames(6);
    assert_ne!(zoom(&r), def);
    let corner = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/transform/topLeft")).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    let steps = r.steps();
    twice(&mut r, corner.center());
    assert!(!editing(&r), "a double-click does not type it");
    assert_eq!(zoom(&r), def, "{}", r.last());
    assert_eq!(r.steps(), steps + 1);
    // the numbers behind it: those of the Inspector, typed after a click
    let row = r.h.tree().nodes.iter().find(|n| n.role == Role::Group && n.reset && n.addr == "clip:11.zoom").map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let x = r.h.tree().nodes.iter().find(|n| n.role == Role::Number && n.path.starts_with(&format!("{row}/"))).cloned().expect("a number");
    let Some(x) = seen(&mut r, &x.path) else { panic!("{}", x.path) };
    r.press(x.center());
    r.frames(2);
    assert!(editing(&r), "a click types it");
    let Rig { sh, h, .. } = &mut r;
    h.run("key cmd+a\ntype 50\nkey enter", &mut |ui| sh.ui(ui)).unwrap();
    r.frames(4);
    let z = zoom(&r);
    assert!((z[0] - 0.5).abs() < 1e-3 || (z[0] - 50.0).abs() < 1e-3, "{z:?}");
}
