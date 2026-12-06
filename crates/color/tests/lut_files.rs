//! cm-lut-formats: LUT files of every kind that is read, against tables whose values are known, and what is written, read again: within 1e-4 (and exactly what
//! was held, where the file can hold it). CLF against the formulas of SMPTE ST 2136-1 and the published constants of camera curves.
use pn_color::lut_text::{parse_dat, parse_pandora, parse_vlt};
use pn_color::{Lut, clf};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn rgb(&mut self, lo: f32, hi: f32) -> [f32; 3] {
        std::array::from_fn(|_| lo + (hi - lo) * self.next())
    }
}
/// Something that mixes channels and is no identity.
fn look(v: [f32; 3]) -> [f32; 3] {
    let l = 0.3 * v[0] + 0.6 * v[1] + 0.1 * v[2];
    [(0.8 * v[0] + 0.2 * l).powf(0.9), 0.9 * v[1] + 0.05, (v[2] * 0.7 + 0.3 * l * l).min(1.0)]
}
fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max)
}
#[track_caller]
fn same(a: &Lut, b: &Lut, lo: f32, hi: f32, most: f32) {
    let mut r = Rng(7);
    for _ in 0..4000 {
        let v = r.rgb(lo, hi);
        assert!(far(a.sample(v), b.sample(v)) <= most, "{v:?}: {:?} and {:?}", a.sample(v), b.sample(v));
    }
}
fn luts() -> Vec<(&'static str, Lut)> {
    let cube = Lut::from_fn(17, "A \"look\" & <more>", look);
    let shaper: Vec<[f32; 3]> = (0..1024).map(|i| i as f32 / 1023.0).map(|x| [x.powf(0.5), x.powf(0.6), x * x]).collect();
    vec![
        ("cube", cube.clone()),
        ("domain", Lut { min: [-0.1; 3], max: [1.5; 3], ..cube.clone() }),
        ("domain of each", Lut { min: [-0.1, 0.0, 0.1], max: [1.5, 1.0, 2.0], ..cube.clone() }),
        ("table", Lut { shaper: shaper.clone(), title: "t".into(), ..Default::default() }),
        ("table with a domain", Lut { shaper: shaper.clone(), shaper_min: [-0.2; 3], shaper_max: [4.0; 3], ..Default::default() }),
        ("shaper and cube", Lut { shaper: shaper.clone(), shaper_min: [0.0; 3], shaper_max: [2.0; 3], ..cube.clone() }),
        ("shaper and cube with a domain", Lut { shaper, shaper_min: [-0.1; 3], shaper_max: [2.0; 3], min: [-0.5; 3], max: [1.25; 3], ..cube }),
    ]
}
#[test]
fn what_is_written_is_read_again() {
    for (name, l) in luts() {
        if name == "cube" {
            assert!(clf::write(&l).unwrap().contains("name=\"A &quot;look&quot; &amp; &lt;more&gt;\""));
        }
        let (back, baked) = clf::parse(&clf::write(&l).unwrap()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert!(!baked, "{name}");
        assert_eq!((back.n, back.shaper.len(), &back.table, &back.shaper), (l.n, l.shaper.len(), &l.table, &l.shaper), "{name}");
        assert_eq!(back.title, l.title, "{name}");
        same(&l, &back, -0.5, 2.5, 2e-6);
        // and by way of a .cube
        let cube = pn_color::lut::parse_cube(&l.to_cube()).unwrap();
        let (again, _) = clf::parse(&clf::write(&cube).unwrap()).unwrap();
        same(&l, &again, -0.5, 2.5, 1e-4);
        same(&cube, &pn_color::lut::parse_cube(&again.to_cube()).unwrap(), -0.5, 2.5, 1e-4);
    }
}
/// The same table in every format: it is the same LUT.
#[test]
fn tables_of_every_maker() {
    for n in [2usize, 9, 17, 33] {
        let want = Lut::from_fn(n, "x", look);
        let at = |r: usize, g: usize, b: usize| want.table[b * n * n + g * n + r];
        let blue_fast = || (0..n * n * n).map(|i| at(i / (n * n), i / n % n, i % n));
        let mut dat = format!("# Made by hand\n3DLUTSIZE {n}\n");
        blue_fast().for_each(|v| dat.push_str(&format!("{} {} {}\r\n", v[0], v[1], v[2])));
        let l = parse_dat(&dat).unwrap();
        same(&l, &want, 0.0, 1.0, 1e-6);
        assert_eq!(l.title, "Made by hand");
        if n == 33 {
            same(&parse_dat(&dat.replace("3DLUTSIZE 33\n", "")).unwrap(), &want, 0.0, 1.0, 1e-6);
        }
        let mut mga = format!("# a comment\nchannel 3d\nin {}\nout 65536\n\nformat lut\n\nvalues\tred\tgreen\tblue\n", n * n * n);
        let mut m3d = format!("in {}\nout 4096\nvalues green blue red\n", n * n * n);
        for (i, v) in blue_fast().enumerate() {
            let q = v.map(|x| (x * 65535.0).round());
            mga.push_str(&format!("{i}\t{}\t{}\t{}\n", q[0], q[1], q[2]));
            let q = v.map(|x| (x * 4095.0).round());
            m3d.push_str(&format!("{} {} {}\n", q[1], q[2], q[0]));
        }
        same(&parse_pandora(&mga).unwrap(), &want, 0.0, 1.0, 1e-4);
        same(&parse_pandora(&m3d).unwrap(), &want, 0.0, 1.0, 1.3e-4);
        let mut vlt = format!("# panasonic vlt file version 1.0\n# source vlt file \"My look\"\nLUT_3D_SIZE {n}\n\n");
        for v in &want.table {
            let q = v.map(|x| (x * 4095.0).round());
            vlt.push_str(&format!("{} {} {}\n", q[0], q[1], q[2]));
        }
        let l = parse_vlt(&vlt).unwrap();
        same(&l, &want, 0.0, 1.0, 1.3e-4);
        assert_eq!(l.title, "My look");
        // what is not whole is refused
        for (name, text) in [("dat", &dat), ("mga", &mga), ("m3d", &m3d), ("vlt", &vlt)] {
            let short = text.trim_end().rsplit_once('\n').unwrap().0;
            let parse = |t: &str| match name {
                "dat" => parse_dat(t),
                "vlt" => parse_vlt(t),
                _ => parse_pandora(t),
            };
            assert!(parse(short).is_err(), "{name} of {n}");
            assert!(parse(&format!("{text}nonsense here\n")).is_err(), "{name} of {n}");
            assert!(parse("").is_err() && parse("\u{0}\u{1}").is_err());
        }
        assert!(parse_pandora(&mga.replace("out 65536", "out 1024")).is_err() && parse_pandora(&mga.replace("channel 3d", "channel 1d")).is_err());
        assert!(parse_pandora(&mga.replace(&format!("in {}", n * n * n), "in 7")).is_err());
        assert!(parse_vlt(&vlt.replacen("\n0 ", "\n-5 ", 1)).is_err() || !vlt.contains("\n0 "));
    }
}
fn list(body: &str) -> String {
    format!("<?xml version=\"1.0\"?>\n<!-- made by hand -->\n<ProcessList xmlns=\"urn:AMPAS:CLF:v3.0\" id=\"a\" name=\"A list\" compCLFversion=\"3.0\">\n<Description>of <![CDATA[ <things> ]]></Description>\n{body}\n</ProcessList>\n")
}
/// A list and what it does, at places.
#[track_caller]
fn does(body: &str, most: f64, f: impl Fn([f64; 3]) -> [f64; 3]) {
    let (l, _) = clf::parse(&list(body)).unwrap_or_else(|e| panic!("{body}: {e:#}"));
    let mut r = Rng(3);
    for k in 0..3000 {
        let v = if k < 11 { [k as f32 / 10.0; 3] } else { r.rgb(0.0, 1.0) };
        let want = f(v.map(f64::from));
        let got = l.sample(v);
        for c in 0..3 {
            assert!((got[c] as f64 - want[c]).abs() <= most * want[c].abs().max(1.0), "{body}\nat {v:?}: {got:?} instead of {want:?}");
        }
    }
}
const D: &str = "inBitDepth=\"32f\" outBitDepth=\"32f\"";
#[test]
fn processes_do_what_they_say() {
    // a range moves and holds; with noClamp it only moves
    does(&format!("<Range {D}><minInValue>0.25</minInValue><maxInValue>0.75</maxInValue><minOutValue>0.1</minOutValue><maxOutValue>0.9</maxOutValue></Range>"), 1e-5, |v| v.map(|x| (0.1 + (x - 0.25) * 1.6).clamp(0.1, 0.9)));
    does(&format!("<Range {D} style=\"noClamp\"><minInValue>0.25</minInValue><maxInValue>0.75</maxInValue><minOutValue>0.1</minOutValue><maxOutValue>0.9</maxOutValue></Range>"), 1e-5, |v| v.map(|x| 0.1 + (x - 0.25) * 1.6));
    does(&format!("<Range {D}><minInValue>0.2</minInValue><minOutValue>0.2</minOutValue></Range>"), 1e-5, |v| v.map(|x| x.max(0.2)));
    // in code values: 64 to 940 of 10 bits is 0 to 1
    does("<Range inBitDepth=\"10i\" outBitDepth=\"32f\"><minInValue>64</minInValue><maxInValue>940</maxInValue><minOutValue>0</minOutValue><maxOutValue>1</maxOutValue></Range>", 2e-5, |v| v.map(|x| ((x * 1023.0 - 64.0) / 876.0).clamp(0.0, 1.0)));
    // a matrix, with an offset, in code values
    let m = [[0.7, 0.2, 0.1], [0.05, 0.9, 0.05], [0.0, 0.3, 0.7]];
    let mul = |v: [f64; 3]| -> [f64; 3] { std::array::from_fn(|r| (0..3).map(|c| m[r][c] * v[c]).sum()) };
    does(&format!("<Matrix {D}><Array dim=\"3 3\">0.7 0.2 0.1 0.05 0.9 0.05 0 0.3 0.7</Array></Matrix>"), 2e-5, mul);
    does(&format!("<Matrix {D}><Array dim=\"3 4\">0.7 0.2 0.1 0.02 0.05 0.9 0.05 -0.03 0 0.3 0.7 0.1</Array></Matrix>"), 2e-5, |v| {
        let o = mul(v);
        [o[0] + 0.02, o[1] - 0.03, o[2] + 0.1]
    });
    does("<Matrix inBitDepth=\"10i\" outBitDepth=\"12i\"><Array dim=\"3 4\">4 0 0 100 0 4 0 0 0 0 2 0</Array></Matrix>", 2e-5, |v| [(v[0] * 1023.0 * 4.0 + 100.0) / 4095.0, v[1] * 1023.0 * 4.0 / 4095.0, v[2] * 1023.0 * 2.0 / 4095.0]);
    // tables: one column for all, three, of code values
    does(&format!("<LUT1D {D}><Array dim=\"3 1\">0 0.25 1</Array></LUT1D>"), 1e-6, |v| v.map(|x| if x < 0.5 { x * 0.5 } else { 0.25 + (x - 0.5) * 1.5 }));
    does("<LUT1D inBitDepth=\"32f\" outBitDepth=\"10i\"><Array dim=\"2 3\">0 1023 0 1023 0 511.5</Array></LUT1D>", 1e-6, |v| [v[0], 1.0 - v[1], v[2] * 0.5]);
    // a cube of two a side: red is the slowest in the file
    does(&format!("<LUT3D {D}><Array dim=\"2 2 2 3\">0 0 0  0 0 1  0 1 0  0 1 1  0.5 0 0  0.5 0 1  0.5 1 0  0.5 1 1</Array></LUT3D>"), 1e-6, |v| [v[0] * 0.5, v[1], v[2]]);
    // a list of several: in their order
    does(&format!("<LUT1D {D}><Array dim=\"2 1\">0 0.5</Array></LUT1D><Matrix {D}><Array dim=\"3 3\">0.7 0.2 0.1 0.05 0.5 0.05 0 0.3 0.4</Array></Matrix><LUT1D {D}><Array dim=\"2 1\">1 0</Array></LUT1D>"), 1e-3, |v| {
        let v = v.map(|x| x * 0.5);
        [0.7 * v[0] + 0.2 * v[1] + 0.1 * v[2], 0.05 * v[0] + 0.5 * v[1] + 0.05 * v[2], 0.3 * v[1] + 0.4 * v[2]].map(|x| 1.0 - x)
    });
    // what is bypassed is not there; what describes it does nothing
    does(&format!("<InputDescriptor>x</InputDescriptor><LUT1D {D} bypass=\"true\"><Array dim=\"2 1\">1 0</Array></LUT1D><LUT1D {D}><Array dim=\"2 1\">0 0.5</Array></LUT1D>"), 1e-6, |v| v.map(|x| x * 0.5));
    // a CDL, forwards, backwards, without holding
    let sop = "<SOPNode><Slope>1.2 1 0.9</Slope><Offset>0.02 -0.05 0</Offset><Power>0.9 1 1.2</Power></SOPNode>";
    let forward = |v: [f64; 3], sat: f64, hold: bool| -> [f64; 3] {
        let h = |x: f64| if hold { x.clamp(0.0, 1.0) } else { x };
        let o: [f64; 3] = std::array::from_fn(|c| {
            let x = h(v[c] * [1.2, 1.0, 0.9][c] + [0.02, -0.05, 0.0][c]);
            if x >= 0.0 { x.powf([0.9, 1.0, 1.2][c]) } else { x }
        });
        let l = 0.2126 * o[0] + 0.7152 * o[1] + 0.0722 * o[2];
        o.map(|x| h(l + sat * (x - l)))
    };
    does(&format!("<ASC_CDL {D} style=\"Fwd\">{sop}<SatNode><Saturation>0.8</Saturation></SatNode></ASC_CDL>"), 2e-3, |v| forward(v, 0.8, true));
    does(&format!("<ASC_CDL {D} style=\"FwdNoClamp\">{sop}</ASC_CDL>"), 1e-4, |v| forward(v, 1.0, false));
    does(&format!("<ASC_CDL {D} style=\"FwdNoClamp\">{sop}</ASC_CDL><ASC_CDL {D} style=\"RevNoClamp\">{sop}</ASC_CDL>"), 2e-3, |v| v);
}
#[test]
fn curves_are_the_published_ones() {
    let log = |style: &str, p: &str| format!("<Log {D} style=\"{style}\"><LogParams {p}/></Log>");
    does(&format!("<Log {D} style=\"antiLog10\"/>"), 2e-4, |v| v.map(|x| 10f64.powf(x)));
    does(&format!("<Log {D} style=\"antiLog2\"/>"), 1e-4, |v| v.map(|x| x.exp2()));
    does(&format!("<Range {D} style=\"noClamp\"><minInValue>0</minInValue><maxInValue>1</maxInValue><minOutValue>0.5</minOutValue><maxOutValue>2</maxOutValue></Range><Log {D} style=\"log2\"/>"), 1e-4, |v| v.map(|x| (0.5 + 1.5 * x).log2()));
    // S-Log3 as a camera curve of the list, against the curve of the program (Sony): both ways
    let p = "base=\"10\" logSideSlope=\"0.255620723362659\" logSideOffset=\"0.410557184750733\" linSideSlope=\"5.26315789473684\" linSideOffset=\"0.0526315789473684\" linSideBreak=\"0.01125\" linearSlope=\"6.62194371177582\"";
    does(&log("cameraLinToLog", p), 2e-4, |v| v.map(|x| pn_color::Transfer::SLog3.encode(x)));
    does(&log("cameraLogToLin", p), 5e-4, |v| v.map(|x| pn_color::Transfer::SLog3.decode(x)));
    // without a slope the line goes on as steep as the curve is there
    let q = "base=\"2\" logSideSlope=\"0.1\" logSideOffset=\"0.4\" linSideSlope=\"4\" linSideOffset=\"0.05\" linSideBreak=\"0.02\"";
    let curve = |x: f64| 0.1 * (4.0 * x + 0.05).log2() + 0.4;
    let steep = 0.1 * 4.0 / ((4.0 * 0.02 + 0.05) * 2f64.ln());
    does(&log("cameraLinToLog", q), 2e-4, |v| v.map(|x| if x <= 0.02 { curve(0.02) + steep * (x - 0.02) } else { curve(x) }));
    does(&log("linToLog", "base=\"2\" logSideSlope=\"0.1\" logSideOffset=\"0.6\" linSideSlope=\"0.9\" linSideOffset=\"0.1\""), 1e-4, |v| v.map(|x| 0.1 * (0.9 * x + 0.1).log2() + 0.6));
    does(&log("logToLin", "base=\"2\" logSideSlope=\"0.5\" logSideOffset=\"0.6\" linSideSlope=\"0.9\" linSideOffset=\"0.1\""), 1e-4, |v| v.map(|x| (((x - 0.6) / 0.5).exp2() - 0.1) / 0.9));
    // the channels may have their own
    does(&format!("<Exponent {D} style=\"basicFwd\"><ExponentParams channel=\"R\" exponent=\"2\"/><ExponentParams channel=\"G\" exponent=\"1.5\"/><ExponentParams channel=\"B\" exponent=\"1\"/></Exponent>"), 1e-4, |v| [v[0].powi(2), v[1].powf(1.5), v[2]]);
    does(&format!("<Exponent {D} style=\"basicRev\"><ExponentParams exponent=\"2.4\"/></Exponent>"), 2e-3, |v| v.map(|x| x.powf(1.0 / 2.4)));
    // the sRGB of the list is the one of the program
    let e = |s: &str| format!("<Exponent {D} style=\"{s}\"><ExponentParams exponent=\"2.4\" offset=\"0.055\"/></Exponent>");
    does(&e("monCurveFwd"), 1e-4, |v| v.map(|x| pn_color::Transfer::Srgb.decode(x)));
    does(&e("monCurveRev"), 4e-4, |v| v.map(|x| pn_color::Transfer::Srgb.encode(x)));
    // below 0: held, mirrored, as it is
    let below = format!("<Range {D} style=\"noClamp\"><minInValue>0</minInValue><maxInValue>1</maxInValue><minOutValue>-1</minOutValue><maxOutValue>1</maxOutValue></Range>");
    let g = |s: &str| format!("{below}<Exponent {D} style=\"{s}\"><ExponentParams exponent=\"2\" offset=\"0.1\"/></Exponent>");
    does(&g("basicFwd"), 1e-4, |v| v.map(|x| (2.0 * x - 1.0).max(0.0).powi(2)));
    does(&g("basicMirrorFwd"), 1e-4, |v| v.map(|x| (2.0 * x - 1.0) * (2.0 * x - 1.0).abs()));
    does(&g("basicPassThruFwd"), 1e-4, |v| v.map(|x| 2.0 * x - 1.0).map(|x| if x > 0.0 { x * x } else { x }));
    // a table over every half float
    let rows: String = (0..65536u32).map(|h| { let (e, m) = ((h >> 10 & 31) as i32, (h & 1023) as f64); let x = if e == 31 { 0.0 } else if e == 0 { m * 2f64.powi(-24) } else { (1.0 + m / 1024.0) * 2f64.powi(e - 15) }; format!("{}\n", if h & 0x8000 != 0 { -x * 0.5 } else { x * 0.5 }) }).collect();
    does(&format!("<LUT1D {D} halfDomain=\"true\"><Array dim=\"65536 1\">{rows}</Array></LUT1D>"), 1e-5, |v| v.map(|x| x * 0.5));
}
/// What a file does not say clearly is refused, with what it is; nothing panics.
#[test]
fn what_is_not_read_is_said() {
    for (body, why) in [
        ("".into(), "empty"),
        (format!("<LUT2D {D}/>"), "LUT2D"),
        ("<LUT1D inBitDepth=\"9i\" outBitDepth=\"32f\"><Array dim=\"2 1\">0 1</Array></LUT1D>".into(), "9i"),
        (format!("<LUT1D {D}><Array dim=\"3 1\">0 1</Array></LUT1D>"), "2 numbers"),
        (format!("<LUT1D {D}><Array dim=\"2 1\">0 x</Array></LUT1D>"), "'x'"),
        (format!("<LUT1D {D} rawHalfs=\"true\"><Array dim=\"2 1\">0 1</Array></LUT1D>"), "rawHalfs"),
        (format!("<LUT1D {D} halfDomain=\"true\"><Array dim=\"2 1\">0 1</Array></LUT1D>"), "65536"),
        (format!("<LUT3D {D}><Array dim=\"2 2 3 3\">0</Array></LUT3D>"), "LUT3D"),
        (format!("<LUT3D {D}><Array dim=\"2 2 2 3\">0 1 2</Array></LUT3D>"), "3 numbers"),
        (format!("<Matrix {D}><Array dim=\"2 2\">1 0 0 1</Array></Matrix>"), "Matrix"),
        (format!("<Log {D} style=\"ln\"/>"), "'ln'"),
        (format!("<Log {D} style=\"cameraLinToLog\"><LogParams base=\"2\"/></Log>"), "linSideBreak"),
        (format!("<Exponent {D} style=\"basicFwd\"/>"), "exponent"),
        (format!("<Exponent {D} style=\"monCurveFwd\"><ExponentParams exponent=\"0.5\" offset=\"0.1\"/></Exponent>"), "no curve"),
        (format!("<ASC_CDL {D} style=\"Rev\"><SOPNode><Slope>0 1 1</Slope></SOPNode></ASC_CDL>"), "turned round"),
        (format!("<ASC_CDL {D}><SOPNode><Slope>1 1</Slope></SOPNode></ASC_CDL>"), "three numbers"),
        (format!("<Range {D}><minInValue>1</minInValue><maxInValue>0</maxInValue><minOutValue>0</minOutValue><maxOutValue>1</maxOutValue></Range>"), "exceed"),
    ] {
        let e = format!("{:#}", clf::parse(&list(&body)).map(|_| ()).unwrap_err());
        assert!(e.contains(why), "{body}: {e}");
    }
    assert!(clf::parse("<LUT/>").is_err() && clf::parse("").is_err() && clf::parse("no xml at all").is_err());
    // cut off anywhere, or with a letter changed: refused or read, never a panic
    let whole = list(&format!("<LUT1D {D}><Array dim=\"2 1\">0 1</Array></LUT1D><Matrix {D}><Array dim=\"3 3\">1 0 0 0 1 0 0 0 1</Array></Matrix>"));
    for i in (0..whole.len()).filter(|i| whole.is_char_boundary(*i)) {
        let _ = clf::parse(&whole[..i]);
        let mut b = whole.clone().into_bytes();
        b[i] = b"<>/\"=x 0"[i % 8];
        let _ = clf::parse(&String::from_utf8_lossy(&b));
    }
}
/// A look for other programs of ACES is light of ACES2065-1 to the same, through codes of ACEScct: a table that does nothing does nothing, at every brightness; another one
/// does in it what it does to the codes.
#[test]
fn a_look_of_aces_is_of_light() {
    let chain = |l: &Lut| clf::Chain::parse(&clf::aces_look(l, "A & B").unwrap()).unwrap();
    let cct = pn_color::space("acescct");
    let (to, back) = (pn_color::Gamut::Ap0.to(pn_color::Gamut::Ap1), pn_color::Gamut::Ap1.to(pn_color::Gamut::Ap0));
    let more = |c: [f32; 3]| [c[0] + 0.02, c[1] * 0.98, c[2]];
    let (none, some) = (chain(&Lut::identity(9)), chain(&Lut::from_fn(33, "x", more)));
    for c in [[0.18; 3], [0.001, 0.002, 0.004], [4.0, 1.0, 0.3], [60.0, 80.0, 20.0], [0.0; 3]] {
        let c = back.apply(c);
        let a = none.apply(c);
        assert!((0..3).all(|i| (a[i] - c[i]).abs() < 2e-5 * c[i].abs().max(0.05)), "{c:?} {a:?}");
        let codes = to.apply(c).map(|v| cct.tf.encode(v) as f32);
        let (b, want) = (some.apply(c), back.apply(more(codes).map(|v| cct.tf.decode(v as f64))));
        assert!((0..3).all(|i| (b[i] - want[i]).abs() < 2e-3 * want[i].abs().max(0.05)), "{c:?} {b:?} {want:?}");
    }
}
