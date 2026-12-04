//! Mends of what judge fourteen found in 360 pictures, mattes and layered pictures: what files say of everything around is drawn as they say it; a view
//! is sampled as finely as it is seen; mattes say how they lie and where they end; a document without its flattened picture is drawn from its layers.
mod cutting;
mod recorded;
use cutting::*;
use recorded::{Movie, boxed, full};
use serde_json::json;

fn u(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}
/// A 360 timeline of one file that says this of itself, its frame as seen (raw code values).
fn shown(name: &str, size: (usize, usize), entry: Vec<u8>, y: impl Fn(usize, usize) -> f32 + Sync, eye: u8) -> (Vec<[f32; 4]>, (u32, u32)) {
    let f = picture_film(&format!("bm18-{name}"), 1, (16, 16), (16, 16), |_, _, _| [0.0; 3]);
    let (w, h) = (256u32, 128u32);
    f.call("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [w, h], "values": {"sphere": true, "stereo": eye > 0}}));
    let p = f.dir.join(format!("{name}.mov"));
    let frames: Vec<Vec<u8>> = (0..2).map(|_| recorded::grey(size, &y)).collect();
    Movie { size, entry, ..Default::default() }.write(&p, &frames);
    let m = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let c = f.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].clone();
    // (everything around, turned by nothing)
    f.call("immersive", json!({"op": "turn", "clips": [c], "yaw": 0}));
    let s = f.app.project().active().unwrap().clone();
    let px = pn_gpu::autorelease(|| f.app.engine.render_frame(&s, s.rate.from_frame(0), &pn_render::RenderOpts { raw: true, eye, ..pn_render::RenderOpts::new(w, h) }).unwrap().px);
    (px, (w, h))
}
fn sv3d(proj: &[Vec<u8>]) -> Vec<u8> {
    boxed(b"sv3d", &[full(b"svhd", &[b"x\0"]), boxed(b"proj", &proj.concat())].concat())
}
fn prhd(y: i32) -> Vec<u8> {
    full(b"prhd", &[&(y << 16).to_be_bytes(), &[0; 4], &[0; 4]])
}
fn equi(t: u32, b: u32, l: u32, r: u32) -> Vec<u8> {
    full(b"equi", &[&u(t), &u(b), &u(l), &u(r)])
}
/// Both eyes above each other, side by side (VR180), a band, a pose: drawn as the file says, the eye that is asked for.
#[test]
fn eyes_parts_and_poses_are_drawn() {
    let q = 0x4000_0000u32;
    let at = |px: &[[f32; 4]], w: u32, x: u32, y: u32| px[(y * w + x) as usize][0];
    // above each other: the left eye (top) brightens to the right, the right eye (below) darkens
    let ramp = |x: usize, y: usize| if y < 128 { x as f32 / 255.0 } else { 1.0 - x as f32 / 255.0 };
    for eye in [0u8, 1, 2] {
        let (px, (w, _)) = shown(&format!("tb{eye}"), (256, 256), [full(b"st3d", &[&[1]]), sv3d(&[prhd(0), equi(0, 0, 0, 0)])].concat(), ramp, eye);
        let (a, b) = (at(&px, w, 40, 64), at(&px, w, 216, 64));
        println!("top-bottom, eye {eye}: {a:.3} at the left, {b:.3} at the right");
        assert!(if eye == 2 { a > b + 0.5 } else { b > a + 0.5 }, "eye {eye}: {a} {b}");
    }
    // beside each other, 180 degrees each: the front half, nothing behind
    let (px, (w, _)) = shown("vr180", (256, 128), [full(b"st3d", &[&[2]]), sv3d(&[prhd(0), equi(0, 0, q, q)])].concat(), |x, _| if x < 128 { 0.8 } else { 0.2 }, 0);
    let (front, back) = (at(&px, w, 128, 64), at(&px, w, 8, 64));
    println!("vr180: {front:.3} in front, {back:.3} behind");
    assert!(front > 0.6 && back < 0.05, "{front} {back}");
    // a band: nothing above and below it
    let (px, (w, _)) = shown("band", (256, 64), [full(b"st3d", &[&[0]]), sv3d(&[prhd(0), equi(q, q, 0, 0)])].concat(), |_, _| 0.8, 0);
    let (mid, top) = (at(&px, w, 100, 64), at(&px, w, 100, 8));
    println!("band: {mid:.3} in the middle, {top:.3} at the top");
    assert!(mid > 0.6 && top < 0.05, "{mid} {top}");
    // a pose of 90 degrees of yaw, counter-clockwise: what lies in the middle of the file is seen 90 degrees to the left
    let (px, (w, _)) = shown("pose", (256, 128), [full(b"st3d", &[&[0]]), sv3d(&[prhd(90), equi(0, 0, 0, 0)])].concat(), |x, _| if (120..136).contains(&x) { 0.9 } else { 0.1 }, 0);
    // (the middle of what is bright)
    let lit: Vec<u32> = (0..w).filter(|x| at(&px, w, *x, 64) > 0.5).collect();
    let middle = lit.iter().sum::<u32>() as f64 / lit.len().max(1) as f64;
    println!("pose: the middle of the file is seen at column {middle} of {w}");
    assert!((middle - 63.5).abs() <= 2.0, "{middle}");
}
/// A view of everything around is sampled as finely as it is seen: a wide view of pixels that alternate is their mean, not some of them.
#[test]
fn views_are_sampled_as_finely_as_they_are_seen() {
    let f = picture_film("bm18-fine", 1, (16, 16), (16, 16), |_, _, _| [0.0; 3]);
    f.call("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [320, 180]}));
    // (a picture of its own pixels, straight: what is reduced is reduced before it is turned)
    let p = f.dir.join("fine.png");
    let px = (0..2048 * 1024).map(|i| { let v = ((i % 2048 + i / 2048) % 2) as f32; [v, v, v, 1.0] }).collect();
    pn_media::save_image(&p, &pn_media::Image { w: 2048, h: 1024, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    f.call("media_set", json!({"op": "set", "ids": [m], "values": {"projection": "equirect"}}));
    let c = f.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].clone();
    f.call("immersive", json!({"op": "reframe", "clips": [c], "yaw": 0, "pitch": 0, "fov": 150}));
    let px = f.picture(0);
    let (n, mean) = (px.len() as f32, px.iter().map(|p| p[1]).sum::<f32>() / px.len() as f32);
    let spread = (px.iter().map(|p| (p[1] - mean).powi(2)).sum::<f32>() / n).sqrt();
    println!("a wide view of 1-pixel stripes: mean {mean:.3}, spread {spread:.4}");
    assert!(spread < 0.05, "{spread}");
}
/// What lies beside what, and where a matte ends, is said by the call that attaches it, by the node and by the check of the project.
#[test]
fn mattes_say_how_they_lie() {
    let f = picture_film("bm18-mattes", 1, (16, 16), (16, 16), |_, _, _| [0.0; 3]);
    f.call("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [64, 36]}));
    let run = |name: &str, n: usize, first: usize| -> serde_json::Value {
        let d = f.dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        for i in 0..n {
            let px = (0..64 * 36).map(|_| [i as f32 / n as f32, 0.5, 0.5, 1.0]).collect();
            pn_media::save_image(&d.join(format!("{name}.{:04}.png", i + first)), &pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        }
        f.call("media_import", json!({"paths": [d.join(format!("{name}.{first:04}.png"))], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].clone()
    };
    let shot = run("shot", 20, 1001);
    let matte = run("roto", 8, 1005);
    // numbered both: by their numbers, where they have some in common
    let o = f.call("media_set", json!({"op": "set", "ids": [shot], "values": {"mattes": [matte]}}));
    let g = f.call("media_get", json!({"ids": [shot]}));
    println!("{} / {}", o["warnings"], g["items"][0]["mattes"]);
    assert_eq!(g["items"][0]["mattes"][0]["lies"]["by"], "numbers");
    assert_eq!(g["items"][0]["mattes"][0]["lies"]["frames"], -4);
    // the footage has a clock: the matte lies from its first picture, and it is said
    f.call("media_set", json!({"op": "set", "ids": [shot], "values": {"start_timecode": "10:00:00:00"}}));
    let o = f.call("media_set", json!({"op": "set", "ids": [shot], "values": {"mattes": [matte]}}));
    println!("{}", o["warnings"]);
    assert!(o["warnings"].to_string().contains("has no timecode"), "{o}");
    let c = f.call("place", json!({"source": {"media": shot}, "mode": "append"}))["video"][0].clone();
    let o = f.call("grade_node", json!({"op": "add", "clip": c, "kind": "matte"}));
    println!("{}", o["warnings"]);
    assert!(o["warnings"].to_string().contains("has no picture for 12 frames"), "{o}");
    let v = f.call("project", json!({"op": "validate"}));
    println!("{v}");
    assert!(v.to_string().contains("external matte"), "{v}");
    // and there is none there: the key of the node is empty behind the end of the matte, there where it is
    let p = f.app.project();
    let s = p.active().unwrap().clone();
    let k = s.clip(pn_commands::id_of(&c).unwrap()).unwrap().clone();
    // (the matte is the key of the first corrector, as a person connects it)
    let n = k.grade.as_ref().unwrap().nodes.iter().find(|n| pn_model::mattes::matte(n).is_some()).unwrap().id;
    let node = k.grade.as_ref().unwrap().nodes.iter().find(|x| x.kind == pn_model::NodeType::Corrector && x.id != n).unwrap().id;
    f.call("grade_node", json!({"op": "connect", "clip": c, "from": n, "to": node, "key": true}));
    let p = f.app.project();
    let s = p.active().unwrap().clone();
    let key = |frame: i64| pn_gpu::autorelease(|| f.app.engine.render_frame(&s, s.rate.from_frame(frame), &pn_render::RenderOpts { key: Some((k.id, node)), output: Some("srgb".into()), ..pn_render::RenderOpts::new(64, 36) }).unwrap().px[0][0]);
    println!("{:?}", (0..20).map(|k| (key(k) * 1000.0).round() / 1000.0).collect::<Vec<_>>());
    let (inside, behind) = (key(2), key(15));
    println!("the key where the matte is {inside:.3}, behind its end {behind:.3}");
    assert!(behind < 0.01 && inside > 0.2, "{inside} {behind}");
}
/// A document of Photoshop that was saved without its flattened picture (resource 1057: hasRealMergedData = 0) is drawn from its layers.
#[test]
fn documents_without_their_composite() {
    use pn_image::psd::make::{L, psd_as};
    let f = picture_film("bm18-psd", 1, (16, 16), (16, 16), |_, _, _| [0.0; 3]);
    let (w, h) = (64u32, 48u32);
    let px = |c: [u16; 4], r: [i32; 4]| -> Vec<[u16; 4]> { vec![c; ((r[2] - r[0]) * (r[3] - r[1])) as usize] };
    let l = [
        L { name: "ground", rect: [0, 0, 48, 64], opacity: 255, visible: true, blend: b"norm", section: 0, px: px([0x4000, 0x8000, 0xc000, 0xffff], [0, 0, 48, 64]), packed: false },
        L { name: "over", rect: [8, 8, 40, 56], opacity: 128, visible: true, blend: b"mul ", section: 0, px: px([0xffff, 0x8000, 0x0000, 0xffff], [8, 8, 40, 56]), packed: true },
    ];
    // what is kept as the flattened picture: white
    let mut d = psd_as(w, h, 16, &l, &vec![[0xffff; 4]; (w * h) as usize], false, 3);
    // image resources: version info, without a flattened picture
    let res = [&b"8BIM"[..], &0x0421u16.to_be_bytes(), &[0, 0], &5u32.to_be_bytes(), &[0, 0, 0, 1, 0, 0]].concat();
    d.splice(30..34, [(res.len() as u32).to_be_bytes().to_vec(), res].concat());
    let p = f.dir.join("no-composite.psd");
    std::fs::write(&p, &d).unwrap();
    let i = pn_media::load_image(&p).unwrap();
    let (g, o) = (i.px[0], i.px[(24 * w + 32) as usize]);
    println!("ground {g:?}, over it {o:?}");
    // the ground, and half of it multiplied by orange
    let want = [0.25, 0.5, 0.75].iter().zip([1.0, 0.5, 0.0]).map(|(b, s)| b * (1.0 - 0.502) + b * s * 0.502).collect::<Vec<_>>();
    assert!((g[0] - 0.25).abs() < 0.01 && (g[2] - 0.75).abs() < 0.01, "{g:?}");
    assert!((0..3).all(|k| (o[k] - want[k] as f32).abs() < 0.01), "{o:?} {want:?}");
    let m = f.call("media_import", json!({"paths": [p]}));
    println!("{m}");
}
