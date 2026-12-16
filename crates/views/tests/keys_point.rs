//! ui-accessibility, "full keyboard operation": the pointer by keys (`⌃P`) comes to every control that the pointer comes to, on every page, and does there
//! what a pointer does: an outline drawn with the pen, a point set on a curve anywhere, a colour picked in the picture. Nothing but keys is pressed.
mod reach;
use pn_ui::prelude::*;
use pn_views::{Obj, Page};
use reach::{Rig, stops};
use std::collections::BTreeSet;

/// The keys that bring the pointer by keys to a place: ⌘ arrows go 64 points, plain ones 8, ⇧ ones 1.
fn go(r: &mut Rig, to: Vec2) {
    let at = r.h.ui.key_pointer().expect("the pointer by keys is on");
    let mut keys = vec![];
    for (d, neg, pos) in [(to.x - at.x, "left", "right"), (to.y - at.y, "up", "down")] {
        let dir = if d < 0.0 { neg } else { pos };
        let mut left = d.abs().round();
        for (step, m) in [(64.0, "cmd+"), (8.0, ""), (1.0, "shift+")] {
            let n = (left / step).floor();
            left -= n * step;
            keys.extend((0..n as usize).map(|_| format!("key {m}{dir}")));
        }
    }
    if !keys.is_empty() {
        r.run(&keys.join("\n"));
    }
}
fn on(r: &mut Rig) {
    if r.h.ui.key_pointer().is_none() {
        r.run("key ctrl+p");
    }
    assert!(r.h.ui.key_pointer().is_some(), "⌃P begins it");
}
/// What the pointer is over: the controls that say they are hovered.
fn hovered(r: &Rig) -> BTreeSet<String> {
    r.h.tree().nodes.iter().filter(|n| n.flags.has(Flags::HOVERED) && n.path != "key-pointer").map(|n| n.path.clone()).collect()
}
fn acts(n: &Node) -> bool {
    pn_ui::core::control::is_control(n.role) && !n.flags.has(Flags::UNAVAILABLE) && n.visible.w > 2.0 && n.visible.h > 2.0
}
/// Wherever the pointer comes to a control, the pointer by keys comes to it too, and the same things are under it.
#[test]
fn the_pointer_by_keys_comes_where_the_pointer_comes() {
    let mut r = Rig::new(Lang::En);
    let (mut tried, mut bad) = (0, vec![]);
    for (page, album) in stops::stops() {
        r.stop(page, album);
        let all: Vec<Node> = r.h.tree().nodes.iter().filter(|n| acts(n) && n.path != "key-pointer").cloned().collect();
        let every = (all.len() / 24).max(1);
        for n in all.iter().step_by(every) {
            let c = n.visible.center();
            on(&mut r);
            go(&mut r, c);
            let at = r.h.ui.key_pointer().unwrap();
            if (at - c).len() > 0.75 {
                bad.push(format!("{}: {} is at {at:?}, not {c:?}", stops::name(page, album), n.path));
                continue;
            }
            r.step();
            let by_keys = hovered(&r);
            r.run("key escape");
            r.run(&format!("mouse {} {}", at.x + 1.0, at.y));
            r.run(&format!("mouse {} {}", at.x, at.y));
            r.step();
            let by_hand = hovered(&r);
            if by_keys != by_hand {
                bad.push(format!("{}: {}: by keys {by_keys:?}, by hand {by_hand:?}", stops::name(page, album), n.path));
            }
            tried += 1;
        }
    }
    assert!(tried > 100, "{tried}");
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}
/// The pointer by keys sets a point on a curve where there is none of the line (⌥ Return), and draws an outline with the pen.
#[test]
fn what_only_a_pointer_did_is_done_by_keys() {
    let mut r = Rig::new(Lang::En);
    // a point of a curve, anywhere
    r.page(Page::Color);
    let c = r.clip(0);
    r.sh.s.click(Obj::Clip(c), None);
    r.settle();
    let tab = r.h.tree().nodes.iter().find(|n| n.role == Role::Tab && n.path.ends_with("/tabs/curves")).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    on(&mut r);
    go(&mut r, tab.visible.center());
    r.run("key enter");
    r.settle();
    let curve = r.h.tree().nodes.iter().find(|n| n.role == Role::Curve && n.visible.w > 60.0).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    let points = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.starts_with(&format!("{}/", curve.path))).count();
    let before = points(&r);
    let b = curve.visible;
    on(&mut r);
    go(&mut r, vec2(b.x + b.w * 0.3, b.y + b.h * 0.25));
    r.run("key alt+enter");
    r.settle();
    assert_eq!(points(&r), before + 1, "{}", r.h.dump());
    r.run("key escape");
    // an outline drawn with the pen: the palette begins it, Return sets each corner, Return on the first one closes it
    r.page(Page::Edit);
    r.sh.s.click(Obj::Clip(c), None);
    r.settle();
    r.run("key cmd+k\ntype Draw a mask\nkey enter");
    r.settle();
    assert!(r.sh.s.viewer.pen.is_some(), "the pen is drawing");
    let pic = r.h.tree().nodes.iter().filter(|n| n.path.contains("viewer/") && n.path.ends_with("/program")).cloned().next();
    let pic = pic.unwrap_or_else(|| panic!("{:?}", r.h.tree().nodes.iter().filter(|n| n.path.contains("viewer") && n.visible.w > 200.0).map(|n| n.path.clone()).collect::<Vec<_>>()));
    let m = pic.visible.center();
    let steps = r.sh.s.app.engine.doc.position().0;
    on(&mut r);
    for p in [m - vec2(40.0, 40.0), m + vec2(40.0, -40.0), m + vec2(40.0, 40.0), m - vec2(40.0, -40.0), m - vec2(40.0, 40.0)] {
        go(&mut r, p);
        r.run("key enter");
    }
    r.settle();
    assert!(r.sh.s.viewer.pen.is_none(), "the first point closes it");
    assert_eq!(r.sh.s.app.engine.doc.position().0, steps + 1, "one step");
    r.run("key escape");
}
/// A colour picked in the picture: the Pick button of the qualifier and then the picture, each by the pointer by keys and Return.
#[test]
fn a_colour_is_picked_in_the_picture_by_keys() {
    let mut r = Rig::new(Lang::En);
    r.page(Page::Color);
    let c = r.clip(0);
    r.sh.s.click(Obj::Clip(c), None);
    r.settle();
    let press = |r: &mut Rig, n: &Node| {
        on(r);
        go(r, n.visible.center());
        r.run("key enter");
        r.settle();
    };
    let tab = r.h.tree().nodes.iter().find(|n| n.role == Role::Tab && n.path.ends_with("/tabs/qualifier")).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    press(&mut r, &tab);
    let pick = r.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.path.ends_with("qualifier/desk.pick")).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    press(&mut r, &pick);
    let pic = r.h.tree().nodes.iter().find(|n| n.path.contains("viewer/") && n.path.ends_with("/program")).cloned().expect("the picture");
    let hue = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.role == Role::Group && n.path.contains("qualifier/qualifier/qual_")).map(|n| format!("{} {}", n.path, n.value)).collect::<Vec<_>>();
    let (steps, was) = (r.sh.s.app.engine.doc.position().0, hue(&r));
    press(&mut r, &pic);
    assert_eq!(r.sh.s.app.engine.doc.position().0, steps + 1, "the colour is picked: {}", r.h.ui.hint());
    assert!(!was.is_empty() && hue(&r) != was, "the ranges are those of the picture: {was:?}, {:?}", hue(&r));
    r.run("key escape");
}
