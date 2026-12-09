//! What somebody wears on the head, and people whose faces are not seen: photographs of the tests (tests/people/sources.txt) with something drawn over them.
mod common;
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use common::Reel;
use pn_color::space;
use pn_vision::frames::*;
use pn_vision::mask::*;

fn photo(name: &str) -> Picture {
    let img = pn_media::load_image(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/people").join(name)).unwrap();
    let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Picture::from_rgb(img.w, img.h, &rgb)
}
/// Every pixel anew: its place in shares of the picture, and its colour (red, green, blue).
fn drawn(p: &Picture, f: impl Fn(f32, f32, [f32; 3]) -> [f32; 3]) -> Picture {
    let mut o = p.clone();
    for (i, c) in o.bgra.chunks_exact_mut(4).enumerate() {
        let (x, y) = (((i as u32 % p.w) as f32 + 0.5) / p.w as f32, ((i as u32 / p.w) as f32 + 0.5) / p.h as f32);
        let v = f(x, y, [c[2] as f32, c[1] as f32, c[0] as f32]);
        (0..3).for_each(|k| c[2 - k] = v[k].round().clamp(0.0, 255.0) as u8)
    }
    o
}
fn ellipse(x: f32, y: f32, c: [f32; 2], r: [f32; 2]) -> f32 {
    ((x - c[0]) / r[0]).hypot((y - c[1]) / r[1])
}
/// Of everybody together, or of whoever is at a place; None: there is none of it.
fn found(p: &Picture, subject: Subject, at: Option<[f32; 2]>) -> Option<Mask> {
    let (w, h) = (p.w, p.h);
    let px = p.bgra.clone();
    let src = Reel::bgra(w, h, 1, move |_, x, y| { let o = (y * w as usize + x) * 4; [px[o + 2], px[o + 1], px[o]] }).shared();
    let o = SegmentOptions { subject, size: PHOTO, at, ..Default::default() };
    let t = segment(&src, 7, 0, 0, 0, View::Display(space("srgb")), &o, &Ctl::NONE).unwrap();
    let mut all: Option<Mask> = None;
    for x in t.iter().filter_map(|t| t.get(0)) {
        match &mut all {
            Some(m) => m.v.iter_mut().zip(&x.v).for_each(|(a, b)| *a = (*a).max(*b)),
            None => all = Some(x),
        }
    }
    all
}
/// What is not as it should be: all of it where it is wanted, none of it elsewhere.
fn wrong(name: &str, m: &Option<Mask>, at: &[(&str, [f32; 2], bool)]) -> Vec<String> {
    let v: Vec<f32> = at.iter().map(|a| m.as_ref().map_or(0.0, |m| m.at(a.1))).collect();
    println!("{name}: {:?}", at.iter().zip(&v).map(|(a, v)| (a.0, *v)).collect::<Vec<_>>());
    at.iter().zip(&v).filter(|(a, v)| if a.2 { **v < 0.8 } else { **v > 0.2 }).map(|(a, v)| format!("{name}, {}: {v:.2}", a.0)).collect()
}
/// A scarf around a head: it is worn, all of it, and no hair. The same head without it has hair.
#[test]
fn a_scarf_around_a_head_is_worn() {
    let bare = photo("tail.jpg");
    let p = drawn(&bare, |x, y, c| {
        let face = ellipse(x, y, [0.452, 0.47], [0.165, 0.24]) < 1.0;
        let head = ellipse(x, y, [0.475, 0.42], [0.235, 0.345]) < 1.0;
        let neck = (0.55..0.9).contains(&y) && (x - 0.46).abs() < 0.2 + (y - 0.7).max(0.0) * 0.9;
        if face || !(head || neck) {
            return c;
        }
        let (a, b) = (x * bare.w as f32, y * bare.h as f32);
        let fold = ((a * 0.6 + b * 1.1 + 60.0 * (b / 90.0).sin()) / 26.0).sin() * 0.5 + 0.5;
        [60.0, 45.0, 90.0].map(|v| v * (0.75 + 0.5 * fold))
    });
    let scarf = [("above the forehead", [0.46, 0.15]), ("beside the face", [0.68, 0.45]), ("on the other side", [0.265, 0.45]), ("below the chin", [0.46, 0.8])];
    let of = |yes: bool, cheek: bool| -> Vec<(&'static str, [f32; 2], bool)> { scarf.iter().map(|(n, q)| (*n, *q, yes)).chain([("cheek", [0.38, 0.5], cheek)]).collect() };
    let mut bad = wrong("scarf clothes", &found(&p, Subject::Clothes, None), &of(true, false));
    bad.extend(wrong("scarf hair", &found(&p, Subject::Hair, None), &of(false, false)));
    bad.extend(wrong("scarf skin", &found(&p, Subject::Skin, None), &of(false, true)));
    bad.extend(wrong("bare hair", &found(&bare, Subject::Hair, None), &[("on top", [0.46, 0.15], true)]));
    bad.extend(wrong("bare clothes", &found(&bare, Subject::Clothes, None), &[("on top", [0.46, 0.15], false), ("suit", [0.2, 0.93], true)]));
    assert!(bad.is_empty(), "{bad:?}")
}
/// A knitted hat on long hair: the hat is worn, and the hair below it is hair, not skin.
#[test]
fn hair_below_a_hat_is_hair() {
    let bare = photo("long.jpg");
    let p = drawn(&bare, |x, y, c| {
        let (mid, half) = ([0.475, 0.31], [0.245, 0.27]);
        let a = ((x - mid[0]) / half[0]).clamp(-1.0, 1.0);
        let rim = 0.3 - 0.06 * (1.0 - a * a);
        if ellipse(x, y, mid, half) > 1.0 || y > rim {
            return c;
        }
        // (ribs, and a brim that is turned up)
        let t = a.asin();
        let knit = 0.62 + 0.15 * ((t * 46.0).sin() + 1.0) + 0.06 * ((y * bare.w as f32 / 5.0).sin() + 1.0);
        [45.0, 45.0, 50.0].map(|v| v * knit * (1.0 - 0.22 * t.abs()) * if y > rim - 0.09 { 1.15 } else { 1.0 })
    });
    let at = |hat: bool, hair: bool, skin: bool, suit: bool| [("hat", [0.48, 0.15], hat), ("hair to the left", [0.265, 0.5], hair), ("hair to the right", [0.72, 0.66], hair), ("cheek", [0.42, 0.5], skin), ("suit", [0.3, 0.88], suit)];
    let mut bad = wrong("hat hair", &found(&p, Subject::Hair, None), &at(false, true, false, false));
    bad.extend(wrong("hat clothes", &found(&p, Subject::Clothes, None), &at(true, false, false, true)));
    bad.extend(wrong("hat skin", &found(&p, Subject::Skin, None), &at(false, false, true, false)));
    assert!(bad.is_empty(), "{bad:?}")
}
/// Somebody from behind: what can be told without a face is told, of everybody and of whoever is at a place.
#[test]
fn somebody_from_behind_has_hair_and_wears_something() {
    let face = photo("long.jpg");
    // (hair over all of the face, in streaks)
    let mut s = 7u32;
    let mut rnd = || { s = s.wrapping_mul(1664525).wrapping_add(1013904223); (s >> 16) as f32 / 65535.0 };
    let raw: Vec<f32> = (0..face.w as usize + 64).map(|_| rnd()).collect();
    let mean = |x: usize, n: usize| raw[x..x + n].iter().sum::<f32>() / n as f32;
    let streak: Vec<f32> = (0..face.w as usize).map(|x| 0.6 + 0.8 * (mean(x, 5) - 0.5) + 1.6 * (mean(x, 41) - 0.5)).collect();
    let p = drawn(&face, |x, y, c| {
        if ellipse(x, y, [0.5, 0.5], [0.2, 0.36]) > 1.0 {
            return c;
        }
        let a = (x * face.w as f32 + 12.0 * (y * face.h as f32 / 70.0).sin()) as usize;
        [205.0, 180.0, 135.0].map(|v| v * streak[a.min(streak.len() - 1)] * (1.1 - 0.3 * y))
    });
    assert!(!has_face(&p).unwrap() && has_face(&face).unwrap());
    let at = |hair: bool| [("crown", [0.5, 0.25], hair), ("back of the head", [0.5, 0.5], hair), ("beside it", [0.3, 0.55], hair), ("suit", [0.2, 0.93], !hair), ("behind them", [0.06, 0.3], false)];
    let mut bad = vec![];
    for who in [None, Some([0.5, 0.5])] {
        bad.extend(wrong("behind hair", &found(&p, Subject::Hair, who), &at(true)));
        bad.extend(wrong("behind clothes", &found(&p, Subject::Clothes, who), &at(false)))
    }
    // (of a face nothing is)
    bad.extend(wrong("behind lips", &found(&p, Subject::Lips, None), &[("anywhere", [0.5, 0.5], false)]));
    assert!(bad.is_empty(), "{bad:?}")
}
/// Whether a face is seen: where no teeth are found, it says whether a mouth is closed or nobody is there.
#[test]
fn a_photo_has_a_face_or_none() {
    use people::*;
    let p = portrait(1200, 900, &[Place { who: Person::cast(1), head: [0.5, 0.4], size: 0.2 }], 1.0);
    let nobody = drawn(&p, |_, y, _| [90.0 + 60.0 * y; 3]);
    assert!(has_face(&p).unwrap() && !has_face(&nobody).unwrap())
}
