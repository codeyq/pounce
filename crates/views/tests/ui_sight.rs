//! Contrast, reduced motion, large text (ui-accessibility; 8.1 to 8.3).
mod reach;
use pn_ui::prelude::*;
use pn_ui::theme::{Theme, ThemeOpts};
use pn_views::prefs::SCALES;
use pn_views::{Obj, Page};
use reach::{H, Rig, W};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// Everything that can be read is read: on every page, with nothing and with a clip chosen, every section open, the viewer's overlays, in both languages (the
/// audit looks at both), with the usual and with increased contrast.
#[test]
fn texts_have_their_contrast() {
    let mut bad = BTreeSet::new();
    let mut texts = 0;
    for contrast in [2u8, 1] {
        let mut r = Rig::new(Lang::En);
        let p = pn_views::prefs::Prefs { contrast, ..r.sh.s.prefs.clone() };
        r.sh.s.set_prefs(p);
        r.settle();
        for (page, album) in reach::stops::stops() {
            r.stop(page, album);
            for clip in [false, true] {
                r.none();
                if clip {
                    let o = Obj::Clip(r.clip(0));
                    r.sh.s.click(o, None);
                    r.settle();
                    for k in pn_views::inspector::grid::known(&mut r.h.ui) {
                        r.h.ui.persist.set_bool(&format!("section/{k}"), true);
                    }
                    r.settle();
                }
                let Rig { sh, h, .. } = &mut r;
                texts += h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).iter().filter(|t| t.visible.w > 1.0).count();
                for v in h.consistency_audit(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().filter(|v| v.rule == "8.1" || v.rule == "2.15") {
                    bad.insert(format!("{} (increased: {}) {v}", reach::stops::name(page, album), contrast == 1));
                }
            }
        }
    }
    assert!(texts > 2000, "{texts}");
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.into_iter().take(60).collect::<Vec<_>>().join("\n"));
}
/// Every level of text on every surface that carries it, and what stands for a state, in every variant of the theme.
#[test]
fn every_level_on_every_surface() {
    for k in 0..4 {
        let o = ThemeOpts { neutral: k & 1 != 0, contrast: k & 2 != 0, inactive: false, light: false };
        let t = Theme::get(o);
        let plain = [t.bg_scope, t.bg_app, t.bg_well, t.bg_pressed, t.bg_lane, t.bg_panel, t.bg_stripe, t.bg_header, t.bg_popover, t.bg_raised];
        // (on these each is drawn one level brighter)
        let raised = [t.bg_sel_dim, t.bg_hover, t.bg_sel, t.bg_on];
        let at_least = |what: &str, a: Color, b: Color, need: f32| assert!(a.contrast(b) >= need - 0.05, "{o:?}: {what}: {} on {} is {:.2}, at least {need}", a.to_hex(), b.to_hex(), a.contrast(b));
        for (name, c, need) in [("text.1", t.text_1, 4.5), ("text.2", t.text_2, 4.5), ("text.3", t.text_3, 4.5), ("text.4", t.text_4, 3.0)] {
            for s in plain {
                at_least(name, c, s, need);
            }
            for s in raised {
                at_least(name, t.promote(c), s, need);
            }
        }
        for (what, c) in [("warning", t.warn), ("error", t.err), ("ok", t.ok), ("info", t.info)] {
            at_least(what, c, t.bg_panel, 4.5);
        }
        at_least("a glyph that is engaged", t.accent, t.bg_on, 5.9);
        for s in [t.bg_panel, t.bg_well, t.bg_raised, t.bg_header, t.bg_popover] {
            at_least("the ring of the keyboard", t.accent, s, 3.0);
        }
        at_least("text on an accent fill", t.text_inv, t.accent, 4.5);
        at_least("text on a chosen name", t.text_inv, t.sel_fill, 4.5);
        at_least("a chosen clip", t.sel_edge, t.bg_lane, 3.0);
        if o.contrast {
            for s in [t.bg_panel, t.bg_app, t.bg_well] {
                at_least("the outline of a control at rest", t.line_firm, s, 3.0);
                at_least("a line that is pulled", t.line_strong, s, 4.5);
            }
            let usual = Theme::get(ThemeOpts { contrast: false, ..o });
            for (a, b) in [(t.text_3, usual.text_3), (t.text_4, usual.text_4), (t.line_soft, usual.line_soft), (t.line_firm, usual.line_firm)] {
                assert!(a.contrast(t.bg_panel) > b.contrast(t.bg_panel), "{o:?}");
            }
        }
    }
}
/// The setting says it, else the system; off is off, whatever the system says. The ring of the keyboard is wider with it.
#[test]
fn contrast_is_what_was_chosen() {
    let mut r = Rig::new(Lang::En);
    r.page(Page::Edit);
    let usual = Theme::get(ThemeOpts::default());
    let on = |r: &Rig| r.h.ui.theme.text_3 != usual.text_3;
    for (setting, system, want) in [(0u8, false, false), (0, true, true), (1, false, true), (1, true, true), (2, false, false), (2, true, false)] {
        r.h.platform().contrast = system;
        let p = pn_views::prefs::Prefs { contrast: setting, ..r.sh.s.prefs.clone() };
        r.sh.s.set_prefs(p);
        r.settle();
        assert_eq!(on(&r), want, "the setting {setting}, the system {system}");
        // as wide as 8.1 says
        let n = r.h.tree().find("edit/viewer/transport/play.toggle").unwrap().clone();
        r.h.ui.set_focus(n.id, true);
        r.run("mouse 0 0");
        r.settle();
        let (w, _) = r.h.pixel_size();
        let px = r.h.pixels().unwrap();
        let a = r.h.ui.theme.accent;
        let is = |x: f32, y: f32| {
            let p = &px[(y as usize * w as usize + x as usize) * 4..][..3];
            [a.r, a.g, a.b].iter().zip(p).all(|(a, b)| (a * 255.0 - *b as f32).abs() < 60.0)
        };
        let wide = (0..8).filter(|d| is(n.rect.cx(), n.rect.y - *d as f32)).count();
        assert!(if want { wide >= 2 } else { wide <= 2 && wide > 0 }, "the setting {setting}, the system {system}: a ring of {wide}");
        r.none();
    }
}
/// What is drawn, without what plays by itself.
fn picture(r: &mut Rig) -> Vec<u8> {
    r.h.pixels().unwrap()
}
/// So many pixels of two pictures are not alike.
fn unlike(a: &[u8], b: &[u8]) -> usize {
    a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 8)).count()
}
/// More than this is no number in a bar that has changed.
const FEW: usize = 400;
/// The window is at rest: the picture of the viewer is there in full (with a full machine that takes seconds), and for longer than anything in the window lasts by itself nothing has changed. (The line
/// "3 clips offline" has its colour for two seconds of the window's time and is as the panel then: where that fell between two pictures of a movement, it was taken for one.)
fn at_rest(r: &mut Rig) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        let was = picture(r);
        let from = r.h.ui.time();
        while r.h.ui.time() - from < 2.5 {
            r.step();
        }
        let whole = r.sh.s.app.engine.playback.current().is_some_and(|c| c.complete) && !r.sh.s.viewer.draft;
        if whole && unlike(&was, &picture(r)) <= FEW {
            return;
        }
        assert!(std::time::Instant::now() < end, "the window never rests (the picture is there: {whole})");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
