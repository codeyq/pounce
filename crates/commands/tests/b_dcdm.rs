//! X'Y'Z' of digital cinema (SMPTE ST 428-1) through the colour management, as any other source: a J2C of the cinema profile and an MXF of it are
//! clips of the space "dcdm", and the viewer shows what the clauses say that their codes are.
mod common;
use common::*;
use pn_base::*;
use serde_json::json;

/// XYZ (1 = the white of 48 cd/m²) as X'Y'Z' of 12 bits: H.273 Table 3, value 17, V = (48 · L / 52.37)^(1/2.6), and 4095 · V rounded (ST 428-1).
fn code(xyz: [f64; 3]) -> [i32; 3] {
    xyz.map(|l| (4095.0 * (48.0 * l / 52.37).powf(1.0 / 2.6)).round() as i32)
}
/// The matrix of BT.709 (H.273 Table 2, value 1: primaries and the white of D65) from its chromaticities (SMPTE RP 177): RGB to XYZ.
fn bt709() -> [[f64; 3]; 3] {
    let xyz = |(x, y): (f64, f64)| [x / y, 1.0, (1.0 - x - y) / y];
    let p = [xyz((0.64, 0.33)), xyz((0.30, 0.60)), xyz((0.15, 0.06))];
    let w = xyz((0.3127, 0.3290));
    // the shares of the primaries in white: p^T s = w (Cramer)
    let m = |c: usize| -> [[f64; 3]; 3] { std::array::from_fn(|i| std::array::from_fn(|j| if j == c { w[i] } else { p[j][i] })) };
    let det = |a: [[f64; 3]; 3]| {
        a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
    };
    let d = det(std::array::from_fn(|i| std::array::from_fn(|j| p[j][i])));
    let s: [f64; 3] = std::array::from_fn(|c| det(m(c)) / d);
    std::array::from_fn(|i| std::array::from_fn(|j| p[j][i] * s[j]))
}
fn solve(m: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    let det = |a: [[f64; 3]; 3]| {
        a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
    };
    let d = det(m);
    std::array::from_fn(|c| det(std::array::from_fn(|i| std::array::from_fn(|j| if j == c { v[i] } else { m[i][j] }))) / d)
}
/// What a viewer of Rec.709 (BT.1886, gamma 2.4) shows of codes of X'Y'Z': their light (H.273 value 17 the other way), in the primaries of BT.709
/// with no white adapted (ST 428-1 says colours as they are), and the curve of the display.
fn shown(c: [i32; 3]) -> [f64; 3] {
    let l = c.map(|v| (v as f64 / 4095.0).powf(2.6) * 52.37 / 48.0);
    solve(bt709(), l).map(|v| v.clamp(0.0, 1.0).powf(1.0 / 2.4))
}

#[test]
fn xyz_is_seen_as_it_is() {
    let _home = Home::new();
    let k = empty("b-dcdm");
    let m = bt709();
    let of = |rgb: [f64; 3]| -> [f64; 3] { std::array::from_fn(|i| (0..3).map(|j| m[i][j] * rgb[j]).sum()) };
    let d65 = [0.3127 / 0.3290, 1.0, (1.0 - 0.3127 - 0.3290) / 0.3290];
    let dci = [0.314 / 0.351, 1.0, (1.0 - 0.314 - 0.351) / 0.351];
    // patches: white of D65 at half, of DCI at 0.4, grey of 18 %, a red, a green-blue and a dark blue of BT.709, black
    let patches: Vec<[i32; 3]> = [
        d65.map(|v| v * 0.5),
        dci.map(|v| v * 0.4),
        d65.map(|v| v * 0.18),
        of([0.6, 0.05, 0.03]),
        of([0.04, 0.5, 0.35]),
        of([0.01, 0.02, 0.2]),
        [0.0; 3],
    ]
    .into_iter()
    .map(code)
    .collect();
    let (w, h) = (16 * patches.len() as u32, 16u32);
    let planes: Vec<Vec<i32>> = (0..3).map(|c| (0..w * h).map(|i| patches[(i % w / 16) as usize][c]).collect()).collect();
    let pic = pn_j2k::Picture {
        width: w,
        height: h,
        planes: planes.iter().map(|d| pn_j2k::Plane { data: d, dx: 1, dy: 1, bits: 12, signed: false }).collect(),
    };
    // reversible, the profile of 2K cinema in Rsiz (what says that its pictures are X'Y'Z' where nothing else does)
    let cs = pn_j2k::encode(&pic, &pn_j2k::Settings { rsiz: 3, mct: false, levels: 3, ..Default::default() }).unwrap();
    let j2c = k.dir.join("xyz.j2c");
    std::fs::write(&j2c, &cs).unwrap();
    let mxf = k.dir.join("xyz.mxf");
    let p = pn_mxf::j2k::Pictures { width: w, height: h, rate: (24, 1), rgb: true, chroma: 444, bits: 12, xyz: true, timecode: None };
    pn_mxf::j2k::write(&mut std::fs::File::create(&mxf).unwrap(), &[cs.clone(), cs.clone()], &p, Some(&cs)).unwrap();
    k.ok("project", json!({"op": "new", "name": "DCDM", "discard": true}));
    for f in [&j2c, &mxf] {
        k.ok("media_import", json!({"paths": [f]}));
        let (id, item) = k.p().media.iter().find(|(_, m)| m.path == *f).map(|(i, m)| (*i, m.clone())).unwrap();
        assert_eq!(item.info.color_space, "dcdm", "{}", f.display());
        assert!(item.info.color_reason.contains("ST 428-1"), "{}", item.info.color_reason);
        k.ok("timeline", json!({"op": "from_media", "media": [format!("media:{id}")], "name": f.file_name().unwrap().to_string_lossy()}));
        let p = k.p();
        let s = p.active().unwrap().clone();
        assert_eq!((s.width, s.height), (w, h));
        let img = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, Time::ZERO, &pn_render::RenderOpts::new(w, h)).unwrap());
        for (n, c) in patches.iter().enumerate() {
            let want = shown(*c);
            let px = img.px[(8 * w + 16 * n as u32 + 8) as usize];
            for ch in 0..3 {
                assert!(
                    (px[ch] as f64 - want[ch]).abs() < 2e-3,
                    "{}: patch {n} {c:?} channel {ch}: {} for {}",
                    f.display(),
                    px[ch],
                    want[ch]
                );
            }
        }
    }
}
