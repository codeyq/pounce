//! photo-develop and photo-albums: photographs go through the nodes of film at the size of their files; crops, straightening, shapes; albums, ratings, search,
//! the lightbox, tags for many, and files that are what their settings say.
mod cutting;
use cutting::*;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct Desk {
    f: Film,
    dir: PathBuf,
}
fn desk(name: &str) -> Desk {
    let f = picture_film(&format!("photo-{name}"), 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let dir = f.dir.join("photos");
    std::fs::create_dir_all(&dir).unwrap();
    Desk { f, dir }
}
/// Where a pixel of a photo lies, in its colours; sRGB.
fn places(x: f64, y: f64) -> [f32; 3] {
    [(0.1 + 0.8 * x) as f32, (0.1 + 0.8 * y) as f32, (0.5 + 0.2 * (x * 9.0).sin() * (y * 7.0).cos()) as f32]
}
impl Desk {
    fn photo(&self, name: &str, (w, h): (u32, u32)) -> PathBuf {
        let p = self.dir.join(name);
        let px = (0..w * h).map(|i| { let c = places(((i % w) as f64 + 0.5) / w as f64, ((i / w) as f64 + 0.5) / h as f64); [c[0], c[1], c[2], 1.0] }).collect();
        let f = if name.ends_with("jpg") { ImageFormat::Jpeg } else { ImageFormat::Png16 };
        pn_media::save_image(&p, &Image { w, h, px, color_space: "srgb".into() }, f, 1.0).unwrap();
        p
    }
    fn import(&self, p: &Path) -> String {
        self.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string()
    }
    /// A photo in an album of its own: (media, clip, album).
    fn alone(&self, name: &str, size: (u32, u32)) -> (String, String, String) {
        let m = self.import(&self.photo(name, size));
        let o = self.f.call("photo", json!({"op": "album", "name": format!("Album of {name}"), "ids": [m]}));
        (m, o["added"][0]["clip"].as_str().unwrap().into(), o["album"].as_str().unwrap().into())
    }
    fn out(&self, name: &str, more: Value) -> (Image, Value) {
        let d = self.dir.join(name);
        let mut a = json!({"op": "export", "folder": d, "format": "png", "space": "srgb", "metadata": "none"});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let o = self.f.call("photo", a);
        // (it is a job of the render queue: it is taken out again, so that the project and its history are as they were)
        self.f.undo();
        (pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap(), o)
    }
}
fn far(i: &Image, want: impl Fn(u32, u32) -> Option<[f32; 3]>) -> f32 {
    let mut m = 0f32;
    for (k, c) in i.px.iter().enumerate() {
        if let Some(w) = want(k as u32 % i.w, k as u32 / i.w) {
            m = m.max((0..3).map(|j| (c[j] - w[j]).abs()).fold(0.0, f32::max))
        }
    }
    m
}
/// "Grade stills at source resolution with node tools", "45 MP still golden": 8256 x 5504 pixels of known light come out as they are, and with a stop more
/// light as twice as much, every one of them; and they are the pixels that a frame of film of that size has that is graded alike.
#[test]
fn forty_five_megapixels() {
    let d = desk("45mp");
    let (w, h) = (8256u32, 5504u32);
    let light = |x: u32, y: u32| -> [f32; 3] {
        let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(1_640_531_527)) >> 20;
        [0.02 + 0.6 * x as f32 / w as f32, 0.02 + 0.5 * y as f32 / h as f32, 0.05 + 0.2 * (n % 64) as f32 / 64.0]
    };
    let p = d.dir.join("big.exr");
    {
        let px = (0..w * h).map(|i| { let c = light(i % w, i / w); [c[0], c[1], c[2], 1.0] }).collect();
        pn_media::save_image(&p, &Image { w, h, px, color_space: "linear-rec709".into() }, ImageFormat::Exr, 1.0).unwrap();
    }
    let m = d.import(&p);
    d.f.call("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "linear-rec709"}}));
    let o = d.f.call("photo", json!({"op": "album", "name": "Big", "ids": [m]}));
    let (clip, album) = (o["added"][0]["clip"].as_str().unwrap().to_string(), o["album"].clone());
    let export = |name: &str| -> Image {
        let o = d.f.call("photo", json!({"op": "export", "ids": [clip], "folder": d.dir.join(name), "format": "exr", "space": "linear-rec709", "metadata": "none"}));
        assert_eq!(o["photos"][0]["size"], json!([w, h]));
        pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap()
    };
    let off = |i: &Image, k: f32| -> f32 {
        let mut e = 0f32;
        for (n, c) in i.px.iter().enumerate() {
            let x = light(n as u32 % w, n as u32 / w);
            e = e.max((0..3).map(|j| (c[j] / (x[j] * k) - 1.0).abs()).fold(0.0, f32::max))
        }
        e
    };
    let t = std::time::Instant::now();
    let e = off(&export("plain"), 1.0);
    println!("as it is: {e:.5}, {:.1} s", t.elapsed().as_secs_f32());
    assert!(e < 0.004, "as it is: {e}");
    d.f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"exposure": 1.0}}));
    let i = export("stop");
    let e = off(&i, 2.0);
    println!("a stop more: {e:.5}");
    assert!(e < 0.006, "a stop more: {e}");
    // the same grade on a frame of film of that size
    d.f.call("grade_node", json!({"op": "add", "clip": clip, "kind": "corrector", "timeline": album}));
    d.f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"contrast": 20, "saturation": -30, "shadows": 20, "temp": 12}}));
    let i = export("graded");
    d.f.call("timeline", json!({"op": "create", "name": "film", "rate": "25", "size": [8192, 5464]}));
    let film = d.f.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    d.f.call("grade_node", json!({"op": "add", "clip": film, "kind": "corrector"}));
    let node = { let p = d.f.app.project(); let c = p.active().unwrap().clip(pn_commands::id_of(&json!(film)).unwrap()).unwrap().clone(); format!("{}/{}", film.replace("clip:", "node:"), c.grade.as_ref().unwrap().nodes[0].id) };
    // (of photos, shadows leave black where it is)
    d.f.call("param_set", json!({"target": node, "values": {"exposure": 1.0, "contrast": 20, "saturation": -30, "shadows": 20, "keep_ends": true, "temp": 12}}));
    let s = d.f.app.project().active().unwrap().clone();
    // (a timeline has 8192 pixels at the most: its frame is rendered at the size of the photo)
    let o = pn_render::RenderOpts { exact: true, output: Some("linear-rec709".into()), quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(w, h) };
    let mut q = pn_model::Sequence::clone(&s);
    (q.width, q.height) = (w, h);
    let q = std::sync::Arc::new(q);
    let pic = pn_gpu::autorelease(|| d.f.app.engine.picture_in(&pn_render::Plan::build(&d.f.app.project(), &q, pn_base::Time::ZERO, &o), pn_gpu::fmt::RGBA32F)).unwrap();
    let mut e = 0f32;
    for (a, b) in i.px.iter().zip(&pic.image.px) {
        e = e.max((0..3).map(|j| (a[j] - b[j]).abs() / (0.05 + b[j].abs())).fold(0.0, f32::max))
    }
    println!("photo and film: {e:.6}");
    assert!(e < 0.002, "photo and film: {e}");
    let _ = album;
}
/// A crop has the pixels of the file that lie in it, every one of them where it was.
#[test]
fn crops_are_pixels_of_the_file() {
    let d = desk("crop");
    let (w, h) = (1200u32, 800u32);
    let (m, clip, _) = d.alone("a.png", (w, h));
    let (i, _) = d.out("whole", json!({"ids": [clip]}));
    let at = |x: f64, y: f64| places(x / w as f64, y / h as f64);
    let e = far(&i, |x, y| Some(at(x as f64 + 0.5, y as f64 + 0.5)));
    println!("whole: {e:.5}");
    assert!((i.w, i.h) == (w, h) && e < 0.004, "{}x{} {e}", i.w, i.h);
    for (n, crop, px) in [("middle", [0.25, 0.25, 0.5, 0.5], [600, 400]), ("corner", [0.5, 0.0, 0.5, 0.25], [600, 200]), ("odd", [0.1, 0.2, 0.333, 0.333], [400, 266])] {
        let o = d.f.call("photo", json!({"op": "edit", "ids": [m], "values": {"crop": crop}}));
        assert_eq!(o["photos"][0]["exported_at"], json!(px), "{o}");
        let (i, _) = d.out(n, json!({"ids": [m]}));
        let (x0, y0) = ((crop[0] * w as f64).round(), (crop[1] * h as f64).round());
        let e = far(&i, |x, y| Some(at(x0 + x as f64 + 0.5, y0 + y as f64 + 0.5)));
        println!("{n}: {}x{} {e:.5}", i.w, i.h);
        assert!([i.w, i.h] == px && e < 0.004, "{n}: {e}");
        // and beside it there is nothing in the album
        let g = d.f.call("photo", json!({"op": "get", "ids": [m]}));
        for k in 0..4 {
            assert!((g["photos"][0]["crop"][k].as_f64().unwrap() - crop[k]).abs() < 1e-4, "{g}");
        }
    }
    // mirrored, with a crop
    d.f.call("photo", json!({"op": "edit", "ids": [m], "values": {"flip_h": true, "crop": [0, 0, 1, 1]}}));
    let (i, _) = d.out("mirrored", json!({"ids": [m]}));
    let e = far(&i, |x, y| Some(at(w as f64 - x as f64 - 0.5, y as f64 + 0.5)));
    assert!(e < 0.004, "mirrored: {e}");
    d.f.call("photo", json!({"op": "edit", "ids": [m], "values": {"flip_h": false, "flip_v": true}}));
    let (i, _) = d.out("flipped", json!({"ids": [m]}));
    let e = far(&i, |x, y| Some(at(x as f64 + 0.5, h as f64 - y as f64 - 0.5)));
    assert!(e < 0.004, "flipped: {e}");
    // turned on its side: the file, wherever it is seen
    d.f.call("photo", json!({"op": "edit", "ids": [m], "values": {"flip_v": false, "turn": 90}}));
    let (i, _) = d.out("turned", json!({"ids": [m]}));
    let e = far(&i, |x, y| Some(at(y as f64 + 0.5, h as f64 - x as f64 - 0.5)));
    println!("turned: {}x{} {e:.5}", i.w, i.h);
    assert!((i.w, i.h) == (h, w) && e < 0.02, "{}x{} {e}", i.w, i.h);
}
/// Straightened: turned about its middle, cropped to what has no empty corner, of the shape it had; as far as it has to be and no further.
#[test]
fn straightened() {
    let d = desk("straight");
    let (w, h) = (1500u32, 1000u32);
    let (m, clip, _) = d.alone("a.png", (w, h));
    for deg in [3.0f64, -7.5, 20.0, -45.0] {
        let o = d.f.call("photo", json!({"op": "edit", "ids": [m], "values": {"straighten": deg}}));
        let (i, _) = d.out(&format!("s{deg}"), json!({"ids": [clip]}));
        // what a rectangle of 3:2 in one that is turned has at the most
        let (c, s) = (deg.to_radians().cos().abs(), deg.to_radians().sin().abs());
        let k = (1.0 / (c + s * h as f64 / w as f64)).min(1.0 / (c + s * w as f64 / h as f64));
        println!("{deg}: {}x{}, at the most {:.1}x{:.1}", i.w, i.h, k * w as f64, k * h as f64);
        assert!((i.w as f64 - k * w as f64).abs() <= 2.0 && (i.h as f64 - k * h as f64).abs() <= 2.0, "{deg}: {o}");
        let (cc, ss) = (deg.to_radians().cos(), deg.to_radians().sin());
        let e = far(&i, |x, y| {
            let (u, v) = (x as f64 + 0.5 - i.w as f64 / 2.0, y as f64 + 0.5 - i.h as f64 / 2.0);
            // turned clockwise by that much: it was there before
            let (a, b) = (u * cc + v * ss, -u * ss + v * cc);
            Some(places((a + w as f64 / 2.0) / w as f64, (b + h as f64 / 2.0) / h as f64))
        });
        println!("   {e:.4}");
        assert!(e < 0.01, "{deg}: {e}");
    }
    // back: all of it
    d.f.call("photo", json!({"op": "edit", "ids": [m], "values": {"straighten": 0}}));
    let (i, _) = d.out("back", json!({"ids": [clip]}));
    assert_eq!((i.w, i.h), (w, h));
    let e = d.f.no("photo", json!({"op": "edit", "ids": [m], "values": {"straighten": 60}}));
    assert!(e.contains("-45..45"), "{e}");
    d.f.call("photo", json!({"op": "edit", "ids": [m], "values": {"straighten": 10}}));
    let e = d.f.no("photo", json!({"op": "edit", "ids": [m], "values": {"crop": [0, 0, 1, 1]}}));
    assert!(e.contains("a corner of it is not on"), "{e}");
}
/// Shapes: the largest crop of a shape, in the middle of what is there; a photo that stands upright has them upright.
#[test]
fn shapes() {
    let d = desk("shapes");
    let (lying, _, _) = d.alone("a.png", (1500, 1000));
    let (upright, _, _) = d.alone("b.png", (1000, 1500));
    for (id, name, want) in [(&lying, "1:1", (1000, 1000)), (&lying, "4:3", (1333, 1000)), (&lying, "16:9", (1500, 844)), (&lying, "9:16", (562, 1000)), (&lying, "2.39:1", (1500, 628)), (&lying, "3:2", (1500, 1000)), (&upright, "1:1", (1000, 1000)), (&upright, "4:3", (1000, 1333)), (&upright, "16:9", (844, 1500)), (&upright, "original", (1000, 1500))] {
        d.f.call("photo", json!({"op": "edit", "ids": [id], "values": {"crop": [0, 0, 1, 1]}}));
        let o = d.f.call("photo", json!({"op": "edit", "ids": [id], "values": {"aspect": name}}));
        let s = &o["photos"][0]["exported_at"];
        let (a, b) = (s[0].as_i64().unwrap(), s[1].as_i64().unwrap());
        assert!((a - want.0).abs() <= 1 && (b - want.1).abs() <= 1, "{name}: {a}x{b}, not {want:?}");
        let c = &o["photos"][0]["crop"];
        assert!((c[0].as_f64().unwrap() + c[2].as_f64().unwrap() / 2.0 - 0.5).abs() < 2e-3, "{c}");
    }
    let e = d.f.no("photo", json!({"op": "edit", "ids": [lying], "values": {"aspect": "wide"}}));
    assert!(e.contains("is no shape"), "{e}");
    let e = d.f.no("photo", json!({"op": "edit", "ids": [lying], "values": {"aspect": "1:1", "crop": [0, 0, 1, 1]}}));
    assert!(e.contains("not both"), "{e}");
    let e = d.f.no("photo", json!({"op": "edit", "ids": [lying], "values": {"expsure": 1}}));
    assert!(e.contains("exposure"), "{e}");
}
/// Many at once, with the tools of nodes; one step takes all of it back, byte for byte.
#[test]
fn many_at_once_and_back() {
    let d = desk("many");
    let ids: Vec<String> = (0..4).map(|i| d.import(&d.photo(&format!("p{i}.png"), (300, 200)))).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "Trip", "ids": ids}));
    assert_eq!((o["photos"].as_i64(), o["size"].clone()), (Some(4), json!([300, 200])));
    let before = pn_model::serialize::project_bytes(&d.f.app.project(), None).unwrap();
    d.f.call("photo", json!({"op": "edit", "album": "Trip", "values": {"exposure": 0.7, "saturation": -20, "aspect": "1:1", "straighten": 4}}));
    let album = d.f.app.project().sequences.values().find(|s| s.album).unwrap().clone();
    for c in &album.video[0].clips {
        let g = c.grade.as_ref().unwrap();
        assert!((g.nodes[0].params.f(schemas::node(), schemas::np::EXPOSURE, pn_base::Time::ZERO) - 0.7).abs() < 1e-6);
    }
    // the tools of nodes are those of film
    let first = format!("clip:{}", album.video[0].clips[0].id);
    d.f.call("grade_node", json!({"op": "add", "clip": first, "kind": "corrector", "timeline": format!("timeline:{}", album.id)}));
    d.f.call("grade", json!({"op": "apply", "from": first, "clips": [format!("clip:{}", album.video[0].clips[1].id)], "timeline": format!("timeline:{}", album.id)}));
    for _ in 0..3 {
        d.f.undo()
    }
    assert!(pn_model::serialize::project_bytes(&d.f.app.project(), None).unwrap() == before);
}

