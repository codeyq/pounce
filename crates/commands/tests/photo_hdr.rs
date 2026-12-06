//! Photographs on an HDR display: what lies above white, in the picture that is drawn and in the files that are written.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
use cutting::*;
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Light of a photo drawn for an HDR display: 1 is white.
fn light(i: &Image) -> Vec<[f32; 3]> {
    let of = pn_color::space(&i.color_space);
    i.px.iter().map(|p| [0, 1, 2].map(|c| of.tf.decode(p[c] as f64) as f32)).collect()
}
struct Album {
    f: Film,
    dir: PathBuf,
    clips: Vec<String>,
}
impl Album {
    fn of(name: &str, plain: bool, files: impl Fn(&Path) -> Vec<PathBuf>) -> Album {
        let f = picture_film(&format!("photo-hdr-{name}"), 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
        let dir = f.dir.join("photos");
        std::fs::create_dir_all(&dir).unwrap();
        let o = f.call("media_import", json!({"paths": files(&dir)}));
        let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
        let o = f.call("photo", json!({"op": "album", "plain": plain, "name": "A", "ids": ids}));
        let clips = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
        Album { f, dir, clips }
    }
    fn edit(&self, i: usize, values: Value) -> Value {
        self.f.call("photo", json!({"op": "edit", "ids": [self.clips[i]], "values": values}))
    }
    fn export(&self, name: &str, more: Value) -> Vec<PathBuf> {
        let mut a = json!({"op": "export", "album": "A", "folder": self.dir.join(name), "overwrite": true});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        let o = self.f.call("photo", a);
        o["photos"].as_array().unwrap().iter().map(|p| p["path"].as_str().unwrap().into()).collect()
    }
}
const W: u32 = 800;
const H: u32 = 400;
/// Light of twelve patches, half a stop apart; the brightest saturates the sensor.
fn patches(x: u32, _: u32) -> [f64; 3] {
    let v = ((x * 12 / W) as f64 * 0.5 - 5.5).exp2();
    // (the lower row is warm)
    [v; 3]
}
fn raws(dir: &Path, n: usize) -> Vec<PathBuf> {
    (0..n).map(|i| { let p = dir.join(format!("R{i}.DNG")); dng::write(&p, W, H, &format!("2026:05:04 10:00:0{i}"), |x, y| { let v = patches(x, y); if y < H / 2 { v } else { [v[0], v[1] * 0.6, v[2] * 0.35] } }); p }).collect()
}
/// Middle of patch `i`; `low`: of the lower row.
fn patch(l: &[[f32; 3]], (w, h): (u32, u32), i: u32, low: bool) -> [f32; 3] {
    let (cx, cy, r) = ((i * 2 + 1) * w / 24, if low { h * 3 / 4 } else { h / 4 }, w / 60);
    let (mut s, mut n) = ([0f32; 3], 0.0);
    for (x, y) in (cx - r..=cx + r).flat_map(|x| (cy - r..=cy + r).map(move |y| (x, y))) {
        (0..3).for_each(|c| s[c] += l[(y * w + x) as usize][c]);
        n += 1.0
    }
    s.map(|v| v / n)
}
/// Patches of a file, as light: 1 is white.
fn seen(p: &Path) -> Vec<[f32; 3]> {
    let i = pn_media::load_image(p).unwrap();
    let l = light(&i);
    [false, true].iter().flat_map(|low| (0..12).map(|n| patch(&l, (i.w, i.h), n, *low)).collect::<Vec<_>>()).collect()
}
fn apart(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max)
}
fn top(p: &[f32; 3]) -> f32 {
    p[0].max(p[1]).max(p[2])
}
const DRAWN: &str = "p3d65-pq";
impl Album {
    /// The photos as they are drawn for an HDR display, and as SDR.
    fn drawn(&self, name: &str) -> Vec<(Vec<[f32; 3]>, Vec<[f32; 3]>)> {
        let hdr = self.export(&format!("{name}-hdr"), json!({"format": "exr", "space": DRAWN}));
        let sdr = self.export(&format!("{name}-sdr"), json!({"format": "png", "space": "display-p3", "metadata": "none"}));
        hdr.iter().zip(&sdr).map(|(h, s)| (seen(h), seen(s))).collect()
    }
}
/// In HDR a photo is the one of SDR up to half of its white, to the last colour; above it lies light that SDR has none of. Without it the display gets SDR, and
/// more of it is more.
#[test]
fn light_above_white() {
    let a = Album::of("above", true, |d| raws(d, 1));
    a.edit(0, json!({"exposure": 4.0}));
    let (h, s) = a.drawn("off").remove(0);
    for (h, s) in h.iter().zip(&s) {
        assert!(apart(h, s) < 0.006 && top(h) <= 1.001, "HDR is off: {h:?} {s:?}")
    }
    let o = a.edit(0, json!({"hdr": 100}));
    assert_eq!(a.f.call("photo", json!({"op": "get", "ids": [a.clips[0]]}))["photos"][0]["hdr"], json!(100.0), "{o}");
    let (h, _) = a.drawn("on").remove(0);
    let sdr = pn_color::DrtParams::new(pn_color::Drt::Pounce, pn_color::Gamut::DavinciWide, pn_color::ColorSpace { tf: pn_color::Transfer::Gamma24, ..pn_color::space(DRAWN) }, 100.0).above(pn_color::space(DRAWN), 203.0, 1.0);
    let (mut same, mut above) = (0, 0);
    for (i, (h, s)) in h.iter().zip(&s).enumerate() {
        if top(s) < 0.49 {
            assert!(apart(h, s) < 0.006, "below half of white: {h:?} {s:?}");
            same += 1
        } else if top(s) < 0.97 && i < 12 {
            // what the formula says of this light (a grey whose SDR is known)
            let x = sdr.ts.inv(s[1] as f64 * 100.0);
            let want = s[1] as f64 * sdr.above.unwrap().gain(x, s[1] as f64);
            assert!((h[1] as f64 / want - 1.0).abs() < 0.02, "{h:?}, and {want:.3} was to be there of {s:?}")
        }
        above += (top(h) > 1.1) as u32
    }
    println!("{same} patches as in SDR, {above} above white, the brightest at {:.2}", h.iter().map(top).fold(0.0, f32::max));
    assert!(same >= 6 && above >= 4);
    a.edit(0, json!({"hdr": 200}));
    let (more, _) = a.drawn("more").remove(0);
    assert!(top(&more[11]) > 1.2 * top(&h[11]) && top(&more[11]) < 4.95 && apart(&more[2], &h[2]) < 0.002, "{:?} {:?}", more[11], h[11]);
    // what prints and SDR displays get is what they got
    let (_, then) = a.drawn("again").remove(0);
    assert!(then.iter().zip(&s).all(|(a, b)| apart(a, b) < 1e-4));
}
/// A JPEG has what lies above white beside its picture. Whoever cannot show it has the picture of SDR; whoever can has the photo as it was drawn for HDR; and as a photo in
/// an album it opens so.
#[test]
fn jpeg_with_a_gain_map() {
    gain_map("jpeg", "jpg")
}
/// The same of HEIC.
#[test]
#[ignore = "uses the hardware encoder"]
fn heic_with_a_gain_map() {
    gain_map("heic", "heic")
}
fn gain_map(format: &str, ext: &str) {
    let a = Album::of(&format!("gain-{format}"), true, |d| raws(d, 1));
    a.edit(0, json!({"exposure": 4.0, "hdr": 100}));
    let (want, sdr) = a.drawn("want").remove(0);
    let f = a.export("file", json!({"format": format, "space": "display-p3", "quality": 1.0})).remove(0);
    assert!(f.extension().unwrap() == ext);
    let base = seen(&f);
    let off = base.iter().zip(&sdr).map(|(a, b)| apart(a, b)).fold(0.0, f32::max);
    assert!(off < 0.02, "the picture is {off} from that of SDR");
    let plain = a.export("plain", json!({"format": format, "space": "display-p3", "quality": 1.0, "hdr": false})).remove(0);
    // it comes into an album as a photo that shows it by itself
    let o = a.f.call("media_import", json!({"paths": [f, plain]}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    let o = a.f.call("photo", json!({"op": "album", "name": "B", "ids": ids}));
    let clips: Vec<&str> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap()).collect();
    let told = a.f.call("photo", json!({"op": "get", "ids": clips}));
    assert_eq!((&told["photos"][0]["hdr"], told["photos"][1].get("hdr")), (&json!(100.0), None), "{told}");
    let out = |name: &str| -> Vec<Vec<[f32; 3]>> {
        let o = a.f.call("photo", json!({"op": "export", "album": "B", "folder": a.dir.join(name), "format": "exr", "space": DRAWN, "overwrite": true}));
        o["photos"].as_array().unwrap().iter().map(|p| seen(Path::new(p["path"].as_str().unwrap()))).collect()
    };
    let got = out("back");
    let mut worst = (0f32, 0);
    for (i, (g, w)) in got[0].iter().zip(&want).enumerate() {
        let d = apart(g, w) / top(w).max(0.1);
        if d > worst.0 {
            worst = (d, i)
        }
    }
    println!("{format}: at most {:.1} % from what was drawn (patch {}: {:?} and {:?}); the brightest at {:.2}", worst.0 * 100.0, worst.1, got[0][worst.1], want[worst.1], got[0].iter().map(top).fold(0.0, f32::max));
    assert!(worst.0 < 0.04, "{worst:?}");
    assert!(got[0].iter().filter(|p| top(p) > 1.1).count() >= 4 && got[1].iter().all(|p| top(p) < 1.01));
    // it can be taken away, and the photo is the one without it
    a.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"hdr": 0}}));
    let none = out("none");
    assert!(none[0].iter().zip(&sdr).all(|(a, b)| apart(a, b) < 0.02), "{:?}", none[0]);
    // the sliders mean the same with it: a stop less is below half of white what it is without, and what lies above white gets darker too
    a.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"hdr": null, "exposure": -1.0}}));
    a.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "values": {"exposure": -1.0}}));
    let half = out("half");
    for (i, w) in got[1].iter().enumerate().filter(|x| top(x.1) < 0.5) {
        assert!(apart(&half[0][i], &half[1][i]) < 0.02, "{i}: {w:?} becomes {:?} and {:?}", half[0][i], half[1][i])
    }
    for (g, h) in got[0].iter().zip(&half[0]).filter(|x| top(x.0) > 1.1) {
        assert!((0.5..0.9).contains(&(top(h) / top(g))), "{g:?} {h:?}")
    }
}
/// AVIF in PQ and HLG, HEIC would be the same picture: what is read back is what was drawn, above white too.
#[test]
fn files_in_pq_and_hlg() {
    let a = Album::of("pq", true, |d| raws(d, 1));
    a.edit(0, json!({"exposure": 4.0, "hdr": 100}));
    let (want, _) = a.drawn("want").remove(0);
    let own = a.export("own", json!({"format": "avif", "quality": 1.0})).remove(0);
    for (name, f) in [("pq by itself", own), ("pq", a.export("pq", json!({"format": "avif", "space": "pq", "quality": 1.0})).remove(0)), ("hlg", a.export("hlg", json!({"format": "avif", "space": "hlg", "quality": 1.0})).remove(0)), ("hlg png", a.export("png", json!({"format": "png", "space": "hlg"})).remove(0))] {
        let i = pn_media::load_image(&f).unwrap();
        let of = pn_color::space(&i.color_space);
        assert!(pn_color::is_hdr(of) && (i.w, i.h) == (W, H), "{name}: {} {}x{}", i.color_space, i.w, i.h);
        // in the colours of the display that the photo was drawn for
        let to = of.gamut.to(pn_color::space(DRAWN).gamut);
        let lit: Vec<[f32; 3]> = i.px.iter().map(|p| {
            let v = match of.tf {
                pn_color::Transfer::Hlg => pn_color::hlg_light([0, 1, 2].map(|c| of.tf.decode(p[c] as f64)), of.gamut.luma()).map(|n| n / 203.0),
                tf => [0, 1, 2].map(|c| tf.decode(p[c] as f64)),
            };
            to.apply(v).map(|v| v as f32)
        }).collect();
        let mut worst = 0f32;
        for (k, w) in want.iter().enumerate() {
            let g = patch(&lit, (i.w, i.h), k as u32 % 12, k >= 12);
            worst = worst.max(apart(&g, w) / top(w).max(0.1))
        }
        println!("{name}: at most {:.1} % from what was drawn", worst * 100.0);
        assert!(worst < 0.04, "{name}: {worst}");
    }
    // eight bits have no room for it
    let e = a.f.no("photo", json!({"op": "export", "album": "A", "folder": a.dir.join("no"), "format": "jpeg", "space": "pq"}));
    assert!(e.contains("more than eight bits"), "{e}");
}
/// One picture that x265 made: what says how it is coded, and its data.
fn hevc(dir: &Path, name: &str, (w, h): (u32, u32), raw: &[u8], grey: bool) -> Option<(Vec<u8>, Vec<u8>)> {
    let (from, to) = (dir.join(format!("{name}.raw")), dir.join(format!("{name}.mp4")));
    std::fs::write(&from, raw).unwrap();
    let (is, as_) = if grey { ("gray", "gray") } else { ("rgb24", "yuvj420p") };
    let args = ["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", is, "-s", &format!("{w}x{h}"), "-i"].map(str::to_string);
    let how = ["-vf", &format!("scale=out_color_matrix=bt709:out_range=full,format={as_}"), "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=none:lossless=1:range=full:colormatrix=bt709:repeat-headers=0", "-frames:v", "1", "-tag:v", "hvc1"].map(str::to_string);
    let o = std::process::Command::new("ffmpeg").args(args).arg(&from).args(how).arg(&to).output().ok()?;
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let b = std::fs::read(&to).unwrap();
    let of = |k: &[u8]| { let i = b.windows(4).position(|x| x == k).unwrap() - 4; b[i..i + u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize].to_vec() };
    Some((of(b"hvcC"), of(b"mdat")[8..].to_vec()))
}
/// A photo as phones write it: HEIC with a gain map as an auxiliary picture, which says that it goes to four times white (the boxes of ISO/IEC 23008-12, put together here: nothing
/// that writes HEIC is in it). Eight greys; the map is nothing on the left half and all of it on the right.
fn phone(dir: &Path) -> Option<PathBuf> {
    let (w, h) = (256u32, 64u32);
    let base: Vec<u8> = (0..w * h).flat_map(|i| [(i % w / 32 % 4 * 60 + 60) as u8; 3]).collect();
    let map: Vec<u8> = (0..w * h / 4).map(|i| if i % (w / 2) < w / 4 { 0 } else { 255 }).collect();
    let (a, g) = (hevc(dir, "base", (w, h), &base, false)?, hevc(dir, "map", (w / 2, h / 2), &map, true)?);
    let bx = |t: &[u8; 4], v: &[&[u8]]| -> Vec<u8> { let v = v.concat(); [&(v.len() as u32 + 8).to_be_bytes()[..], t, &v].concat() };
    let full = |t: &[u8; 4], v: u8, flags: u8, p: &[&[u8]]| bx(t, &[&[&[v, 0, 0, flags][..]], p].concat());
    let b16 = |v: &[u16]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
    let b32 = |v: &[u32]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
    let says = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:HDRGainMap="http://ns.apple.com/HDRGainMap/1.0/"><HDRGainMap:HDRGainMapVersion>131072</HDRGainMap:HDRGainMapVersion><HDRGainMap:HDRGainMapHeadroom>4.000000</HDRGainMap:HDRGainMapHeadroom></rdf:Description></rdf:RDF></x:xmpmeta>"#;
    let data = [a.1, g.1, says.to_vec()];
    let ipco = bx(b"ipco", &[
        &a.0, &full(b"ispe", 0, 0, &[&b32(&[w, h])]), &bx(b"colr", &[b"nclx", &b16(&[12, 13, 1]), &[0x80]]), &full(b"pixi", 0, 0, &[&[3, 8, 8, 8]]),
        &g.0, &full(b"ispe", 0, 0, &[&b32(&[w / 2, h / 2])]), &full(b"pixi", 0, 0, &[&[1, 8]]), &full(b"auxC", 0, 0, &[b"urn:com:apple:photo:2020:aux:hdrgainmap\0"]),
    ]);
    let ipma = full(b"ipma", 0, 0, &[&b32(&[2]), &b16(&[1]), &[4, 0x81, 2, 3, 4], &b16(&[2]), &[4, 0x85, 6, 7, 0x88]]);
    let meta = |mut at: u32| {
        let iloc: Vec<u8> = data.iter().zip(1u16..).flat_map(|(x, i)| { let v = [b16(&[i, 0, 1]), b32(&[at, x.len() as u32])].concat(); at += x.len() as u32; v }).collect();
        let item = |i: u16, hidden: u8, t: &[u8]| full(b"infe", 2, hidden, &[&b16(&[i, 0]), t]);
        full(b"meta", 0, 0, &[
            &full(b"hdlr", 0, 0, &[&[0; 4], b"pict", &[0; 13]]), &full(b"pitm", 0, 0, &[&b16(&[1])]), &full(b"iloc", 0, 0, &[&[0x44, 0], &b16(&[3]), &iloc]),
            &full(b"iinf", 0, 0, &[&b16(&[3]), &item(1, 0, b"hvc1\0"), &item(2, 1, b"hvc1\0"), &item(3, 1, b"mime\0application/rdf+xml\0")]),
            &full(b"iref", 0, 0, &[&bx(b"auxl", &[&b16(&[2, 1, 1])]), &bx(b"cdsc", &[&b16(&[3, 1, 2])])]), &bx(b"iprp", &[&ipco, &ipma]),
        ])
    };
    let ftyp = bx(b"ftyp", &[b"heic", &[0; 4], b"mif1heic"]);
    let at = (ftyp.len() + meta(0).len() + 8) as u32;
    let f = dir.join("IMG_0001.HEIC");
    std::fs::write(&f, [ftyp, meta(at), bx(b"mdat", &[&data.concat()])].concat()).unwrap();
    Some(f)
}
/// The photo of a phone opens with what its gain map says, and a display without that light gets the picture that lies in the file.
#[test]
fn heic_of_a_phone() {
    let f = picture_film("photo-hdr-phone", 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let Some(file) = phone(&f.dir) else { return println!("skipped: no ffmpeg") };
    let m = f.call("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
    let c = f.call("photo", json!({"op": "album", "name": "A", "ids": [m]}))["added"][0]["clip"].clone();
    assert_eq!(f.call("photo", json!({"op": "get", "ids": [c]}))["photos"][0]["hdr"], json!(100.0));
    let out = |name: &str, format: &str, space: &str| -> Vec<f32> {
        let o = f.call("photo", json!({"op": "export", "album": "A", "folder": f.dir.join(name), "format": format, "space": space, "metadata": "none", "overwrite": true}));
        let i = pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap();
        let l = light(&i);
        (0..8).map(|k| l[(32 * i.w + k * 32 + 16) as usize][1]).collect()
    };
    let (sdr, hdr) = (out("sdr", "png", "display-p3"), out("hdr", "exr", DRAWN));
    println!("SDR {sdr:?}\nHDR {hdr:?}");
    for k in 0..8 {
        let want = pn_color::Transfer::Srgb.decode((k % 4 * 60 + 60) as f64 / 255.0) as f32;
        assert!((sdr[k] - want).abs() < 0.015, "{k}: {sdr:?}");
        let times = if k < 4 { 1.0 } else { 4.0 };
        assert!((hdr[k] / (want * times) - 1.0).abs() < 0.05, "{k}: {} for {}", hdr[k], want * times)
    }
}
/// HDR is of a set; of one photo where that is asked for; one step back takes it from all; it goes along with light when settings are put on others, and back with it.
#[test]
fn hdr_of_a_set() {
    let a = Album::of("set", true, |d| raws(d, 3));
    let of = || -> Vec<f64> { a.f.call("photo", json!({"op": "get", "ids": a.clips}))["photos"].as_array().unwrap().iter().map(|p| p["hdr"].as_f64().unwrap_or(0.0)).collect() };
    a.f.call("grade_group", json!({"op": "add", "clips": a.clips[..2], "timeline": "A"}));
    a.edit(0, json!({"hdr": 100}));
    assert_eq!(of(), [100.0, 100.0, 0.0]);
    a.f.call("photo", json!({"op": "edit", "ids": [a.clips[1]], "alone": true, "values": {"hdr": 150}}));
    assert_eq!(of(), [100.0, 150.0, 0.0]);
    a.f.undo();
    a.f.undo();
    assert_eq!(of(), [0.0; 3]);
    a.edit(2, json!({"hdr": true}));
    a.f.call("photo", json!({"op": "paste", "ids": [a.clips[0]], "from": a.clips[2], "what": ["color"]}));
    assert_eq!(of(), [0.0, 0.0, 100.0]);
    a.f.call("photo", json!({"op": "paste", "ids": [a.clips[0]], "from": a.clips[2], "what": ["light"]}));
    assert_eq!(of(), [100.0; 3]);
    // a look over it changes nothing about it
    a.edit(0, json!({"look": "clean_cinema"}));
    assert_eq!(of(), [100.0; 3]);
    a.f.call("photo", json!({"op": "reset", "ids": [a.clips[2]], "what": ["light"]}));
    assert_eq!(of(), [100.0, 100.0, 0.0]);
    // so much more than each of them has
    a.f.call("photo", json!({"op": "edit", "ids": [a.clips[0], a.clips[2]], "values": {"hdr": {"add": 50}}}));
    assert_eq!(of(), [150.0, 150.0, 50.0]);
    for v in [json!(201), json!(-1), json!("much")] {
        let e = a.f.no("photo", json!({"op": "edit", "ids": [a.clips[0]], "values": {"hdr": v}}));
        assert!(e.starts_with("hdr"), "{e}")
    }
}
/// What a map of the light above white costs an export in full size, by turns with and without it.
#[test]
#[ignore = "measures exports of media/photos/6232.arw (61 megapixels)"]
fn how_long_an_export_takes() {
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos/6232.arw");
    if !f.is_file() {
        return println!("no camera RAW files: media/photos");
    }
    let a = Album::of("time", false, |_| vec![f.clone()]);
    a.edit(0, json!({"hdr": 100, "exposure": 1.0}));
    a.export("first", json!({"format": "jpeg"}));
    for turn in 0..4 {
        for hdr in [false, true] {
            let t = std::time::Instant::now();
            let f = a.export("x", json!({"format": "jpeg", "space": "display-p3", "hdr": hdr}));
            println!("turn {turn}, map {hdr}: {:.2} s, {:.1} MB", t.elapsed().as_secs_f64(), std::fs::metadata(&f[0]).unwrap().len() as f64 / 1e6)
        }
    }
}
/// Real photos as they are in SDR and in HDR (two stops darker, so that a picture shows it), with how much of each lies how far above white: for looking at.
#[test]
#[ignore = "writes pictures of media/photos into the folder that POUNCE_LOOK names"]
fn real_photos() {
    let Some(to) = std::env::var_os("POUNCE_LOOK").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&to).unwrap();
    let mut v: Vec<PathBuf> = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos")).unwrap().flatten().map(|e| e.path()).filter(|p| pn_media::is_raw_photo(p)).collect();
    v.sort();
    let a = Album::of("real", false, |_| v.clone());
    let sdr = a.export("sdr", json!({"format": "png8", "space": "display-p3", "within": {"long": 1400}, "metadata": "none"}));
    (0..v.len()).for_each(|i| drop(a.edit(i, json!({"hdr": 100}))));
    let hdr = a.export("hdr", json!({"format": "exr", "space": "p3d65-pq", "within": {"long": 1400}}));
    for (s, h) in sdr.iter().zip(&hdr) {
        let (s, h) = (pn_media::load_image(s).unwrap(), pn_media::load_image(h).unwrap());
        let name = hdr.iter().position(|p| pn_media::load_image(p).unwrap().px == h.px).and_then(|i| v.get(i)).map(|p| pn_base::file_stem(&p.to_string_lossy()).to_string()).unwrap();
        let (a, b) = (light(&s), light(&h));
        let top = |p: &[f32; 3]| p[0].max(p[1]).max(p[2]);
        let mut all: Vec<f32> = b.iter().map(top).collect();
        all.sort_by(f32::total_cmp);
        let at = |k: f64| all[((all.len() - 1) as f64 * k) as usize];
        // what is darker than half of white is to be as it was
        let same = a.iter().zip(&b).filter(|x| top(x.0) < 0.45).map(|(p, q)| (0..3).map(|c| (p[c] - q[c]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
        println!("{name}: {}x{} half {:.2}, 90 % {:.2}, 99 % {:.2}, 99.9 % {:.2}, most {:.2}; above white {:.1} %; below half of white at most {same:.4} apart", h.w, h.h, at(0.5), at(0.9), at(0.99), at(0.999), at(1.0), all.iter().filter(|v| **v > 1.02).count() as f64 * 100.0 / all.len() as f64);
        let out = |l: &[[f32; 3]], k: f32| Image { w: h.w, h: h.h, px: l.iter().map(|p| { let v = p.map(|v| pn_color::Transfer::Srgb.encode((v * k) as f64) as f32); [v[0], v[1], v[2], 1.0] }).collect(), color_space: "display-p3".into() };
        pn_media::save_image(&to.join(format!("{name}-a.png")), &out(&a, 1.0), ImageFormat::Png8, 1.0).unwrap();
        pn_media::save_image(&to.join(format!("{name}-b.png")), &out(&b, 1.0), ImageFormat::Png8, 1.0).unwrap();
        pn_media::save_image(&to.join(format!("{name}-c.png")), &out(&a, 0.25), ImageFormat::Png8, 1.0).unwrap();
        pn_media::save_image(&to.join(format!("{name}-d.png")), &out(&b, 0.25), ImageFormat::Png8, 1.0).unwrap();
    }
}
