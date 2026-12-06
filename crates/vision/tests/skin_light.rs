//! Skin in a light that falls from one side: the cheek in the shade is as much skin as the one in the light, and the edge between them is no edge of the mask.
mod common;
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use common::Reel;
use people::*;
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
    // (everybody together)
    let mut m = t[0].get(0).unwrap();
    for x in t.iter().skip(1).filter_map(|t| t.get(0)) {
        m.v.iter_mut().zip(&x.v).for_each(|(a, b)| *a = (*a).max(*b))
    }
    m
}
/// A portrait whose light falls off across the face: at the far cheek it is `dim` of what it is at the near one.
fn side_lit(k: usize, dim: f32) -> (Picture, [f32; 2], f32) {
    let (w, h) = (1440u32, 1440u32);
    let (head, size) = ([0.5, 0.4], 0.16);
    let mut p = portrait(w, h, &[Place { who: Person::cast(k), head, size }], 1.0);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let a = ((x as f32 / w as f32 - (head[0] - 0.6 * size)) / (1.2 * size)).clamp(0.0, 1.0);
            let f = 1.0 + (dim - 1.0) * a * a * (3.0 - 2.0 * a);
            let o = (y * w as usize + x) * 4;
            // (in linear light, as a shade is)
            for c in 0..3 {
                let v = pn_color::Transfer::Srgb.decode(p.bgra[o + c] as f64 / 255.0) * f as f64;
                p.bgra[o + c] = (pn_color::Transfer::Srgb.encode(v) * 255.0).round() as u8
            }
        }
    }
    (p, head, size)
}
#[test]
fn the_cheek_in_the_shade_is_skin_too() {
    for (k, dim) in [(0, 0.25), (1, 0.25), (3, 0.2)] {
        let (p, head, size) = side_lit(k, dim);
        if let Ok(d) = std::env::var("PN_VISION_OUT") {
            std::fs::write(std::path::Path::new(&d).join(format!("side{k}.png")), pn_vision::synth::png(p.w as usize, p.h as usize, &p.rgb())).unwrap()
        }
        let place = |a: f32, d: f32| [head[0] + a * size, head[1] + d * size];
        let skin = of(&p, Subject::Skin);
        let at = [("lit cheek", place(-0.35, 0.3), true), ("shaded cheek", place(0.35, 0.3), true), ("shaded jaw", place(0.3, 0.75), true), ("above the forehead", place(0.0, -1.0), false)];
        let v: Vec<(&str, f32)> = at.iter().map(|(n, q, _)| (*n, skin.at(*q))).collect();
        println!("{k}: {v:?}");
        assert!(v.iter().zip(&at).all(|(x, a)| if a.2 { x.1 > 0.7 } else { x.1 < 0.3 }), "{k}: {v:?}");
    }
}
/// Two astronauts in the cupola of the station (NASA iss074e0604606, public domain; tests/people/sources.txt): her face lies in the light of the cabin on one
/// side and in the blue light of the window on the other. All of her face and his is skin; their hair, shirts and what is behind are none.
#[test]
fn a_face_half_in_the_blue_shade_is_skin_all_over() {
    let img = pn_media::load_image(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/people/cupola_two.jpg")).unwrap();
    let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    let p = Picture::from_rgb(img.w, img.h, &rgb);
    let m = of(&p, Subject::Skin);
    let at = [
        ("her cheek in the shade", [0.10, 0.66], true),
        ("her jaw in the shade", [0.12, 0.72], true),
        ("her neck in the shade", [0.059, 0.742], true),
        ("her throat above the collar", [0.106, 0.85], true),
        ("her cheek in the light", [0.19, 0.67], true),
        ("his forehead", [0.52, 0.71], true),
        ("her hair", [0.02, 0.48], false),
        ("her collar", [0.08, 0.92], false),
        ("his shirt", [0.45, 0.95], false),
        ("his hair", [0.575, 0.655], false),
        ("behind him", [0.68, 0.70], false),
    ];
    let v: Vec<(&str, f32)> = at.iter().map(|(n, q, _)| (*n, m.at(*q))).collect();
    println!("{v:?}");
    let wrong: Vec<&(&str, f32)> = v.iter().zip(&at).filter(|(x, a)| if a.2 { x.1 < 0.6 } else { x.1 > 0.3 }).map(|x| x.0).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}
/// Real photographs, where they are at hand (PN_SKIN_PHOTOS, paths split by ':'): each with its skin in red, into PN_VISION_OUT. Nothing is asked of them.
#[test]
fn skin_of_photographs_is_drawn() {
    let (Ok(list), Ok(out)) = (std::env::var("PN_SKIN_PHOTOS"), std::env::var("PN_VISION_OUT")) else { return };
    for f in list.split(':') {
        let img = pn_media::load_image(std::path::Path::new(f)).unwrap();
        let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        let p = Picture::from_rgb(img.w, img.h, &rgb);
        let t = std::time::Instant::now();
        let m = of(&p, Subject::Skin);
        println!("{f}: {} ms", t.elapsed().as_millis());
        let mut o = p.rgb();
        for i in 0..(p.w * p.h) as usize {
            let a = m.at([((i as u32 % p.w) as f32 + 0.5) / p.w as f32, ((i as u32 / p.w) as f32 + 0.5) / p.h as f32]) * 0.6;
            o[i * 3] = (o[i * 3] as f32 * (1.0 - a) + 255.0 * a) as u8;
            o[i * 3 + 1] = (o[i * 3 + 1] as f32 * (1.0 - a)) as u8;
            o[i * 3 + 2] = (o[i * 3 + 2] as f32 * (1.0 - a)) as u8;
        }
        let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().to_string();
        std::fs::write(std::path::Path::new(&out).join(format!("{name}.png")), pn_vision::synth::png(p.w as usize, p.h as usize, &o)).unwrap()
    }
}
