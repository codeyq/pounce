//! What is seen, measured on pixels and on the tree: surfaces, lines on the device grid, scrollbars, columns, targets, names.
use pn_ui::core::surface;
use pn_ui::prelude::*;
use pn_ui::widgets::ListView;

struct Shot {
    px: Vec<u8>,
    w: usize,
    k: f32,
}
impl Shot {
    fn of(h: &mut Headless, k: f32) -> Shot {
        let px = h.pixels().unwrap();
        Shot { px, w: h.pixel_size().0 as usize, k }
    }
    /// Device pixel.
    fn dev(&self, x: usize, y: usize) -> Color {
        let i = (y * self.w + x) * 4;
        Color::hex((self.px[i] as u32) << 16 | (self.px[i + 1] as u32) << 8 | self.px[i + 2] as u32)
    }
    fn at(&self, x: f32, y: f32) -> Color {
        self.dev((x * self.k) as usize, (y * self.k) as usize)
    }
}
/// Controls are at least 1.12:1 and lines 1.4:1 against whatever they lie on.
#[test]
fn controls_and_lines_stand_out_on_every_surface() {
    let mut h = Headless::new(400.0, 300.0, 2.0);
    let t = h.ui.theme;
    let on = |h: &mut Headless, base: Color| {
        let mut r = vec![];
        let mut f = |ui: &mut Ui| {
            let s = ui.screen();
            ui.draw.rect(s, base);
            r = ui.on_surface(base, |ui| {
                let items = [Choice::new("a", "One"), Choice::new("b", "Two")];
                let b = Button::new("Secondary").at(rect(20.0, 20.0, 100.0, 22.0)).show(ui).rect;
                let d = Dropdown::new("Menu", &items).at(rect(20.0, 60.0, 100.0, 22.0)).show(ui, &mut 0).rect;
                let g = Segmented::new("Seg", &items).at(rect(20.0, 100.0, 100.0, 22.0)).show(ui, &mut 0).rect;
                let f = TextField::new("Field").at(rect(20.0, 140.0, 100.0, 22.0)).show(ui, &mut String::new()).rect;
                ui.draw_keycap(rect(20.0, 180.0, 16.0, 16.0), "");
                let line = ui.surface().line;
                ui.draw.hline(20.0, 220.0, 100.0, line);
                vec![b, d, rect(g.cx(), g.y, g.w * 0.5, g.h), f, rect(20.0, 180.0, 16.0, 16.0)]
            });
        };
        h.settle(0.5, &mut f);
        drop(f);
        let s = Shot::of(h, 2.0);
        let name = base.to_hex();
        for q in &r {
            // the fill or the outline
            let c = (s.at(q.x + 4.0, q.cy()).contrast(base)).max(s.at(q.cx(), q.y + 0.2).contrast(base));
            assert!(c >= surface::CONTROL - 0.005, "{q:?} on {name}: {c:.3}");
        }
        let c = s.at(60.0, 220.2).contrast(base);
        assert!(c >= surface::LINE, "line on {name}: {c:.3}");
    };
    for base in
        [t.bg_panel, t.bg_header, t.bg_stripe, t.bg_popover, t.bg_raised, t.bg_lane, t.ok_wash, t.warn_wash, t.err_wash, t.info_wash]
    {
        on(&mut h, base);
    }
}
#[test]
fn popovers_and_panels_choose_the_surface() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let t = h.ui.theme;
    let mut got = vec![];
    let mut f = |ui: &mut Ui| {
        got.clear();
        let s = ui.screen();
        Panel::new("p", "Panel").tools(|ui| assert_eq!(ui.surface().base, ui.theme.bg_header)).show(ui, s, |ui| {
            got.push(ui.surface().base);
            let id = Id::new("pop");
            ui.open_popup(id, Id::NONE);
            ui.popup(id, &PopupOpts::new(rect(10.0, 10.0, 10.0, 10.0), 100.0), |ui| got.push(ui.surface().base));
            got.push(ui.surface().base);
        });
    };
    h.settle(0.2, &mut f);
    drop(f);
    assert_eq!(got, [t.bg_panel, t.bg_popover, t.bg_panel]);
}
/// Overflow can be seen without moving the pointer, and ends with the content.
#[test]
fn overflow_always_shows_a_scrollbar() {
    for rows in [4usize, 60] {
        let mut h = Headless::new(200.0, 200.0, 2.0);
        let (mut pos, mut moved) = (0.0f64, 0);
        let mut f = |ui: &mut Ui| {
            let s = ui.screen();
            ui.draw.rect(s, ui.theme.bg_panel);
            ScrollArea::vertical("list").show(ui, rect(0.0, 0.0, 100.0, 200.0), |ui| {
                for _ in 0..rows {
                    ui.row(20.0, |_| {});
                }
            });
            moved += ui.scroller("own", rect(100.0, 0.0, 100.0, 200.0), true, rows as f64 * 20.0, 200.0, &mut pos) as i32;
        };
        h.step(0.0, &mut f);
        h.run("wait 2", &mut f).unwrap();
        let s = Shot::of(&mut h, 2.0);
        let panel = h.ui.theme.bg_panel;
        for x in [100.0, 200.0] {
            let seen = (0..200).any(|y| s.at(x - 5.0, y as f32).contrast(panel) >= surface::LINE);
            assert_eq!(seen, rows == 60, "{rows} rows at {x}");
        }
        if rows == 60 {
            h.run("down 195 10\nmouse 195 40\nmouse 195 70\nup 195 70", &mut f).unwrap();
            drop(f);
            assert!(moved > 0 && pos > 300.0, "{pos}");
        }
    }
}
/// One-point lines are one point of one color at 1x and 2x, wherever the layout puts them.
#[test]
fn ticks_stand_on_the_device_grid() {
    for k in [1.0f32, 2.0] {
        for dx in [0.0, 0.3, 0.5, 0.77] {
            let d = ParamDesc::vec4("gain", "Gain").range(0.0, 4.0).def4([1.0; 4]);
            let mut h = Headless::new(300.0, 340.0, k);
            let v = ParamVal { v: [1.01, 0.97, 1.0, 1.013], addr: "n:1.gain", ..Default::default() };
            h.settle(0.2, &mut |ui: &mut Ui| {
                let s = ui.screen();
                ui.draw.rect(s, ui.theme.bg_panel);
                ColorWheel::gain(&d).show(ui, rect(20.0 + dx, 10.0 + dx, 240.0, 300.0), &v);
            });
            let dial = h.tree().nodes.iter().find(|n| n.role == Role::Slider).expect("dial").rect;
            let s = Shot::of(&mut h, k);
            let y = ((dial.y + 8.0) * k) as usize;
            // runs of pixels that are not the well
            let (a, b) = (((dial.x + 4.0) * k) as usize, ((dial.r() - 4.0) * k) as usize);
            let well = h.ui.theme.bg_well;
            let mut run = 0;
            let mut runs = vec![];
            for x in a..b {
                if s.dev(x, y).contrast(well) > 1.05 {
                    run += 1;
                } else if run > 0 {
                    runs.push(run);
                    run = 0;
                }
            }
            assert!(runs.len() > 8, "{runs:?}");
            // the window cuts the outer ones; the mark in the middle may touch a tick
            let inner = &runs[1..runs.len() - 1];
            assert!(inner.iter().all(|r| *r == k as i32 || *r == 2 * k as i32), "at {k}x, {dx}: {runs:?}");
            assert!(inner.iter().filter(|r| **r != k as i32).count() <= 1, "at {k}x, {dx}: {runs:?}");
        }
    }
}
#[test]
fn slider_tracks_can_be_seen() {
    let d = ParamDesc::float("x", "X").range(-1.0, 1.0);
    for k in [1.0f32, 2.0] {
        let mut h = Headless::new(300.0, 60.0, k);
        let mut v = 0.0f32;
        h.settle(0.2, &mut |ui: &mut Ui| {
            let s = ui.screen();
            ui.draw.rect(s, ui.theme.bg_panel);
            ui.param(&d, &mut v);
        });
        let r = h.tree().nodes.iter().find(|n| n.role == Role::Slider).unwrap().rect;
        let s = Shot::of(&mut h, k);
        let c = s.at(r.x + 10.0, r.cy()).contrast(h.ui.theme.bg_panel);
        assert!(c >= surface::LINE, "{c}");
    }
}
/// Numbers, units and diamonds of a panel stand under each other whatever the rows are.
#[test]
fn rows_of_a_panel_share_their_columns() {
    const A: ParamDesc = ParamDesc::float("a", "Amount").range(0.0, 1.0).animatable();
    const B: ParamDesc = ParamDesc::float("b", "Angle").range(-180.0, 180.0).unit("°").animatable();
    const C: ParamDesc = ParamDesc::float("c", "Cutoff").range(20.0, 20000.0).unit("Hz").animatable();
    const D: ParamDesc = ParamDesc::bool("d", "Flip").animatable();
    const E: ParamDesc = ParamDesc::float("e", "Speed").range(0.0, 800.0).unit("%");
    let mut h = Headless::new(360.0, 300.0, 2.0);
    let mut f = |ui: &mut Ui| {
        let s = ui.screen();
        Panel::new("i", "Inspector").show(ui, s, |ui| {
            ui.gap(0.0);
            for d in [&A, &B, &C, &D, &E] {
                let addr = format!("clip:1.{}", d.id);
                ui.param_row(d, &ParamVal { v: [0.5, 0.0, 0.0, 0.0], addr: &addr, ..Default::default() });
            }
        });
    };
    h.settle(0.3, &mut f);
    let rect_of = |h: &Headless, p: &str| h.tree().find(p).unwrap_or_else(|| panic!("{p}")).rect;
    let ends: Vec<f32> = ["a", "b", "c", "e"].iter().map(|p| rect_of(&h, &format!("{p}/slider")).r()).collect();
    assert!(ends.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01), "tracks end at {ends:?}");
    let nums: Vec<f32> = ["a", "b", "c", "e"].iter().map(|p| rect_of(&h, &format!("{p}/value")).r()).collect();
    assert!(nums.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01), "numbers end at {nums:?}");
    let keys: Vec<f32> = ["a", "b", "c", "d"].iter().map(|p| rect_of(&h, &format!("{p}/key")).cx()).collect();
    assert!(keys.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01), "diamonds at {keys:?}");
    assert!((rect_of(&h, "d/value").r() - nums[0]).abs() < 8.0, "the switch stands in the column of the numbers");
    // nothing changes from frame to frame
    let before = h.dump();
    h.run("wait 0.2", &mut f).unwrap();
    assert_eq!(before, h.dump());
}
/// Small drawings, full targets (G-74).
#[test]
fn small_buttons_have_full_targets() {
    const A: ParamDesc = ParamDesc::float("a", "Amount").range(0.0, 1.0).animatable();
    let mut h = Headless::new(360.0, 200.0, 2.0);
    let mut s = String::from("text");
    let mut f = |ui: &mut Ui| {
        ui.param_row(&A, &ParamVal { addr: "clip:1.a", ..Default::default() });
        IconButton::new("more", "More").small().show(ui);
        SearchField::new("search").show(ui, &mut s);
    };
    h.settle(0.2, &mut f);
    for p in ["a/key", "more", "search/close"] {
        let n = h.tree().find(p).unwrap_or_else(|| panic!("{p}"));
        assert!(n.hit.w >= 22.0 && n.hit.h >= 22.0, "{p}: {:?}", n.hit);
    }
}
/// A dropdown without room still shows its chevron and opens.
#[test]
fn a_dropdown_never_disappears() {
    let mut h = Headless::new(300.0, 200.0, 1.0);
    let items = [Choice::new("a", "One"), Choice::new("b", "Two")];
    let mut i = 0;
    let mut f = |ui: &mut Ui| {
        Dropdown::new("Look", &items).at(rect(20.0, 20.0, 0.0, 22.0)).show(ui, &mut i);
    };
    h.settle(0.1, &mut f);
    let r = h.tree().find("Look").unwrap().visible;
    assert!(r.w >= 22.0, "{r:?}");
    h.run("click Look\nwait 0.3\nclick Two", &mut f).unwrap();
    drop(f);
    assert_eq!(i, 1);
}
/// Rows without names are read out as what they show; fields by their purpose; a text edited in place is in the tree.
#[test]
fn everything_has_a_name() {
    let mut h = Headless::new(300.0, 300.0, 1.0);
    let mut sel = Selection::<usize>::default();
    let (mut q, mut own) = (String::new(), String::from("Clip"));
    let keys: Vec<usize> = (0..3).collect();
    let mut f = |ui: &mut Ui| {
        SearchField::new("search").show(ui, &mut q);
        let id = Id::new("inplace");
        let r = rect(10.0, 260.0, 100.0, 20.0);
        ui.set_focus(id, false);
        ui.edit_box(id, r, r, &mut own, &Default::default());
        ListView::new("list").show(ui, rect(0.0, 60.0, 300.0, 180.0), &keys, &mut sel, |ui, i, r, _| {
            ui.draw.text_in(r, ["A001", "B002", "C003"][i], T11, ui.theme.text_1, Align::Left);
            ui.draw.text_in(r, "24 fps", T11, ui.theme.text_2, Align::Right);
        });
    };
    h.settle(0.2, &mut f);
    let names: Vec<&str> = h.tree().nodes.iter().filter(|n| n.role == Role::Row).map(|n| n.label.as_str()).collect();
    assert_eq!(names, ["A001, 24 fps", "B002, 24 fps", "C003, 24 fps"]);
    assert!(h.tree().find("list/rows/1/row.1").is_some() || h.dump().contains("row.1"), "paths stay: {}", h.dump());
    let s = h.tree().find("search").unwrap();
    assert!(s.label != "search" && !s.label.is_empty(), "{}", s.label);
    let e = h.tree().by_id(Id::new("inplace")).expect("the text in place");
    assert_eq!((e.role, e.value.as_str()), (Role::Field, "Clip"));
}
/// The four numbers under a wheel have the same decimals, whatever fits (B10).
#[test]
fn numbers_of_a_wheel_have_the_same_decimals() {
    let d = ParamDesc::vec4("lift", "Lift").range(-1.0, 1.0);
    for w in [110.0f32, 130.0, 150.0, 180.0, 240.0] {
        let mut h = Headless::new(300.0, 340.0, 2.0);
        let v = ParamVal { v: [-0.0123, 0.004, 0.021, -0.01], addr: "n:1.lift", ..Default::default() };
        h.settle(0.2, &mut |ui: &mut Ui| {
            let s = ui.screen();
            ui.draw.rect(s, ui.theme.bg_panel);
            ColorWheel::lift(&d).show(ui, rect(20.0, 10.0, w, 300.0), &v);
        });
        let n: Vec<usize> =
            h.tree().nodes.iter().filter(|n| n.role == Role::Number).map(|n| n.value.split('.').nth(1).map_or(0, str::len)).collect();
        assert!(n.len() == 4 && n.windows(2).all(|p| p[0] == p[1]), "{w}: {n:?}");
    }
}
/// The lines over the picture lie on the device grid when they run along it: the same three rows everywhere, none of them blended (section 3).
#[test]
fn lines_over_the_picture_lie_on_the_pixels() {
    use pn_ui::widgets::osc::*;
    for (scale, line, casing) in [(1.0f32, 2usize, 1usize), (2.0, 3, 2)] {
        // places and sizes that are not on the grid
        for d in [0.0f32, 0.13, 0.25, 0.38, 0.5, 0.75, 0.87] {
            let mut h = Headless::new(400.0, 300.0, scale);
            let t = h.ui.theme;
            let map = PictureMap::new(rect(40.0 + d, 30.0 + d, 320.0, 240.0 - d), vec2(1920.0, 1080.0));
            let geom = BoxGeom { center: vec2(960.0, 540.0), size: vec2(1920.0, 1080.0), anchor: vec2(960.0, 540.0), ..Default::default() };
            let back = Color::hex(0x305070);
            for subject in [true, false] {
                let mut draw = |ui: &mut Ui| {
                    ui.draw.rect(rect(0.0, 0.0, 400.0, 300.0), back);
                    let look = OscLook { subject, ..OscLook::new("box", "clip:1") };
                    Gizmos::new(map, rect(0.0, 0.0, 400.0, 300.0)).boxed(ui, "box", &geom, &BoxOpts::transform(look, vec2(1920.0, 1080.0)));
                };
                for _ in 0..3 {
                    h.step(1.0 / 60.0, &mut draw);
                }
                let s = Shot::of(&mut h, scale);
                let want = if subject { vec![casing, line, casing] } else { vec![scale as usize] };
                // through the left and the right edge, and through the top and the bottom one, away from the handles
                let (w, hh) = ((400.0 * scale) as usize, (300.0 * scale) as usize);
                let (y, x) = ((90.0 * scale) as usize, (120.0 * scale) as usize);
                let row: Vec<Color> = (0..w).map(|x| s.dev(x, y)).collect();
                let col: Vec<Color> = (0..hh).map(|y| s.dev(x, y)).collect();
                for (name, v) in [("left", &row[..w / 4]), ("right", &row[w * 3 / 4..]), ("top", &col[..hh / 4]), ("bottom", &col[hh * 3 / 4..])] {
                    let mut runs: Vec<(Color, usize)> = vec![];
                    for c in v {
                        match runs.last_mut() {
                            Some(r) if r.0 == *c => r.1 += 1,
                            _ => runs.push((*c, 1)),
                        }
                    }
                    let mid: Vec<usize> = runs[1..runs.len() - 1].iter().map(|r| r.1).collect();
                    assert_eq!(mid, want, "{name}, {d} off the grid at {scale}x, subject {subject}: {runs:?}");
                    if subject {
                        assert_eq!(runs[2].0, t.osc_line, "{name}: the line itself");
                        assert_eq!(runs[1].0, runs[3].0, "{name}: the same casing on both sides");
                    }
                }
            }
        }
    }
}
/// Increased contrast gives every control at rest its outline (8.1).
#[test]
fn increased_contrast_outlines_controls() {
    for base in [false, true] {
        let mut h = Headless::new(400.0, 260.0, 2.0);
        h.ui.opts.theme.contrast = true;
        let (mut r, mut i) = (vec![], 0);
        let mut f = |ui: &mut Ui| {
            let t = ui.theme;
            let base = if base { t.bg_raised } else { t.bg_panel };
            let s = ui.screen();
            ui.draw.rect(s, base);
            let items = [Choice::new("a", "One"), Choice::new("b", "Two")];
            r = ui.on_surface(base, |ui| {
                let b = Button::new("Secondary").at(rect(20.0, 20.0, 100.0, 22.0)).show(ui).rect;
                let d = Dropdown::new("Menu", &items).at(rect(20.0, 60.0, 100.0, 22.0)).show(ui, &mut i).rect;
                let g = Dropdown::new("Bare", &items).bare().at(rect(20.0, 100.0, 100.0, 22.0)).show(ui, &mut i).rect;
                let s = Segmented::new("Seg", &items).at(rect(20.0, 140.0, 100.0, 22.0)).show(ui, &mut i).rect;
                let f = TextField::new("Field").at(rect(20.0, 180.0, 100.0, 22.0)).show(ui, &mut String::new()).rect;
                vec![b, d, g, s, f]
            });
        };
        h.settle(0.5, &mut f);
        drop(f);
        let line = h.ui.theme.line_firm;
        let s = Shot::of(&mut h, 2.0);
        for q in &r {
            let c = s.at(q.cx(), q.y + 0.2);
            assert!((c.r - line.r).abs() < 0.03, "{q:?}: {} and not {}", c.to_hex(), line.to_hex());
        }
    }
}
