//! What landscapes are made of, in photographs (tests/land: Carol M. Highsmith, Library of Congress, public domain): each kind is found where it is, and not where something else is.
use pn_vision::frames::Picture;
use pn_vision::mask::{Mask, Subject, photo};

fn load(name: &str) -> Picture {
    let i = pn_media::load_image(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/land").join(name)).unwrap();
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Picture::from_rgb(i.w, i.h, &rgb)
}
fn find(p: &Picture, s: Subject) -> Mask {
    let m = photo::land(p, false, s.of_land().unwrap()).unwrap();
    assert_eq!((m.w, m.h), (p.w, p.h));
    m
}
/// How much of a box (left, top, right, bottom in hundredths of the photo) it covers.
fn covers(m: &Mask, b: [f32; 4]) -> f32 {
    let at = |k: usize, i: u32| (b[k] + (b[k + 2] - b[k]) * (i as f32 + 0.5) / 40.0) / 100.0;
    (0..1600).map(|i| m.at([at(0, i % 40), at(1, i / 40)])).sum::<f32>() / 1600.0
}
struct Case {
    name: &'static str,
    of: Subject,
    is: &'static [[f32; 4]],
    not: &'static [[f32; 4]],
}
#[test]
fn each_kind_is_where_it_is() {
    use Subject::*;
    let mut bad = vec![];
    for c in [
        // a lake in the evening, trees and a house on its shore
        Case { name: "h48671.jpg", of: Water, is: &[[2.0, 68.0, 98.0, 98.0]], not: &[[0.0, 0.0, 100.0, 35.0], [5.0, 45.0, 25.0, 50.0]] },
        Case { name: "h48671.jpg", of: Plants, is: &[[8.0, 45.0, 24.0, 50.0]], not: &[[0.0, 0.0, 100.0, 35.0], [2.0, 68.0, 98.0, 98.0]] },
        // a road over a bridge, before a wall of rock
        Case { name: "h53581.jpg", of: Ground, is: &[[25.0, 78.0, 70.0, 98.0]], not: &[[0.0, 0.0, 100.0, 11.0], [10.0, 40.0, 40.0, 46.0]] },
        Case { name: "h53581.jpg", of: Mountains, is: &[[5.0, 40.0, 40.0, 46.0], [72.0, 19.0, 95.0, 28.0]], not: &[[0.0, 0.0, 100.0, 11.0], [25.0, 78.0, 70.0, 98.0]] },
        // a red barn in the meadows
        Case { name: "h46756.jpg", of: Buildings, is: &[[74.0, 54.0, 92.0, 60.0]], not: &[[0.0, 0.0, 100.0, 14.0], [30.0, 75.0, 60.0, 98.0]] },
        Case { name: "h46756.jpg", of: Plants, is: &[[30.0, 75.0, 60.0, 98.0]], not: &[[0.0, 0.0, 100.0, 14.0], [74.0, 54.0, 92.0, 60.0]] },
    ] {
        let m = find(&load(c.name), c.of);
        let (is, not): (Vec<f32>, Vec<f32>) = (c.is.iter().map(|b| covers(&m, *b)).collect(), c.not.iter().map(|b| covers(&m, *b)).collect());
        println!("{} {:?}: {is:.2?}, beside it {not:.2?}", c.name, c.of);
        if is.iter().any(|v| *v < 0.7) || not.iter().any(|v| *v > 0.05) {
            bad.push(format!("{} {:?}: {is:.2?}, beside it {not:.2?}", c.name, c.of))
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"))
}
/// What is not there is not found.
#[test]
fn what_is_not_there_is_not_found() {
    for of in [Subject::Water, Subject::Mountains] {
        assert_eq!(find(&load("h46756.jpg"), of).area(), 0.0, "{of:?}")
    }
    let grey = Picture::from_rgb(640, 480, &vec![128; 640 * 480 * 3]);
    for of in [Subject::Water, Subject::Plants, Subject::Buildings, Subject::Mountains, Subject::Ground] {
        assert_eq!(find(&grey, of).area(), 0.0, "{of:?}")
    }
}
