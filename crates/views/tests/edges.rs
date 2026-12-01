//! Handles at the edge of a panel, beside a splitter (G-74: areas of neighbours do not overlap): every point of them presses them, and the
//! splitter keeps what is left of its own.
use places::{Rig, down, places, up};
use pn_base::{Vec2, vec2};

mod places;

/// Press at a point, go `dx` sideways, let go.
fn drag(r: &mut Rig, p: Vec2, dx: f32) {
    let m = r.mv(p);
    r.frame(vec![m]);
    r.frame(vec![down(p)]);
    for k in 1..=4 {
        let m = r.mv(p + vec2(dx * k as f32 / 4.0, 0.0));
        r.frame(vec![m]);
    }
    r.frame(vec![up(p + vec2(dx, 0.0))]);
    r.frames(3);
}
/// What the splitters of the page give: the widths of the panels.
fn panels(r: &Rig) -> Vec<(String, f32)> {
    r.h.tree().nodes.iter().filter(|n| n.path.ends_with("/panel")).map(|n| (n.path.clone(), n.rect.w)).collect()
}
#[test]
fn every_point_of_a_handle_presses_it() {
    let mut pressed = 0;
    for (page, path, split, dx) in [
        ("color", "color/overview/start", "color/color.stage/split.0", 40.0),
        ("audio", "audio/timeline/overview/end", "audio/audio.main/split.0", -40.0),
    ] {
        for size in [format!("{page} 1280"), format!("{page} 1728"), page.to_string()] {
            let pl = places().into_iter().find(|p| p.name == size).unwrap();
            // whole points across, and the first, a middle and the last point down
            for k in 0..5 {
                for down in [0.5, 9.0, 17.5] {
                    let mut r = Rig::new(&pl);
                    let h = r.find(path).unwrap_or_else(|| panic!("{size}: no {path}")).rect;
                    assert_eq!((h.w, h.h), (5.0, 18.0), "{size}");
                    let grip = r.find(split).unwrap().rect;
                    assert!(h.x - grip.r() < 0.5 || grip.x - h.r() < 0.5, "{size}: it stands beside the splitter: {h:?} {grip:?}");
                    let (scale, before) = (r.sh.s.tl.scale, panels(&r));
                    drag(&mut r, vec2(h.x + k as f32 + 0.5, h.y + down), dx);
                    assert!(r.sh.s.tl.scale > scale * 1.01, "{size}: point {k}, {down} of {path} does not zoom");
                    assert_eq!(panels(&r), before, "{size}: point {k}, {down} of {path} moves a splitter");
                    pressed += 1;
                }
            }
            // the splitter: its gutter beside the handle, the panel on the other side, and above the handle all of it
            let h = Rig::new(&pl).find(path).unwrap().rect;
            let g = Rig::new(&pl).find(split).unwrap().rect;
            let out = if dx > 0.0 { -1.0 } else { 1.0 };
            for p in [
                vec2(g.cx(), h.cy()),
                vec2(g.cx() + out * 2.0, h.cy()),
                vec2(g.cx() - out * 2.0, h.y - 30.0),
                vec2(g.cx() + out * 2.0, h.y - 30.0),
            ] {
                // one way or the other: a panel may have its least width already
                let moved = [30.0, -30.0].into_iter().any(|by| {
                    let mut r = Rig::new(&pl);
                    let (scale, before) = (r.sh.s.tl.scale, panels(&r));
                    drag(&mut r, p, by);
                    // (a view that shows everything goes on to do so: the scale follows the width)
                    assert!((r.sh.s.tl.scale / scale - 1.0).abs() < 0.1, "{size}: {p:?} of {split} zooms");
                    panels(&r) != before
                });
                assert!(moved, "{size}: {p:?} of {split} moves nothing");
            }
        }
    }
    assert_eq!(pressed, 2 * 3 * 5 * 3);
}
/// What an agent names by its path is the handle itself.
#[test]
fn a_handle_is_not_covered() {
    for (size, path) in [("color 1728", "color/overview/start"), ("color 1728", "color/overview/end"), ("audio 1728", "audio/timeline/overview/end")] {
        let r = Rig::new(&places().into_iter().find(|p| p.name == size).unwrap());
        let n = r.find(path).unwrap();
        assert_eq!(r.h.ui.covered(n.id), None, "{path}");
    }
}

/// What lies outside of the timeline is not eaten first: the end of the visible range goes with the hand from the first point on, also where everything
/// is shown (G-19).
#[test]
fn the_ends_of_the_overview_follow_the_hand() {
    for page in ["edit 1728", "edit 1280"] {
        let pl = places().into_iter().find(|p| p.name == page).unwrap_or_else(|| panic!("{page}: {:?}", places().iter().map(|p| p.name.clone()).collect::<Vec<_>>()));
        for (end, by) in [("end", -40.0), ("end", -200.0), ("start", 30.0), ("start", 160.0)] {
            let mut r = Rig::new(&pl);
            r.h.ui.run("view.fit");
            r.frames(4);
            let path = format!("edit/timeline/overview/{end}");
            let h = r.find(&path).unwrap_or_else(|| panic!("{page}: no {path}")).rect;
            drag(&mut r, vec2(h.cx(), h.cy()), by);
            let to = r.find(&path).unwrap().rect;
            assert!((to.x - h.x - by).abs() < 3.0, "{page}: {end} pulled {by}: went {}", to.x - h.x);
        }
    }
}
