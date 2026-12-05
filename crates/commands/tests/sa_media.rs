//! Footage and pictures on a timeline against reference figures: tagged stills (fmt-stills), a movie at a rate of its own (media-attributes, fmt-hfr).
mod common;
#[path = "../../media/tests/common/png.rs"]
mod png;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use png::*;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

fn line(k: &Kit, rate: &str, w: u32, h: u32) {
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": rate, "size": [w, h]}));
}
fn at(k: &Kit, t: Time) -> pn_media::Image {
    let q = k.app.engine.active().unwrap();
    pn_gpu::autorelease(|| k.app.engine.render_frame(&q, t, &RenderOpts { quality: Quality::High, ..RenderOpts::new(q.width, q.height) }).unwrap())
}
fn brought(k: &Kit, file: &Path) -> String {
    k.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
/// Colours of sRGB that lie inside of every space here.
const COLOURS: [[f64; 3]; 8] = [[0.02, 0.02, 0.02], [0.95, 0.95, 0.95], [0.5, 0.5, 0.5], [0.8, 0.3, 0.25], [0.3, 0.75, 0.35], [0.25, 0.35, 0.85], [0.9, 0.85, 0.3], [0.7, 0.52, 0.42]];
/// Tagged test images match the reference after colour conversion: pictures of the same colours in several spaces, each with the profile that another
/// program embedded, look the same on a timeline, and look as sRGB says.
#[test]
fn tagged_pictures_are_the_colours_they_say() {
    let k = empty("sa-tagged");
    let gamma = |g: f64| move |v: f64| v.max(0.0).powf(1.0 / g);
    let romm_code = |v: f64| v.max(0.0).powf(1.0 / 1.8);
    let in_romm = |c: [f64; 3]| apply(&inverse(&romm()), apply(&to_d50(SRGB), c.map(srgb_light))).map(romm_code);
    let own = 1.9;
    let cases: Vec<(&str, Vec<[f64; 3]>, Vec<u8>)> = vec![
        ("sRGB", COLOURS.map(|c| in_space(SRGB, srgb_code, c)).to_vec(), system_profile("sRGB Profile")),
        ("Display P3", COLOURS.map(|c| in_space(P3, srgb_code, c)).to_vec(), system_profile("Display P3")),
        ("Adobe RGB", COLOURS.map(|c| in_space(ADOBE, gamma(563.0 / 256.0), c)).to_vec(), system_profile("AdobeRGB1998")),
        ("ROMM RGB", COLOURS.map(in_romm).to_vec(), system_profile("ROMM RGB")),
        ("BT.2020 of 2.4", COLOURS.map(|c| in_space(BT2020, gamma(2.4), c)).to_vec(), profile(BT2020, 2.4, "Some BT.2020")),
        ("a profile of nobody", COLOURS.map(|c| in_space(OWN, gamma((own * 256.0f64).round() / 256.0), c)).to_vec(), profile(OWN, own, "Nobody's RGB")),
    ];
    for (name, colours, icc) in &cases {
        for ext in ["png", "tif"] {
            // eight fields of 32 x 64
            let px: Vec<[f64; 3]> = (0..256 * 64).map(|i| colours[i % 256 / 32]).collect();
            let f = k.dir.join(format!("{}.{ext}", name.replace([' ', '\''], "-")));
            std::fs::write(&f, if ext == "png" { png16(256, 64, &px, icc) } else { tiff16(256, 64, &px, icc) }).unwrap();
            line(&k, "25", 256, 64);
            k.ok("color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
            let m = brought(&k, &f);
            k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "overwrite", "at": "0"}));
            let i = at(&k, Time::ZERO);
            for (n, want) in COLOURS.iter().enumerate() {
                let got = i.px[32 * i.w as usize + n * 32 + 16];
                assert!((0..3).all(|c| (got[c] as f64 - want[c]).abs() < 0.006), "{name} in {ext}: {got:?} for {want:?}");
            }
        }
    }
}
/// A HEIC picture of one frame that x265 made: the boxes of HEIF are put together here, so nothing that writes HEIC is in it. `turn`: times 90 degrees
/// anticlockwise that it is to be shown.
fn heic(dir: &Path, w: u32, h: u32, px: &[[f64; 3]], turn: u8) -> Option<Vec<u8>> {
    let (raw, mov) = (dir.join("heic.rgb"), dir.join("heic.mp4"));
    std::fs::write(&raw, px.iter().flat_map(|c| c.map(|v| (v * 255.0).round() as u8)).collect::<Vec<u8>>()).unwrap();
    let size = format!("{w}x{h}");
    let args = ["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &size, "-i", raw.to_str().unwrap(), "-vf", "scale=out_color_matrix=bt709:out_range=full:flags=accurate_rnd+full_chroma_int,format=yuvj420p", "-frames:v", "1", "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "qp=4:keyint=1:log-level=none:range=full:repeat-headers=0", "-tag:v", "hvc1"];
    match std::process::Command::new("ffmpeg").args(args).arg(&mov).output() {
        Ok(o) => assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr)),
        Err(_) => return None,
    }
    let b = std::fs::read(&mov).unwrap();
    let at = |what: &[u8]| b.windows(4).position(|x| x == what).unwrap_or_else(|| panic!("no {}", String::from_utf8_lossy(what))) - 4;
    let of = |i: usize| &b[i..i + u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize];
    let (hvcc, data) = (of(at(b"hvcC")).to_vec(), of(at(b"mdat"))[8..].to_vec());
    let bx = |t: &[u8; 4], parts: &[&[u8]]| -> Vec<u8> { let v = parts.concat(); [&(v.len() as u32 + 8).to_be_bytes()[..], t, &v].concat() };
    let full = |t: &[u8; 4], v: u8, parts: &[&[u8]]| bx(t, &[&[&[v, 0, 0, 0][..]], parts].concat());
    let u16s = |v: &[u16]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
    let ftyp = bx(b"ftyp", &[b"heic", &[0; 4], b"mif1", b"heic"]);
    // what is said of the picture: how it is coded, its size, its colours (Rec.709 primaries, sRGB, the matrix of Rec.709, full range), its bits, its turn
    let mut props = vec![hvcc, full(b"ispe", 0, &[&w.to_be_bytes(), &h.to_be_bytes()]), bx(b"colr", &[b"nclx", &u16s(&[1, 13, 1]), &[0x80]]), full(b"pixi", 0, &[&[3, 8, 8, 8]])];
    if turn > 0 {
        props.push(bx(b"irot", &[&[turn]]))
    }
    let uses: Vec<u8> = (0..props.len() as u8).map(|i| i + 1 | if i == 0 || i == 4 { 0x80 } else { 0 }).collect();
    let meta = |offset: u32| {
        full(
            b"meta",
            0,
            &[
                &full(b"hdlr", 0, &[&[0; 4], b"pict", &[0; 13]]),
                &full(b"pitm", 0, &[&u16s(&[1])]),
                &full(b"iloc", 0, &[&[0x44, 0], &u16s(&[1, 1, 0, 1]), &offset.to_be_bytes(), &(data.len() as u32).to_be_bytes()]),
                &full(b"iinf", 0, &[&u16s(&[1]), &full(b"infe", 2, &[&u16s(&[1, 0]), b"hvc1", &[0]])]),
                &bx(b"iprp", &[&bx(b"ipco", &[&props.concat()]), &full(b"ipma", 0, &[&1u32.to_be_bytes(), &u16s(&[1]), &[uses.len() as u8], &uses])]),
            ],
        )
    };
    let head = ftyp.len() + meta(0).len() + 8;
    Some([ftyp, meta(head as u32), bx(b"mdat", &[&data])].concat())
}
/// HEIC (fmt-stills): a picture whose values are known comes in as a still of its size and is, on a timeline, the colours that were put into it; one that
/// says that it is to be turned is turned. (What `formats.still_heic` of the suite would say, of a file that no encoder of the system wrote.)
#[test]
fn heic_pictures_are_the_colours_they_say() {
    let k = empty("sa-heic");
    for turn in 0..4u8 {
        // eight fields of 32 x 64
        let px: Vec<[f64; 3]> = (0..256 * 64).map(|i| COLOURS[i % 256 / 32]).collect();
        let Some(b) = heic(&k.dir, 256, 64, &px, turn) else { return println!("skipped: no ffmpeg") };
        let f = k.dir.join(format!("fields{turn}.heic"));
        std::fs::write(&f, b).unwrap();
        let (w, h) = if turn % 2 == 0 { (256, 64) } else { (64, 256) };
        line(&k, "25", w, h);
        k.ok("color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
        let m = brought(&k, &f);
        let i = k.app.project().media[&m[6..].parse().unwrap()].info.clone();
        assert!(i.is_still() && (i.video[0].width, i.video[0].height) == (w, h), "{turn}: {:?}", i.video);
        assert_eq!(i.color_space, "srgb", "{}", i.color_reason);
        k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "overwrite", "at": "0"}));
        let i = at(&k, Time::ZERO);
        assert_eq!((i.w, i.h), (w, h));
        for (n, want) in COLOURS.iter().enumerate() {
            // the middle of the field, turned anticlockwise
            let (x, y) = (n as u32 * 32 + 16, 32);
            let (x, y) = match turn { 0 => (x, y), 1 => (y, 255 - x), 2 => (255 - x, 63 - y), _ => (63 - y, x) };
            let got = i.px[(y * i.w + x) as usize];
            assert!((0..3).all(|c| (got[c] as f64 - want[c]).abs() <= 5.0 / 255.0), "turned {turn}: field {n} is {got:?}, not {want:?}");
        }
    }
}
/// Colours that sRGB does not have, of a picture whose profile is known to nobody here, are there where the output has them.
#[test]
fn wide_colours_of_an_unknown_profile() {
    let k = empty("sa-wide");
    // of Display P3
    let colours = [[0.95, 0.2, 0.15], [0.2, 0.95, 0.25], [0.15, 0.2, 0.95], [0.9, 0.9, 0.2], [0.6, 0.6, 0.6]];
    let px: Vec<[f64; 3]> = colours.iter().map(|c| apply(&inverse(&romm()), apply(&to_d50(P3), c.map(srgb_light))).map(|v| v.max(0.0).powf(1.0 / 1.8))).collect();
    let f = k.dir.join("wide.png");
    std::fs::write(&f, png16(160, 64, &(0..160 * 64).map(|i| px[i % 160 / 32]).collect::<Vec<_>>(), &system_profile("ROMM RGB"))).unwrap();
    line(&k, "25", 160, 64);
    k.ok("color_manage", json!({"op": "set", "values": {"output": "display-p3"}}));
    let m = brought(&k, &f);
    k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "overwrite", "at": "0"}));
    let i = at(&k, Time::ZERO);
    for (n, want) in colours.iter().enumerate() {
        let got = i.px[32 * i.w as usize + n * 32 + 16];
        assert!((0..3).all(|c| (got[c] as f64 - want[c]).abs() < 0.008), "{got:?} for {want:?}");
    }
}
/// Rate conform of a movie: every frame of the timeline shows the frame that the arithmetic says, and a batch is one step. 120 pictures a second, each
/// of a grey of its own, at 24: five times as long, one picture after the other.
#[test]
fn a_movie_is_played_at_the_rate_that_is_said() {
    let k = empty("sa-conform");
    let grey = |n: i64| 0.1 + 0.01 * n as f64;
    let f = k.dir.join("hfr.mov");
    let args = ["-y", "-v", "error", "-f", "lavfi", "-i", "color=black:s=64x36:r=120:d=0.5,format=yuv422p10le,geq=lum='64+876*(0.1+0.01*N)':cb=512:cr=512", "-c:v", "prores_ks", "-profile:v", "3", "-threads", "4", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-movflags", "write_colr"];
    match std::process::Command::new("ffmpeg").args(args).arg(&f).output() {
        Ok(o) => assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr)),
        Err(_) => return println!("skipped: no ffmpeg"),
    }
    let g = k.dir.join("second.mov");
    std::fs::copy(&f, &g).unwrap();
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let s = edit::new_sequence(&mut p, "T", FrameRate::new(24, 1), 64, 36, 1, 1).unwrap();
    p.active_sequence = s;
    k.app.engine.doc.reset(p);
    let ids = [brought(&k, &f), brought(&k, &g)];
    k.ok("media_set", json!({"op": "set", "ids": ids, "values": {"color_space": "rec709-g24"}}));
    let shown = |k: &Kit, n: i64| {
        let i = at(k, FrameRate::new(24, 1).from_frame(n));
        i.px[18 * 64 + 32][1] as f64
    };
    let clear = |k: &Kit| drop(k.app.engine.doc.edit("clear", "", |p| { let s = p.active_sequence; Arc::make_mut(&mut p.seq_mut(s)?.video[0]).clips.clear(); Ok(()) }).unwrap());
    for (rate, per) in [("", 5.0), ("24", 1.0), ("48", 2.0), ("12", 0.5), ("120000/1001", 5.0 / 1.001)] {
        let steps = k.app.engine.doc.position().0;
        k.ok("media_set", json!({"op": "set", "ids": ids, "values": {"attributes": {"conform_rate": rate}}}));
        assert!(k.app.engine.doc.position().0 <= steps + 1, "one step");
        for m in &ids {
            clear(&k);
            let c = k.ok("place", json!({"source": {"media": m, "audio": false}, "mode": "overwrite", "at": "0"}))["video"][0].as_str().unwrap()[5..].parse::<Id>().unwrap();
            let q = k.app.engine.active().unwrap();
            let frames = FrameRate::new(24, 1).to_frame_round(q.clip(c).unwrap().dur);
            assert!((frames as f64 - 60.0 / per).abs() <= 1.0, "{rate}: {frames} frames");
            for n in 0..frames.min((60.0 / per) as i64) {
                let want = (n as f64 * per + 1e-6).floor() as i64;
                assert!((shown(&k, n) - grey(want)).abs() < 0.004, "{rate}: frame {n} shows {} for picture {want}", shown(&k, n));
            }
        }
    }
}
/// A movie of an iPhone with stereo and ambisonic sound: the stereo one is placed and heard, the ambisonic one is chosen by its number and heard as the
/// scene it is (decoded for the loudspeakers of its track); a copy that Pounce makes of the file has every track.
#[test]
fn ambisonic_sound_is_chosen() {
    let k = empty("sa-ambisonic");
    let tone = |i: usize, hz: f32| 0.2 * (i as f32 * hz * std::f32::consts::TAU / 48000.0).sin();
    // stereo: 200 Hz in both; the scene: 1000 Hz from the left, 300 Hz from the right, 500 Hz from the front
    let stereo: Vec<f32> = (0..96_000).flat_map(|i| [tone(i, 200.0); 2]).collect();
    let scene: Vec<f32> = (0..96_000).flat_map(|i| { let (l, r, f) = (tone(i, 1000.0), tone(i, 300.0), tone(i, 500.0)); [l + r + f, l - r, 0.0, f] }).collect();
    pn_media::write_wav(&k.dir.join("s.wav"), 48000, 2, 24, &stereo).unwrap();
    pn_media::write_wav(&k.dir.join("f.wav"), 48000, 4, 24, &scene).unwrap();
    let f = k.dir.join("IMG_0001.mov");
    let o = std::process::Command::new("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=gray:s=64x36:r=24:d=2", "-i"]).arg(k.dir.join("s.wav")).arg("-i").arg(k.dir.join("f.wav")).args(["-map", "0", "-map", "1", "-map", "2", "-c:v", "prores_ks", "-c:a", "pcm_s24le"]).arg(&f).output();
    match o {
        Ok(o) => assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr)),
        Err(_) => return println!("skipped: no ffmpeg"),
    }
    // the second sound is ACN, SN3D, of four channels
    let mut b = std::fs::read(&f).unwrap();
    let at = b.windows(4).enumerate().filter(|w| w.1 == b"chan").map(|w| w.0).last().unwrap();
    b[at + 8..at + 20].copy_from_slice(&[(190u32 << 16 | 4).to_be_bytes(), [0; 4], [0; 4]].concat());
    std::fs::write(&f, b).unwrap();
    line(&k, "24", 64, 36);
    let m = brought(&k, &f);
    let i = k.ok("media_get", json!({"ids": [m], "fields": ["streams"]}))["items"][0].clone();
    let roles: Vec<&str> = i["streams"]["tracks"].as_array().unwrap().iter().map(|t| t["role"].as_str().unwrap()).collect();
    assert_eq!((roles, i["streams"]["audio"][1]["layout"].as_str()), (vec!["picture", "sound", "ambisonic sound"], Some("ambisonic 1")), "{i}");
    let hear = |k: &Kit| {
        let (p, s) = (k.app.project(), k.app.engine.active().unwrap());
        let y = pn_audio::offline::render_range(&p, &s, 48000, (0, 96_000), &*k.app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap();
        move |c: usize, hz: f64| {
            let (s, q) = (24_000..72_000).fold((0.0, 0.0), |(s, q), i| {
                let (x, p) = (y[i * 2 + c] as f64, i as f64 * hz * std::f64::consts::TAU / 48000.0);
                (s + x * p.sin(), q + x * p.cos())
            });
            (s * s + q * q as f64).sqrt() * 2.0 / 48_000.0
        }
    };
    let near = |a: f64, b: f64| (a - b).abs() < 0.004;
    let o = k.ok("place", json!({"source": {"media": m}, "mode": "append"}));
    assert_eq!(o["audio"].as_array().unwrap().len(), 1, "one sound: {o}");
    let y = hear(&k);
    assert!(near(y(0, 200.0), 0.2) && near(y(1, 200.0), 0.2) && near(y(0, 1000.0), 0.0) && near(y(1, 300.0), 0.0));
    k.ok("history", json!({"op": "undo"}));
    let o = k.ok("place", json!({"source": {"media": m, "sound_streams": [1]}, "mode": "append"}));
    assert_eq!(o["audio"].as_array().unwrap().len(), 1, "{o}");
    let y = hear(&k);
    assert!(near(y(0, 200.0), 0.0) && near(y(1, 200.0), 0.0), "the stereo one is not heard");
    // decoded for the two loudspeakers of stereo (aud-ambisonics): what is to the left is louder on the left, to the right on the right, ahead on
    // both alike
    let (l, r, l3, r3, lf, rf) = (y(0, 1000.0), y(1, 1000.0), y(0, 300.0), y(1, 300.0), y(0, 500.0), y(1, 500.0));
    println!("left {l:.4} {r:.4}, right {l3:.4} {r3:.4}, front {lf:.4} {rf:.4}");
    assert!(l > 2.0 * r && l > 0.05, "left: {l} {r}");
    assert!(r3 > 2.0 * l3 && r3 > 0.05, "right: {l3} {r3}");
    assert!((lf - rf).abs() < 0.02 * lf && lf > 0.05, "front: {lf} {rf}");
    k.ok("history", json!({"op": "undo"}));
    let o = k.ok("place", json!({"source": {"media": m, "sound_streams": [1, 0, 1]}, "mode": "append"}));
    assert_eq!(o["audio"].as_array().unwrap().len(), 2, "both, when both are asked for: {o}");
    for bad in [json!([2]), json!([])] {
        let e = k.no("place", json!({"source": {"media": m, "sound_streams": bad}, "mode": "append"}));
        assert!(e.contains("sound stream"), "{e}");
    }
    // copied with everything that is in it
    let to = k.dir.join("archive");
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("film.pounce")}));
    k.ok("project", json!({"op": "archive", "path": to}));
    let copy = std::fs::read_dir(to.join("Media")).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "mov")).unwrap();
    let roles = |p: &Path| pn_media::probe(p).unwrap().tracks;
    assert!(roles(&copy) == roles(&f) && std::fs::read(&copy).unwrap() == std::fs::read(&f).unwrap());
}
/// Straight and premultiplied alpha with a choice of one clip: two clips of one picture, over a background, each as its own choice says; the other clip and
/// the medium stay as they are; it goes with copies and splits, not with another picture in its place, and back with one undo.
#[test]
fn the_alpha_of_one_clip() {
    let k = empty("sa-clip-alpha");
    let (c, a, b) = ([0.6f64, 0.3, 0.2], 0.5f64, [0.1f64, 0.4, 0.7]);
    let put = |name: &str, px: [f32; 4]| {
        let f = k.dir.join(name);
        pn_media::save_image(&f, &pn_media::Image { w: 64, h: 36, px: vec![px; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
        f
    };
    let glass = put("glass.png", [c[0] as f32, c[1] as f32, c[2] as f32, a as f32]);
    let (below, plain) = (put("below.png", [b[0] as f32, b[1] as f32, b[2] as f32, 1.0]), put("plain.png", [0.9, 0.9, 0.9, 1.0]));
    line(&k, "25", 64, 36);
    k.ok("color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
    let (g, u, p) = (brought(&k, &glass), brought(&k, &below), brought(&k, &plain));
    k.ok("place", json!({"source": {"media": u, "duration": "8s"}, "mode": "overwrite", "at": "0", "track": "V1"}));
    k.ok("track", json!({"op": "add", "kind": "video"}));
    let clips: Vec<String> = (0..2).map(|n| k.ok("place", json!({"source": {"media": g, "duration": "2s"}, "mode": "overwrite", "at": format!("{}s", n * 2), "track": "V2"}))["video"][0].as_str().unwrap().to_string()).collect();
    let over = |c: [f64; 3], a: f64| -> [f64; 3] { std::array::from_fn(|i| c[i] * a + b[i] * (1.0 - a)) };
    let (straight, ignored) = (over(c, a), c);
    // the colours of the file are multiplied already: over the background they lie as they are
    let premultiplied: [f64; 3] = std::array::from_fn(|i| c[i] + b[i] * (1.0 - a));
    let is = |t: f64, want: [f64; 3], what: &str| {
        let px = at(&k, Time::from_secs(t)).px[18 * 64 + 32];
        assert!((0..3).all(|i| (px[i] as f64 - want[i].min(1.0)).abs() < 0.006), "{what}: {px:?} for {want:?}");
    };
    let set = |clip: &str, v: &str| k.ok("param_set", json!({"target": clip, "values": {"alpha": v}}));
    let both = |x: [f64; 3], y: [f64; 3], what: &str| {
        is(1.0, x, what);
        is(3.0, y, what);
    };
    both(straight, straight, "as the file says");
    let steps = k.app.engine.doc.position().0;
    set(&clips[0], "ignore");
    assert_eq!(k.app.engine.doc.position().0, steps + 1);
    both(ignored, straight, "one is opaque");
    set(&clips[1], "premultiplied");
    both(ignored, premultiplied, "the other one is premultiplied");
    // the medium's choice is that of clips without one
    k.ok("media_set", json!({"op": "set", "ids": [g], "values": {"attributes": {"alpha": "premultiplied"}}}));
    set(&clips[1], "auto");
    both(ignored, premultiplied, "as the medium says");
    set(&clips[1], "straight");
    both(ignored, straight, "against the medium");
    let read = |c: &str| k.ok("param_get", json!({"target": c, "params": ["alpha"]}))["params"][0]["value"].clone();
    assert_eq!((read(&clips[0]), read(&clips[1]), read(&g)), (json!("ignore"), json!("straight"), json!("premultiplied")));
    // undo, and through a file
    k.ok("history", json!({"op": "undo"}));
    both(ignored, premultiplied, "undone");
    k.ok("history", json!({"op": "redo"}));
    let text = serde_json::to_string(&*k.app.project()).unwrap();
    let back: Project = serde_json::from_str(&text).unwrap();
    let of = |p: &Project, c: &str| p.active().unwrap().clip(c[5..].parse().unwrap()).unwrap().input.alpha;
    assert_eq!((of(&back, &clips[0]), of(&back, &clips[1])), (AlphaMode::Ignore, AlphaMode::Straight));
    // copies and splits have it
    k.ok("edit", json!({"op": "split", "clips": [clips[0]], "at": "1s"}));
    is(0.5, ignored, "the first half");
    is(1.5, ignored, "the second half");
    k.ok("edit", json!({"op": "copy", "clips": [clips[1]]}));
    k.ok("edit", json!({"op": "paste", "at": "5s"}));
    is(5.5, straight, "the copy");
    // another picture in its place is read as it says
    k.ok("media_set", json!({"op": "set", "ids": [g], "values": {"attributes": {"alpha": "auto"}}}));
    k.ok("place", json!({"source": {"media": g, "duration": "2s"}, "mode": "replace", "at": "0.2s", "track": "V2"}));
    is(0.5, straight, "replaced");
    // what has no alpha has no choice, and sound has none
    let o = k.ok("place", json!({"source": {"media": p, "duration": "1s"}, "mode": "overwrite", "at": "7s", "track": "V2"}))["video"][0].as_str().unwrap().to_string();
    let e = k.no("param_set", json!({"target": o, "values": {"alpha": "ignore"}}));
    assert!(e.contains("no alpha channel") || e.contains("alpha channel"), "{e}");
    let e = k.app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "param_set", json!({"target": o, "values": {"alpha": "ignore"}})).err().unwrap();
    assert!(format!("{e:#}").contains("have no alpha channel"), "{e:#}");
    assert_eq!(of(&k.app.project(), &o), AlphaMode::Auto);
    // another recording in the place of its own: it goes on only with one that has a channel like it
    let all = k.app.project();
    let m = |id: &str| all.media[&id[6..].parse().unwrap()].clone();
    let r = pn_model::camera_rules::Reading { alpha: AlphaMode::Ignore, ..Default::default() };
    assert_eq!((r.onto(&m(&g), &m(&g)).alpha, r.onto(&m(&g), &m(&p)).alpha), (AlphaMode::Ignore, AlphaMode::Auto));
}