/// What opens, closes, scrolls and moves, as scripts: (name, what is done before, what is done).
const MOVES: [(&str, &str, &str); 7] = [
    ("a menu", "", "rclick edit/timeline/V1/header"),
    ("the palette", "", "key cmd+k"),
    ("a popover", "", "click edit/viewer/overlays"),
    ("a popover closes", "click edit/viewer/overlays", "key escape"),
    ("the palette closes", "key cmd+k", "key escape"),
    ("a list", "", "click edit/viewer/zoom"),
    ("the end of a list", "", "click edit/inspector/body"),
];
/// With reduced motion what is done is there at once: menus, popovers, the palette, scrolling to something. Without, it moves (which shows that this can fail).
#[test]
fn reduced_motion_moves_nothing() {
    let mut moved: BTreeMap<bool, Vec<&str>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for still in [true, false] {
        for (what, before, now) in MOVES {
            let mut r = Rig::new(Lang::En);
            r.h.ui.opts.reduced_motion = Some(still);
            let p = pn_views::prefs::Prefs { reduce_motion: if still { 1 } else { 2 }, ..r.sh.s.prefs.clone() };
            r.sh.s.set_prefs(p);
            r.page(Page::Edit);
            r.none();
            let path = now.split(' ').nth(1).unwrap_or("");
            if path.contains('/') && r.h.tree().find(path).is_none() {
                continue;
            }
            if !before.is_empty() {
                r.run(before);
                r.settle();
            }
            // (what comes or goes by itself is there or gone before it is done)
            at_rest(&mut r);
            r.run(now);
            let at = picture(&mut r);
            r.settle();
            r.settle();
            let after = picture(&mut r);
            seen.insert(what);
            if unlike(&at, &after) > FEW {
                moved.entry(still).or_default().push(what);
            }
        }
        // to what the keyboard comes to out of view
        let mut r = Rig::new(Lang::En);
        let p = pn_views::prefs::Prefs { reduce_motion: if still { 1 } else { 2 }, ..r.sh.s.prefs.clone() };
        r.sh.s.set_prefs(p);
        r.page(Page::Edit);
        r.none();
        let o = Obj::Clip(r.clip(0));
        r.sh.s.click(o, None);
        r.settle();
        let first = r.h.tree().nodes.iter().find(|n| n.path.starts_with("edit/inspector/body/") && n.role == Role::Slider && n.visible.w > 0.0).unwrap().id;
        r.h.ui.set_focus(first, true);
        r.settle();
        for _ in 0..40 {
            let was = r.h.tree().nodes.iter().find(|n| n.path.starts_with("edit/inspector/body/") && n.role == Role::Slider).map(|n| n.rect.y);
            r.run("key tab");
            let y = |r: &Rig| r.focused().map(|n| n.rect.y);
            let one = y(&r);
            r.settle();
            let end = y(&r);
            let now = r.h.tree().nodes.iter().find(|n| n.path.starts_with("edit/inspector/body/") && n.role == Role::Slider).map(|n| n.rect.y);
            if was != now {
                seen.insert("scrolling");
                if one != end {
                    moved.entry(still).or_default().push("scrolling");
                    break;
                }
            }
        }
    }
    assert!(seen.contains("scrolling") && seen.len() >= 5, "{seen:?}");
    assert!(!moved.contains_key(&true), "with reduced motion these move: {:?}", moved[&true]);
    assert!(moved.get(&false).is_some_and(|v| v.contains(&"scrolling") && v.len() >= 2), "without it only these do: {moved:?}");
}
/// The caret does not blink with it.
#[test]
fn the_caret_stands_still() {
    for still in [true, false] {
        let mut r = Rig::new(Lang::En);
        let p = pn_views::prefs::Prefs { reduce_motion: if still { 1 } else { 2 }, ..r.sh.s.prefs.clone() };
        r.sh.s.set_prefs(p);
        r.page(Page::Edit);
        r.none();
        r.run("key cmd+k\ntype zoom\nwait 1");
        let mut pictures = BTreeSet::new();
        for _ in 0..8 {
            let Rig { sh, h, .. } = &mut r;
            for _ in 0..8 {
                h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            }
            let px = picture(&mut r);
            // (the line that is typed into)
            let w = r.h.pixel_size().0 as usize;
            let f = r.focused().expect("the palette is typed into").rect;
            let row: Vec<u8> = (f.y as usize..f.b() as usize).flat_map(|y| px[(y * w + f.x as usize) * 4..(y * w + f.r() as usize) * 4].to_vec()).collect();
            pictures.insert(row);
        }
        assert_eq!(pictures.len() == 1, still, "reduced motion: {still}, {} pictures", pictures.len());
    }
}
fn controls(r: &Rig) -> BTreeSet<String> {
    use Role::*;
    r.h.tree().nodes.iter().filter(|n| matches!(n.role, Button | Toggle | Checkbox | Radio | Switch | Slider | Knob | Fader | Field | Number | Timecode | Dropdown | Tab | Color | Wheel) && n.rect.w > 0.0).map(|n| n.path.clone()).collect()
}
/// The interface in every size: texts are as much larger as is said, none is smaller than ten points of that size, nothing of the controls is lost, and what does not
/// fit a window cannot be chosen and says why. By keys as well (`⌥⌘=`, `⌥⌘-`).
#[test]
fn text_is_as_large_as_was_chosen() {
    let heights = |r: &mut Rig| -> BTreeMap<String, f32> {
        let Rig { sh, h, .. } = r;
        let k = h.ui.opts.scale;
        h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().filter(|t| t.visible.w > 1.0).map(|t| (t.text.clone(), t.rect.h * k)).collect()
    };
    let mut r = Rig::new(Lang::En);
    r.h.resize(2560.0, 1440.0, 2.0);
    let mut usual = None;
    for (i, k) in SCALES.iter().enumerate() {
        let p = pn_views::prefs::Prefs { ui_scale: *k, ..r.sh.s.prefs.clone() };
        r.sh.s.set_prefs(p);
        r.page(Page::Edit);
        let o = Obj::Clip(r.clip(0));
        r.sh.s.click(o, None);
        r.settle();
        // (the mark of a draft stands in the viewer until the picture is there in full, and is no control that a size takes away)
        at_rest(&mut r);
        assert_eq!(r.h.ui.opts.scale, *k);
        let h = heights(&mut r);
        let drawn = r.h.ui.draw.scale;
        assert!((drawn - 2.0 * k).abs() < 1e-3, "{drawn}");
        if *k == 1.0 {
            usual = Some((h.clone(), controls(&r)));
        }
        let Some((base, all)) = &usual else { continue };
        // the same words, in their size
        let same: Vec<(&String, f32)> = h.iter().filter_map(|(t, v)| Some((t, v / base.get(t)?))).collect();
        assert!(same.len() > 60, "{}", same.len());
        for (t, x) in &same {
            assert!((x - k).abs() < 0.06 * k, "'{t}' is {x:.2} times as large, not {k}");
        }
        // (what stands in rows comes and goes with them; a tab that has no room is in the list behind the last one)
        let now = controls(&r);
        let here = |p: &String| now.contains(p) || p.contains("/rows/") || p.rsplit_once('/').is_some_and(|x| x.0.ends_with("/tabs") && now.contains(&format!("{}/more", x.0)));
        let lost: Vec<&String> = all.iter().filter(|p| !here(p)).collect();
        assert!(lost.is_empty(), "at {k} these are gone: {lost:?}");
        // audited: nothing cut off, nothing over something else, nothing too small
        let Rig { sh, h, .. } = &mut r;
        let bad: Vec<String> = h.consistency_audit(&mut |ui: &mut Ui| sh.ui(ui)).iter().filter(|v| ["2.15", "8.1", "2.18", "G-74"].contains(&v.rule)).map(|v| v.to_string()).collect();
        assert!(bad.is_empty(), "at {k}: {bad:#?}");
        assert_eq!(SCALES.len(), 5, "{i}");
    }
    // by keys, up to what fits
    for (w, h, most) in [(1512.0, 982.0, 1.25f32), (1728.0, 1117.0, 1.25), (2560.0, 1440.0, 1.5)] {
        let mut r = Rig::new(Lang::En);
        r.h.resize(w, h, 2.0);
        r.settle();
        for _ in 0..6 {
            r.run("key alt+cmd+=");
            r.settle();
        }
        assert_eq!(r.sh.s.prefs.ui_scale, most, "{w} x {h}");
        assert!(r.h.ui.cmds.reason("ui.larger").is_some_and(|w| !w.is_empty()), "it says why there is no larger one");
        for _ in 0..6 {
            r.run("key alt+cmd+minus");
            r.settle();
        }
        assert_eq!(r.sh.s.prefs.ui_scale, SCALES[0]);
        // and what does not fit is refused where it is chosen, with the reason
        let small = pn_views::prefs::max_scale(&r.h.ui);
        assert!((small - (w / 1180.0f32).min(h / 720.0)).abs() < 1e-3, "{small}");
    }
    let _ = json!({});
    let _ = (W, H);
}
