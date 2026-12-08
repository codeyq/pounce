//! Skin and hair of people in photographs (tests/people/sources.txt): each is where it is, of whoever it is and whatever is beside it, and nowhere else.
mod common;
use common::Reel;
use pn_color::space;
use pn_vision::frames::*;
use pn_vision::mask::*;

fn photo(name: &str) -> Picture {
    let img = pn_media::load_image(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/people").join(name)).unwrap();
    let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Picture::from_rgb(img.w, img.h, &rgb)
}
/// Of everybody together; nothing where there is none of it.
fn of(p: &Picture, subject: Subject) -> Mask {
    let (w, h) = (p.w, p.h);
    let px = p.bgra.clone();
    let src = Reel::bgra(w, h, 1, move |_, x, y| { let o = (y * w as usize + x) * 4; [px[o + 2], px[o + 1], px[o]] }).shared();
    let o = SegmentOptions { subject, size: PHOTO, ..Default::default() };
    let t = segment(&src, 7, 0, 0, 0, View::Display(space("srgb")), &o, &Ctl::NONE).unwrap();
    let mut m = Mask::empty(w, h);
    for x in t.iter().filter_map(|t| t.get(0)) {
        m.v.iter_mut().zip(&x.v).for_each(|(a, b)| *a = (*a).max(*b))
    }
    m
}
/// Mean of a mask over a little square around a place.
fn around(m: &Mask, q: [f32; 2]) -> f32 {
    let r = 3i32;
    (-r..=r).flat_map(|j| (-r..=r).map(move |i| (i, j))).map(|(i, j)| m.at([q[0] + i as f32 / m.w as f32, q[1] + j as f32 / m.h as f32])).sum::<f32>() / ((2 * r + 1) * (2 * r + 1)) as f32
}
/// What is not as it should be: all of it where it is wanted, none of it elsewhere.
fn wrong(name: &str, p: &Picture, m: &Mask, at: &[(&str, [f32; 2], bool)]) -> Vec<String> {
    // (drawn, where PN_VISION_OUT says: the mask in red)
    if let Ok(d) = std::env::var("PN_VISION_OUT") {
        let mut o = p.rgb();
        for (i, v) in m.v.iter().enumerate() {
            let a = *v as f32 / 255.0 * 0.6;
            [255.0, 0.0, 0.0].iter().enumerate().for_each(|(c, t)| o[i * 3 + c] = (o[i * 3 + c] as f32 * (1.0 - a) + t * a) as u8)
        }
        std::fs::write(std::path::Path::new(&d).join(format!("{}.png", name.replace(' ', "_"))), pn_vision::synth::png(p.w as usize, p.h as usize, &o)).unwrap()
    }
    let v: Vec<(&str, f32)> = at.iter().map(|(n, q, _)| (*n, around(m, *q))).collect();
    println!("{name}: {v:?}");
    v.iter().zip(at).filter(|(x, a)| if a.2 { x.1 < 0.85 } else { x.1 > 0.2 }).map(|(x, _)| format!("{name}, {}: {:.2}", x.0, x.1)).collect()
}
/// Her neck lies in the shade, and the shirt throws green light on it: all of it is skin, down to the collar and below the chain.
#[test]
fn a_neck_in_the_shade_is_skin_without_a_hole() {
    let p = photo("neck.jpg");
    let at = [
        ("cheek", [0.40, 0.40], true),
        ("where the green light falls", [0.228, 0.515], true),
        ("neck on the side of the shade", [0.17, 0.60], true),
        ("throat", [0.43, 0.72], true),
        ("below the chain", [0.425, 0.965], true),
        ("collar", [0.20, 0.80], false),
        ("shirt", [0.75, 0.93], false),
        ("hair", [0.10, 0.20], false),
    ];
    let mut bad = wrong("neck", &p, &of(&p, Subject::Skin), &at);
    // a small light of a colour that no skin has, without an edge: a lamp, or the sun through a glass
    let mut lit = p.clone();
    let (at, wide) = ([0.33, 0.60], 0.018 * p.w as f32);
    for (i, px) in lit.bgra.chunks_exact_mut(4).enumerate() {
        let d = [(i as u32 % p.w) as f32 - at[0] * p.w as f32, (i as u32 / p.w) as f32 - at[1] * p.h as f32];
        let a = (-(d[0] * d[0] + d[1] * d[1]) / (2.0 * wide * wide)).exp();
        [0.55, 1.0, 0.6].iter().enumerate().for_each(|(c, k)| px[c] = (px[c] as f32 * (1.0 + a * (k - 1.0))).round() as u8)
    }
    bad.extend(wrong("neck in a green light", &lit, &of(&lit, Subject::Skin), &[("where it falls", at, true), ("beside it", [0.25, 0.60], true)]));
    assert!(bad.is_empty(), "{bad:?}");
}
/// Under her jaw lies a line of shade, as dark as her hair and as hard: it is skin, as what is above and below it.
#[test]
fn the_shade_under_a_jaw_is_skin() {
    let p = photo("jaw.jpg");
    let at = [("cheek", [0.38, 0.40], true), ("under the jaw", [0.477, 0.521], true), ("neck", [0.53, 0.58], true), ("hair", [0.42, 0.14], false), ("collar", [0.33, 0.55], false)];
    let bad = wrong("jaw", &p, &of(&p, Subject::Skin), &at);
    assert!(bad.is_empty(), "{bad:?}");
}
/// A white suit in the shade of a head is no skin, nor is what is within its collar; and none of it is hair.
#[test]
fn a_suit_beside_a_face_is_no_skin() {
    let p = photo("suit.jpg");
    let suit = [("suit beside the ear", [0.611, 0.1976], false), ("suit behind the head", [0.622, 0.17], false), ("suit on the other side", [0.385, 0.20], false), ("within the collar", [0.425, 0.275], false)];
    let skin = [("cheek", [0.463, 0.21], true), ("neck", [0.498, 0.294], true), ("forehead", [0.49, 0.14], true)];
    let mut bad = wrong("suit skin", &p, &of(&p, Subject::Skin), &[&suit[..], &skin[..]].concat());
    bad.extend(wrong("suit hair", &p, &of(&p, Subject::Hair), &suit));
    assert!(bad.is_empty(), "{bad:?}");
}
/// A bald head is skin up to its top, where it shines; dark skin, whose light and shine are further apart than of light skin.
#[test]
fn a_bald_head_is_skin_up_to_its_top() {
    let p = photo("bald.jpg");
    let top = [("top of the head", [0.459, 0.212]), ("where it shines", [0.56, 0.232])];
    let at = [("forehead", [0.42, 0.25], true), ("cheek", [0.546, 0.363], true), ("neck", [0.50, 0.50], true), ("ear", [0.655, 0.36], true), ("collar", [0.35, 0.60], false), ("wall", [0.80, 0.30], false)];
    for of_face in [Subject::Skin, Subject::FaceSkin] {
        let all: Vec<(&str, [f32; 2], bool)> = top.iter().map(|(n, q)| (*n, *q, true)).chain(at.iter().copied().filter(|a| of_face == Subject::Skin || !matches!(a.0, "neck" | "ear"))).collect();
        let bad = wrong(&format!("bald {of_face:?}"), &p, &of(&p, of_face), &all);
        assert!(bad.is_empty(), "{bad:?}");
    }
    let none: Vec<(&str, [f32; 2], bool)> = top.iter().map(|(n, q)| (*n, *q, false)).collect();
    let bad = wrong("bald Hair", &p, &of(&p, Subject::Hair), &none);
    assert!(bad.is_empty(), "{bad:?}");
}
/// Her hair hangs beside his face, of nearly the colour of his skin: it is hers and hair, not his and skin.
#[test]
fn hair_beside_somebody_elses_face_is_no_skin() {
    let p = photo("side_by_side.jpg");
    let hair = [("her hair beside him", [0.503, 0.484]), ("her hair below", [0.512, 0.565])];
    let skin = [("her cheek", [0.30, 0.45], true), ("his cheek", [0.66, 0.53], true), ("his chin", [0.655, 0.61], true), ("her hair on top", [0.33, 0.17], false)];
    let at: Vec<(&str, [f32; 2], bool)> = hair.iter().map(|(n, q)| (*n, *q, false)).chain(skin).collect();
    let mut bad = wrong("beside skin", &p, &of(&p, Subject::Skin), &at);
    // (the last of it before his ear, which is nearer to his eyes than to hers)
    bad.extend(wrong("beside face", &p, &of(&p, Subject::FaceSkin), &[&at[..], &[("her hair before his ear", [0.524, 0.469], false)]].concat()));
    let at: Vec<(&str, [f32; 2], bool)> = hair.iter().map(|(n, q)| (*n, *q, true)).chain(skin.map(|(n, q, t)| (n, q, !t))).collect();
    bad.extend(wrong("beside hair", &p, &of(&p, Subject::Hair), &at));
    assert!(bad.is_empty(), "{bad:?}");
}
/// Hair that is wanted, and what is none; and of skin the other way round: none of that hair.
fn hair_and_skin(name: &str, hair: &[(&str, [f32; 2])], none: &[(&str, [f32; 2])]) -> Vec<String> {
    let p = photo(name);
    let at: Vec<(&str, [f32; 2], bool)> = hair.iter().map(|(n, q)| (*n, *q, true)).chain(none.iter().map(|(n, q)| (*n, *q, false))).collect();
    let mut bad = wrong(&format!("{name} hair"), &p, &of(&p, Subject::Hair), &at);
    let at: Vec<(&str, [f32; 2], bool)> = hair.iter().map(|(n, q)| (*n, *q, false)).chain(none.iter().filter(|x| x.0 == "cheek").map(|(n, q)| (*n, *q, true))).collect();
    for s in [Subject::Skin, Subject::FaceSkin] {
        bad.extend(wrong(&format!("{name} {s:?}"), &p, &of(&p, s), &at))
    }
    bad
}
/// Light hair to the shoulders, on both sides and before the ears: all of it is hair and none of it skin, and the collar and the black shirt beside it are neither.
#[test]
fn long_hair_is_hair_down_to_its_end() {
    let hair = [("crown", [0.48, 0.12]), ("left, as high as the ear", [0.272, 0.442]), ("left, below the jaw", [0.247, 0.713]), ("right, as high as the ear", [0.713, 0.476]), ("right, below the jaw", [0.747, 0.696])];
    let none = [("cheek", [0.43, 0.51]), ("neck", [0.54, 0.75]), ("shirt", [0.622, 0.815]), ("collar", [0.413, 0.747]), ("shoulder", [0.147, 0.866]), ("flag", [0.10, 0.35])];
    let bad = hair_and_skin("long.jpg", &hair, &none);
    assert!(bad.is_empty(), "{bad:?}");
}
/// Dark curls, half of them in the shade.
#[test]
fn curls_in_the_shade_are_hair() {
    let hair = [("crown", [0.543, 0.10]), ("left, as high as the ear", [0.33, 0.49]), ("left, below the jaw", [0.327, 0.82]), ("right", [0.755, 0.33])];
    let none = [("cheek", [0.58, 0.55]), ("suit", [0.60, 0.95]), ("wall", [0.92, 0.5])];
    let bad = hair_and_skin("curls.jpg", &hair, &none);
    assert!(bad.is_empty(), "{bad:?}");
}
/// Hair that is tied hangs behind the neck, with nothing of it between there and the head; ears and neck are none.
#[test]
fn hair_behind_a_neck_is_hair() {
    let hair = [("crown", [0.48, 0.15]), ("behind the neck", [0.631, 0.627])];
    let none = [("cheek", [0.40, 0.52]), ("neck", [0.469, 0.70]), ("ear", [0.666, 0.46]), ("collar", [0.62, 0.82]), ("wall", [0.85, 0.3])];
    let bad = hair_and_skin("tail.jpg", &hair, &none);
    assert!(bad.is_empty(), "{bad:?}");
}
/// Her hair shines on top as her skin does, and hangs before the sleeve of who stands behind her: it is hair, and his sleeve is not.
#[test]
fn hair_that_shines_is_hair_and_a_sleeve_behind_it_is_not() {
    let hair = [("crown", [0.493, 0.602]), ("before his sleeve", [0.383, 0.735]), ("left, below the jaw", [0.429, 0.877]), ("right, below the jaw", [0.636, 0.848]), ("his hair", [0.143, 0.21])];
    let none = [("cheek", [0.471, 0.746]), ("neck", [0.529, 0.89]), ("shoulder", [0.686, 0.94]), ("his sleeve", [0.307, 0.819]), ("wall", [0.857, 0.731])];
    let bad = hair_and_skin("over.jpg", &hair, &none);
    assert!(bad.is_empty(), "{bad:?}");
}
/// Her hair has nearly the colour of her skin and lies as smoothly: it is hair all the same, before the ears and down to the suit.
#[test]
fn hair_of_the_colour_of_skin_is_hair() {
    let hair = [("crown", [0.545, 0.12]), ("left, as high as the ear", [0.348, 0.429]), ("left, below the jaw", [0.26, 0.74]), ("right, as high as the ear", [0.70, 0.429]), ("right, below the jaw", [0.78, 0.72])];
    let none = [("cheek", [0.473, 0.471]), ("collar", [0.521, 0.83]), ("suit", [0.938, 0.943]), ("wall", [0.128, 0.286])];
    let bad = hair_and_skin("pale.jpg", &hair, &none);
    assert!(bad.is_empty(), "{bad:?}");
}