// ------------------------------------------------------------------ albums
/// A JPEG that says how it was taken (EXIF 2.32, 4.6: IFD0, Exif IFD, GPS IFD).
fn taken(d: &Desk, name: &str, size: (u32, u32)) -> PathBuf {
    let p = d.photo(name, size);
    let j = std::fs::read(&p).unwrap();
    let mut data: Vec<u8> = vec![];
    let entry = |tag: u16, ty: u16, n: u32, v: [u8; 4]| [&tag.to_be_bytes()[..], &ty.to_be_bytes(), &n.to_be_bytes(), &v].concat();
    // IFD0 at 8 with 5 entries, Exif IFD behind it with 5, GPS with 4, then what does not fit
    let (n0, n1, n2) = (4usize, 5usize, 4usize);
    let exif_at = 8 + 2 + n0 * 12 + 4;
    let gps_at = exif_at + 2 + n1 * 12 + 4;
    let base = gps_at + 2 + n2 * 12 + 4;
    let mut put = |b: &[u8]| -> [u8; 4] { let at = (base + data.len()) as u32; data.extend_from_slice(b); if data.len() % 2 == 1 { data.push(0) } at.to_be_bytes() };
    let make = put(b"NIKON CORPORATION\0");
    let model = put(b"NIKON Z f\0");
    let date = put(b"2026:05:04 10:11:12\0");
    let lens = put(b"NIKKOR Z 40mm f/2\0");
    let expo = put(&[1u32.to_be_bytes(), 250u32.to_be_bytes()].concat());
    let fnum = put(&[28u32.to_be_bytes(), 10u32.to_be_bytes()].concat());
    let lat = put(&[48u32, 1, 8, 1, 30, 1].iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>());
    let lon = put(&[11u32, 1, 34, 1, 0, 1].iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>());
    let mut t = b"MM\0*\0\0\0\x08".to_vec();
    t.extend((n0 as u16).to_be_bytes());
    t.extend(entry(0x10f, 2, 18, make));
    t.extend(entry(0x110, 2, 10, model));
    t.extend(entry(0x8769, 4, 1, (exif_at as u32).to_be_bytes()));
    t.extend(entry(0x8825, 4, 1, (gps_at as u32).to_be_bytes()));
    t.extend([0; 4]);
    t.extend((n1 as u16).to_be_bytes());
    t.extend(entry(0x829a, 5, 1, expo));
    t.extend(entry(0x829d, 5, 1, fnum));
    t.extend(entry(0x8827, 3, 1, [3, 0x20, 0, 0]));
    t.extend(entry(0x9003, 2, 20, date));
    t.extend(entry(0xa434, 2, 18, lens));
    t.extend([0; 4]);
    t.extend((n2 as u16).to_be_bytes());
    t.extend(entry(1, 2, 2, *b"N\0\0\0"));
    t.extend(entry(2, 5, 3, lat));
    t.extend(entry(3, 2, 2, *b"E\0\0\0"));
    t.extend(entry(4, 5, 3, lon));
    t.extend([0; 4]);
    t.extend(&data);
    let seg = [b"Exif\0\0", &t[..]].concat();
    let out = [&j[..2], &[0xff, 0xe1], &((seg.len() + 2) as u16).to_be_bytes(), &seg, &j[2..]].concat();
    std::fs::write(&p, out).unwrap();
    p
}
/// "exported set equals settings": names, sizes, formats and what is said, read back from the files.
#[test]
fn a_set_is_what_its_settings_say() {
    let d = desk("export");
    let ids: Vec<String> = (0..3).map(|i| d.import(&taken(&d, &format!("IMG_{i}.jpg"), [(900, 600), (600, 900), (800, 800)][i]))).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "Set", "ids": ids}));
    assert_eq!(o["size"], json!([2160, 2160]), "upright and lying ones: a square");
    d.f.call("photo", json!({"op": "tag", "ids": [ids[0], ids[1]], "rating": 4, "add": ["lake", "dawn"], "notes": "At the lake"}));
    d.f.call("photo", json!({"op": "tag", "ids": [ids[1]], "rating": 2, "remove": ["dawn"]}));
    let go = |name: &str, more: Value| -> Vec<Value> {
        let mut a = json!({"op": "export", "album": "Set", "folder": d.dir.join(name)});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        d.f.call("photo", a)["photos"].as_array().unwrap().clone()
    };
    let sizes = |v: &[Value]| -> Vec<(u32, u32)> { v.iter().map(|r| { let i = pn_media::probe(Path::new(r["path"].as_str().unwrap())).unwrap(); assert_eq!(r["size"], json!([i.video[0].width, i.video[0].height])); (i.video[0].width, i.video[0].height) }).collect() };
    for (name, size, want) in [
        ("as", Value::Null, [(900, 600), (600, 900), (800, 800)]),
        ("long", json!({"long": 450}), [(450, 300), (300, 450), (450, 450)]),
        ("short", json!({"short": 300}), [(450, 300), (300, 450), (300, 300)]),
        ("box", json!({"width": 300, "height": 300}), [(300, 200), (200, 300), (300, 300)]),
        ("half", json!({"percent": 50}), [(450, 300), (300, 450), (400, 400)]),
        ("mp", json!({"megapixels": 0.135}), [(450, 300), (300, 450), (367, 367)]),
        ("never-larger", json!({"long": 5000}), [(900, 600), (600, 900), (800, 800)]),
    ] {
        let mut a = json!({"metadata": "none"});
        if !size.is_null() {
            a["within"] = size
        }
        assert_eq!(sizes(&go(name, a)), want, "{name}");
    }
    for (format, ext, kind) in [("jpeg", "jpg", "public.jpeg"), ("png", "png", "public.png"), ("png8", "png", ""), ("tiff", "tif", "public.tiff"), ("tiff8", "tif", ""), ("exr", "exr", "")] {
        let v = go(&format!("f-{format}"), json!({"format": format}));
        let p = PathBuf::from(v[0]["path"].as_str().unwrap());
        assert_eq!(p.file_name().unwrap().to_str().unwrap(), format!("IMG_0.{ext}"), "{kind}");
        let i = pn_media::load_image(&p).unwrap();
        assert_eq!((i.w, i.h), (900, 600));
        assert_eq!(pn_media::probe(&p).unwrap().video[0].bit_depth, match format { "png" | "tiff" => 16, "exr" => 16, _ => 8 }, "{format}");
    }
    // names
    let v = go("names", json!({"name": "{date}_{camera}_{n}_{rating}", "metadata": "none"}));
    let n: Vec<String> = v.iter().map(|r| Path::new(r["path"].as_str().unwrap()).file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(n, ["2026-05-04_NIKON Z f_0001_4.jpg", "2026-05-04_NIKON Z f_0002_2.jpg", "2026-05-04_NIKON Z f_0003_0.jpg"]);
    let v = go("same", json!({"name": "photo", "metadata": "none"}));
    assert!(v[1]["path"].as_str().unwrap().ends_with("photo_2.jpg") && v[2]["path"].as_str().unwrap().ends_with("photo_3.jpg"));
    // what is said
    let says = |v: &Value| pn_media::says(Path::new(v["path"].as_str().unwrap())).unwrap();
    for format in ["jpeg", "tiff", "png"] {
        let v = go(&format!("said-{format}"), json!({"format": format, "artist": "Qing Tian", "copyright": "(c) 2026", "location": true}));
        let s = says(&v[0]);
        println!("{format}: {s:?}");
        let want = [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f"), ("lens", "NIKKOR Z 40mm f/2"), ("iso", "800"), ("shutter", "1/250"), ("aperture", "f/2.8"), ("date", "2026:05:04 10:11:12"), ("rating", "4"), ("keywords", "lake, dawn"), ("artist", "Qing Tian"), ("copyright", "(c) 2026"), ("caption", "At the lake"), ("gps", "+48.1417+11.5667/")];
        for (k, x) in want {
            assert_eq!(s.get(k).map(String::as_str), Some(x), "{format}: {k} {s:?}");
        }
        let s = says(&v[1]);
        assert_eq!((s.get("rating").map(String::as_str), s.get("keywords").map(String::as_str)), (Some("2"), Some("lake")));
    }
    let v = go("no-place", json!({}));
    assert!(!says(&v[0]).contains_key("gps"), "where it was taken goes along only when it is asked for");
    let v = go("camera", json!({"metadata": "camera"}));
    let s = says(&v[0]);
    assert!(s.contains_key("lens") && !s.contains_key("rating") && !s.contains_key("keywords") && !s.contains_key("caption"), "{s:?}");
    let v = go("none", json!({"metadata": "none"}));
    let s = says(&v[0]);
    assert!(!s.contains_key("lens") && !s.contains_key("rating"), "{s:?}");
    // a colour space: the file says it, and the colours are the same
    let a = pn_media::load_image(Path::new(go("p3", json!({"space": "display-p3", "format": "png"}))[0]["path"].as_str().unwrap())).unwrap();
    let b = pn_media::load_image(Path::new(go("srgb", json!({"space": "srgb", "format": "png"}))[0]["path"].as_str().unwrap())).unwrap();
    assert_eq!((a.color_space.as_str(), b.color_space.as_str()), ("display-p3", "srgb"));
    let (p3, srgb) = (pn_color::space("display-p3"), pn_color::space("srgb"));
    let mid = (300 * 900 + 450) as usize;
    let c = p3.convert(srgb, [a.px[mid][0], a.px[mid][1], a.px[mid][2]].map(|v| v as f64));
    assert!((0..3).all(|k| (c[k] as f32 - b.px[mid][k]).abs() < 0.004), "{c:?} {:?}", b.px[mid]);
}
/// Nothing is written over, nothing is half done without being said.
#[test]
fn nothing_is_written_over() {
    let d = desk("over");
    let p = d.photo("a.png", (90, 60));
    let m = d.import(&p);
    d.f.call("photo", json!({"op": "album", "name": "A", "ids": [m]}));
    let a = json!({"op": "export", "album": "A", "folder": d.dir, "format": "png"});
    let e = d.f.no("photo", a.clone());
    assert!(e.contains("is there already"), "{e}");
    let mut b = a.clone();
    b["overwrite"] = json!(true);
    let e = d.f.no("photo", b);
    assert!(e.contains("is media of this project"), "{e}");
    let mut c = a.clone();
    c["folder"] = json!(d.dir.join("out"));
    d.f.call("photo", c.clone());
    assert!(d.f.no("photo", c.clone()).contains("overwrite=true"));
    c["overwrite"] = json!(true);
    d.f.call("photo", c);
    for (k, v, why) in [("within", json!({"lng": 3}), "lng"), ("within", json!({}), "within is empty"), ("format", json!("bmp"), "format"), ("space", json!("slog3"), "space"), ("name", json!("{nme}"), "has a word that is not known"), ("quality", json!(0.5), "lose nothing")] {
        let mut x = a.clone();
        x["folder"] = json!(d.dir.join("no"));
        x[k] = v;
        let e = d.f.no("photo", x);
        assert!(e.contains(why), "{k}: {e}");
        assert!(!d.dir.join("no").exists(), "{k}");
    }
}
/// What was exported is exported again into the same folder after Pounce was opened anew (nobody remembers then who wrote the file, and it says which camera took
/// the picture); what a camera recorded is never replaced.
#[test]
fn exported_again_another_day() {
    let export = |d: &Desk| {
        let m = d.import(&taken(d, "DSC_1.jpg", (90, 60)));
        d.f.call("photo", json!({"op": "album", "name": "A", "ids": [m]}));
        json!({"op": "export", "album": "A", "folder": d.dir.join("out"), "name": "lake", "format": "jpeg", "overwrite": true})
    };
    let was = {
        let d = desk("day-one");
        let a = export(&d);
        let o = d.f.call("photo", a);
        let f = PathBuf::from(o["photos"][0]["path"].as_str().unwrap());
        assert!(pn_media::says(&f).unwrap()["camera.model"].contains("NIKON Z f"), "it says what it was taken with");
        std::fs::read(f).unwrap()
    };
    let d = desk("day-two");
    let a = export(&d);
    let f = d.dir.join("out/lake.jpg");
    std::fs::create_dir_all(d.dir.join("out")).unwrap();
    std::fs::write(&f, &was).unwrap();
    d.f.call("photo", json!({"op": "edit", "album": "A", "values": {"exposure": 1.0}}));
    d.f.call("photo", a.clone());
    assert!(std::fs::read(&f).unwrap() != was, "the new one is there");
    // another picture of a camera, in a folder that no project knows
    let other = d.dir.join("card");
    std::fs::create_dir_all(&other).unwrap();
    let original = other.join("lake.jpg");
    std::fs::rename(taken(&d, "DSC_2.jpg", (90, 60)), &original).unwrap();
    let was = std::fs::read(&original).unwrap();
    let mut b = a;
    b["folder"] = json!(other);
    let e = d.f.no("photo", b);
    assert!(e.contains("recorded by"), "{e}");
    assert!(std::fs::read(&original).unwrap() == was);
}
/// Albums: made, added to, taken from; found by the search of the pool; shown in the lightbox.
#[test]
fn albums() {
    let d = desk("albums");
    let ids: Vec<String> = (0..5).map(|i| d.import(&d.photo(&format!("p{i}.png"), (300, 200)))).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "One", "ids": ids[..3]}));
    let album = o["album"].as_str().unwrap().to_string();
    let o = d.f.call("photo", json!({"op": "album", "album": "One", "ids": ids[1..]}));
    assert_eq!((o["photos"].as_i64(), o["were_there"].as_i64(), o["added"].as_array().unwrap().len()), (Some(5), Some(2), 2));
    // another size of the album: what lies in it follows, as in every timeline (pn_model::edit::resize)
    let first = d.f.app.project().sequences.values().find(|s| s.album).unwrap().video[0].clips[0].id;
    d.f.call("param_set", json!({"target": format!("clip:{first}"), "timeline": album, "values": {"position": [30, 20]}}));
    let o = d.f.call("photo", json!({"op": "album", "album": "One", "ids": [ids[0]], "size": [600, 400]}));
    let s = d.f.app.project().sequences.values().find(|s| s.album).unwrap().clone();
    let at = s.clip(first).unwrap().video.value(schemas::clip_video(), "position", pn_base::Time::ZERO);
    assert!((s.width, s.height) == (600, 400) && at[..2] == [60.0, 40.0], "{at:?} {o}");
    d.f.undo();
    for (i, r) in [5, -1, 3, 0, 4].iter().enumerate() {
        d.f.call("photo", json!({"op": "tag", "ids": [ids[i]], "rating": r, "color": if i == 2 { "orange" } else { "none" }, "add": [if i % 2 == 0 { "sea" } else { "hill" }]}));
    }
    let found = |text: &str| -> Vec<String> { d.f.call("photo", if text.is_empty() { json!({"op": "list", "album": "One"}) } else { json!({"op": "list", "album": "One", "text": text}) })["photos"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_string()).collect() };
    assert_eq!(found("rating:>=4"), ["p0.png", "p4.png"]);
    assert_eq!(found("sea rating:>=3"), ["p0.png", "p2.png", "p4.png"]);
    assert_eq!(found("label:orange"), ["p2.png"]);
    assert_eq!(found(""), ["p0.png", "p1.png", "p2.png", "p3.png", "p4.png"]);
    // the lightbox shows it, as it shows film
    let o = pn_gpu::autorelease(|| d.f.app.call(&pn_commands::Ctx::none(), "frame_sheet", json!({"op": "lightbox", "timeline": album, "filter": "all"}))).unwrap();
    assert_eq!(o.json["tiles"].as_array().or(o.json["frames"].as_array()).map(Vec::len), Some(5), "{}", o.json);
    assert_eq!(o.images.len(), 1);
    let o = d.f.call("photo", json!({"op": "album", "album": "One", "ids": [ids[1]], "take_out": true}));
    assert_eq!(o["removed"], 1);
    let s = d.f.app.project().sequences.values().find(|s| s.album).unwrap().clone();
    let c: Vec<i64> = s.video[0].clips.iter().map(|c| s.rate.to_frame(c.start)).collect();
    let one = s.rate.to_frame(pn_base::Time::SECOND);
    assert_eq!(c, (0..4).map(|k| k * one).collect::<Vec<_>>(), "those behind it close the place");
    d.f.undo();
    assert_eq!(d.f.call("photo", json!({"op": "list", "album": "One"}))["found"], 5);
    let film = d.f.media.as_str().unwrap().to_string();
    assert!(d.f.no("photo", json!({"op": "album", "name": "", "ids": [film]})).contains("name"));
    assert!(d.f.no("photo", json!({"op": "edit", "ids": ["media:9999"], "values": {"exposure": 1}})).contains("is in no album"));
    assert!(d.f.no("photo", json!({"op": "list", "album": "Two"})).contains("there is no album 'Two'"));
}
/// What is not a value of what it is for is refused, and nothing is changed.
#[test]
fn values_are_checked() {
    let d = desk("values");
    let (m, _, _) = d.alone("a.png", (300, 200));
    for (v, why) in [
        (json!({"straighten": "a little"}), "straighten"), (json!({"straighten": [3]}), "straighten"), (json!({"straighten": 46}), "-45..45"), (json!({"turn": 45}), "90, 180 or 270"), (json!({"flip_h": "maybe"}), "flip_h"),
        (json!({"crop": [0, 0, 1]}), "crop"), (json!({"crop": [0.5, 0, 0.6, 1]}), "beyond the photo"), (json!({"crop": "all"}), "crop"), (json!({"aspect": "wide"}), "no shape"), (json!({"aspect": 1.5}), "aspect"),
        (json!({"aspect": "1:1", "crop": [0, 0, 1, 1]}), "not both"), (json!({"exposure": "bright"}), "exposure"), (json!({"expsure": 1}), "exposure"), (json!({"raw_exposure": 1}), "raw"), (json!({}), "empty"),
    ] {
        let e = d.f.no("photo", json!({"op": "edit", "ids": [m], "values": v}));
        assert!(e.contains(why), "{v}: {e}");
    }
}
