//! A beard is hair: the hair mask takes it, the skin masks leave it, and the skin above it is skin all the same.
mod common;
use common::Reel;
use pn_color::space;
use pn_vision::frames::*;
use pn_vision::mask::*;

fn of(p: &Picture, subject: Subject) -> Mask {
    let (w, h) = (p.w, p.h);
    let px = p.bgra.clone();
    let src = Reel::bgra(w, h, 1, move |_, x, y| { let o = (y * w as usize + x) * 4; [px[o + 2], px[o + 1], px[o]] }).shared();
    let o = SegmentOptions { subject, size: PHOTO, ..Default::default() };
    let t = segment(&src, 7, 0, 0, 0, View::Display(space("srgb")), &o, &Ctl::NONE).unwrap();
    assert!(!t.is_empty(), "{subject:?}");
    let mut m = t[0].get(0).unwrap();
    for x in t.iter().skip(1).filter_map(|t| t.get(0)) {
        m.v.iter_mut().zip(&x.v).for_each(|(a, b)| *a = (*a).max(*b))
    }
    m
}
fn photo(name: &str) -> Picture {
    let img = pn_media::load_image(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/people").join(name)).unwrap();
    let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Picture::from_rgb(img.w, img.h, &rgb)
}
/// Mean of a mask over a little square around a place (a beard is hairs with skin between them).
fn around(m: &Mask, q: [f32; 2], p: &Picture) -> f32 {
    let r = 3i32;
    let mut s = 0.0;
    for j in -r..=r {
        for i in -r..=r {
            s += m.at([q[0] + i as f32 / p.w as f32, q[1] + j as f32 / p.h as f32])
        }
    }
    s / ((2 * r + 1) * (2 * r + 1)) as f32
}
fn wrong(name: &str, m: &Mask, p: &Picture, at: &[(&str, [f32; 2], bool)]) -> Vec<String> {
    // (drawn, where PN_VISION_OUT says: the mask in red)
    if let Ok(d) = std::env::var("PN_VISION_OUT") {
        let mut o = p.rgb();
        for i in 0..(p.w * p.h) as usize {
            let a = m.at([((i as u32 % p.w) as f32 + 0.5) / p.w as f32, ((i as u32 / p.w) as f32 + 0.5) / p.h as f32]) * 0.6;
            o[i * 3] = (o[i * 3] as f32 * (1.0 - a) + 255.0 * a) as u8;
            o[i * 3 + 1] = (o[i * 3 + 1] as f32 * (1.0 - a)) as u8;
            o[i * 3 + 2] = (o[i * 3 + 2] as f32 * (1.0 - a)) as u8;
        }
        std::fs::write(std::path::Path::new(&d).join(format!("beard_{}.png", name.replace(' ', "_"))), pn_vision::synth::png(p.w as usize, p.h as usize, &o)).unwrap()
    }
    let v: Vec<(&str, f32)> = at.iter().map(|(n, q, _)| (*n, around(m, *q, p))).collect();
    println!("{name}: {v:?}");
    v.iter().zip(at).filter(|(x, a)| if a.2 { x.1 < 0.6 } else { x.1 > 0.3 }).map(|(x, _)| format!("{name} {}: {:.2}", x.0, x.1)).collect()
}
/// An astronaut with a full beard in the cupola (NASA iss069e010671, public domain; tests/people/sources.txt).
#[test]
fn a_full_beard_is_hair_and_no_skin() {
    let p = photo("cupola_alneyadi.jpg");
    let skin = [
        ("forehead", [0.675, 0.2125], true),
        ("cheek under the right eye", [0.647, 0.296], true),
        ("cheek under the left eye", [0.708, 0.296], true),
        ("moustache", [0.667, 0.325], false),
        ("beard at the chin", [0.675, 0.379], false),
        ("beard at the right jaw", [0.642, 0.358], false),
        ("beard at the left jaw", [0.714, 0.346], false),
    ];
    let mut bad = wrong("skin", &of(&p, Subject::Skin), &p, &skin);
    bad.extend(wrong("face skin", &of(&p, Subject::FaceSkin), &p, &skin));
    // (hair is soft at its edges and where it is thin: the beard is asked to be hair nearly as much as the hair on the head is)
    let hair = of(&p, Subject::Hair);
    let head = [[0.681, 0.167], [0.694, 0.167], [0.739, 0.242]].iter().map(|q| around(&hair, *q, &p)).sum::<f32>() / 3.0;
    let beard = [("moustache", [0.667, 0.325]), ("beard at the chin", [0.675, 0.379]), ("beard at the right jaw", [0.642, 0.358]), ("beard at the left jaw", [0.714, 0.346])];
    let none = [("forehead", [0.675, 0.2125]), ("cheek under the right eye", [0.647, 0.296]), ("sweatshirt under the beard", [0.722, 0.421]), ("sweatshirt", [0.75, 0.525]), ("wall above the head", [0.664, 0.125]), ("frame of the window behind the ear", [0.7514, 0.345])];
    let b: Vec<(&str, f32)> = beard.iter().map(|(n, q)| (*n, around(&hair, *q, &p))).collect();
    let n: Vec<(&str, f32)> = none.iter().map(|(n, q)| (*n, around(&hair, *q, &p))).collect();
    println!("hair: on the head {head:.2}, beard {b:?}, none {n:?}");
    assert!(head > 0.3, "{head}");
    bad.extend(b.iter().filter(|x| x.1 < 0.8 * head).map(|x| format!("hair {}: {:.2} (on the head {head:.2})", x.0, x.1)));
    bad.extend(n.iter().filter(|x| x.1 > 0.15).map(|x| format!("hair {}: {:.2}", x.0, x.1)));
    // (drawn too, where PN_VISION_OUT says)
    wrong("hair", &hair, &p, &[]);
    assert!(bad.is_empty(), "{bad:?}");
}
/// Real photographs, where they are at hand (PN_HAIR_PHOTOS, paths split by ':'): each with its hair in red, into PN_VISION_OUT. Nothing is asked of them.
#[test]
fn hair_of_photographs_is_drawn() {
    let (Ok(list), Ok(_)) = (std::env::var("PN_HAIR_PHOTOS"), std::env::var("PN_VISION_OUT")) else { return };
    for f in list.split(':') {
        let img = pn_media::load_image(std::path::Path::new(f)).unwrap();
        let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        let p = Picture::from_rgb(img.w, img.h, &rgb);
        let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().to_string();
        wrong(&format!("hair of {name}"), &of(&p, Subject::Hair), &p, &[]);
    }
}
