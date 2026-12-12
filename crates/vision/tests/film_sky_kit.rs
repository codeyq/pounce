//! The sky that films use (`mask::photo::film_sky`, then laid on the edges as `segment` does), on footage of the kit whose sky is known (tests/skies):
//! as it was recorded and as it is shown.
use pn_vision::frames::{Picture, View, Want, grab};
use pn_vision::mask::Mask;
use std::path::PathBuf;

/// What is in tests/skies, its file, how it is recorded, its frames at 1 and at 3 seconds.
const KIT: [(&str, &str, &str, [i64; 2]); 13] = [
    ("zf-ocean", "NIKON Z f/DSC_2103.MOV", "nlog", [120, 360]),
    ("a7-lake", "SONY ILCE-7RM5/C0011.MP4", "slog3-sgamut3cine", [60, 180]),
    ("a7-dunes", "SONY ILCE-7RM5/C0012.MP4", "slog3-sgamut3cine", [24, 72]),
    ("a7-ridge", "SONY ILCE-7RM5/C0013.MP4", "slog3-sgamut3cine", [24, 72]),
    ("a7-milky", "SONY ILCE-7RM5/C0014.MP4", "slog3-sgamut3cine", [24, 72]),
    ("p4-road", "DJI Osmo Pocket 4/DJI_20260903064512_0001_D.MP4", "dlog-dgamut", [60, 180]),
    ("p4-ocean", "DJI Osmo Pocket 4/DJI_20260903065230_0002_D.MP4", "dlog-dgamut", [30, 90]),
    ("m4-terraces", "DJI Mini 4 Pro/DJI_20260903070301_0004_D.MP4", "dlogm", [30, 90]),
    ("m4-lake", "DJI Mini 4 Pro/DJI_20260903071544_0005_D.MP4", "dlogm", [30, 90]),
    ("m4-ridge", "DJI Mini 4 Pro/DJI_20260903072010_0006_D.MP4", "dlogm", [30, 90]),
    ("ip-dusk", "iPhone 17 Pro/IMG_4102.MOV", "applelog", [60, 180]),
    ("hd-dusk", "HD/CLIP0002.MP4", "rec709", [25, 75]),
    ("m4-dunes", "DJI Mini 4 Pro/DJI_20260903080000_0007_D.MP4", "rec709", [30, 90]),
];
fn iou(a: &Mask, t: &Mask) -> f64 {
    assert_eq!((a.w, a.h), (t.w, t.h));
    let (mut i, mut u) = (0.0, 0.0);
    for (x, y) in a.v.iter().zip(&t.v) {
        i += (*x > 127 && *y > 127) as u8 as f64;
        u += (*x > 127 || *y > 127) as u8 as f64
    }
    if u > 0.0 { i / u } else { 1.0 }
}
fn known(id: &str) -> Mask {
    let t = pn_media::load_image(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/skies/{id}.png"))).unwrap();
    Mask { w: t.w, h: t.h, v: t.px.iter().map(|c| if c[0] > 0.5 { 255 } else { 0 }).collect() }
}
fn sheet(name: &str, p: &Picture, m: &Mask) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/film-sky-kit");
    let (w, h) = (p.w as usize, p.h as usize);
    let rgb: Vec<u8> = (0..h).flat_map(|y| p.bgra[y * w * 4..(y + 1) * w * 4].chunks(4).flat_map(|c| [c[2], c[1], c[0]]).chain((0..w).flat_map(|x| [m.v[y * w + x]; 3]).collect::<Vec<_>>()).collect::<Vec<_>>()).collect();
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(format!("{dir}/{name}.png"), pn_vision::synth::png(w * 2, h, &rgb));
}
/// Every take, its IoU.
fn kit() -> Vec<(String, &'static str, f64)> {
    let kit = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit.new");
    let mut rows = vec![];
    for (id, file, space, at) in KIT {
        let Ok(src) = pn_media::open_video(&kit.join(file), 0, pn_media::OpenOptions::default()) else {
            println!("not run: {file}");
            continue;
        };
        for (at, id) in [(at[0], id.to_string()), (at[1], format!("{id}-3"))] {
            let truth = known(&id);
            for (how, view) in [("as recorded", View::Code), ("as shown", View::Display(pn_color::find_space(space).unwrap().space))] {
                let p = grab(&src, at, &Want::picture(480, view)).unwrap().picture.unwrap();
                let raw = pn_vision::mask::photo::film_sky(&p, false).unwrap();
                let m = pn_vision::mask::finish(&pn_vision::mask::Plate::new(&p).unwrap(), &raw, &[], 0.0, true).unwrap();
                let k = iou(&m, &truth);
                println!("{id}, {how}: IoU {k:.3} (before it is laid on the edges {:.3})", iou(&raw, &truth));
                sheet(&format!("{id}-{}", how.replace(' ', "-")), &p, &m);
                rows.push((id.clone(), how, k));
            }
        }
    }
    let mean = rows.iter().map(|r| r.2).sum::<f64>() / rows.len().max(1) as f64;
    println!("mean {mean:.4}, {} of {} below 0.95", rows.iter().filter(|r| r.2 < 0.95).count(), rows.len());
    rows
}
/// As a viewer shows them, as films are looked at (`View::Display`): every one at least 0.95 (the least was 0.959; before the sky of footage was taken with it, dusk was 0.5,
/// terraces 0.61, dunes 0.37). As recorded it is not asked: the dusk of the iPhone in Apple Log stays 0.45.
#[test]
fn skies_of_the_kit_in_films() {
    let low: Vec<_> = kit().into_iter().filter(|r| r.1 == "as shown" && r.2 < 0.95).collect();
    assert!(low.is_empty(), "{low:?}");
}
/// Photographs of tests/ (land, people): how far the sky of films is from that of a photo, and pictures of those that differ.
#[test]
#[ignore = "a measurement"]
fn photographs_as_films() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
    for dir in ["land", "people"] {
        let mut names: Vec<_> = std::fs::read_dir(root.join(dir)).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jpg")).collect();
        names.sort();
        for f in names {
            let i = pn_media::load_image(&f).unwrap();
            let (w, h) = (640u32, (i.h * 640 / i.w).max(2));
            let k = i.w as f32 / w as f32;
            let p = Picture { w, h, bgra: (0..w * h).flat_map(|n| { let c = i.px[((n / w) as f32 * k) as usize * i.w as usize + ((n % w) as f32 * k) as usize]; [c[2], c[1], c[0], 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8) }).collect() };
            let photo = pn_vision::mask::sky_of_photo(&p, false).unwrap();
            let film = pn_vision::mask::photo::film_sky(&p, false).unwrap();
            let name = f.file_stem().unwrap().to_string_lossy().to_string();
            println!("{dir}/{name}: photo {:.3}, film {:.3}, IoU {:.3}", photo.area(), film.area(), iou(&photo, &film));
            if iou(&photo, &film) < 0.98 {
                sheet(&format!("photo-{name}"), &p, &film)
            }
        }
    }
}
