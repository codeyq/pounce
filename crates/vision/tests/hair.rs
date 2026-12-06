//! Hair and clothes of people that are drawn: each is where it is, and nowhere else.
mod common;
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use common::Reel;
use people::*;
use pn_color::space;
use pn_vision::frames::*;
use pn_vision::mask::*;

#[test]
fn hair_and_clothes_are_told_apart() {
    let (w, h) = (1440u32, 1080u32);
    let (head, size) = ([0.5, 0.36], 0.15);
    for k in [0, 1] {
        let who = Person { hair_len: 2.0, ..Person::cast(k) };
        let p = portrait(w, h, &[Place { who, head, size }], 1.0);
        if let Ok(d) = std::env::var("PN_VISION_OUT") {
            std::fs::write(std::path::Path::new(&d).join(format!("hair{k}.png")), pn_vision::synth::png(w as usize, h as usize, &p.rgb())).unwrap()
        }
        let src = Reel::bgra(w, h, 1, move |_, x, y| { let o = (y * w as usize + x) * 4; [p.bgra[o + 2], p.bgra[o + 1], p.bgra[o]] }).shared();
        let of = |subject: Subject| {
            let o = SegmentOptions { subject, size: PHOTO, ..Default::default() };
            let t = segment(&src, 7, 0, 0, 0, View::Display(space("srgb")), &o, &Ctl::NONE).unwrap();
            assert_eq!(t.len(), 1, "{subject:?} of {k}");
            t[0].get(0).unwrap()
        };
        let (hair, worn) = (of(Subject::Hair), of(Subject::Clothes));
        let place = |a: f32, d: f32| [head[0] + a * size * h as f32 / w as f32, head[1] + d * size];
        let (top, cheek, chest, beside) = (place(0.0, -1.05), place(0.35, 0.3), place(0.0, 3.0), place(3.4, -1.0));
        println!("{k}: hair {:.2} {:.2} {:.2} {:.2}, clothes {:.2} {:.2} {:.2} {:.2}", hair.at(top), hair.at(cheek), hair.at(chest), hair.at(beside), worn.at(top), worn.at(cheek), worn.at(chest), worn.at(beside));
        assert!(hair.at(top) > 0.7 && hair.at(cheek) < 0.15 && hair.at(chest) < 0.15 && hair.at(beside) < 0.05);
        assert!(worn.at(chest) > 0.7 && worn.at(cheek) < 0.05 && worn.at(top) < 0.05 && worn.at(beside) < 0.05);
    }
}
/// Skin goes up to where the hair begins, wherever that is; neck, arms and hands are skin too, and of a face they are none. Hair is none of it.
#[test]
fn skin_ends_where_the_hair_begins() {
    let (w, h) = (1440u32, 1440u32);
    for (k, near) in [(0, true), (1, true), (3, true), (0, false), (1, false)] {
        let (head, size) = if near { ([0.5, 0.4], 0.16) } else { ([0.5, 0.2], 0.1) };
        let p = portrait(w, h, &[Place { who: Person::cast(k), head, size }], 1.0);
        if let Ok(d) = std::env::var("PN_VISION_OUT") {
            std::fs::write(std::path::Path::new(&d).join(format!("skin{k}{near}.png")), pn_vision::synth::png(w as usize, h as usize, &p.rgb())).unwrap()
        }
        let src = Reel::bgra(w, h, 1, move |_, x, y| { let o = (y * w as usize + x) * 4; [p.bgra[o + 2], p.bgra[o + 1], p.bgra[o]] }).shared();
        let of = |subject: Subject| {
            let o = SegmentOptions { subject, size: PHOTO, ..Default::default() };
            let t = segment(&src, 7, 0, 0, 0, View::Display(space("srgb")), &o, &Ctl::NONE).unwrap();
            assert_eq!(t.len(), 1, "{subject:?} of {k}");
            t[0].get(0).unwrap()
        };
        let (skin, hair) = (of(Subject::Skin), of(Subject::Hair));
        let face = near.then(|| of(Subject::FaceSkin));
        let place = |a: f32, d: f32| [head[0] + a * size, head[1] + d * size];
        // (name, where, seen from near by, skin of the face, skin, hair)
        for (name, q, there, f, s, n) in [
            ("forehead", place(0.12, -0.56), true, true, true, false),
            ("cheek", place(0.35, 0.3), true, true, true, false),
            ("neck", place(0.0, 1.25), true, false, true, false),
            ("hand", place(1.75, 4.6), !near, false, true, false),
            ("chest", place(0.0, 2.8), true, false, false, false),
            ("above the forehead", place(0.0, -1.0), true, false, false, true),
            ("beside them", place(2.9, 1.0), true, false, false, false),
        ] {
            let v = [face.as_ref().map(|m| (m.at(q), f)), Some((skin.at(q), s)), Some((hair.at(q), n))];
            println!("{k} {near} {name}: {v:?}");
            for (v, want) in v.into_iter().flatten().filter(|_| there) {
                assert!(if want { v > 0.7 } else { v < 0.3 }, "{k} {near} {name}: {v}")
            }
        }
    }
}
/// A stroke over the head of somebody is over a part of them: all of them is offered.
#[test]
fn a_stroke_over_a_part_finds_the_whole() {
    let (w, h) = (1440u32, 1080u32);
    let (head, size) = ([0.5, 0.36], 0.11);
    let p = portrait(w, h, &[Place { who: Person::cast(1), head, size }], 1.0);
    let s = pn_vision::heal::Spot { points: vec![[head[0] - 0.02, head[1]], [head[0] + 0.02, head[1]]], radius: 0.1, ..Default::default() };
    let pn_vision::heal::Thing { mask: m, under: covered, .. } = pn_vision::heal::thing(&p, &s, None).unwrap().expect("somebody");
    println!("{covered} of them is under the stroke; {:.2} {:.2} {:.2}", m.at(head), m.at([head[0], head[1] + 3.2 * size]), m.at([0.08, 0.1]));
    assert!((0.1..0.6).contains(&covered), "{covered}");
    assert!(m.at(head) > 0.8 && m.at([head[0], head[1] + 3.2 * size]) > 0.8 && m.at([0.08, 0.1]) < 0.05);
    let beside = pn_vision::heal::Spot { points: vec![[0.08, 0.1]], radius: 0.04, ..Default::default() };
    assert!(pn_vision::heal::thing(&p, &beside, None).unwrap().is_none(), "nothing is there")
}
