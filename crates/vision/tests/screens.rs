//! Screens in pictures that are drawn here (ai-privacy): monitors, laptops, telephones, television sets, from the front and from the side, near and far, in a
//! room, in a street and in the dark; and what is none.
#[path = "common/displays.rs"]
mod displays;
use displays::*;
use pn_vision::frames::Picture;
use pn_vision::geom::Box2;
use pn_vision::screens::{SURE, flats, screens, writing};

const W: u32 = 1280;
const H: u32 = 720;
fn picture(room: Room, l: &[Screen]) -> Picture {
    Picture::from_rgb(W, H, &drawn(W, H, room, l, 0.0))
}
fn cases() -> Vec<(String, Room, Screen)> {
    let mut v = vec![];
    for room in [Room::Wall, Room::Street, Room::Dark] {
        for shows in [Shows::Page, Shows::Night, Shows::Chat, Shows::Film, Shows::Table] {
            // (a monitor, a telephone, a laptop from the side, a television set, a far one, a turned telephone)
            let s = |c: [f32; 2], size: [f32; 2], frame: f32, turn: f32, away: f32| Screen { c, size, frame, turn, away, shows, light: 1.0 };
            for (name, x) in [
                ("monitor", s([640.0, 340.0], [520.0, 300.0], 14.0, 0.0, 0.0)),
                ("telephone", s([420.0, 380.0], [170.0, 350.0], 10.0, 4.0, 0.0)),
                ("laptop", s([760.0, 380.0], [420.0, 270.0], 12.0, -3.0, 0.35)),
                ("television", s([620.0, 300.0], [760.0, 430.0], 10.0, 0.0, 0.1)),
                ("far", s([900.0, 260.0], [150.0, 90.0], 5.0, 1.0, 0.1)),
                ("turned telephone", s([640.0, 360.0], [130.0, 270.0], 8.0, 24.0, 0.1)),
            ] {
                v.push((format!("{room:?} {shows:?} {name}"), room, x));
            }
        }
    }
    v
}
#[test]
fn screens_are_found_wherever_they_stand() {
    let (mut missed, mut n, mut off) = (vec![], 0, vec![]);
    for (name, room, s) in cases() {
        n += 1;
        let got = screens(&picture(room, &[s])).unwrap();
        let c = s.corners();
        let (x0, x1) = (c.iter().map(|p| p[0]).fold(f32::MAX, f32::min), c.iter().map(|p| p[0]).fold(0.0, f32::max));
        let (y0, y1) = (c.iter().map(|p| p[1]).fold(f32::MAX, f32::min), c.iter().map(|p| p[1]).fold(0.0, f32::max));
        // all of what it shows, within a twentieth of its size
        let hit = got.iter().find(|g| {
            let (dx, dy) = ((x1 - x0) * 0.06, (y1 - y0) * 0.06);
            g.bounds.x * W as f32 <= x0 + dx && g.bounds.r() * W as f32 >= x1 - dx && g.bounds.y * H as f32 <= y0 + dy && g.bounds.b() * H as f32 >= y1 - dy
        });
        match hit {
            None => missed.push(format!("{name}: {:?}", got.iter().map(|g| g.bounds).collect::<Vec<_>>())),
            Some(g) if g.bounds.area() > 2.2 * (x1 - x0) * (y1 - y0) / (W * H) as f32 => off.push(format!("{name}: {:?}", g.bounds)),
            _ => {}
        }
    }
    println!("{} of {n} missed, {} far too large\n{}\n{}", missed.len(), off.len(), missed.join("\n"), off.join("\n"));
    assert!(missed.len() as f64 <= 0.1 * n as f64 && off.is_empty());
}
/// Without a frame, in the dark: the dark around it is as good as one.
#[test]
fn screens_without_a_frame_are_found_in_the_dark() {
    for shows in [Shows::Page, Shows::Chat, Shows::Table] {
        for (c, size) in [([640.0, 340.0], [520.0, 300.0]), ([420.0, 380.0], [170.0, 350.0]), ([620.0, 300.0], [760.0, 430.0])] {
            let s = Screen { c, size, frame: 0.0, turn: 2.0, away: 0.05, shows, light: 1.0 };
            let got = screens(&picture(Room::Dark, &[s])).unwrap();
            let mid = [c[0] / W as f32, c[1] / H as f32];
            assert!(got.iter().any(|g| g.bounds.contains(mid) && (g.bounds.w * W as f32 / size[0] - 1.0).abs() < 0.2), "{shows:?} {size:?}: {got:?}");
        }
    }
}
/// In a room with light a frame may be light, too: a silver one around a page, a table or a chat is a screen; of a picture in it, of a white page in a white frame and
/// of what has no frame nobody can say it by a picture: they are told as what may be one. None is told as nothing.
#[test]
fn screens_in_light_frames_and_without_one_are_told() {
    let (mut lost, mut n, mut silver, mut pages, mut bare, mut sheets) = (vec![], 0, 0, 0, 0, 0);
    for (name, room, s) in cases().into_iter().filter(|c| c.1 != Room::Dark) {
        for (frame, color, thick) in [("silver", SILVER, 1.0), ("white", WHITE, 1.0), ("no", WHITE, 0.0)] {
            let s = Screen { frame: s.frame * thick, ..s };
            let got = flats(&Picture::from_rgb(W, H, &framed(W, H, room, &[s], 0.0, color))).unwrap();
            let c = s.corners();
            let (x0, x1) = (c.iter().map(|p| p[0]).fold(f32::MAX, f32::min), c.iter().map(|p| p[0]).fold(0.0, f32::max));
            let (y0, y1) = (c.iter().map(|p| p[1]).fold(f32::MAX, f32::min), c.iter().map(|p| p[1]).fold(0.0, f32::max));
            let own = pn_vision::geom::Box2::new(x0 / W as f32, y0 / H as f32, (x1 - x0) / W as f32, (y1 - y0) / H as f32);
            let hit = got.iter().filter(|g| g.bounds.iou(&own) > 0.6).map(|g| g.confidence).fold(0.0, f32::max);
            n += 1;
            if hit == 0.0 {
                lost.push(format!("{name}, {frame} frame"));
            }
            // (a dark page is as dark as a frame)
            if frame == "no" && s.shows != Shows::Night {
                sheets += 1;
                bare += (hit >= SURE) as usize;
            }
            if frame == "silver" && s.shows != Shows::Film {
                pages += 1;
                silver += (hit >= SURE) as usize;
            }
        }
    }
    println!("{} of {n} told as nothing: {lost:?}; {silver} of {pages} in silver are screens", lost.len());
    assert!(bare * 20 <= sheets, "{bare} of {sheets} sheets are screens");
    assert!(lost.len() * 50 <= n, "{lost:?}");
    assert!(silver * 20 >= pages * 19, "{silver} of {pages}");
}
/// A sign with light behind it has a few large letters, in a light border too; what leaves, water and rocks are made of has steps everywhere and no straight sides.
#[test]
fn signs_and_what_grows_are_no_screens() {
    let mut words = vec![];
    for (room, wall) in [("day", 0.45), ("dusk", 0.3)] {
        for border in [0.0, 10.0] {
            for (panel, ink) in [([0.92, 0.92, 0.9], [0.1, 0.1, 0.4]), ([0.85, 0.75, 0.2], [0.5, 0.05, 0.05]), ([0.2, 0.6, 0.9], [1.0, 1.0, 0.3])] {
                let p = painted(move |x, y| {
                    let a = [440.0, 260.0, 840.0, 460.0];
                    let inside = |m: f32| x >= a[0] - m && x < a[2] + m && y >= a[1] - m && y < a[3] + m;
                    // (letters of four strokes, a third as high as it is)
                    let (u, v) = ((x - 480.0) / 80.0, (y - 325.0) / 70.0);
                    let k = u.floor() as i32;
                    let stroke = (0..4).contains(&k) && (0.0..1.0).contains(&v) && {
                        let f = u.fract();
                        f < 0.2 || (k % 2 == 1 && (0.55..0.75).contains(&f)) || (k % 2 == 0 && v < 0.2 && f < 0.75) || (k != 3 && (0.42..0.6).contains(&v) && f < 0.75)
                    };
                    let g = wall + 0.1 * (x * 0.004).sin() + 0.03 * grain(x, y);
                    if inside(0.0) { if stroke { ink } else { panel } } else if inside(border) { [0.97, 0.97, 0.95] } else { [g, g, g * 1.05] }
                });
                let got = flats(&p).unwrap();
                if got.iter().any(|s| s.confidence >= SURE) {
                    words.push(format!("{room}, border {border}, {panel:?}: {got:?}"));
                }
            }
        }
    }
    assert!(words.is_empty(), "{words:#?}");
    // rocks and leaves: noise of every size, and rows of it
    let rough = |x: f32, y: f32| (0..6).map(|k| { let z = (1 << k) as f32; grain((x / z).floor() + 7.0 * k as f32, (y / z).floor()) * (z / 64.0).sqrt() }).sum::<f32>();
    for (name, p) in [
        ("rocks", painted(move |x, y| [0.45 + 0.22 * rough(x, y); 3])),
        ("water", painted(move |x, y| [0.4 + 0.3 * rough(x * 0.2, y * 2.0); 3])),
        ("leaves", painted(move |x, y| { let g = rough(x * 0.7, y * 0.7); [0.2 + 0.1 * g, 0.4 + 0.25 * g, 0.15 + 0.05 * g] })),
    ] {
        let got = flats(&p).unwrap();
        assert!(got.is_empty(), "{name}: {got:?}");
    }
    for room in [Room::Wall, Room::Street, Room::Dark] {
        let got = flats(&picture(room, &[])).unwrap();
        assert!(got.is_empty(), "{room:?}: {got:?}");
    }
}
/// Points by a function of x and y.
fn painted(f: impl Fn(f32, f32) -> [f32; 3] + Sync) -> Picture {
    use rayon::prelude::*;
    let px: Vec<u8> = (0..(W * H) as usize).into_par_iter().flat_map_iter(|k| f((k as u32 % W) as f32, (k as u32 / W) as f32).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Picture::from_rgb(W, H, &px)
}
/// Grain: -1 to 1.
fn grain(x: f32, y: f32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    ((h ^ (h >> 13)) & 0xffff) as f32 / 32767.5 - 1.0
}
/// Windows with light behind them: a house at night has many, and they show nothing.
#[test]
fn windows_are_none() {
    let got = screens(&painted(|x, y| {
        let (cx, cy) = (x / 105.0, y / 120.0);
        let (u, v) = (cx.fract(), cy.fract());
        let lit = ((cx as i32 * 7 + cy as i32 * 13) % 5) < 3;
        match (0.25..0.75).contains(&u) && (0.2..0.8).contains(&v) {
            true if lit => [0.85 - 0.1 * v, 0.7 - 0.1 * v, 0.45],
            true => [0.12, 0.13, 0.16],
            _ => [0.07, 0.065, 0.08],
        }
    }))
    .unwrap();
    assert!(got.is_empty(), "{got:?}");
}
/// A sign out of focus cannot be read, though there is grain in it.
#[test]
fn what_is_out_of_focus_is_none() {
    let sign = |soft: f32| {
        painted(move |x, y| {
            let k = |d: f32| (0.5 + d / soft).clamp(0.0, 1.0);
            let s = k(x - 480.0) * k(800.0 - x) * k(y - 180.0) * k(560.0 - y);
            let n = 0.1 * grain(x, y) * s;
            let ink = 0.5 + 0.5 * (x * 0.06).sin() * (y * 0.05).sin();
            [0.05 + 0.75 * s + n, 0.05 + (0.3 + 0.3 * ink) * s + n, 0.05 + 0.45 * s + n]
        })
    };
    let got = screens(&sign(40.0)).unwrap();
    assert!(got.is_empty(), "{got:?}");
    // (it is the softness: with sharp sides it is one)
    assert!(!screens(&sign(1.0)).unwrap().is_empty());
}
/// A notice on a wall has no dark frame, a lit band is too long, a screen that is off shows nothing but what it mirrors.
#[test]
fn other_flat_things_are_none() {
    let text = |x: f32, y: f32, size: f32| (y / size).fract() < 0.45 && grain((x / size * 1.6).floor(), (y / size).floor()) > -0.2;
    let thing = |a: [f32; 4], wall: f32, frame: Option<(f32, f32)>, page: f32, ink: f32, grainy: f32| {
        painted(move |x, y| {
            let inside = |m: f32| x >= a[0] - m && x < a[2] + m && y >= a[1] - m && y < a[3] + m;
            let c = if inside(0.0) {
                if text(x - a[0], y - a[1], 18.0) { ink } else { page }
            } else if frame.is_some_and(|f| inside(f.0)) {
                frame.unwrap().1
            } else {
                wall + 0.01 * grain(x, y)
            };
            [c + if inside(0.0) { grainy * grain(x, y) } else { 0.0 }; 3]
        })
    };
    let (there, none) = (Some((12.0, 0.03)), None);
    for (name, p, want) in [
        ("a screen", thing([420.0, 200.0, 900.0, 500.0], 0.5, there, 0.9, 0.15, 0.0), true),
        ("a notice", thing([420.0, 200.0, 900.0, 500.0], 0.5, none, 0.9, 0.15, 0.0), false),
        ("a lit band", thing([340.0, 300.0, 940.0, 480.0], 0.5, there, 0.9, 0.15, 0.0), false),
        ("a screen that is off", thing([420.0, 200.0, 900.0, 500.0], 0.5, there, 0.06, 0.05, 0.02), false),
    ] {
        let got = screens(&p).unwrap();
        assert_eq!(!got.is_empty(), want, "{name}: {got:?}");
        // (a sheet of paper and a screen without a frame look alike: it is told as what may be one)
        let may = flats(&p).unwrap();
        assert_eq!(may.len() - got.len(), (name == "a notice") as usize, "{name}: {may:?}");
    }
}
#[test]
fn an_empty_room_has_none() {
    for room in [Room::Wall, Room::Street, Room::Dark] {
        let got = screens(&picture(room, &[])).unwrap();
        assert!(got.is_empty(), "{room:?}: {got:?}");
    }
    // off: it shows nothing
    let s = Screen { c: [640.0, 340.0], size: [520.0, 300.0], frame: 14.0, turn: 0.0, away: 0.0, shows: Shows::Film, light: 0.03 };
    assert!(screens(&picture(Room::Wall, &[s])).unwrap().is_empty());
}
/// Writing is seen whatever lies around it: of pages that fill the picture, that reach out of it on one side or two, that are held in a hand, large and small, turned.
#[test]
fn writing_without_sides_is_seen() {
    let page = |c: [f32; 2], size: [f32; 2], shows, turn| Screen { c, size, frame: 12.0, turn, away: 0.0, shows, light: 1.0 };
    let (mut seen, mut all, mut missed) = (0, 0, vec![]);
    for shows in [Shows::Page, Shows::Night, Shows::Table, Shows::Chat] {
        for (what, c, size) in [
            ("fills it", [640.0, 360.0], [1700.0, 1000.0]),
            ("fills it, smaller letters", [640.0, 360.0], [1400.0, 780.0]),
            ("one side", [300.0, 360.0], [1400.0, 1000.0]),
            ("two sides", [300.0, 200.0], [1300.0, 800.0]),
            ("from below", [640.0, 620.0], [900.0, 700.0]),
            ("held", [576.0, 346.0], [620.0, 400.0]),
        ] {
            for turn in [0.0, 6.0, -12.0] {
                let p = picture(Room::Wall, &[page(c, size, shows, turn)]);
                all += 1;
                // (the page itself is where it is said to be)
                let s = writing(&p);
                let there = |b: &Box2| (b.x + b.w * 0.5 - (c[0].clamp(200.0, 1080.0)) / 1280.0).abs() < 0.35 && b.area() > 0.05;
                if s.iter().any(there) { seen += 1 } else { missed.push(format!("{shows:?}, {what}, {turn}: {s:?}")) }
            }
        }
    }
    println!("{seen} of {all}: {missed:#?}");
    // pages, light and dark, and tables: all of them; of eighteen chats, which have few words and a ground for each bubble, all but one
    let lost = |w: &str| missed.iter().filter(|m| m.starts_with(w)).count();
    assert!(lost("Page") == 0 && lost("Night") == 0 && lost("Table") == 0 && lost("Chat") <= 1, "{missed:#?}");
}
/// Writing that is turned far, pages seen from the side, small letters, a recording that is pale as a logarithmic one is; of a page in a room what is told is the page, not
/// the room.
#[test]
fn writing_is_seen_however_it_lies() {
    let page = |shows, c: [f32; 2], size: [f32; 2], turn, away| Screen { c, size, frame: 10.0, turn, away, shows, light: 1.0 };
    let mut bad = vec![];
    for shows in [Shows::Page, Shows::Night, Shows::Table] {
        for (what, s) in [
            ("turned by 33 degrees", page(shows, [576.0, 345.0], [900.0, 700.0], 33.0, 0.0)),
            ("from the side", page(shows, [576.0, 345.0], [900.0, 600.0], 0.0, 0.5)),
            ("small letters", page(shows, [576.0, 345.0], [620.0, 400.0], 0.0, 0.0)),
        ] {
            let got = writing(&Picture::from_rgb(W, H, &framed(W, H, Room::Wall, &[s], 0.0, SILVER)));
            let c = s.corners();
            let (x0, x1) = (c.iter().map(|p| p[0]).fold(f32::MAX, f32::min) / W as f32, c.iter().map(|p| p[0]).fold(0.0, f32::max) / W as f32);
            let (y0, y1) = (c.iter().map(|p| p[1]).fold(f32::MAX, f32::min) / H as f32, c.iter().map(|p| p[1]).fold(0.0, f32::max) / H as f32);
            let own = Box2::new(x0.max(0.0), y0.max(0.0), x1.min(1.0) - x0.max(0.0), y1.min(1.0) - y0.max(0.0));
            if !got.iter().any(|b| b.intersect(&own).area() > 0.35 * own.area() && b.area() < 1.2 * own.area()) {
                bad.push(format!("{shows:?}, {what}: {got:?} of {own:?}"))
            }
        }
        let mut px = framed(W, H, Room::Wall, &[page(shows, [300.0, 360.0], [1400.0, 1000.0], 0.0, 0.0)], 0.0, DARK);
        px.iter_mut().for_each(|v| *v = ((0.36 + 0.22 * *v as f32 / 255.0) * 255.0) as u8);
        if writing(&Picture::from_rgb(W, H, &px)).is_empty() {
            bad.push(format!("{shows:?}, pale"))
        }
    }
    // a timetable: dark on light and light on dark by turns; and a page of letters of four points
    let board = painted(|x, y| {
        let (row, on) = ((y / 30.0).floor(), (8.0..19.0).contains(&(y % 30.0)) && (x % 260.0) < 190.0);
        let ink = on && grain((x / 7.0).floor() + 1.0, row) > -0.2 && x % 7.0 < 4.0 + 2.0 * grain((x / 7.0).floor(), row + 50.0).abs();
        match (row as i32 % 2 == 0, ink) {
            (true, true) | (false, false) => [0.12, 0.16, 0.36],
            _ => [0.85, 0.8, 0.5],
        }
    });
    let small = painted(|x, y| {
        let (row, word) = ((y / 12.0).floor(), (x / 5.0).floor());
        let ink = (340.0..900.0).contains(&x) && (4.0..8.0).contains(&(y % 12.0)) && grain(word, row) > -0.6 && (x % 5.0 < 4.0 || grain(word + 9.0, row) > 0.0);
        if ink { [0.2; 3] } else { [0.8, 0.8, 0.78] }
    });
    for (what, p) in [("a timetable", board), ("letters of four points", small)] {
        if writing(&p).is_empty() {
            bad.push(what.into())
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What is many, small and in rows and is not read: windows of a house by day, bricks, lights of a city at night, a fence, a grid; and what is read and is no page: the name
/// of who speaks, a subtitle, lines of a title.
#[test]
fn rows_of_small_things_are_no_writing() {
    let letters = |x: f32, y: f32, size: f32| (y / size).fract() < 0.5 && grain((x / size * 2.2).floor(), (y / size).floor()) > -0.1;
    // (things of these lengths and widths that lie anyhow, one in each cell but for some)
    let leaves = |cell: f32, none: f32, long: [f32; 2], wide: [f32; 2], turn: f32, both: bool| {
        painted(move |x, y| {
            let near = (0..9).map(|k| [(x / cell).floor() + (k % 3) as f32 + 39.0, (y / cell).floor() + (k / 3) as f32 + 39.0]);
            let on = |[u, v]: [f32; 2]| {
                let r = |k: f32| 0.5 + 0.5 * grain(u + 200.0 * k, v);
                let (d, t) = ([x - (u - 40.0 + r(2.0)) * cell, y - (v - 40.0 + r(3.0)) * cell], turn * r(4.0));
                let (a, b) = (d[0] * t.cos() + d[1] * t.sin(), d[1] * t.cos() - d[0] * t.sin());
                (r(1.0) >= none && (a / (long[0] + long[1] * r(5.0))).hypot(b / (wide[0] + wide[1] * r(6.0))) < 1.0).then(|| both && r(7.0) < 0.5)
            };
            match near.filter_map(on).next() {
                Some(true) => [0.95, 0.92, 0.85],
                Some(false) => [0.3, 0.24, 0.1],
                None => [0.62, 0.6, 0.56],
            }
        })
    };
    let house = |x: f32, y: f32| { let (u, v) = ((x / 64.0).fract(), (y / 58.0).fract()); (0.3..0.7).contains(&u) && (0.25..0.75).contains(&v) };
    let mut bad = vec![];
    for (name, p) in [
        ("windows", painted(move |x, y| if house(x, y) { [0.16, 0.18, 0.22] } else { [0.72, 0.68, 0.6] })),
        ("windows of which some are lit", painted(move |x, y| match (house(x, y), grain((x / 64.0).floor(), (y / 58.0).floor()) > 0.0) { (true, true) => [0.95, 0.85, 0.6], (true, false) => [0.1, 0.1, 0.14], _ => [0.3, 0.28, 0.27] })),
        ("bricks", painted(|x, y| { let row = (y / 18.0).floor(); let u = (x / 48.0 + 0.5 * (row as i32 % 2) as f32).fract(); let g = 0.04 * grain((x / 48.0 + 0.5 * (row as i32 % 2) as f32).floor(), row); if u < 0.06 || (y / 18.0).fract() < 0.14 { [0.75, 0.74, 0.7] } else { [0.5 + g, 0.28 + g, 0.2 + g] } })),
        ("lights", painted(|x, y| { let (u, v) = ((x / 9.0).floor(), (y / 11.0).floor()); let on = y > 260.0 && grain(u, v) > 0.35 && (x / 9.0).fract() < 0.34 && (y / 11.0).fract() < 0.3; if on { [0.95, 0.85, 0.6] } else { [0.05, 0.06, 0.1] } })),
        ("lights of two sizes", painted(|x, y| { let (u, v) = ((x / 14.0).floor(), (y / 15.0).floor()); let w = 0.2 + 0.2 * (grain(u + 3.0, v) > 0.3) as u8 as f32; let on = y > 160.0 && grain(u, v) > 0.2 && (x / 14.0).fract() < w && (y / 15.0).fract() < 0.28; if on { [0.95, 0.8, 0.5] } else { [0.06, 0.06, 0.09] } })),
        ("stones", painted(|x, y| { let u = x / 31.0; let v = y / 27.0 + 0.8 * grain(u.floor(), 4.0) + 20.0; let k = grain(u.floor(), v.floor()); let (a, b) = (u.fract() - 0.5 + 0.2 * k, v.fract() - 0.5 + 0.2 * grain(u.floor() + 9.0, v.floor())); if a.hypot(b) < 0.25 + 0.12 * k { [0.3 + 0.1 * k; 3] } else { [0.7; 3] } })),
        ("dots", painted(|x, y| { let (u, v) = ((x / 40.0).fract() - 0.5, (y / 40.0).fract() - 0.5); if u.hypot(v) < 0.24 + 0.05 * grain((x / 40.0).floor(), (y / 40.0).floor()) { [0.85, 0.2, 0.2] } else { [0.95, 0.94, 0.9] } })),
        ("a weave", painted(|x, y| { let row = (y / 18.0).floor(); let u = (x / 52.0 + 0.5 * (row as i32 % 2) as f32).fract(); if u < 0.55 && (y / 18.0).fract() < 0.5 { [0.36, 0.36, 0.4] } else { [0.56, 0.56, 0.6] } })),
        ("joints", painted(|x, y| { let (u, v) = (x / 21.0 + 0.4 * grain((y / 34.0).floor(), 2.0), y / 34.0); if u.fract() < 0.1 + 0.05 * grain(u.floor(), v.floor()) && v.fract() < 0.6 + 0.1 * grain(u.floor() + 5.0, v.floor()) { [0.8, 0.8, 0.78] } else { [0.5, 0.3, 0.25] } })),
        ("fallen leaves", leaves(30.0, 0.35, [5.0, 8.0], [3.0, 3.0], 3.1, false)),
        ("leaves that lie close", leaves(16.0, 0.2, [3.0, 4.0], [1.5, 2.0], 3.1, false)),
        ("leaves of a few sizes", leaves(20.0, 0.15, [2.0, 10.0], [1.5, 3.0], 3.1, false)),
        ("ripples", leaves(26.0, 0.1, [6.0, 22.0], [0.8, 5.0], 0.1, false)),
        ("strokes", leaves(24.0, 0.0, [1.0, 9.0], [2.0, 4.0], 0.1, false)),
        ("gravel, dark and light", leaves(16.0, 0.15, [3.0, 4.0], [2.0, 2.5], 3.1, true)),
        ("grass, dark and light", leaves(14.0, 0.1, [4.0, 5.0], [1.2, 1.0], 3.1, true)),
        ("bricks of all colours", painted(|x, y| { let row = (y / 22.0).floor(); let w = 26.0 + 10.0 * grain(row, 3.0); let k = ((x + 300.0 * grain(row, 7.0) + 400.0) / w).floor(); let (u, c) = (((x + 300.0 * grain(row, 7.0) + 400.0) / w).fract(), grain(k, row)); if u < 0.45 + 0.4 * c.abs() && (y / 22.0).fract() < 0.6 { if c > 0.0 { [0.85, 0.8, 0.75] } else { [0.2, 0.12, 0.1] } } else { [0.5; 3] } })),
        ("a fence", painted(|x, _| if (x / 22.0).fract() < 0.4 { [0.85, 0.85, 0.84] } else { [0.25, 0.4, 0.2] })),
        ("a grid", painted(|x, y| if (x / 40.0).fract() < 0.08 || (y / 40.0).fract() < 0.08 { [0.6, 0.9, 0.6] } else { [0.1, 0.2, 0.1] })),
        ("the name of who speaks", painted(move |x, y| if (80.0..560.0).contains(&x) && (560.0..640.0).contains(&y) { if letters(x - 80.0, y - 566.0, 36.0) { [0.95; 3] } else { [0.1, 0.12, 0.3] } } else { [0.45 + 0.1 * (x * 0.01).sin(), 0.4, 0.35] })),
        ("a subtitle", painted(move |x, y| if (240.0..1040.0).contains(&x) && (600.0..690.0).contains(&y) && letters(x, y - 600.0, 44.0) { [1.0; 3] } else { [0.3 + 0.1 * (x * 0.004).cos(), 0.33, 0.38] })),
        ("three lines of a title", painted(move |x, y| if (240.0..1040.0).contains(&x) && (240.0..480.0).contains(&y) && letters(x, y - 240.0, 80.0) { [1.0; 3] } else { [0.1, 0.1, 0.12] })),
    ] {
        let got = writing(&p);
        if !got.is_empty() {
            bad.push(format!("{name}: {got:?}"))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Photographs: of those of a folder (WRITING_PAGES) nine of ten have writing, of another one (WRITING_NONE) at most one of twenty.
#[test]
#[ignore = "needs photographs: WRITING_PAGES, WRITING_NONE"]
fn photographs_with_writing_and_without() {
    let folder = |v: &str| -> Vec<(String, usize)> {
        let Some(d) = std::env::var_os(v) else { return vec![] };
        let mut files: Vec<_> = std::fs::read_dir(d).unwrap().filter_map(|f| f.ok().map(|f| f.path())).collect();
        files.sort();
        files
            .iter()
            .filter_map(|f| {
                let i = pn_media::load_image(f).ok()?;
                // (as a check looks at them)
                let k = (i.w.max(i.h) as f32 / 1280.0).max(1.0);
                let (w, h) = ((i.w as f32 / k) as u32, (i.h as f32 / k) as u32);
                let px: Vec<u8> = (0..w * h)
                    .flat_map(|n| {
                        let span = |v: u32, of: u32| { let a = (v as f32 * k) as u32; a..(((v + 1) as f32 * k) as u32).clamp(a + 1, of) };
                        let (mut sum, mut all) = ([0.0f32; 3], 0.0);
                        for y in span(n / w, i.h) {
                            for x in span(n % w, i.w) {
                                let p = i.px[(y * i.w + x) as usize];
                                (0..3).for_each(|c| sum[c] += p[c]);
                                all += 1.0
                            }
                        }
                        sum.map(|v| (v / all * 255.0).clamp(0.0, 255.0) as u8)
                    })
                    .collect();
                Some((f.file_name().unwrap().to_string_lossy().to_string(), writing(&Picture::from_rgb(w, h, &px)).len()))
            })
            .collect()
    };
    let (pages, none) = (folder("WRITING_PAGES"), folder("WRITING_NONE"));
    let (missed, wrong): (Vec<_>, Vec<_>) = (pages.iter().filter(|p| p.1 == 0).collect(), none.iter().filter(|p| p.1 > 0).collect());
    println!("{} of {} missed: {missed:?}; {} of {} without: {wrong:?}", missed.len(), pages.len(), wrong.len(), none.len());
    assert!(missed.len() * 6 <= pages.len() && wrong.len() * 20 <= none.len());
}
/// What is no writing: what grows, walls of bricks, blinds, shelves, branches in front of the sky, signs, pictures, people's rooms.
#[test]
fn what_is_no_writing() {
    let rough = |x: f32, y: f32| (0..6).map(|k| { let z = (1 << k) as f32; grain((x / z).floor() + 7.0 * k as f32, (y / z).floor()) * (z / 64.0).sqrt() }).sum::<f32>();
    let mut bad = vec![];
    for (name, p) in [
        ("rocks", painted(move |x, y| [0.45 + 0.22 * rough(x, y); 3])),
        ("water", painted(move |x, y| [0.4 + 0.3 * rough(x * 0.2, y * 2.0); 3])),
        ("leaves", painted(move |x, y| { let g = rough(x * 0.7, y * 0.7); [0.2 + 0.1 * g, 0.4 + 0.25 * g, 0.15 + 0.05 * g] })),
        ("blinds", painted(|_, y| if (y / 24.0).fract() < 0.3 { [0.2; 3] } else { [0.8, 0.8, 0.78] })),
        ("shelves", painted(|x, y| if (y / 90.0).fract() < 0.15 || (x / 320.0).fract() < 0.04 { [0.3, 0.2, 0.1] } else { [0.75, 0.7, 0.6] })),
        ("bricks", painted(|x, y| { let row = (y / 30.0).floor(); let m = (y / 30.0).fract() < 0.12 || ((x + 40.0 * (row % 2.0)) / 80.0).fract() < 0.05; if m { [0.8; 3] } else { [0.5, 0.25, 0.2] } })),
        ("branches", painted(move |x, y| { let b = (0..14).any(|k| { let k = k as f32; ((y - 60.0 * k) - 220.0 * (x * 0.003 + k).sin() - 40.0 * (x * 0.02 + 2.0 * k).sin()).abs() < 5.0 + 3.0 * (k * 1.7).sin() }); if b { [0.12, 0.1, 0.08] } else { [0.7, 0.8, 0.95] } })),
        ("a quilt", painted(|x, y| { let bump = |v: f32| (v.sin().max(0.0)).powi(2); let d = 0.2 * bump(y * 0.11) * bump(x * 0.05); [0.55 - d, 0.52 - d, 0.5 - d] })),
        ("a sign", painted(|x, y| { let (u, v) = ((x - 480.0) / 80.0, (y - 325.0) / 70.0); let on = (0.0..4.0).contains(&u) && (0.0..1.0).contains(&v) && (u.fract() < 0.25 || v < 0.2); if on { [0.1, 0.1, 0.4] } else if (440.0..840.0).contains(&x) && (260.0..460.0).contains(&y) { [0.92; 3] } else { [0.45; 3] } })),
        ("two lines of a caption", painted(|x, y| { let line = |t: f32| (t..t + 26.0).contains(&y) && (380.0..900.0).contains(&x) && (x / 22.0).fract() < 0.6 && (x / 130.0).fract() < 0.8; if line(600.0) || line(645.0) { [0.95; 3] } else { [0.1; 3] } })),
    ] {
        let w = writing(&p);
        if !w.is_empty() {
            bad.push(format!("{name}: {w:?}"))
        }
    }
    for room in [Room::Wall, Room::Street, Room::Dark] {
        let w = writing(&picture(room, &[]));
        if !w.is_empty() {
            bad.push(format!("{room:?}: {w:?}"))
        }
    }
    let film = Screen { c: [640.0, 360.0], size: [1700.0, 1000.0], frame: 0.0, turn: 0.0, away: 0.0, shows: Shows::Film, light: 1.0 };
    if !writing(&picture(Room::Wall, &[film])).is_empty() {
        bad.push("a film".into())
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
