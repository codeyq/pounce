//! A colour picked before the picture of the node is there (a short press right after the Pick button, a key): it is picked when that comes, as if it had been
//! pressed then. Before, the press was lost: the hint said for one pass that the picture is being prepared, and the eyedropper was put away.
mod reach;
use pn_base::fault;
use pn_ui::prelude::*;
use pn_views::{Obj, Page};
use reach::Rig;
use std::sync::Mutex;

/// The tests take turns: what comes late is armed for the whole program.
static TURN: Mutex<()> = Mutex::new(());
const LATE: &str = "desk.input.late";

fn armed(r: &mut Rig) -> Node {
    r.page(Page::Color);
    let c = r.clip(0);
    r.sh.s.click(Obj::Clip(c), None);
    r.settle();
    let tab = r.h.tree().nodes.iter().find(|n| n.role == Role::Tab && n.path.ends_with("/tabs/qualifier")).map(|n| n.path.clone()).expect("the qualifier");
    r.run(&format!("click {tab}"));
    r.settle();
    let pick = r.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.path.ends_with("qualifier/desk.pick")).map(|n| n.path.clone()).expect("Pick");
    r.run(&format!("click {pick}"));
    r.settle();
    assert!(r.sh.s.pick.armed.is_some());
    r.h.tree().nodes.iter().find(|n| n.path.contains("viewer/") && n.path.ends_with("/program")).cloned().expect("the picture")
}
fn steps(r: &Rig) -> usize {
    r.sh.s.app.engine.doc.position().0
}
fn ranges(r: &Rig) -> Vec<String> {
    r.h.tree().nodes.iter().filter(|n| n.role == Role::Group && n.path.contains("qualifier/qualifier/qual_")).map(|n| format!("{} {}", n.path, n.value)).collect()
}
#[test]
fn a_press_before_the_picture_is_there_picks_when_it_comes() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = Rig::new(Lang::En);
    let pic = armed(&mut r);
    let (n, was, m) = (steps(&r), ranges(&r), pic.visible.center());
    r.run(&format!("mouse {} {}", m.x, m.y));
    fault::arm(LATE, 12);
    r.run(&format!("down {} {}\nup {} {}", m.x, m.y, m.x, m.y));
    assert!(fault::left(LATE) > 0 && steps(&r) == n, "nothing to pick from yet: {} left", fault::left(LATE));
    assert!(r.h.ui.hint().contains("being prepared"), "{}", r.h.ui.hint());
    for _ in 0..20 {
        r.step();
    }
    r.settle();
    assert_eq!(fault::left(LATE), 0);
    assert_eq!(steps(&r), n + 1, "one step, when the picture has come");
    assert!(ranges(&r) != was && r.sh.s.pick.armed.is_none(), "{:?}", ranges(&r));
    for _ in 0..8 {
        r.step();
    }
    assert_eq!(steps(&r), n + 1, "once");
}
#[test]
fn a_press_that_waits_is_taken_back_by_esc_and_by_another_clip() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    for how in ["esc", "another"] {
        let mut r = Rig::new(Lang::En);
        let pic = armed(&mut r);
        let (n, m) = (steps(&r), pic.visible.center());
        r.run(&format!("mouse {} {}", m.x, m.y));
        fault::arm(LATE, 12);
        r.run(&format!("down {} {}\nup {} {}", m.x, m.y, m.x, m.y));
        assert_eq!(steps(&r), n);
        match how {
            "esc" => r.run("key escape"),
            _ => {
                let c = r.clip(1);
                r.sh.s.click(Obj::Clip(c), None)
            }
        }
        for _ in 0..24 {
            r.step();
        }
        r.settle();
        fault::arm(LATE, 0);
        assert_eq!(steps(&r), n, "{how}: nothing is picked any more");
        assert!(how != "esc" || !r.sh.s.sel.is_empty(), "Esc took the pick back and nothing else");
    }
}
/// The same of a curve: a point at the value that was pressed.
#[test]
fn a_point_of_a_curve_is_picked_when_the_picture_comes() {
    let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = Rig::new(Lang::En);
    armed(&mut r);
    r.run("key escape");
    let path = |r: &Rig, end: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(end) && n.visible.w > 2.0).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {end}"));
    let tab = path(&r, "/tabs/curves");
    r.run(&format!("click {tab}"));
    r.settle();
    let pick = path(&r, "curves/desk.pick");
    r.run(&format!("click {pick}"));
    r.settle();
    let m = r.h.tree().nodes.iter().find(|n| n.path.contains("viewer/") && n.path.ends_with("/program")).map(|n| n.visible.center()).expect("the picture");
    let points = |r: &Rig| r.sh.s.target_node().map(|(_, n)| n).and_then(|n| r.sh.s.target_clip().and_then(|c| c.grade.as_ref().and_then(|g| g.nodes.iter().find(|x| x.id == n).map(|x| x.curves.y.len())))).unwrap_or(0);
    let (n, was) = (steps(&r), points(&r));
    r.run(&format!("mouse {} {}", m.x, m.y));
    fault::arm(LATE, 12);
    r.run(&format!("down {} {}\nup {} {}", m.x, m.y, m.x, m.y));
    assert_eq!((steps(&r), points(&r)), (n, was));
    for _ in 0..20 {
        r.step();
    }
    r.settle();
    assert_eq!(steps(&r), n + 1);
    assert!(points(&r) > was, "{} points", points(&r));
}
